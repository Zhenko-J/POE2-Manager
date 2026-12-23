//! What each orb brings on average, ready to show. The gains are PoB2's; how often each affix
//! comes is a community estimate (ADR-0010).

use poe2_advisor::{Weights, craft_odds};
use poe2_market::{AffixWeight, affix_page};
use poe2_model::{CraftItem, ModGain, Side, Stats};
use serde::Serialize;

use crate::{upgrade::mod_view, workbench::weights_in};

/// An item measured by PoB2, tier by tier, for the build it was measured on.
#[derive(Debug, Clone, PartialEq)]
pub struct CraftPool {
    /// The item, with its rolls.
    pub item: CraftItem,
    /// Stats of the build.
    pub base: Stats,
    /// What matters to the player.
    pub weights: Weights,
}

/// The averages, or why there are none.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ChanceReport {
    /// The orbs that make sense now, the plain one first.
    pub orbs: Vec<OrbView>,
    /// Chance of each affix that can still come, with the first orb.
    pub affixes: Vec<AffixChance>,
    /// Affixes nobody has measured, counted as average ones.
    pub not_measured: usize,
    /// Why there is no estimate.
    pub note: Option<&'static str>,
}

/// One orb. Chances and changes in percent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OrbView {
    /// What it uses up.
    pub uses: Vec<String>,
    /// Chance of a better item.
    pub better: f64,
    /// Chance of a worse item; `None` when nothing is removed.
    pub worse: Option<f64>,
    /// Average change in damage (`None`: the build has none).
    pub damage: Option<f64>,
    /// Average change in survival.
    pub survival: Option<f64>,
    /// Orbs for 8 chances in 10 of a better item.
    pub tries: Option<u32>,
}

/// Chance of one kind of affix, all its tiers together, in percent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AffixChance {
    /// `prefix` or `suffix`, as in [`crate::craft::AffixView`].
    pub side: &'static str,
    /// Its text there.
    pub text: String,
    /// The chance.
    pub chance: f64,
}

impl ChanceReport {
    fn none(note: &'static str) -> Self {
        Self {
            note: Some(note),
            ..Self::default()
        }
    }
}

impl CraftPool {
    /// Page of estimates to read for this item (see [`affix_page`]), or the answer when no
    /// page can help.
    ///
    /// # Errors
    ///
    /// The report that says why.
    pub fn page(&self) -> Result<String, ChanceReport> {
        let item = &self.item;
        if item.locked.is_some() {
            return Err(ChanceReport::none("This item can no longer be changed."));
        }
        if !item.certain
            || !item.unread.is_empty()
            || item.affixes.iter().any(|a| a.group.is_none())
        {
            return Err(ChanceReport::none(
                "The affixes of this item are not all certain: paste its detailed text (Ctrl+Alt+C in game).",
            ));
        }
        affix_page(&item.kind, &item.attributes)
            .ok_or_else(|| ChanceReport::none("There is no estimate for this kind of item."))
    }

    /// The averages, with the estimates read on that page.
    #[must_use]
    pub fn report(&self, estimates: &[AffixWeight]) -> ChanceReport {
        let Some(odds) = craft_odds(&self.item, weights_in(estimates), &self.base, &self.weights)
        else {
            return ChanceReport::none(
                "Nobody has measured enough affixes of this kind of item yet.",
            );
        };
        ChanceReport {
            orbs: odds
                .orbs
                .into_iter()
                .map(|orb| {
                    let change = mod_view(
                        &ModGain {
                            damage: orb.damage,
                            survival: orb.survival,
                            ..ModGain::default()
                        },
                        &self.base,
                    );
                    OrbView {
                        uses: orb.uses,
                        better: orb.better * 100.0,
                        worse: orb.worse.map(|chance| chance * 100.0),
                        damage: change.damage,
                        survival: change.survival,
                        tries: orb.tries,
                    }
                })
                .collect(),
            affixes: self
                .item
                .options
                .iter()
                .filter_map(|option| {
                    Some(AffixChance {
                        side: match option.side {
                            Side::Prefix => "prefix",
                            Side::Suffix => "suffix",
                        },
                        text: option.gain.text.clone(),
                        chance: odds.families.get(&option.family)? * 100.0,
                    })
                })
                .collect(),
            not_measured: odds.not_measured,
            note: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::CraftOption;

    use poe2_model::CraftRoll;

    use super::*;

    fn pool() -> CraftPool {
        let gain = |survival| ModGain {
            text: format!("+{survival} life"),
            survival,
            ..ModGain::default()
        };
        let roll = |name: &str, survival| CraftRoll {
            name: name.to_owned(),
            level: 10,
            group: name.to_owned(),
            family: name.to_owned(),
            gain: gain(survival),
            ..CraftRoll::default()
        };
        CraftPool {
            item: CraftItem {
                rarity: "RARE".to_owned(),
                kind: "Ring".to_owned(),
                certain: true,
                max_prefix: 1,
                rolls: vec![roll("Good", 50.0), roll("Useless", 0.0)],
                options: vec![CraftOption {
                    gain: gain(50.0),
                    family: "Good".to_owned(),
                    ..CraftOption::default()
                }],
                ..CraftItem::default()
            },
            base: Stats {
                total_ehp: 1000.0,
                ..Stats::default()
            },
            weights: Weights::default(),
        }
    }

    fn estimate(name: &str, weight: Option<u32>) -> AffixWeight {
        AffixWeight {
            name: name.to_owned(),
            prefix: true,
            level: 10,
            weight,
        }
    }

    #[test]
    fn estimates_are_matched_by_name_side_and_level_and_shown_in_percent() {
        let pool = pool();
        assert_eq!(pool.page().as_deref(), Ok("Rings"));
        let report = pool.report(&[estimate("good", Some(100)), estimate("Useless", Some(300))]);
        let orb = &report.orbs[0];
        assert_eq!(orb.uses, ["Exalted Orb"]);
        assert!((orb.better - 25.0).abs() < 1e-9);
        assert!(orb.survival.is_some_and(|s| (s - 1.25).abs() < 1e-9));
        assert_eq!(orb.damage, None);
        assert_eq!(report.affixes[0].text, "+50 life");
        assert!((report.affixes[0].chance - 25.0).abs() < 1e-9);
    }

    #[test]
    fn it_says_why_there_is_no_estimate() {
        let report = pool().report(&[estimate("Good", Some(100)), estimate("Useless", None)]);
        assert!(report.orbs.is_empty() && report.note.is_some());
        for spoil in [
            |i: &mut CraftItem| i.kind = "Jewel".to_owned(),
            |i: &mut CraftItem| i.certain = false,
            |i: &mut CraftItem| i.locked = Some("corrupted".to_owned()),
        ] {
            let mut pool = pool();
            spoil(&mut pool.item);
            assert!(pool.page().is_err_and(|report| report.note.is_some()));
        }
    }
}
