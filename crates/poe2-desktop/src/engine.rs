//! PoB2 engine thread.
//!
//! `ItemEvaluator` is not `Send` (Lua): it lives in this thread, which receives
//! requests through a channel and returns [`Message`]s through a callback. The same thread watches
//! the PoB2 saves (builds folder) and reloads the build when it changes.

use std::{
    collections::BTreeMap,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use poe2_advisor::{
    Alert, Focus, ItemComparison, ItemHeader, Rarity, Verdict, is_unidentified, parse_item_header,
    stack_size,
};
use poe2_assistant::{
    ItemEvaluator, ItemReport,
    chances::CraftPool,
    compare::{Comparison, compare_sheets},
    craft::CraftReport,
    market::{PriceLine, PriceState, has_reference_price},
    possible_uniques,
    sheet::CharacterSheet,
    tree_diff::{TreeComparison, compare_trees, single_tree},
    upgrade::SlotReport,
};
use poe2_build_io::{BuildWatcher, GameFileWatcher, default_builds_dir};
use poe2_model::{
    Attribute, AttributeChoice, ImportOptions, PassiveTree, Resistances, Stats, TradeItem,
};
use serde::Serialize;

use crate::prices::PriceJob;

/// Maximum number of notes shown under the verdict (the window has a fixed height).
const MAX_NOTES: usize = 3;
/// Kind of a message that is one sentence and nothing else.
const SENTENCE: &str = "sentence";
/// Said over the game when the calculation cannot answer any more.
pub const STOPPED: &str = "The calculation stopped: restart POE2 Manager";
/// Most uniques an unidentified one is said to be: a longer list hides the game.
const MAX_CANDIDATES: usize = 5;

/// Pause between two polls of the builds folder when no request arrives.
const BUILD_POLL: Duration = Duration::from_secs(1);

/// Request sent to the engine.
pub enum Request {
    /// Evaluate the text of a copied item.
    Evaluate {
        /// Number of the key press, given back in [`Evaluation`].
        press: u64,
        /// Text copied from the game, in English.
        text: String,
        /// What reading it in the language of the game left to say ([`reading_notes`]).
        notes: Vec<Note>,
    },
    /// Build the character sheet of the loaded build and send it on the channel.
    /// The error is the full cause chain, ready to show in the main window.
    Sheet(Sender<Result<CharacterSheet, String>>),
    /// Send the sheet of the target build (`None`: no target is set).
    TargetSheet(Sender<Result<Option<CharacterSheet>, String>>),
    /// Send what differs between the live character and the target (`None`: no target).
    Compare(Sender<Result<Option<Comparison>, String>>),
    /// Send the live character's passive tree alone, drawn as a comparison with itself
    /// (every allocated node is `shared`): the Tree tab without a target.
    LiveTree(Sender<Result<TreeComparison, String>>),
    /// Send what would improve one slot of the live character. One slot per request, so
    /// that a copied item never waits behind the whole gear.
    Upgrades {
        /// Slot name (`Ring 1`).
        slot: String,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the advice.
        reply: Sender<Result<SlotReport, String>>,
    },
    /// Send crafting advice for an item.
    Craft {
        /// Text of the item.
        text: String,
        /// Slot it is worn in; `None`: where it does best.
        slot: Option<String>,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the advice.
        reply: Sender<Result<CraftReport, String>>,
    },
    /// Send an item measured tier by tier, for the averages of the Craft tab.
    CraftPool {
        /// Text of the item.
        text: String,
        /// Slot it is worn in; `None`: where it does best.
        slot: Option<String>,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the measures.
        reply: Sender<Result<CraftPool, String>>,
    },
    /// Compare a saved item again with the live character.
    Recheck {
        /// Text of the item.
        text: String,
        /// Receives the card and the build it was compared with.
        reply: Sender<Result<(Message, String), String>>,
    },
    /// Describe an item in the trade site's terms. Nothing is sent.
    TradeItem {
        /// Text of the item.
        text: String,
        /// Receives the description.
        reply: Sender<Result<TradeItem, String>>,
    },
    /// Send what identifies the live character: a verdict given for another one is outdated.
    BuildId(Sender<Result<String, String>>),
    /// Replace the target build (`None` clears it) and reply once it is loaded, or why not.
    SetTarget {
        /// Build code or XML of the new target.
        text: Option<String>,
        /// Receives `Ok(())` once the target's sheet is computed.
        reply: Sender<Result<(), String>>,
    },
    /// Change which attribute attribute passives give when the `.build` file does not say;
    /// reloads the live character if it comes from a `.build` file.
    SetAttributeChoice {
        /// The new rule.
        choice: AttributeChoice,
        /// Receives `Ok(())` once the live character was recomputed with it.
        reply: Sender<Result<(), String>>,
    },
    /// Change where the live character comes from: a game `.build` file (`Some`), or the
    /// PoB2 builds folder (`None`). Replies once the new source is loaded; a source that
    /// cannot be loaded is refused and the previous live character stays.
    SetLiveSource {
        /// The `.build` file, or `None` for the PoB2 builds folder.
        game_build: Option<PathBuf>,
        /// Receives `Ok(())` once the live character comes from the new source.
        reply: Sender<Result<(), String>>,
    },
}

/// The card shown by the overlay. Texts are displayed with `textContent`, never as HTML.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Message {
    /// `upgrade`, `equivalent`, `downgrade`, `info` or `error` (CSS class).
    pub kind: &'static str,
    /// Item name, or the message itself.
    pub title: String,
    /// Base type, when it is not the title.
    pub base: Option<String>,
    /// `normal`, `magic`, `rare`, `unique` or `other`: colour of the title.
    pub rarity: &'static str,
    /// Comparison with the build, if there is one.
    pub verdict: Option<VerdictView>,
    /// Consequences and warnings, most important first.
    pub notes: Vec<Note>,
    /// The uniques an unidentified one could be.
    pub candidates: Vec<Candidate>,
    /// Price block, when the item can have one.
    pub price: Option<PriceLine>,
    /// What the player can do next.
    pub hint: Option<String>,
    /// Set when the item was added to the player's stash list (or could not be).
    pub saved: Option<String>,
    /// The verdict is still to come.
    pub waiting: bool,
}

/// What changes if the item is worn.
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct VerdictView {
    /// Slot whose item is replaced: the best one when several are possible.
    pub slot: String,
    /// Whether other slots were tried and are not better.
    pub best_of_several: bool,
    /// Change in damage per second.
    pub damage: f64,
    /// Same, in percent of the current value (`None`: there is none now).
    pub damage_percent: Option<f64>,
    /// Change in effective hit points.
    pub survival: f64,
    /// Same, in percent.
    pub survival_percent: Option<f64>,
    /// Gain in score, to rank items.
    pub gain: f64,
}

/// A unique an unidentified item could be.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Candidate {
    /// Name.
    pub name: String,
    /// What it would change on the build; `None`: it cannot be worn or compared.
    pub verdict: Option<VerdictView>,
    /// Its price, in words, once known.
    pub price: Option<String>,
}

/// One line under the verdict.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Note {
    /// `bad`, `good`, `warn` or `muted` (CSS class).
    pub kind: &'static str,
    /// Text.
    pub text: String,
}

impl Note {
    fn new(kind: &'static str, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

/// What the player must know about an item read in another language than English.
#[must_use]
pub fn reading_notes(read: &poe2_lang::Reading) -> Vec<Note> {
    let mut notes = Vec::new();
    if let Some(first) = read.unread.first() {
        let count = read.unread.len();
        notes.push(Note::new(
            "warn",
            format!("Lines not read in your language, not counted: {count} ({first})"),
        ));
    }
    if let [taken, others @ ..] = read.same_name.as_slice()
        && !others.is_empty()
    {
        notes.push(Note::new(
            "warn",
            format!(
                "Read as {taken}, but {} has the same name",
                others.join(", ")
            ),
        ));
    }
    notes
}

/// Result of [`Request::Evaluate`].
#[derive(Debug)]
pub struct Evaluation {
    /// Number of the key press.
    pub press: u64,
    /// What to show at once.
    pub message: Message,
    /// The build it was compared with (see [`Request::BuildId`]).
    pub build: String,
    /// The price to look up next, if the item can have one.
    pub price: Option<PriceJob>,
}

impl Message {
    /// Information message.
    #[must_use]
    pub fn info(text: &str) -> Self {
        Self {
            kind: "info",
            title: text.to_owned(),
            ..Self::default()
        }
    }

    /// One sentence and nothing else: what happened, or what to do.
    #[must_use]
    pub fn sentence(text: &str) -> Self {
        Self {
            kind: SENTENCE,
            ..Self::info(text)
        }
    }

    /// The item of `text` before its verdict: its name at once.
    #[must_use]
    pub fn pending(text: &str) -> Self {
        let card = parse_item_header(text).map_or_else(|_| Self::info("…"), |h| Self::item(&h));
        Self {
            waiting: true,
            ..card
        }
    }

    /// Whether something is still to come: the verdict, or the price.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.waiting
            || self
                .price
                .as_ref()
                .is_some_and(|price| price.state == PriceState::Loading)
    }

    /// The card of an item, without a verdict yet.
    fn item(header: &ItemHeader) -> Self {
        Self {
            kind: "info",
            title: header.name.clone(),
            base: header.base_type.clone(),
            rarity: rarity_class(&header.rarity),
            ..Self::default()
        }
    }
}

pub fn rarity_class(rarity: &Rarity) -> &'static str {
    match rarity {
        Rarity::Normal => "normal",
        Rarity::Magic => "magic",
        Rarity::Rare => "rare",
        Rarity::Unique => "unique",
        Rarity::Other(_) => "other",
    }
}

/// `delta` in percent of `base`; `None` when there is nothing to compare with.
fn percent_of(delta: f64, base: f64) -> Option<f64> {
    (base > 0.0).then(|| delta / base * 100.0)
}

fn verdict_view(report: &ItemReport, base: &Stats) -> VerdictView {
    let c = &report.comparison;
    VerdictView {
        slot: report.slot.clone(),
        best_of_several: !report.alternatives.is_empty(),
        damage: c.damage_delta,
        damage_percent: percent_of(c.damage_delta, base.combined_dps),
        survival: c.defence_delta,
        survival_percent: percent_of(c.defence_delta, base.total_ehp),
        gain: c.gain,
    }
}

/// Why the numbers of an item without runes are better than its text says.
const WITH_WORN_RUNES: &str = "Compared with the same runes and anoint";
/// The most a resistance counts for, unless the character raised it.
const RESISTANCE_CAP: f64 = 75.0;

/// `Fire Resistance: 61% (-14%)`: the resistances the item changes, those that go down first. Only
/// the ones that matter: under the cap, or below zero for chaos, before or after.
fn resistance_notes([before, after]: &[Resistances; 2]) -> Vec<Note> {
    let mut changes: Vec<_> = [
        ("Fire", before.fire, after.fire, RESISTANCE_CAP),
        ("Cold", before.cold, after.cold, RESISTANCE_CAP),
        (
            "Lightning",
            before.lightning,
            after.lightning,
            RESISTANCE_CAP,
        ),
        ("Chaos", before.chaos, after.chaos, 0.0),
    ]
    .into_iter()
    .filter(|(_, before, after, enough)| before.min(*after) < *enough)
    // Plus zero: -0.4 is written 0, not -0.
    .map(|(name, before, after, _)| (name, after.round() + 0.0, after.round() - before.round()))
    .filter(|(_, _, change)| *change != 0.0)
    .collect();
    changes.sort_by_key(|(_, _, change)| *change > 0.0);
    let say = |(name, now, change): (&str, f64, f64)| {
        let kind = if change > 0.0 { "good" } else { "bad" };
        Note::new(kind, format!("{name} Resistance: {now}% ({change:+}%)"))
    };
    changes.into_iter().map(say).collect()
}

/// The notes of a comparison: `warning` first, then what goes wrong, then what gets better.
/// Only the first sentence of an alert: the advice is in the main window.
fn notes(
    comparison: &ItemComparison,
    resistances: &[Resistances; 2],
    warning: Option<String>,
) -> Vec<Note> {
    // Said with the resistances, in fewer words.
    let is_other = |alert: &&Alert| !alert.message.contains(" Resistance ");
    let (worse, better): (Vec<_>, Vec<_>) = resistance_notes(resistances)
        .into_iter()
        .partition(|note| note.kind == "bad");
    let short = |message: &str| {
        let sentence = message.split(". ").next().unwrap_or(message);
        sentence.trim_end_matches('.').to_owned()
    };
    let mut notes: Vec<Note> = warning
        .map(|text| Note::new("warn", text))
        .into_iter()
        .chain(
            comparison
                .new_alerts
                .iter()
                .filter(is_other)
                .map(|a| Note::new("bad", short(&a.message))),
        )
        .chain(worse)
        .chain(better)
        .chain(
            comparison
                .resolved_alerts
                .iter()
                .filter(is_other)
                .map(|a| Note::new("good", format!("Fixed: {}", short(&a.message)))),
        )
        .collect();
    if notes.len() > MAX_NOTES {
        let extra = notes.len() - MAX_NOTES;
        notes.truncate(MAX_NOTES);
        notes.push(Note::new("muted", format!("and {extra} more")));
    }
    notes
}

/// Engine configuration.
pub struct EngineConfig {
    pub pob_src: PathBuf,
    /// Fixed build; `None`: follow the PoB2 builds folder.
    pub build: Option<PathBuf>,
    pub builds_dir: Option<PathBuf>,
    /// The game's `.build` file used as the live character (`None`: follow PoB2).
    pub game_build: Option<PathBuf>,
    /// Attribute given by attribute passives the `.build` file does not decide.
    pub attribute_choice: AttributeChoice,
    pub focus: Focus,
    /// Build text of the target build remembered from a previous run.
    pub target: Option<String>,
}

/// What the page is told about the target: its sheet, nothing when none is set, or why
/// it could not be read.
fn target_reply(target: Option<&TargetResult>) -> Result<Option<CharacterSheet>, String> {
    target.cloned().transpose()
}

fn verdict_kind(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Upgrade => "upgrade",
        Verdict::Equivalent => "equivalent",
        Verdict::Downgrade => "downgrade",
    }
}

/// File name and last modification time (Unix seconds) of a build file. `None` when the
/// file has no name or its metadata cannot be read: the sheet then simply omits them.
fn build_file_info(path: &Path) -> Option<(String, u64)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let seconds = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((name, seconds))
}

/// Adds what only the engine knows to a sheet: the build file, and a warning when the
/// newest save of the build failed to load (the sheet then shows the previous build).
fn annotate_sheet(
    sheet: CharacterSheet,
    build_file: Option<&(String, u64)>,
    last_error: Option<&anyhow::Error>,
) -> CharacterSheet {
    let sheet = match build_file {
        Some((name, modified)) => sheet.with_build_file(name.clone(), *modified),
        None => sheet,
    };
    match last_error {
        Some(error) => sheet.with_stale_warning(format!("{error:#}")),
        None => sheet,
    }
}

/// The sheet of the target build, or why it could not be computed.
type TargetResult = Result<CharacterSheet, String>;

/// The target build the user follows: its text, its sheet and its tree.
///
/// A new target replaces the previous one only when it loaded: a failed Load must not
/// destroy a working target. Pure state, so it is tested without PoB2.
#[derive(Default)]
struct TargetState {
    /// Build text of the target.
    text: Option<String>,
    /// Sheet of the target, computed once per change; `None` until computed.
    sheet: Option<TargetResult>,
    /// Passive tree of the target, read with its sheet.
    tree: Option<PassiveTree>,
}

impl TargetState {
    /// A target remembered from a previous run, not read yet.
    fn remembered(text: Option<String>) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    fn tree(&self) -> Option<&PassiveTree> {
        self.tree.as_ref()
    }

    fn is_read(&self) -> bool {
        self.sheet.is_some()
    }

    fn reply(&self) -> Result<Option<CharacterSheet>, String> {
        target_reply(self.sheet.as_ref())
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    /// Replaces the target with `text` when `read` succeeded; on failure the previous
    /// target stays and the reason is returned.
    fn accept(
        &mut self,
        text: String,
        read: Result<(CharacterSheet, PassiveTree), String>,
    ) -> Result<(), String> {
        let (sheet, tree) = read?;
        *self = Self {
            text: Some(text),
            sheet: Some(Ok(sheet)),
            tree: Some(tree),
        };
        Ok(())
    }

    /// Records the read of the remembered target at startup. A failure is kept as the
    /// target's state (the page shows it) and is retried only at the next Load.
    fn record_startup(&mut self, read: Result<(CharacterSheet, PassiveTree), String>) {
        match read {
            Ok((sheet, tree)) => {
                self.sheet = Some(Ok(sheet));
                self.tree = Some(tree);
            }
            Err(error) => {
                self.sheet = Some(Err(error));
                self.tree = None;
            }
        }
    }
}

struct Engine {
    config: EngineConfig,
    evaluator: Option<ItemEvaluator>,
    /// Text of the live build in the engine (to put it back after reading the target).
    live_text: Option<String>,
    /// The target the user follows.
    target: TargetState,
    /// File the current build was read from.
    build_file: Option<(String, u64)>,
    watcher: Option<BuildWatcher>,
    /// Set while the live character comes from a game `.build` file.
    game_watcher: Option<GameFileWatcher>,
    /// The target build's choice on each attribute passive it allocates: with
    /// [`AttributeChoice::Auto`] the live character, converted from a `.build` file, takes
    /// them for the nodes it shares with the target, so it is converted again whenever
    /// they change.
    target_attributes: BTreeMap<u32, Attribute>,
    /// Attribute choices read together with the target being loaded, not adopted yet.
    pending_attributes: Option<BTreeMap<u32, Attribute>>,
    /// What the conversion of the game's `.build` file lost or guessed; empty for a PoB2 build.
    conversion: Vec<String>,
    last_error: Option<anyhow::Error>,
}

impl Engine {
    /// Loads a build: starts PoB2 at the first build, reloads afterwards.
    fn load(&mut self, path: &PathBuf) -> Result<()> {
        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        match &mut self.evaluator {
            Some(evaluator) => evaluator.set_build(&text),
            None => {
                self.evaluator = Some(ItemEvaluator::start(&self.config.pob_src, &text)?);
                Ok(())
            }
        }
        .with_context(|| format!("build {}", path.display()))?;
        self.build_file = build_file_info(path);
        self.live_text = Some(text);
        self.conversion.clear();
        self.read_remembered_target();
        Ok(())
    }

    /// What the `.build` conversion is told besides the file.
    fn import_options(&self) -> ImportOptions {
        ImportOptions {
            attribute_choice: self.config.attribute_choice,
            target_attributes: self.target_attributes.clone(),
        }
    }

    /// Converts the game `.build` file and makes it the live character: starts PoB2 at the
    /// first build, reconverts after. A file that cannot be converted leaves the previous
    /// live character in place (the evaluator restores it).
    fn convert_game_build(&mut self, path: &Path) -> Result<()> {
        let options = self.import_options();
        let import = match &mut self.evaluator {
            Some(evaluator) => evaluator.set_game_build_with(path, &options),
            None => ItemEvaluator::start_from_game_file_with(&self.config.pob_src, path, &options)
                .map(|(evaluator, import)| {
                    self.evaluator = Some(evaluator);
                    import
                }),
        }
        .with_context(|| format!("game build {}", path.display()))?;
        self.build_file = build_file_info(path);
        self.live_text = Some(import.xml);
        self.conversion = import.report.warning_lines();
        Ok(())
    }

    /// [`Engine::convert_game_build`], then reads the target remembered from a previous run.
    fn load_game_build(&mut self, path: &Path) -> Result<()> {
        self.convert_game_build(path)?;
        self.read_remembered_target();
        Ok(())
    }

    /// Takes the attribute choices read with the target that was just accepted (or none,
    /// when it was cleared). With the automatic rule the live character depends on them:
    /// if they changed it is converted again. A failure keeps the previous live character
    /// and is shown like any other failed reload.
    fn adopt_target_attributes(&mut self, attributes: BTreeMap<u32, Attribute>) {
        if attributes == self.target_attributes {
            return;
        }
        self.target_attributes = attributes;
        self.reconvert_live_if_automatic();
    }

    fn reconvert_live_if_automatic(&mut self) {
        if self.config.attribute_choice != AttributeChoice::Auto {
            return;
        }
        let Some(path) = self.game_watcher.as_ref().map(|w| w.path().to_path_buf()) else {
            return;
        };
        if let Err(error) = self.convert_game_build(&path) {
            eprintln!("game build not reconverted for the target: {error:#}");
            self.last_error = Some(error);
        }
    }

    /// Reads the target remembered from a previous run, once, when a live build exists.
    fn read_remembered_target(&mut self) {
        if self.target.text().is_some() && !self.target.is_read() {
            let read = self.read_target(None);
            let adopted = self.pending_attributes.take().filter(|_| read.is_ok());
            self.target.record_startup(read);
            if let Some(attributes) = adopted {
                self.adopt_target_attributes(attributes);
            }
        }
    }

    /// Changes the attribute rule and recomputes the live character with it.
    fn set_attribute_choice(&mut self, choice: AttributeChoice) -> Result<(), String> {
        let previous = std::mem::replace(&mut self.config.attribute_choice, choice);
        let Some(path) = self.game_watcher.as_ref().map(|w| w.path().to_path_buf()) else {
            return Ok(());
        };
        if let Err(error) = self.convert_game_build(&path) {
            self.config.attribute_choice = previous;
            return Err(format!("{error:#}"));
        }
        Ok(())
    }

    /// Switches where the live character comes from. The new source is loaded first; only
    /// when that worked do the watchers change, so a refused source changes nothing.
    fn set_live_source(&mut self, game_build: Option<PathBuf>) -> Result<(), String> {
        let describe = |error: &dyn std::fmt::Display| format!("{error:#}");
        match game_build {
            Some(path) => {
                // Inspect the file first: once the character is loaded nothing may fail
                // before the watchers are switched. Its current state is not a change.
                let mut watcher = GameFileWatcher::new(path.clone());
                watcher.poll().map_err(|error| describe(&error))?;
                // Set before the load: the attribute passives chosen by the target are only
                // followed when the live character is known to come from this file.
                let before = self.game_watcher.replace(watcher);
                if let Err(error) = self.load_game_build(&path) {
                    self.game_watcher = before;
                    return Err(describe(&error));
                }
                self.watcher = None;
            }
            None => {
                let dir = self
                    .config
                    .builds_dir
                    .clone()
                    .or_else(default_builds_dir)
                    .ok_or("PoB2 builds folder not found: pass --builds-dir")?;
                let mut watcher = BuildWatcher::new(dir.clone());
                let newest = watcher.poll().map_err(|error| describe(&error))?;
                let path = newest.ok_or_else(|| {
                    format!(
                        "No PoB2 build found in {}: save a build in PoB2 first",
                        dir.display()
                    )
                })?;
                let before = self.game_watcher.take();
                if let Err(error) = self.load(&path) {
                    self.game_watcher = before;
                    return Err(describe(&error));
                }
                self.watcher = Some(watcher);
            }
        }
        self.last_error = None;
        Ok(())
    }

    /// Reads a target's sheet and tree with the single engine: load it, read, reload the
    /// live build. `text` defaults to the remembered target. Needs a live build.
    fn read_target(&mut self, text: Option<&str>) -> Result<(CharacterSheet, PassiveTree), String> {
        let (Some(evaluator), Some(live)) = (self.evaluator.as_mut(), self.live_text.as_deref())
        else {
            return Err("No live build is loaded yet: the PoB2 engine starts with it".to_owned());
        };
        let Some(target) = text.or(self.target.text()) else {
            return Err("No target build".to_owned());
        };
        evaluator
            .with_other_build(target, live, |engine| {
                Ok((
                    engine.sheet()?,
                    engine.passive_tree()?,
                    engine.attribute_choices()?,
                ))
            })
            .map(|(sheet, tree, attributes)| {
                self.pending_attributes = Some(attributes);
                (sheet, tree)
            })
            .map_err(|error| format!("{error:#}"))
    }

    /// Sets (or clears) the target. A target that cannot be read is refused and the
    /// previous one stays.
    fn set_target(&mut self, text: Option<String>) -> Result<(), String> {
        let Some(text) = text else {
            self.target.clear();
            self.adopt_target_attributes(BTreeMap::new());
            return Ok(());
        };
        let read = self.read_target(Some(&text));
        let adopted = self.pending_attributes.take().filter(|_| read.is_ok());
        self.target.accept(text, read)?;
        if let Some(attributes) = adopted {
            self.adopt_target_attributes(attributes);
        }
        Ok(())
    }

    fn target_sheet(&self) -> Result<Option<CharacterSheet>, String> {
        self.target.reply()
    }

    /// Changes whenever the live character does. Kept in the stash file: a value from
    /// another version of the app only makes the items be compared again.
    fn build_id(&self) -> String {
        let mut hasher = std::hash::DefaultHasher::new();
        self.evaluator
            .as_ref()
            .map(ItemEvaluator::build_text)
            .hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    fn recheck(&self, text: &str) -> Result<(Message, String), String> {
        let header = parse_item_header(text).map_err(|error| error.to_string())?;
        let message = if matches!(header.rarity, Rarity::Other(_)) {
            Message::item(&header)
        } else {
            self.compare(text, &header).0
        };
        Ok((message, self.build_id()))
    }

    fn trade_item(&self, text: &str) -> Result<TradeItem, String> {
        self.evaluator
            .as_ref()
            .ok_or("No live build is loaded")?
            .trade_item(text)
            .map_err(|error| format!("{error:#}"))
    }

    fn upgrades(&self, slot: &str, focus: Focus) -> Result<SlotReport, String> {
        self.evaluator
            .as_ref()
            .ok_or("No live build is loaded")?
            .slot_upgrades(slot, focus)
            .map_err(|error| format!("{error:#}"))
    }

    fn craft(&self, text: &str, slot: Option<&str>, focus: Focus) -> Result<CraftReport, String> {
        self.evaluator
            .as_ref()
            .ok_or("No live build is loaded")?
            .craft(text, slot, focus)
            .map_err(|error| format!("{error:#}"))
    }

    fn craft_pool(
        &self,
        text: &str,
        slot: Option<&str>,
        focus: Focus,
    ) -> Result<CraftPool, String> {
        self.evaluator
            .as_ref()
            .ok_or("No live build is loaded")?
            .craft_pool(text, slot, focus)
            .map_err(|error| format!("{error:#}"))
    }

    fn comparison(&self) -> Result<Option<Comparison>, String> {
        let Some(target) = self.target_sheet()? else {
            return Ok(None);
        };
        let comparison = compare_sheets(&self.sheet()?, &target);
        let (Some(evaluator), Some(target_tree)) = (&self.evaluator, self.target.tree()) else {
            return Ok(Some(comparison));
        };
        let live_tree = evaluator
            .passive_tree()
            .map_err(|error| format!("{error:#}"))?;
        Ok(Some(
            comparison.with_tree(compare_trees(&live_tree, target_tree)),
        ))
    }

    /// The live character's tree alone (see [`single_tree`]). Lets the page draw the tree when no target is set.
    fn live_tree(&self) -> Result<TreeComparison, String> {
        let Some(evaluator) = &self.evaluator else {
            return Err("No PoB2 build is loaded: there is no passive tree to show".to_owned());
        };
        let tree = evaluator
            .passive_tree()
            .map_err(|error| format!("{error:#}"))?;
        Ok(single_tree(&tree))
    }

    /// The character sheet of the loaded build, or a message saying why there is none.
    fn sheet(&self) -> Result<CharacterSheet, String> {
        let Some(evaluator) = &self.evaluator else {
            return Err(match &self.last_error {
                Some(error) => format!("{error:#}"),
                None => "No PoB2 build found: save a build in PoB2 or pass --build".to_owned(),
            });
        };
        let sheet = evaluator.sheet().map_err(|error| format!("{error:#}"))?;
        Ok(
            annotate_sheet(sheet, self.build_file.as_ref(), self.last_error.as_ref())
                .with_conversion_warnings(self.conversion.clone()),
        )
    }

    /// Returns whether the sheet changed: a new build was loaded, or loading one failed
    /// (the page must then show the stale warning).
    fn poll_builds(&mut self) -> bool {
        if self.game_watcher.is_some() {
            return self.poll_game_build();
        }
        let Some(watcher) = &mut self.watcher else {
            return false;
        };
        match watcher.poll() {
            Ok(Some(path)) => match self.load(&path) {
                Ok(()) => {
                    eprintln!("build loaded");
                    self.last_error = None;
                    return true;
                }
                Err(error) => {
                    eprintln!("build ignored: {error:#}");
                    self.last_error = Some(error);
                    return true;
                }
            },
            Ok(None) => {}
            Err(error) => return self.report_once(error),
        }
        false
    }

    /// Keeps a problem of the watched folder or file. Returns whether it is new: one that
    /// lasts is told once, not at every look.
    fn report_once(&mut self, error: impl std::error::Error + Send + Sync + 'static) -> bool {
        let error = anyhow::Error::new(error);
        let known = self.last_error.as_ref().map(ToString::to_string);
        if known.as_deref() == Some(error.to_string().as_str()) {
            return false;
        }
        self.last_error = Some(error);
        true
    }

    /// Same contract as [`Engine::poll_builds`], for the game's `.build` file. A file that
    /// stays unreadable is reported once, not once per poll.
    fn poll_game_build(&mut self) -> bool {
        let Some(watcher) = &mut self.game_watcher else {
            return false;
        };
        let path = watcher.path().to_path_buf();
        match watcher.poll() {
            Ok(false) => false,
            Ok(true) => {
                match self.load_game_build(&path) {
                    Ok(()) => {
                        eprintln!("game build loaded");
                        self.last_error = None;
                    }
                    Err(error) => {
                        eprintln!("game build ignored: {error:#}");
                        self.last_error = Some(error);
                    }
                }
                true
            }
            Err(error) => self.report_once(error),
        }
    }

    fn evaluate(&self, item_text: &str) -> (Message, Option<PriceJob>) {
        let header = match parse_item_header(item_text) {
            Ok(header) => header,
            Err(error) => {
                eprintln!("not an item: {error}");
                return (Message::sentence(crate::win::NOT_READ), None);
            }
        };
        // Currency, gems, runes…: nothing to compare with the build, only a price.
        if matches!(header.rarity, Rarity::Other(_)) {
            let message = Message::item(&header);
            let stack = stack_size(item_text);
            return (message, Some(PriceJob::Reference(header, stack)));
        }
        if header.rarity == Rarity::Unique && header.base_type.is_none() {
            match self.unidentified(&header) {
                Ok(Some((message, job))) => return (message, Some(job)),
                Ok(None) => {}
                Err(error) => eprintln!("cannot list the uniques of this base: {error:#}"),
            }
        }
        let (message, compared) = self.compare(item_text, &header);
        let price = self.price_job(item_text, header, compared);
        (message, price)
    }

    /// An unidentified unique: every one it could be, the best for the build first. `None`
    /// when PoB2 knows no unique on this base.
    fn unidentified(&self, header: &ItemHeader) -> Result<Option<(Message, PriceJob)>> {
        let base = header
            .name
            .strip_prefix("Superior ")
            .unwrap_or(&header.name);
        let uniques = possible_uniques(&self.config.pob_src, base)?;
        if uniques.is_empty() {
            return Ok(None);
        }
        let verdict = |text: &str| {
            let evaluator = self.evaluator.as_ref()?;
            match evaluator.evaluate(text, self.config.focus) {
                Ok(report) => Some(verdict_view(&report, evaluator.base_stats())),
                Err(error) => {
                    eprintln!("a unique was not compared: {error:#}");
                    None
                }
            }
        };
        let mut candidates: Vec<Candidate> = uniques
            .into_iter()
            .map(|(name, text)| Candidate {
                verdict: verdict(&text),
                name,
                price: None,
            })
            .collect();
        let gain = |one: &Candidate| one.verdict.as_ref().map_or(f64::NEG_INFINITY, |v| v.gain);
        candidates.sort_by(|a, b| gain(b).total_cmp(&gain(a)));
        let names = candidates.iter().map(|one| ItemHeader {
            name: one.name.clone(),
            base_type: Some(base.to_owned()),
            ..header.clone()
        });
        let price = PriceJob::OneOf(names.collect());
        let text = match candidates.len() {
            1 => "Not identified: it can only be this one".to_owned(),
            count if count <= MAX_CANDIDATES => format!("Not identified: one of these {count}"),
            count => {
                format!("Not identified: the {MAX_CANDIDATES} best for you, of {count} possible")
            }
        };
        candidates.truncate(MAX_CANDIDATES);
        let message = Message {
            notes: vec![Note::new("muted", text)],
            candidates,
            ..Message::item(header)
        };
        Ok(Some((message, price)))
    }

    /// The verdict on the build, and whether there is one.
    fn compare(&self, item_text: &str, header: &ItemHeader) -> (Message, bool) {
        // The item may still have a price: say why there is no verdict, and go on.
        let card = Message::item(header);
        let without_verdict = |reason: &str| {
            let notes = vec![Note::new("muted", reason)];
            (
                Message {
                    notes,
                    ..card.clone()
                },
                false,
            )
        };
        let Some(evaluator) = &self.evaluator else {
            return match &self.last_error {
                Some(error) => {
                    eprintln!("no build to compare with: {error:#}");
                    without_verdict("No verdict: your character could not be read")
                }
                None => without_verdict("No verdict: add your character in POE2 Manager"),
            };
        };
        match evaluator.evaluate(item_text, self.config.focus) {
            Ok(report) => {
                let warning = self.last_error.as_ref().map(|error| {
                    eprintln!("the build was not read again: {error:#}");
                    "Compared with your former save: the last one could not be read".to_owned()
                });
                let mut notes = notes(&report.comparison, &report.resistances, warning);
                if report.borrowed {
                    notes.push(Note::new("muted", WITH_WORN_RUNES));
                }
                let message = Message {
                    kind: verdict_kind(report.comparison.verdict),
                    verdict: Some(verdict_view(&report, evaluator.base_stats())),
                    notes,
                    ..card
                };
                (message, true)
            }
            Err(error) => {
                eprintln!("item not compared: {error:#}");
                without_verdict("No verdict: your character cannot wear it, or it was not read")
            }
        }
    }

    /// Where the price of a gear item can come from, if anywhere.
    fn price_job(&self, item_text: &str, header: ItemHeader, compared: bool) -> Option<PriceJob> {
        // White items that are not gear (keys, fragments) are listed by name.
        if has_reference_price(&header) || (header.rarity == Rarity::Normal && !compared) {
            return Some(PriceJob::Reference(header, stack_size(item_text)));
        }
        // The mods of an unidentified item are hidden: similar items would mean nothing.
        if !matches!(header.rarity, Rarity::Magic | Rarity::Rare) || is_unidentified(item_text) {
            return None;
        }
        match self.evaluator.as_ref()?.trade_item(item_text) {
            Ok(item) => Some(PriceJob::Similar(item)),
            Err(error) => {
                eprintln!("no trade search for this item: {error:#}");
                None
            }
        }
    }
}

/// Sends `outcome` on `reply`, or an engine-crash error when the work panicked. Returns
/// `false` when the engine must stop (it panicked: PoB2's state cannot be trusted).
fn answer_or_stop<T>(
    outcome: std::thread::Result<Result<T, String>>,
    reply: &Sender<Result<T, String>>,
) -> bool {
    // A dropped receiver means the window stopped waiting: nothing to do.
    match outcome {
        Ok(answer) => {
            let _ = reply.send(answer);
            true
        }
        Err(_) => {
            let _ = reply.send(Err("The PoB2 engine crashed: restart the app".to_owned()));
            false
        }
    }
}

/// Spawns the engine thread. `on_message` receives each result (from this thread);
/// `on_reload` is called when the builds folder has provided a new build.
///
/// # Errors
///
/// The thread cannot be created.
pub fn spawn(
    config: EngineConfig,
    on_message: impl Fn(Evaluation) + Send + 'static,
    on_reload: impl Fn() + Send + 'static,
) -> Result<Sender<Request>> {
    let (tx, rx) = mpsc::channel::<Request>();
    thread::Builder::new()
        .name("poe2-engine".to_owned())
        .spawn(move || {
            let mut engine = Engine {
                evaluator: None,
                live_text: None,
                target: TargetState::remembered(config.target.clone()),
                build_file: None,
                watcher: None,
                game_watcher: None,
                target_attributes: BTreeMap::new(),
                pending_attributes: None,
                conversion: Vec::new(),
                last_error: None,
                config,
            };
            if let Some(path) = engine.config.game_build.clone() {
                engine.game_watcher = Some(GameFileWatcher::new(path));
                // The first poll loads the file (and records its state).
                engine.poll_game_build();
            } else if let Some(path) = engine.config.build.clone() {
                if let Err(error) = engine.load(&path) {
                    engine.last_error = Some(error);
                }
            } else if let Some(dir) = engine.config.builds_dir.clone().or_else(default_builds_dir) {
                engine.watcher = Some(BuildWatcher::new(dir));
                engine.poll_builds();
            } else {
                engine.last_error = Some(anyhow::anyhow!(
                    "PoB2 builds folder not found: pass --builds-dir or --build"
                ));
            }
            loop {
                match rx.recv_timeout(BUILD_POLL) {
                    Ok(Request::Sheet(reply)) => {
                        // No `on_reload`: this reply already carries the newest state.
                        engine.poll_builds();
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.sheet()
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::TargetSheet(reply)) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.target_sheet()
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::Compare(reply)) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.comparison()
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::LiveTree(reply)) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.live_tree()
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::Upgrades { slot, focus, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.upgrades(&slot, focus)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::Craft {
                        text,
                        slot,
                        focus,
                        reply,
                    }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.craft(&text, slot.as_deref(), focus)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::CraftPool {
                        text,
                        slot,
                        focus,
                        reply,
                    }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.craft_pool(&text, slot.as_deref(), focus)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::Recheck { text, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.recheck(&text)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::TradeItem { text, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.trade_item(&text)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::BuildId(reply)) => {
                        let _ = reply.send(Ok(engine.build_id()));
                    }
                    Ok(Request::SetTarget { text, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.set_target(text)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::SetAttributeChoice { choice, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.set_attribute_choice(choice)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::SetLiveSource { game_build, reply }) => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.set_live_source(game_build)
                            }));
                        if !answer_or_stop(outcome, &reply) {
                            break;
                        }
                    }
                    Ok(Request::Evaluate {
                        press,
                        text,
                        mut notes,
                    }) => {
                        if engine.poll_builds() {
                            on_reload();
                        }
                        // A panic (Lua, evaluation) must not leave the key press without a reply.
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.evaluate(&text)
                            }));
                        match outcome {
                            Ok((mut message, price)) => {
                                // A sentence says it all: what was not read does not matter.
                                if message.kind != SENTENCE {
                                    notes.append(&mut message.notes);
                                    message.notes = notes;
                                }
                                on_message(Evaluation {
                                    press,
                                    message,
                                    build: engine.build_id(),
                                    price,
                                });
                            }
                            Err(_) => {
                                on_message(Evaluation {
                                    press,
                                    message: Message::sentence(STOPPED),
                                    build: String::new(),
                                    price: None,
                                });
                                break;
                            }
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if engine.poll_builds() {
                            on_reload();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .context("creating the PoB2 engine thread")?;
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real PoB2 (one engine per process, so this is the only test that starts one).
    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn a_game_build_file_is_the_live_character_and_the_source_can_be_switched() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../poe2-build-io/tests/fixtures");
        let builds_dir = std::env::temp_dir().join(format!("poe2-live-{}", std::process::id()));
        fs::create_dir_all(&builds_dir).expect("builds dir");
        fs::copy(
            fixtures.join("witch-infernalist-lvl80.xml"),
            builds_dir.join("pob2-save.xml"),
        )
        .expect("copy pob2 build");
        let config = EngineConfig {
            pob_src: PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set")),
            build: None,
            builds_dir: Some(builds_dir.clone()),
            game_build: Some(fixtures.join("live-witch-infernalist.build")),
            attribute_choice: AttributeChoice::Auto,
            focus: Focus::Balanced,
            target: None,
        };
        let requests = spawn(config, |_| {}, || {}).expect("spawn");
        let sheet = || -> Result<CharacterSheet, String> {
            let (reply, answer) = mpsc::channel();
            requests.send(Request::Sheet(reply)).expect("engine alive");
            answer.recv().expect("answer")
        };
        let switch = |game_build: Option<PathBuf>| -> Result<(), String> {
            let (reply, answer) = mpsc::channel();
            requests
                .send(Request::SetLiveSource { game_build, reply })
                .expect("engine alive");
            answer.recv().expect("answer")
        };

        // 1. Started on the game file: its character, with the conversion notes.
        let first = sheet().expect("sheet");
        assert_eq!(first.character.ascendancy.as_deref(), Some("Infernalist"));
        assert_eq!(first.items.len(), 14);
        assert!(!first.conversion_warnings.is_empty());
        assert_eq!(
            first.build_file.as_ref().map(|f| f.name.as_str()),
            Some("live-witch-infernalist.build")
        );

        // The live tree alone: every allocated node shared, nothing to change.
        let (reply, answer) = mpsc::channel();
        requests
            .send(Request::LiveTree(reply))
            .expect("engine alive");
        let tree = answer.recv().expect("answer").expect("live tree");
        // The allocated set includes the free start nodes, so it is at least the points
        // PoB2 counted, and every one of its nodes is drawn.
        assert!(
            tree.shared.len() as u32 >= tree.points_live + tree.ascendancy_points_live,
            "{} shared for {} + {} points",
            tree.shared.len(),
            tree.points_live,
            tree.ascendancy_points_live
        );
        let drawn: std::collections::HashSet<u32> = tree.nodes.iter().map(|n| n.id).collect();
        assert!(tree.shared.iter().all(|id| drawn.contains(id)));
        assert!(tree.to_allocate.is_empty() && tree.to_refund.is_empty());
        assert!(!tree.nodes.is_empty());

        // 2. A file that does not exist is refused; the character stays.
        let refused = switch(Some(builds_dir.join("missing.build")));
        assert!(refused.expect_err("refused").contains("missing.build"));
        let unchanged = sheet().expect("sheet");
        assert_eq!(unchanged.items.len(), 14);

        // A file that exists but is not a build is refused too, and nothing is committed:
        // the character stays and the file is still followed.
        let broken = builds_dir.join("broken.build");
        fs::write(&broken, "not json").expect("write");
        let refused = switch(Some(broken));
        assert!(
            refused
                .expect_err("refused")
                .contains("not a readable .build file")
        );
        assert_eq!(sheet().expect("sheet").items.len(), 14);

        // The attribute rule: the game's file does not say which attribute its attribute
        // passives give. Automatic = class primary (Intelligence for a Witch).
        assert_eq!(
            (first.attributes.strength, first.attributes.intelligence),
            (41.0, 145.0)
        );
        let set_choice = |choice: AttributeChoice| -> Result<(), String> {
            let (reply, answer) = mpsc::channel();
            requests
                .send(Request::SetAttributeChoice { choice, reply })
                .expect("engine alive");
            answer.recv().expect("answer")
        };
        set_choice(AttributeChoice::Fixed(Attribute::Strength)).expect("strength");
        assert_eq!(sheet().expect("sheet").attributes.strength, 146.0);
        set_choice(AttributeChoice::Auto).expect("auto");
        assert_eq!(sheet().expect("sheet").attributes.strength, 41.0);

        // Setting a target recomputes the live character with its attribute choices where
        // the two builds share a node: the live character still loads and still says so.
        let (reply, answer) = mpsc::channel();
        let target = fs::read_to_string(fixtures.join("witch-infernalist-lvl80.xml")).expect("xml");
        requests
            .send(Request::SetTarget {
                text: Some(target),
                reply,
            })
            .expect("engine alive");
        answer.recv().expect("answer").expect("target set");
        let with_target = sheet().expect("sheet");
        assert_eq!(with_target.items.len(), 14);
        assert!(
            with_target
                .conversion_warnings
                .iter()
                .any(|line| line.contains("10 str / 2 dex / 9 int")),
            "{:?}",
            with_target.conversion_warnings
        );

        // 3. Back to the PoB2 builds folder: the PoB2 build, no conversion notes.
        switch(None).expect("switch to the folder");
        let pob2 = sheet().expect("sheet");
        assert_eq!(pob2.character.level, 80);
        assert!(pob2.conversion_warnings.is_empty());
        assert_eq!(
            pob2.build_file.as_ref().map(|f| f.name.as_str()),
            Some("pob2-save.xml")
        );
        fs::remove_dir_all(&builds_dir).expect("cleanup");
    }

    #[test]
    fn a_saved_game_build_that_is_gone_is_said_not_silently_dropped() {
        let config = EngineConfig {
            pob_src: PathBuf::from("unused"),
            build: None,
            builds_dir: None,
            game_build: Some(PathBuf::from("no/such/live.build")),
            attribute_choice: AttributeChoice::Auto,
            focus: Focus::Balanced,
            target: None,
        };
        let requests = spawn(config, |_| {}, || {}).expect("spawn");
        let (reply, answer) = mpsc::channel();

        requests.send(Request::Sheet(reply)).expect("engine alive");
        let error = answer.recv().expect("answer").expect_err("no sheet");

        assert!(
            error.starts_with("Live .build file not found: no/such/live.build"),
            "{error}"
        );
    }

    #[test]
    fn a_currency_is_priced_even_without_a_build() {
        let config = EngineConfig {
            pob_src: PathBuf::from("unused"),
            build: None,
            builds_dir: None,
            game_build: Some(PathBuf::from("no/such/live.build")),
            attribute_choice: AttributeChoice::Auto,
            focus: Focus::Balanced,
            target: None,
        };
        let (results, received) = mpsc::channel();
        let requests = spawn(
            config,
            move |evaluation| results.send(evaluation).expect("test alive"),
            || {},
        )
        .expect("spawn");
        let evaluate = |press: u64, text: &str| {
            requests
                .send(Request::Evaluate {
                    press,
                    text: text.to_owned(),
                    notes: Vec::new(),
                })
                .expect("engine alive");
            received.recv().expect("evaluation")
        };

        let orb = evaluate(7, "Rarity: Currency\nChaos Orb\n--------\nStack Size: 3/20");
        assert_eq!(orb.press, 7);
        assert_eq!(orb.message.title, "Chaos Orb");
        assert!(
            matches!(&orb.price, Some(PriceJob::Reference(h, Some(3))) if h.name == "Chaos Orb"),
            "{orb:?}"
        );

        let rare = evaluate(8, "Rarity: Rare\nDoom Loop\nSapphire Ring");
        assert!(
            rare.message.notes[0].text.starts_with("No verdict"),
            "{rare:?}"
        );
        assert!(rare.price.is_none());

        let nonsense = evaluate(9, "hello");
        assert_eq!(nonsense.message.kind, SENTENCE);
    }

    #[test]
    fn what_could_not_be_read_in_the_players_language_is_said() {
        let read = poe2_lang::Reading {
            unread: vec!["unknown line 5".to_owned()],
            same_name: vec!["Warden Bow".to_owned(), "Protector Bow".to_owned()],
            ..Default::default()
        };
        let notes = reading_notes(&read);
        assert_eq!(notes.len(), 2);
        assert!(notes[0].text.contains("1 (unknown line 5)"));
        assert!(notes[1].text.contains("Warden Bow, but Protector Bow"));
        assert!(reading_notes(&poe2_lang::Reading::default()).is_empty());
    }

    #[test]
    fn the_live_tree_of_an_engine_without_a_build_says_why_there_is_none() {
        let config = EngineConfig {
            pob_src: PathBuf::from("unused"),
            build: None,
            builds_dir: None,
            game_build: Some(PathBuf::from("no/such/live.build")),
            attribute_choice: AttributeChoice::Auto,
            focus: Focus::Balanced,
            target: None,
        };
        let requests = spawn(config, |_| {}, || {}).expect("spawn");
        let (reply, answer) = mpsc::channel();

        requests
            .send(Request::LiveTree(reply))
            .expect("engine alive");
        let error = answer.recv().expect("answer").expect_err("no tree");

        assert!(error.contains("no passive tree to show"), "{error}");
    }

    #[test]
    fn build_file_info_gives_the_file_name_and_a_modification_time() {
        let path = std::env::temp_dir().join(format!("poe2-desktop-{}.xml", std::process::id()));
        fs::write(&path, "<PathOfBuilding2/>").expect("write temp file");

        let info = build_file_info(&path);
        fs::remove_file(&path).expect("remove temp file");

        let (name, modified) = info.expect("file info");
        assert!(
            name.starts_with("poe2-desktop-") && name.ends_with(".xml"),
            "{name}"
        );
        assert!(modified > 1_600_000_000, "{modified}");
    }

    #[test]
    fn a_failed_reload_marks_the_sheet_as_stale_with_the_reason() {
        let error = anyhow::anyhow!("cannot parse Witch.xml");

        let stale = annotate_sheet(CharacterSheet::default(), None, Some(&error));
        let fresh = annotate_sheet(CharacterSheet::default(), None, None);

        assert_eq!(
            stale.stale_warning.as_deref(),
            Some("cannot parse Witch.xml")
        );
        assert_eq!(fresh.stale_warning, None);
    }

    #[test]
    fn the_sheet_carries_the_build_file_name_and_time() {
        let file = ("Witch.xml".to_owned(), 1_700_000_000);

        let sheet = annotate_sheet(CharacterSheet::default(), Some(&file), None);

        let found = sheet.build_file.expect("build file");
        assert_eq!(
            (found.name.as_str(), found.modified_unix),
            ("Witch.xml", 1_700_000_000)
        );
    }

    fn read_of(name: &str) -> Result<(CharacterSheet, PassiveTree), String> {
        let sheet = CharacterSheet::default().with_build_file(name, 0);
        Ok((sheet, PassiveTree::default()))
    }

    #[test]
    fn a_target_that_fails_to_load_leaves_the_previous_one_untouched() {
        let mut state = TargetState::default();
        state
            .accept("first".to_owned(), read_of("first"))
            .expect("first");

        let outcome = state.accept("second".to_owned(), Err("bad build".to_owned()));

        assert_eq!(outcome, Err("bad build".to_owned()));
        assert_eq!(state.text(), Some("first"));
        assert_eq!(
            state
                .reply()
                .expect("reply")
                .expect("sheet")
                .build_file
                .map(|file| file.name)
                .as_deref(),
            Some("first")
        );
        assert!(state.tree().is_some());
    }

    #[test]
    fn a_target_that_loads_replaces_the_previous_one() {
        let mut state = TargetState::default();
        state
            .accept("first".to_owned(), read_of("first"))
            .expect("first");

        state
            .accept("second".to_owned(), read_of("second"))
            .expect("second");

        assert_eq!(state.text(), Some("second"));
        assert_eq!(
            state
                .reply()
                .expect("reply")
                .expect("sheet")
                .build_file
                .map(|file| file.name)
                .as_deref(),
            Some("second")
        );
    }

    #[test]
    fn clearing_forgets_the_target_and_its_tree() {
        let mut state = TargetState::default();
        state
            .accept("first".to_owned(), read_of("first"))
            .expect("first");

        state.clear();

        assert_eq!(state.text(), None);
        assert_eq!(state.reply(), Ok(None));
        assert!(state.tree().is_none());
    }

    #[test]
    fn a_remembered_target_that_fails_at_startup_is_kept_with_its_error() {
        let mut state = TargetState::remembered(Some("saved".to_owned()));

        state.record_startup(Err("bad build".to_owned()));

        assert_eq!(state.text(), Some("saved"));
        assert_eq!(state.reply(), Err("bad build".to_owned()));
    }

    #[test]
    fn the_target_reply_is_nothing_the_sheet_or_the_reason() {
        let sheet = CharacterSheet::default();

        assert_eq!(target_reply(None), Ok(None));
        assert_eq!(target_reply(Some(&Ok(sheet.clone()))), Ok(Some(sheet)));
        assert_eq!(
            target_reply(Some(&Err("bad build".to_owned()))),
            Err("bad build".to_owned())
        );
    }

    #[test]
    fn a_panicking_request_answers_with_a_crash_error_and_stops_the_engine() {
        let (reply, answers) = mpsc::channel::<Result<u8, String>>();

        let keep_going = answer_or_stop(Ok(Ok(7)), &reply);
        let stopped = answer_or_stop(Err(Box::new("boom")), &reply);

        assert!(keep_going && !stopped);
        assert_eq!(answers.recv(), Ok(Ok(7)));
        assert!(
            answers
                .recv()
                .expect("answer")
                .expect_err("crash")
                .contains("crashed")
        );
    }

    #[test]
    fn build_file_info_is_none_for_a_missing_file() {
        assert_eq!(build_file_info(Path::new("does/not/exist.xml")), None);
    }

    fn alerts(messages: &[&str]) -> Vec<poe2_advisor::Alert> {
        messages
            .iter()
            .map(|message| poe2_advisor::Alert {
                severity: poe2_advisor::Severity::Critical,
                message: (*message).to_owned(),
            })
            .collect()
    }

    fn comparison(new: &[&str], resolved: &[&str]) -> ItemComparison {
        ItemComparison {
            verdict: Verdict::Downgrade,
            gain: -0.3,
            damage_delta: 50.0,
            defence_delta: -10.0,
            new_alerts: alerts(new),
            resolved_alerts: alerts(resolved),
        }
    }

    #[test]
    fn notes_keep_the_first_sentence_and_put_the_warning_first() {
        let notes = notes(
            &comparison(
                &["Spirit over-reserved by 5: remove an aura. Or two."],
                &["Missing 3 Strength (7 of 10 required): a gem cannot be used."],
            ),
            &UNCHANGED,
            Some("Build not reloaded".to_owned()),
        );

        assert_eq!(notes[0], Note::new("warn", "Build not reloaded"));
        assert_eq!(
            notes[1],
            Note::new("bad", "Spirit over-reserved by 5: remove an aura")
        );
        assert_eq!(notes[2].kind, "good");
    }

    const CAPPED: Resistances = Resistances {
        fire: 75.0,
        cold: 75.0,
        lightning: 75.0,
        chaos: 10.0,
    };
    const UNCHANGED: [Resistances; 2] = [CAPPED, CAPPED];

    #[test]
    fn a_resistance_is_said_once_with_its_change() {
        let before = Resistances {
            cold: 50.0,
            lightning: 60.0,
            ..CAPPED
        };
        let after = Resistances {
            fire: 61.0,
            cold: 70.0,
            lightning: 60.2,
            chaos: 30.0,
        };
        // The advisor names the same resistance twice: as it was, and as it is.
        let alerts = comparison(
            &[
                "Fire Resistance at 61%: 14% short of the 75% cap. Add some.",
                "Cold Resistance at 70%: 5% short of the 75% cap. Add some.",
            ],
            &["Cold Resistance at 50%: 25% short of the 75% cap. Add some."],
        );

        assert_eq!(
            notes(&alerts, &[before, after], None),
            [
                Note::new("bad", "Fire Resistance: 61% (-14%)"),
                Note::new("good", "Cold Resistance: 70% (+20%)"),
            ],
            "neither the same number again nor a chaos resistance above zero"
        );

        let [before, after] = [-20.0, -0.4].map(|chaos| Resistances { chaos, ..CAPPED });
        assert_eq!(
            resistance_notes(&[before, after]),
            [Note::new("good", "Chaos Resistance: 0% (+20%)")]
        );
    }

    #[test]
    fn too_many_notes_are_counted_not_hidden() {
        let notes = notes(
            &comparison(&["a", "b", "c", "d", "e"], &[]),
            &UNCHANGED,
            None,
        );

        assert_eq!(notes.len(), MAX_NOTES + 1);
        assert_eq!(notes[MAX_NOTES], Note::new("muted", "and 2 more"));
    }

    #[test]
    fn a_change_is_a_percentage_of_the_current_value_when_there_is_one() {
        assert_eq!(percent_of(50.0, 200.0), Some(25.0));
        assert_eq!(percent_of(50.0, 0.0), None);
    }
}
