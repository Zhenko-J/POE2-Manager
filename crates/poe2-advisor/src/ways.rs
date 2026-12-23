//! Ways to improve an item beyond orbs and essences: marks of the league, bones of the Abyss,
//! runes, the Fracturing Orb and corruption.
//!
//! The rules are those of the game's own texts (item descriptions and glossary, read on
//! 2026-12-23). The gains come from PoB2; how often each result comes is not published, so it
//! is not told here.

use poe2_model::{CraftAffix, CraftExtra, CraftItem, ExtraSource, Side, Stats};

use crate::{
    CraftStep, Weights,
    craft::{HELPS, HIGH_ORB_LEVELS, View, name, omen, one_line, other},
};

/// Results shown for each way.
const RESULTS_SHOWN: usize = 5;
/// Highest item level of the weakest bones and of the Upgrading Forgemarks.
const GNAWED_UP_TO: u32 = 64;
const UPGRADING_UP_TO: u32 = 35;
/// Lowest item level at which the best bones, whose affixes are of level 40 or more, make sense.
const ANCIENT_FROM: u32 = 40;
/// A Fracturing Orb needs this many affixes.
const FRACTURE_NEEDS: usize = 4;

/// One way, and the results that would help, the best first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftWay {
    /// What to do, what it uses and what it risks.
    pub step: CraftStep,
    /// Results that help this build. The game draws among more than these.
    pub results: Vec<CraftExtra>,
}

/// What a kind of item takes: the marks and bones differ.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Weapon,
    Armour,
    Jewellery,
    Belt,
    Jewel,
}

fn family(kind: &str) -> Option<Family> {
    Some(match kind {
        "Body Armour" | "Gloves" | "Boots" | "Helmet" | "Shield" | "Focus" => Family::Armour,
        "Amulet" | "Ring" => Family::Jewellery,
        "Belt" => Family::Belt,
        "Jewel" => Family::Jewel,
        "" | "Flask" | "Charm" => return None,
        _ if kind.contains("Waystone") || kind.contains("Tablet") => return None,
        _ => Family::Weapon, // weapons and quivers
    })
}

/// The Forgemarks for this kind of item: plain, Greater (level 35), Perfect (level 50).
pub(crate) fn forgemarks(kind: &str) -> &'static [&'static str] {
    match family(kind) {
        Some(Family::Weapon) => &["Crimson Iron", "Sanguine Iron", "Sovereign Iron"],
        Some(Family::Armour | Family::Belt) => &["Scarlet Hide", "Incurable Hide", "Undying Hide"],
        Some(Family::Jewellery) => &["Vermilion Gold", "Auric Gold", "Eternal Gold"],
        Some(Family::Jewel) => &["Raw Bloodstone"],
        None => &[],
    }
}

/// The bone of the Abyss for this kind of item, of the plainest grade its level allows.
pub(crate) fn bone(kind: &str, item_level: Option<u32>) -> Option<String> {
    let family = family(kind)?;
    let low = family != Family::Jewel && (1..=GNAWED_UP_TO).contains(&item_level.unwrap_or(0));
    let grade = if low { "Gnawed" } else { "Preserved" };
    Some(format!("{grade} {}", bone_of(family)))
}

fn bone_of(family: Family) -> &'static str {
    match family {
        Family::Weapon => "Jawbone",
        Family::Armour => "Rib",
        Family::Jewellery | Family::Belt => "Collarbone",
        Family::Jewel => "Cranium",
    }
}

/// Omen that guarantees an affix of this lord of the Abyss. It names weapons and jewellery only.
pub(crate) fn lord_omen(lord: &str, kind: &str) -> Option<&'static str> {
    if !matches!(
        family(kind)?,
        Family::Weapon | Family::Jewellery | Family::Belt
    ) {
        return None;
    }
    match lord {
        "ulaman" => Some("Omen of the Sovereign"),
        "amanamu" => Some("Omen of the Liege"),
        "kurgal" => Some("Omen of the Blackblooded"),
        _ => None,
    }
}

/// The people whose blood gives Bloodforged affixes.
const GIVERS: [&str; 4] = ["karui", "ezomyte", "maraketh", "vampire"];

/// What puts the Bloodmark of `giver` on an item.
pub(crate) fn vial(giver: &str, kind: &str) -> Option<&'static str> {
    Some(match giver {
        "karui" => "Bloodvial of Komaki",
        "ezomyte" => "Bloodvial of Eldra",
        "maraketh" => "Bloodvial of Rithva",
        "vampire" if kind == "Jewel" => "Bloodstone of Sevira",
        "vampire" => "Bloodvial of Sevira",
        _ => return None,
    })
}

/// Whether a mark can be put on the item: a rare one without a locked affix.
pub(crate) fn takes_a_mark(item: &CraftItem) -> bool {
    item.rarity == "RARE"
        && item.locked.is_none()
        && !item.affixes.is_empty()
        && !item.affixes.iter().any(|a| a.fractured)
}

/// The ways worth knowing for `item`, for the build whose stats are `base`: the surest first.
#[must_use]
pub fn other_ways(item: &CraftItem, base: &Stats, weights: &Weights) -> Vec<CraftWay> {
    if item.locked.is_some() {
        return Vec::new();
    }
    let view = View {
        item,
        base,
        weights,
    };
    let mut ways = Vec::new();
    ways.extend(view.rune());
    ways.extend(view.catalyst());
    ways.extend(view.anvil());
    if item.rarity == "RARE" {
        ways.extend(view.abyss());
        ways.extend(view.bloodmarks());
        ways.extend(view.forgemark());
        ways.extend(view.upgrading_forgemark());
        ways.extend(view.fracture());
    }
    ways.extend(view.corruption());
    ways
}

impl View<'_> {
    /// Results of one source that help, the best first, and how many there are in all.
    fn results(&self, wanted: impl Fn(&CraftExtra) -> bool) -> (Vec<CraftExtra>, usize) {
        let all: Vec<_> = self.item.extras.iter().filter(|e| wanted(e)).collect();
        let mut good: Vec<_> = all
            .iter()
            .filter(|e| self.worth(&e.gain) >= HELPS)
            .map(|e| (*e).clone())
            .collect();
        good.sort_by(|a, b| self.worth(&b.gain).total_cmp(&self.worth(&a.gain)));
        (good, all.len())
    }

    fn rune(&self) -> Option<CraftWay> {
        let (mut results, _) = self.results(|e| e.source == ExtraSource::Rune);
        if self.item.sockets == 0 {
            let has_room = self.item.socket_limit > 0;
            return has_room.then(|| CraftWay {
                step: CraftStep {
                    title: "Add a socket for a rune".to_owned(),
                    why: "This item has none yet. Copy it again afterwards: the best runes are then measured here.".to_owned(),
                    uses: vec!["Artificer's Orb".to_owned()],
                    ..CraftStep::default()
                },
                results: Vec::new(),
            });
        }
        results.truncate(RESULTS_SHOWN);
        let best = results.first()?;
        let full = self.item.empty_sockets == 0;
        Some(CraftWay {
            step: CraftStep {
                title: if full {
                    "Change the weakest rune"
                } else {
                    "Fill the empty socket"
                }
                .to_owned(),
                why: "The result is sure: a rune always gives what it says. The best ones for this build:".to_owned(),
                uses: vec![best.from.clone()],
                better: Vec::new(),
                risk: full.then(|| "The rune it replaces is lost.".to_owned()),
            },
            results,
        })
    }

    fn catalyst(&self) -> Option<CraftWay> {
        let (mut results, _) = self.results(|e| e.source == ExtraSource::Catalyst);
        results.truncate(RESULTS_SHOWN);
        let best = results.first()?;
        Some(CraftWay {
            step: CraftStep {
                title: "Raise the values with a catalyst".to_owned(),
                why: "It adds quality that raises one kind of affix, and nothing is lost. The results show the item at 20% quality; the game does not say how much one catalyst adds.".to_owned(),
                uses: vec![best.from.clone()],
                better: Vec::new(),
                risk: Some("An item keeps a single kind of quality: another catalyst replaces it.".to_owned()),
            },
            results,
        })
    }

    fn anvil(&self) -> Option<CraftWay> {
        let (results, _) = self.results(|e| e.source == ExtraSource::Anvil);
        results.first()?;
        Some(CraftWay {
            step: CraftStep {
                title: "Change its base at the Verisium Anvil".to_owned(),
                why: "The runeforged base has more to give. The gain below supposes that the affixes stay as they are.".to_owned(),
                uses: vec!["Verisium".to_owned()],
                better: Vec::new(),
                risk: Some("The anvil shows the result and its cost before you accept: check there that your affixes are kept.".to_owned()),
            },
            results,
        })
    }

    fn abyss(&self) -> Option<CraftWay> {
        let family = family(&self.item.kind)?;
        if self.item.desecrated {
            return None;
        }
        // Nothing is removed while a place is free: only the free sides can get something.
        let free = self.free(Side::Prefix) + self.free(Side::Suffix);
        let (mut results, all) = self
            .results(|e| e.source == ExtraSource::Abyss && (free == 0 || self.free(e.side) > 0));
        let best = results.first()?.clone();
        let level = self.item.item_level.unwrap_or(0);
        let mut uses = vec![bone(&self.item.kind, self.item.item_level)?];
        let mut why = format!(
            "It adds a hidden affix; at the Well of Souls you choose it among several. {} of the {all} special affixes of the Abyss for this item help this build, and ordinary ones can come too.",
            results.len()
        );
        if self.free(best.side) > 0 && self.free(other(best.side)) > 0 {
            uses.push(format!("Omen of {} Necromancy", omen(best.side)));
            why.push_str(&format!(" The omen makes it a {}.", name(best.side)));
        }
        if let Some(lord) = lord_omen(&best.from, &self.item.kind) {
            uses.push(lord.to_owned());
            why.push_str(" The last omen guarantees an affix of the lord who gives the best one.");
        }
        results.truncate(RESULTS_SHOWN);
        Some(CraftWay {
            step: CraftStep {
                title: "Use a bone of the Abyss".to_owned(),
                why,
                uses,
                better: if family != Family::Jewel && level >= ANCIENT_FROM {
                    vec![format!("Ancient {}", bone_of(family))]
                } else {
                    Vec::new()
                },
                risk: Some(
                    if free == 0 {
                        "The item is full: a random affix is removed first. It works only once per item."
                    } else {
                        "It works only once per item."
                    }
                    .to_owned(),
                ),
            },
            results,
        })
    }

    /// One way for each vial, since each one draws among its own affixes.
    fn bloodmarks(&self) -> Vec<CraftWay> {
        if !takes_a_mark(self.item) {
            return Vec::new();
        }
        let Some(gone) = self.weakest(Some(Side::Suffix)) else {
            return Vec::new();
        };
        GIVERS
        .into_iter()
        .filter_map(|giver| {
            let vial = vial(giver, &self.item.kind)?;
            let (mut results, all) =
                self.results(|e| e.source == ExtraSource::Bloodmark && e.from == giver);
            results.retain(|e| self.worth(&e.gain) > self.worth(&gone.gain).max(0.0));
            if results.is_empty() {
                return None;
            }
            let count = results.len();
            results.truncate(RESULTS_SHOWN);
            Some(CraftWay {
                step: CraftStep {
                    title: "Turn a suffix into a Bloodforged one".to_owned(),
                    why: format!(
                        "You choose the suffix it takes: give up \"{}\". At the Reforging Bench it becomes one of {all} special affixes, {count} of which are better for this build. PoB2 cannot measure them all.",
                        one_line(&gone.gain.text)
                    ),
                    uses: vec![vial.to_owned()],
                    better: Vec::new(),
                    risk: Some(FOR_GOOD.to_owned()),
                },
                results,
            })
        })
        .collect()
    }

    fn forgemark(&self) -> Option<CraftWay> {
        if !takes_a_mark(self.item) {
            return None;
        }
        let gone = self.weakest(None)?;
        if self.worth(&gone.gain) >= HELPS {
            return None; // every affix helps: nothing to give up to chance
        }
        let marks = forgemarks(&self.item.kind);
        let better = marks
            .iter()
            .skip(1)
            .zip(HIGH_ORB_LEVELS)
            .filter(|(_, (level, _))| self.item.item_level.is_some_and(|own| own >= *level))
            .map(|(mark, _)| (*mark).to_owned())
            .collect();
        Some(CraftWay {
            step: CraftStep {
                title: "Reforge a useless affix".to_owned(),
                why: format!(
                    "This mark is a currency item: buy one and put it on the item. You choose the affix it takes, so nothing useful is lost: give up \"{}\". At the Reforging Bench it becomes a random affix this item can have.",
                    one_line(&gone.gain.text)
                ),
                uses: vec![(*marks.first()?).to_owned()],
                better,
                risk: Some(FOR_GOOD.to_owned()),
            },
            results: Vec::new(),
        })
    }

    fn upgrading_forgemark(&self) -> Option<CraftWay> {
        let low = self
            .item
            .item_level
            .is_some_and(|own| own <= UPGRADING_UP_TO);
        if !low || !takes_a_mark(self.item) {
            return None;
        }
        let raised = self
            .item
            .affixes
            .iter()
            .filter(|a| a.tier.is_some_and(|tier| tier > 1) && self.worth(&a.gain) >= HELPS)
            .max_by(|a, b| self.worth(&a.gain).total_cmp(&self.worth(&b.gain)))?;
        let resin = match family(&self.item.kind)? {
            Family::Weapon => "Sanguar Resin",
            Family::Armour | Family::Belt => "Sanguar Thread",
            Family::Jewellery => "Sanguar Oil",
            Family::Jewel => return None,
        };
        Some(CraftWay {
            step: CraftStep {
                title: "Raise your best affix by one tier".to_owned(),
                why: format!(
                    "Put it on \"{}\", then go to the Reforging Bench. It only exists for items up to level 35.",
                    one_line(&raised.gain.text)
                ),
                uses: vec![resin.to_owned()],
                ..CraftStep::default()
            },
            results: Vec::new(),
        })
    }

    /// Worth it only when most affixes are to be replaced around a very good one.
    fn fracture(&self) -> Option<CraftWay> {
        let affixes = &self.item.affixes;
        let locked = affixes.iter().any(|a| a.fractured);
        if locked || affixes.len() < FRACTURE_NEEDS || self.item.desecrated {
            return None;
        }
        let value = |a: &&CraftAffix| self.worth(&a.gain);
        let best = affixes
            .iter()
            .max_by(|a, b| value(a).total_cmp(&value(b)))?;
        let useful = affixes.iter().filter(|a| self.is_useful(a)).count();
        if value(&best) < HELPS || useful * 2 > affixes.len() {
            return None;
        }
        Some(CraftWay {
            step: CraftStep {
                title: "Lock the good affix before replacing the others".to_owned(),
                why: format!(
                    "It locks one affix at random: 1 chance in {} that it is \"{}\". Once locked, no orb can remove it.",
                    affixes.len(),
                    one_line(&best.gain.text)
                ),
                uses: vec!["Fracturing Orb".to_owned()],
                better: Vec::new(),
                risk: Some("If it locks a useless affix, that one stays for good.".to_owned()),
            },
            results: Vec::new(),
        })
    }

    fn corruption(&self) -> Option<CraftWay> {
        let (mut results, all) = self.results(|e| e.source == ExtraSource::Corruption);
        if results.is_empty() {
            return None;
        }
        let why = format!(
            "The result cannot be foreseen. It can add one of {all} enchantments, {} of which help this build.",
            results.len()
        );
        results.truncate(RESULTS_SHOWN);
        Some(CraftWay {
            step: CraftStep {
                title: "Very last: corrupt it".to_owned(),
                why,
                uses: vec!["Vaal Orb".to_owned()],
                better: Vec::new(),
                risk: Some("It can also spoil the item, and nothing can be crafted on it afterwards. Never on an item you cannot replace.".to_owned()),
            },
            results,
        })
    }
}

/// What every mark has in common.
const FOR_GOOD: &str = "The new affix is locked for good, and the item takes no other mark afterwards: put all your marks on it before you reforge.";

#[cfg(test)]
mod tests {
    use poe2_model::ModGain;

    use super::*;

    fn gain(text: &str, survival: f64) -> ModGain {
        ModGain {
            text: text.to_owned(),
            survival,
            ..ModGain::default()
        }
    }

    fn affix(text: &str, side: Side, survival: f64) -> CraftAffix {
        CraftAffix {
            gain: gain(text, survival),
            side,
            tier: Some(3),
            ..CraftAffix::default()
        }
    }

    fn extra(source: ExtraSource, from: &str, side: Side, survival: f64) -> CraftExtra {
        CraftExtra {
            source,
            from: from.to_owned(),
            side,
            gain: gain(from, survival),
            ..CraftExtra::default()
        }
    }

    fn ring() -> CraftItem {
        CraftItem {
            rarity: "RARE".to_owned(),
            kind: "Ring".to_owned(),
            item_level: Some(80),
            max_prefix: 3,
            max_suffix: 3,
            affixes: vec![
                affix("life", Side::Prefix, 9.0),
                affix("light", Side::Suffix, 0.0),
            ],
            extras: vec![
                extra(ExtraSource::Abyss, "ulaman", Side::Suffix, 5.0),
                extra(ExtraSource::Abyss, "kurgal", Side::Prefix, 0.0),
                extra(ExtraSource::Bloodmark, "maraketh", Side::Suffix, 4.0),
                extra(ExtraSource::Bloodmark, "maraketh", Side::Suffix, 8.0),
                extra(ExtraSource::Corruption, "", Side::Prefix, 2.0),
            ],
            ..CraftItem::default()
        }
    }

    fn ways(item: &CraftItem) -> Vec<CraftWay> {
        let base = Stats {
            combined_dps: 100.0,
            total_ehp: 100.0,
            ..Stats::default()
        };
        other_ways(item, &base, &Weights::default())
    }

    fn uses(ways: &[CraftWay]) -> Vec<&str> {
        ways.iter().map(|w| w.step.uses[0].as_str()).collect()
    }

    #[test]
    fn a_ring_gets_the_bones_vials_and_metals_made_for_it() {
        let ways = ways(&ring());
        assert_eq!(
            uses(&ways),
            [
                "Preserved Collarbone",
                "Bloodvial of Rithva",
                "Vermilion Gold",
                "Vaal Orb"
            ]
        );
        // The omens follow the best result: a suffix of Ulaman.
        assert_eq!(
            ways[0].step.uses[1..],
            ["Omen of Dextral Necromancy", "Omen of the Sovereign"]
        );
        assert_eq!(ways[0].step.better, ["Ancient Collarbone"]);
        assert_eq!(ways[2].step.better, ["Auric Gold", "Eternal Gold"]);
        // The best result first, and what does not help is left out.
        let gains: Vec<_> = ways[1]
            .results
            .iter()
            .map(|r| r.gain.survival as i32)
            .collect();
        assert_eq!(gains, [8, 4]);
        assert_eq!(ways[0].results.len(), 1);
    }

    #[test]
    fn a_locked_affix_forbids_every_mark() {
        let mut item = ring();
        item.affixes[0].fractured = true;
        assert_eq!(uses(&ways(&item)), ["Preserved Collarbone", "Vaal Orb"]);
        item.desecrated = true;
        assert_eq!(uses(&ways(&item)), ["Vaal Orb"]);
        item.locked = Some("corrupted".to_owned());
        assert!(ways(&item).is_empty());
    }

    #[test]
    fn a_bone_promises_nothing_on_a_full_side_while_the_other_is_free() {
        let mut item = ring();
        item.max_suffix = 1;
        assert!(!uses(&ways(&item)).contains(&"Preserved Collarbone"));
        // Full on both sides: a random affix goes first, so either side can come.
        item.max_prefix = 1;
        assert!(uses(&ways(&item)).contains(&"Preserved Collarbone"));
    }

    #[test]
    fn armour_ignores_the_omens_of_the_lords_and_low_items_get_low_bones() {
        let mut item = ring();
        item.kind = "Gloves".to_owned();
        item.item_level = Some(30);
        let ways = ways(&item);
        assert_eq!(
            ways[0].step.uses,
            ["Gnawed Rib", "Omen of Dextral Necromancy"]
        );
        assert!(ways[0].step.better.is_empty());
        assert!(uses(&ways).contains(&"Sanguar Thread"));
    }

    #[test]
    fn a_mark_never_takes_a_useful_affix() {
        let mut item = ring();
        item.affixes[1] = affix("fire", Side::Suffix, 6.0);
        let ways = ways(&item);
        assert!(!uses(&ways).contains(&"Vermilion Gold"));
        // Only the Bloodmark that beats the suffix given up is left.
        let vial = ways
            .iter()
            .find(|w| w.step.uses[0].starts_with("Bloodvial"));
        assert_eq!(vial.expect("vial").results.len(), 1);
    }

    #[test]
    fn a_rune_is_proposed_for_a_socket_only() {
        let mut item = ring();
        item.socket_limit = 2;
        assert_eq!(uses(&ways(&item))[0], "Artificer's Orb");
        item.sockets = 1;
        item.extras
            .push(extra(ExtraSource::Rune, "Iron Rune", Side::Prefix, 3.0));
        let found = ways(&item);
        assert_eq!(found[0].step.uses, ["Iron Rune"]);
        assert!(found[0].step.risk.is_some(), "the rune in place is lost");
        item.empty_sockets = 1;
        assert!(ways(&item)[0].step.risk.is_none());
    }

    #[test]
    fn the_good_affix_of_a_poor_item_is_worth_locking() {
        let mut item = ring();
        item.affixes.push(affix("mana", Side::Prefix, 0.0));
        assert!(!uses(&ways(&item)).contains(&"Fracturing Orb"));
        item.affixes.push(affix("thorns", Side::Prefix, 0.0));
        assert!(uses(&ways(&item)).contains(&"Fracturing Orb"));
    }
}
