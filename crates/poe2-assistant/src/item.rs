//! Evaluation of an item copied from the game on a build.

use std::path::Path;

use std::collections::BTreeMap;

use anyhow::{Context, Error, Result, bail};
use poe2_advisor::{
    Focus, ItemComparison, ItemHeader, Rarity, Verdict, Weights, compare_item, diagnose,
    is_unidentified, level_alert, outdated_tree_alert, parse_item_header, stack_size,
};
use poe2_build_io::{build_xml_from_text, parse_game_build};
use poe2_market::{NinjaClient, UreqTransport};
use poe2_model::{
    Attribute, BuildSteps, CraftItem, ExampleItem, ImportOptions, Resistances, TradeItem,
};
use poe2_pob::PobEngine;

use crate::{
    chances::CraftPool,
    craft::{CraftReport, craft_report},
    endgame_item::{is_endgame_item, read as read_endgame_item},
    market::{has_reference_price, pick_league, reference_price},
    pasted::{Refusal, is_game_text},
    placement::{Placement, best_placement, placement_in},
    sheet::CharacterSheet,
    upgrade::{SlotReport, slot_report},
};

/// Maximum size of an item text. A real item is ~1 KB; the bound protects
/// against any input (file, standard input, clipboard).
pub const MAX_ITEM_BYTES: u64 = 64 * 1024;

/// A PoB2 engine with a loaded build. Only one per process (PoB2 changes the
/// working directory); the type is not `Send` (Lua).
pub struct ItemEvaluator {
    engine: PobEngine,
    xml: String,
    stats: poe2_model::Stats,
    /// What was lost or guessed when `xml` was converted from the text of a `.build` file.
    notes: Vec<String>,
    /// Set when PoB2 could not be put back on `xml` after a failed load: the engine then
    /// holds an unknown build, and every read refuses to answer from it.
    poisoned: bool,
}

/// A build PoB2 accepted.
struct Loaded {
    xml: String,
    stats: poe2_model::Stats,
    notes: Vec<String>,
}

/// What a poisoned evaluator answers.
const UNUSABLE: &str = "PoB2 engine unusable: restart the app";

/// Result of the evaluation of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemReport {
    /// Header of the item.
    pub header: ItemHeader,
    /// Replaced slot: the most advantageous one ("Ring 2"…).
    pub slot: String,
    /// Gain in the other valid slots (ring, flask…), if any.
    pub alternatives: Vec<(String, f64)>,
    /// Judgement against the build.
    pub comparison: ItemComparison,
    /// The resistances of the character, without the item then with it.
    pub resistances: [Resistances; 2],
    /// Whether it was measured with the runes or the anoint of the item it replaces.
    pub borrowed: bool,
}

/// Digits in a row that no item and no build ever has. PoB2 takes minutes to read a number of
/// a thousand digits.
const ENDLESS_NUMBER: usize = 60;

fn has_endless_number(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit())
        .any(|digits| digits.len() > ENDLESS_NUMBER)
}

/// Refuses a text that cannot be an item copied from the game.
fn check_item_text(text: &str) -> Result<()> {
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_ITEM_BYTES {
        bail!(
            "item text too long (more than {} KB): this is not an item copied from the game",
            MAX_ITEM_BYTES / 1024
        );
    }
    if has_endless_number(text) {
        bail!("this text is not an item copied from the game");
    }
    Ok(())
}

impl ItemEvaluator {
    /// Starts PoB2 (~3 s) and loads `build_text`.
    ///
    /// # Errors
    ///
    /// Those of [`ItemEvaluator::start_with`].
    pub fn start(pob_src: &Path, build_text: &str) -> Result<Self> {
        Self::start_with(pob_src, build_text, &ImportOptions::default())
    }

    /// Starts PoB2 (~3 s) and loads `build_text`: a build code, a build XML, or the content of a
    /// game `.build` file, converted as `options` says.
    ///
    /// # Errors
    ///
    /// PoB2 startup, unreadable text, or build refused by PoB2.
    pub fn start_with(pob_src: &Path, build_text: &str, options: &ImportOptions) -> Result<Self> {
        let engine = PobEngine::start(pob_src).context("starting PoB2")?;
        let loaded = Self::load(&engine, build_text, options)?;
        Ok(Self {
            engine,
            xml: loaded.xml,
            stats: loaded.stats,
            notes: loaded.notes,
            poisoned: false,
        })
    }

    /// Replaces the current build.
    ///
    /// # Errors
    ///
    /// Those of [`ItemEvaluator::set_build_with`].
    pub fn set_build(&mut self, build_text: &str) -> Result<()> {
        self.set_build_with(build_text, &ImportOptions::default())
    }

    /// Replaces the current build by `build_text`, read as [`ItemEvaluator::start_with`] does.
    ///
    /// # Errors
    ///
    /// Build text unreadable, or refused by PoB2. PoB2 can refuse a
    /// build after it started loading it and is then left without a usable build, so on
    /// a refusal the previous build is loaded again; the previous build stays the
    /// current one. If that reload fails too the evaluator is poisoned: every read then
    /// answers "PoB2 engine unusable: restart the app".
    pub fn set_build_with(&mut self, build_text: &str, options: &ImportOptions) -> Result<()> {
        self.ensure_usable()?;
        match Self::load(&self.engine, build_text, options) {
            Ok(loaded) => {
                self.xml = loaded.xml;
                self.stats = loaded.stats;
                self.notes = loaded.notes;
                Ok(())
            }
            Err(error) => {
                if let Err(restore) = Self::load_xml(&self.engine, &self.xml) {
                    self.poisoned = true;
                    return Err(error
                        .context(format!(
                            "and the previous build could not be restored ({restore:#}): {UNUSABLE}"
                        ))
                        .context(Refusal::Broken));
                }
                Err(error)
            }
        }
    }

    /// What was lost or guessed when the current build was converted from a `.build` file.
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Puts the current build on one of the steps its author prepared
    /// ([`CharacterSheet::steps`](crate::sheet::CharacterSheet)).
    ///
    /// # Errors
    ///
    /// The build has no such step (nothing changes), or PoB2 fails.
    pub fn show_step(&mut self, step: &str) -> Result<()> {
        self.ensure_usable()?;
        self.engine
            .show_step(step)
            .context("showing a step of the build")?;
        self.xml = self.engine.export_build_xml().context("keeping the step")?;
        self.stats = self.engine.stats().context("stats of the step")?;
        Ok(())
    }

    fn ensure_usable(&self) -> Result<()> {
        if self.poisoned {
            return Err(Error::msg(UNUSABLE).context(Refusal::Broken));
        }
        Ok(())
    }

    /// Loads a build code, a build XML, or the text of a game `.build` file.
    fn load(engine: &PobEngine, build_text: &str, options: &ImportOptions) -> Result<Loaded> {
        if has_endless_number(build_text) {
            bail!("unreadable build: it holds a number of more than {ENDLESS_NUMBER} digits");
        }
        let (xml, notes) = if is_game_text(build_text) {
            let game = parse_game_build(build_text).context("unreadable .build file")?;
            let (xml, report) = engine
                .import_game_build_with(&game, options)
                .context("converting the .build file")?;
            (xml, report.warning_lines())
        } else {
            let xml = build_xml_from_text(build_text).context("unreadable build code")?;
            if has_endless_number(&xml) {
                bail!("unreadable build: it holds a number of more than {ENDLESS_NUMBER} digits");
            }
            (xml, Vec::new())
        };
        let stats = Self::load_xml(engine, &xml)?;
        Ok(Loaded { xml, stats, notes })
    }

    fn load_xml(engine: &PobEngine, xml: &str) -> Result<poe2_model::Stats> {
        engine
            .load_build_xml(xml, "base")
            .context("loading the build")?;
        engine.stats().context("stats of the starting build")
    }

    /// The attribute chosen on each attribute passive of the loaded build, by node id (the
    /// target build's choices, read with [`ItemEvaluator::with_other_build`]).
    ///
    /// # Errors
    ///
    /// PoB2 refuses the read.
    pub fn attribute_choices(&self) -> Result<BTreeMap<u32, Attribute>> {
        self.ensure_usable()?;
        self.engine
            .attribute_choices()
            .context("reading the attribute passives")
    }

    /// The passive tree of the loaded build: allocated nodes, points, and the nodes to draw.
    ///
    /// # Errors
    ///
    /// PoB2 refuses the read.
    pub fn passive_tree(&self) -> Result<poe2_model::PassiveTree> {
        self.ensure_usable()?;
        self.engine
            .passive_tree()
            .context("reading the passive tree")
    }

    /// Runs `read` on another build, then puts the engine back on `live_text`.
    ///
    /// This is how the target build is read with the single PoB2 engine of the process:
    /// load it, read its sheet, reload the live build. The live build is put back on any
    /// failure: when `other_text` is refused ([`ItemEvaluator::set_build`] reloads the
    /// previous build) and when `read` fails.
    ///
    /// # Errors
    ///
    /// `other_text` cannot be loaded, `read` fails, or the live build cannot be reloaded;
    /// in that last case the evaluator is poisoned (reads answer "PoB2 engine unusable:
    /// restart the app") rather than answering from the wrong build.
    pub fn with_other_build<R>(
        &mut self,
        other_text: &str,
        live_text: &str,
        read: impl FnOnce(&mut Self) -> Result<R>,
    ) -> Result<R> {
        self.ensure_usable()?;
        self.set_build(other_text)
            .context("loading the other build")?;
        let result = read(self);
        if let Err(error) = self.set_build(live_text) {
            // `set_build` would restore the other build, which is the wrong one here.
            self.poisoned = true;
            return Err(error
                .context(format!(
                    "reloading the live build after reading the other one: {UNUSABLE}"
                ))
                .context(Refusal::Broken));
        }
        result
    }

    /// Stats of the current build, without an item.
    #[must_use]
    pub fn base_stats(&self) -> &poe2_model::Stats {
        &self.stats
    }

    /// Snapshot of the loaded build for the desktop app's main window. The engine stays
    /// on the build; the caller adds the file name with
    /// [`CharacterSheet::with_build_file`].
    ///
    /// # Errors
    ///
    /// PoB2 refuses one of the reads (character, equipped items, skill groups).
    pub fn sheet(&self) -> Result<CharacterSheet> {
        self.ensure_usable()?;
        let info = self.engine.character().context("reading the character")?;
        let items = self
            .engine
            .equipped_items()
            .context("reading the equipped items")?;
        let groups = self
            .engine
            .skill_groups()
            .context("reading the skill groups")?;
        // Only a list to choose from: the build is shown without it.
        let steps = self.engine.steps().unwrap_or_else(|error| {
            eprintln!("steps of the build not read: {error}");
            BuildSteps::default()
        });
        let mut alerts = diagnose(&self.stats);
        // First: it says how far the other numbers can be trusted.
        alerts.splice(0..0, outdated_tree_alert(&info));
        Ok(
            CharacterSheet::from_parts(&info, &self.stats, &alerts, &items, &groups)
                .with_conversion_warnings(self.notes.clone())
                .with_steps(steps),
        )
    }

    /// Equips `item_text` (text copied from the game) in the build and compares it to the
    /// starting build. The engine is then put back on the original build.
    ///
    /// # Errors
    ///
    /// Text too long or without a recognised header, PoB2 refusal (unknown item, no
    /// compatible slot), or engine become unusable.
    pub fn evaluate(&self, item_text: &str, focus: Focus) -> Result<ItemReport> {
        self.judged(item_text, focus, |weights| {
            if is_unidentified(item_text) {
                bail!("identify it first: its mods are hidden");
            }
            best_placement(&self.engine, &self.xml, item_text, &self.stats, weights)
                .context("PoB2 could not equip this item")
        })
    }

    /// [`ItemEvaluator::evaluate`] in `slot`, even when another one would suit the item better.
    ///
    /// # Errors
    ///
    /// Those of [`ItemEvaluator::evaluate`], or an item that does not go in `slot`.
    pub fn evaluate_in(&self, item_text: &str, slot: &str, focus: Focus) -> Result<ItemReport> {
        self.judged(item_text, focus, |weights| {
            placement_in(
                &self.engine,
                &self.xml,
                item_text,
                slot,
                &self.stats,
                weights,
            )
            .with_context(|| format!("PoB2 could not equip this item in {slot}"))
        })
    }

    /// Tries the item where `place` puts it, and judges it against the build.
    fn judged(
        &self,
        item_text: &str,
        focus: Focus,
        place: impl FnOnce(&Weights) -> Result<Placement>,
    ) -> Result<ItemReport> {
        self.ensure_usable()?;
        check_item_text(item_text)?;
        let header = parse_item_header(item_text)?;
        let weights = Weights::for_focus(focus);
        let character = self.engine.character().context("reading the character")?;
        let placement = place(&weights)?;
        Ok(report(
            item_text,
            header,
            placement,
            character.level,
            &weights,
        ))
    }
}

impl ItemEvaluator {
    /// The item in the trade site's terms, for a search of similar items. Nothing is sent.
    ///
    /// # Errors
    ///
    /// PoB2 does not recognise the item, or the engine is unusable.
    pub fn trade_item(&self, item_text: &str) -> Result<TradeItem> {
        self.ensure_usable()?;
        check_item_text(item_text)?;
        self.engine
            .trade_item(item_text)
            .context("PoB2 could not describe this item for the trade site")
    }

    /// The build items are compared with, in PoB2's XML.
    #[must_use]
    pub fn build_text(&self) -> &str {
        &self.xml
    }

    /// What would improve `slot` most for this build. Nothing is sent. The engine is put
    /// back on the build afterwards.
    ///
    /// # Errors
    ///
    /// Unknown slot, PoB2 refusal, or engine unusable.
    pub fn slot_upgrades(&self, slot: &str, focus: Focus) -> Result<SlotReport> {
        self.ensure_usable()?;
        let weights = Weights::for_focus(focus);
        let found = self
            .engine
            .slot_upgrades(slot, weights.damage, weights.defence)
            .with_context(|| format!("PoB2 could not look for upgrades for {slot}"))?;
        let try_on = |item: &Option<ExampleItem>| {
            item.as_ref()
                .map(|item| self.try_on(&item.text, slot, &weights))
                .transpose()
        };
        let (example, best) = (try_on(&found.example)?, try_on(&found.best)?);
        Ok(slot_report(
            slot,
            &found,
            example.as_ref().map(|(change, item)| (change, item)),
            best.as_ref().map(|(change, item)| (change, item)),
            &self.stats,
        ))
    }

    /// Wears a made-up item in `slot`, then puts the build back.
    fn try_on(
        &self,
        text: &str,
        slot: &str,
        weights: &Weights,
    ) -> Result<(ItemComparison, TradeItem)> {
        let worn = self
            .engine
            .equip_item_in(text, slot)
            .and_then(|_| self.engine.stats());
        // Put back on the build before any error leaves.
        let restored = self.engine.load_build_xml(&self.xml, "base");
        let stats = worn.context("PoB2 could not equip the example item")?;
        restored?;
        let described = self
            .engine
            .trade_item(text)
            .context("PoB2 could not describe the example item")?;
        Ok((compare_item(&self.stats, &stats, weights), described))
    }

    /// Crafting advice for an item, worn or not. `slot`: where it is worn; `None` picks the
    /// slot where it does best. Nothing is sent, and the build is not changed.
    ///
    /// # Errors
    ///
    /// Text that is not an item, an item that is never crafted, or engine unusable.
    pub fn craft(&self, item_text: &str, slot: Option<&str>, focus: Focus) -> Result<CraftReport> {
        let report = if let Some((name, item)) = endgame(item_text)? {
            craft_report(&name, "", &item, &self.stats, &Weights::for_focus(focus))
        } else {
            let (name, slot, weights) = self.craft_place(item_text, slot, focus)?;
            let item = self.engine.craft_item(item_text, &slot)?;
            craft_report(&name, &slot, &item, &self.stats, &weights)
        };
        Ok(CraftReport {
            text: item_text.to_owned(),
            ..report
        })
    }

    /// The same item measured tier by tier, to work out what each orb brings on average.
    ///
    /// # Errors
    ///
    /// Those of [`ItemEvaluator::craft`].
    pub fn craft_pool(
        &self,
        item_text: &str,
        slot: Option<&str>,
        focus: Focus,
    ) -> Result<CraftPool> {
        if let Some((_, item)) = endgame(item_text)? {
            return Ok(CraftPool {
                item,
                base: self.stats,
                weights: Weights::for_focus(focus),
            });
        }
        let (_, slot, weights) = self.craft_place(item_text, slot, focus)?;
        Ok(CraftPool {
            item: self.engine.craft_item_with_rolls(item_text, &slot)?,
            base: self.stats,
            weights,
        })
    }

    /// Name of the item, slot to measure it in, and what matters to the player.
    fn craft_place(
        &self,
        item_text: &str,
        slot: Option<&str>,
        focus: Focus,
    ) -> Result<(String, String, Weights)> {
        self.ensure_usable()?;
        check_item_text(item_text)?;
        let header = parse_item_header(item_text)?;
        let weights = Weights::for_focus(focus);
        let slot = match slot {
            Some(slot) => slot.to_owned(),
            None if is_jewel(&header) => "Jewel".to_owned(),
            None => {
                best_placement(&self.engine, &self.xml, item_text, &self.stats, &weights)
                    .context("this item has no place in your gear")?
                    .slot
            }
        };
        Ok((header.name, slot, weights))
    }
}

/// The judgement of an item tried on.
fn report(
    item_text: &str,
    header: ItemHeader,
    placement: Placement,
    level: u32,
    weights: &Weights,
) -> ItemReport {
    let mut comparison = compare_item(&placement.base, &placement.stats, weights);
    comparison
        .new_alerts
        .splice(0..0, level_alert(item_text, level));
    ItemReport {
        comparison,
        header,
        slot: placement.slot,
        alternatives: placement.alternatives,
        resistances: [placement.base.resistances, placement.stats.resistances],
        borrowed: placement.borrowed,
    }
}

fn verdict_label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Upgrade => "UPGRADE",
        Verdict::Equivalent => "EQUIVALENT",
        Verdict::Downgrade => "REGRESSION",
    }
}

impl ItemReport {
    /// Report lines (CLI and overlay), `price` on the last line if given.
    #[must_use]
    pub fn lines(&self, price: Option<&str>) -> Vec<String> {
        let base = self
            .header
            .base_type
            .as_deref()
            .map_or_else(String::new, |b| format!(" ({b})"));
        let c = &self.comparison;
        let mut lines = vec![
            format!("{}{base}", self.header.name),
            format!(
                "{} (replaces {}): gain {:+.2}   DPS {:+.1}   EHP {:+.0}",
                verdict_label(c.verdict),
                self.slot,
                c.gain,
                c.damage_delta,
                c.defence_delta
            ),
        ];
        lines.extend(
            c.new_alerts
                .iter()
                .map(|a| format!("  new problem: {}", a.message)),
        );
        lines.extend(
            c.resolved_alerts
                .iter()
                .map(|a| format!("  resolved: {}", a.message)),
        );
        if !self.alternatives.is_empty() {
            let others: Vec<String> = self
                .alternatives
                .iter()
                .map(|(slot, gain)| format!("{slot} {gain:+.2}"))
                .collect();
            lines.push(format!("  other slots (gain): {}", others.join(", ")));
        }
        lines.extend(price.map(str::to_owned));
        lines
    }
}

/// Every unique an unidentified item on `base` could be: its name, and a text of the item to
/// evaluate. Empty when PoB2 knows none.
///
/// # Errors
///
/// PoB2's folder cannot be read.
pub fn possible_uniques(pob_src: &Path, base: &str) -> Result<Vec<(String, String)>> {
    let uniques = poe2_pob::uniques_on(pob_src, base)?;
    Ok(uniques
        .into_iter()
        .map(|unique| (unique.name, format!("Rarity: Unique\n{}", unique.raw)))
        .collect())
}

/// poe.ninja price of a copied item, in one sentence; an outage is only a message (never
/// an error). Rare, magic and normal items have no reference rate.
#[must_use]
pub fn price_summary(item_text: &str, header: &ItemHeader, league: Option<String>) -> String {
    if !has_reference_price(header) {
        return if header.rarity == Rarity::Unique {
            "price: not estimated (unidentified unique, name unknown)".to_owned()
        } else {
            "price: not estimated (poe.ninja has no rate for this rarity)".to_owned()
        };
    }
    let lookup = || -> Result<String> {
        let mut client = NinjaClient::new(UreqTransport::default());
        let league = pick_league(&mut client, league)?;
        let found = reference_price(&mut client, &league, header, stack_size(item_text))?;
        Ok(found.map_or_else(
            || format!("price: not listed on poe.ninja ({league})"),
            |line| format!("price: {}", line.text()),
        ))
    };
    lookup().unwrap_or_else(|error| format!("price unavailable: {error:#}"))
}

/// Jewels go in the passive tree, not in a gear slot.
fn is_jewel(header: &ItemHeader) -> bool {
    let base = header.base_type.as_deref().unwrap_or(&header.name);
    header.item_class.as_deref() == Some("Jewels")
        || ["Ruby", "Emerald", "Sapphire", "Diamond"]
            .iter()
            .any(|gem| base == *gem || base == format!("Time-Lost {gem}"))
}

/// Name and affixes of a waystone or a tablet, which PoB2 does not know. `None`: another item.
fn endgame(item_text: &str) -> Result<Option<(String, CraftItem)>> {
    check_item_text(item_text)?;
    let header = parse_item_header(item_text)?;
    let class = header.item_class.as_deref();
    if class.is_some_and(|class| class.contains("Relic")) {
        bail!("neither the game nor PoB2 says how a relic can be crafted");
    }
    if !is_endgame_item(class) {
        return Ok(None);
    }
    let rarity = match header.rarity {
        Rarity::Normal => "NORMAL",
        Rarity::Magic => "MAGIC",
        Rarity::Rare => "RARE",
        _ => bail!("only normal, magic and rare items can be crafted"),
    };
    let base = header.base_type.as_deref().unwrap_or(&header.name);
    let item = read_endgame_item(item_text, class.unwrap_or_default(), rarity, base);
    Ok(Some((header.name, item)))
}

#[cfg(test)]
mod tests {
    use poe2_advisor::{Alert, Severity};

    use super::*;

    #[test]
    fn a_number_without_end_is_refused_before_pob2_reads_it() {
        let item = |digits: usize| format!("Rarity: Rare\nX\nY\n+{} to X", "9".repeat(digits));

        assert!(check_item_text(&item(ENDLESS_NUMBER)).is_ok());
        assert!(check_item_text(&item(ENDLESS_NUMBER + 1)).is_err());
    }

    fn comparison(verdict: Verdict) -> ItemComparison {
        ItemComparison {
            verdict,
            gain: 0.4,
            damage_delta: 12.0,
            defence_delta: -30.0,
            new_alerts: vec![Alert {
                severity: Severity::Critical,
                message: "fire 20%".to_owned(),
            }],
            resolved_alerts: vec![Alert {
                severity: Severity::Warning,
                message: "negative chaos".to_owned(),
            }],
        }
    }

    fn header(text: &str) -> ItemHeader {
        parse_item_header(text).expect("header")
    }

    #[test]
    fn the_report_names_the_item_the_verdict_the_alerts_and_the_price() {
        let report = ItemReport {
            resistances: [Resistances::default(); 2],
            header: header("Rarity: Rare\nDoom Loop\nSapphire Ring\n--------"),
            slot: "Ring 1".to_owned(),
            alternatives: vec![("Ring 2".to_owned(), -0.2)],
            comparison: comparison(Verdict::Downgrade),
            borrowed: false,
        };

        let lines = report.lines(Some("price: 1.00 divine"));

        assert_eq!(lines[0], "Doom Loop (Sapphire Ring)");
        assert!(
            lines[1].starts_with("REGRESSION (replaces Ring 1): gain +0.40"),
            "{}",
            lines[1]
        );
        assert!(lines.iter().any(|l| l == "  new problem: fire 20%"));
        assert!(lines.iter().any(|l| l == "  resolved: negative chaos"));
        assert!(
            lines
                .iter()
                .any(|l| l == "  other slots (gain): Ring 2 -0.20"),
            "{lines:?}"
        );
        assert_eq!(lines.last().map(String::as_str), Some("price: 1.00 divine"));
    }

    #[test]
    fn a_non_unique_item_has_no_price_and_does_not_call_the_network() {
        let line = price_summary("", &header("Rarity: Rare\nX\nY\n--------"), None);

        assert!(line.contains("not estimated"), "{line}");
    }

    #[test]
    fn an_unidentified_unique_is_not_searched_on_poe_ninja() {
        let line = price_summary("", &header("Rarity: Unique\nSapphire Ring\n--------"), None);

        assert!(line.contains("unidentified"), "{line}");
    }
}
