//! What an orb brings on average, and how often it helps.
//!
//! PoB2 measures the gain of each affix; how often each comes is an estimate given by the
//! caller, because the game does not publish it. An orb draws one affix among those that fit:
//! the kinds already on the item are out, and so are the sides that are full.

use std::collections::BTreeMap;

use poe2_model::{CraftAffix, CraftItem, CraftRoll, ModGain, Side, Stats};

use crate::{
    Weights,
    craft::{HELPS, HIGH_ORB_LEVELS, LOW_ORB_LEVELS, View, omen},
    not_measured, takes_a_mark,
    ways::forgemarks,
    worth,
};

/// Below this share of affixes with a known weight, an answer would be a guess.
const MIN_KNOWN: f64 = 0.8;
/// "Tries" are counted for this chance of at least one success.
const CONFIDENCE: f64 = 0.8;

/// Tells how often a roll comes, compared with the others.
pub type WeightOf<'a> = &'a dyn Fn(&CraftRoll) -> Option<f64>;

/// What one orb does, on average.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OrbOdds {
    /// What it uses up, by name.
    pub uses: Vec<String>,
    /// Chance that the item ends up better for this build (0 to 1).
    pub better: f64,
    /// Chance that it ends up worse; `None` for an orb that removes nothing.
    pub worse: Option<f64>,
    /// Average change in damage, in PoB2's unit.
    pub damage: f64,
    /// Average change in survival, in PoB2's unit.
    pub survival: f64,
    /// Orbs for 8 chances in 10 of a good result, each on an item like this one. `None` when
    /// nothing good can come.
    pub tries: Option<u32>,
}

/// The orbs that make sense on an item now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftOdds {
    /// The plain orb first, then its dearer versions, then those with an omen.
    pub orbs: Vec<OrbOdds>,
    /// Chance of each kind of affix with the first orb, by [`CraftRoll::family`].
    pub families: BTreeMap<String, f64>,
    /// Affixes whose weight nobody has measured: they count as average ones.
    pub not_measured: usize,
}

/// One possible result.
struct Outcome<'a> {
    chance: f64,
    added: &'a CraftRoll,
    removed: Option<&'a CraftAffix>,
}

/// Which affix a Chaos Orb removes.
#[derive(Clone, Copy, PartialEq)]
enum Removes {
    Nothing,
    AnyOne,
    /// With an Omen of Whittling.
    LowestLevel,
    /// A Forgemark: the player chooses, so the least useful one.
    Chosen,
}

/// The averages for `item`, whose [`CraftItem::rolls`] must be filled. `weight_of` tells how
/// often a roll comes, compared with the others. `None` when the item cannot be changed, when
/// its affixes are not all known, or when too few weights are.
#[must_use]
pub fn craft_odds(
    item: &CraftItem,
    weight_of: impl Fn(&CraftRoll) -> Option<f64>,
    base: &Stats,
    weights: &Weights,
) -> Option<CraftOdds> {
    if item.locked.is_some() {
        return None;
    }
    let averages = Averages {
        item,
        pool: Pool::new(item, weight_of)?,
        base,
        weights,
    };
    let (orbs, families) = averages.orbs();
    (!orbs.is_empty()).then_some(CraftOdds {
        orbs,
        families,
        not_measured: averages.pool.not_measured,
    })
}

/// The affixes orbs draw from, with how often each comes.
pub(crate) struct Pool<'a> {
    rolls: Vec<(&'a CraftRoll, f64)>,
    not_measured: usize,
}

impl<'a> Pool<'a> {
    /// `None` when the affixes of `item` are not all known, or when too few weights are.
    pub(crate) fn new(
        item: &'a CraftItem,
        weight_of: impl Fn(&CraftRoll) -> Option<f64>,
    ) -> Option<Self> {
        let known: Vec<f64> = item.rolls.iter().filter_map(&weight_of).collect();
        let unread = !item.unread.is_empty() || item.affixes.iter().any(|a| a.group.is_none());
        if unread || !item.certain || known.is_empty() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)] // a few hundred affixes
        let (count, all) = (known.len() as f64, item.rolls.len() as f64);
        if count / all < MIN_KNOWN {
            return None;
        }
        let mean = known.iter().sum::<f64>() / count;
        Some(Self {
            rolls: item
                .rolls
                .iter()
                .map(|roll| (roll, weight_of(roll).unwrap_or(mean)))
                .collect(),
            not_measured: item.rolls.len() - known.len(),
        })
    }

    /// What an orb can add beside `others`, on `only` one side or on any, and the chance of
    /// each. They add up to 1, unless nothing can come.
    pub(crate) fn draw(
        &self,
        others: &[&CraftAffix],
        places: [usize; 2],
        only: Option<Side>,
        min_level: u32,
    ) -> Vec<(&'a CraftRoll, f64)> {
        let fits = |roll: &CraftRoll| {
            let on_side = others.iter().filter(|a| a.side == roll.side).count();
            only.is_none_or(|side| side == roll.side)
                && on_side < places[usize::from(roll.side == Side::Suffix)]
                && others.iter().all(|a| a.group.as_ref() != Some(&roll.group))
                && (roll.level >= min_level || self.is_top_of_a_low_family(roll, min_level))
        };
        let pool: Vec<_> = self.rolls.iter().filter(|(roll, _)| fits(roll)).collect();
        let total: f64 = pool.iter().map(|(_, weight)| weight).sum();
        pool.into_iter()
            .map(|(roll, weight)| (*roll, weight / total))
            .collect()
    }

    /// A minimum level never shuts out a whole kind of affix: when no tier reaches it, the
    /// highest one can still come.
    fn is_top_of_a_low_family(&self, roll: &CraftRoll, min_level: u32) -> bool {
        self.rolls
            .iter()
            .filter(|(other, _)| other.family == roll.family)
            .all(|(other, _)| other.level < min_level && other.level <= roll.level)
    }
}

struct Averages<'a> {
    item: &'a CraftItem,
    pool: Pool<'a>,
    base: &'a Stats,
    weights: &'a Weights,
}

impl<'a> Averages<'a> {
    fn orbs(&self) -> (Vec<OrbOdds>, BTreeMap<String, f64>) {
        let (orb, places, grades, removes) = match self.item.rarity.as_str() {
            "NORMAL" => ("Orb of Transmutation", 1, &LOW_ORB_LEVELS, Removes::Nothing),
            "MAGIC" if self.item.affixes.len() < 2 => {
                ("Orb of Augmentation", 1, &LOW_ORB_LEVELS, Removes::Nothing)
            }
            // A jewel has two places a side, everything else three; magic items say one.
            "MAGIC" if self.item.can_be_rare => {
                ("Regal Orb", 2, &HIGH_ORB_LEVELS, Removes::Nothing)
            }
            "RARE" if self.item.affixes.len() < self.item.max_prefix + self.item.max_suffix => {
                ("Exalted Orb", 0, &HIGH_ORB_LEVELS, Removes::Nothing)
            }
            "RARE" => ("Chaos Orb", 0, &HIGH_ORB_LEVELS, Removes::AnyOne),
            _ => return (Vec::new(), BTreeMap::new()),
        };
        // 0: the places PoB2 counted, which some affixes change.
        let places = match places {
            0 => [self.item.max_prefix, self.item.max_suffix],
            n => [n, n],
        };
        let mut orbs = Vec::new();
        let mut families = BTreeMap::new();
        for outcome in self.outcomes(places, removes, None, 0) {
            *families.entry(outcome.added.family.clone()).or_default() += outcome.chance;
        }
        let mut add = |removes, only: Option<Side>, omen: Option<String>| {
            let plain = std::iter::once((0, String::new()));
            let better = grades
                .iter()
                .filter(|(level, _)| self.item.item_level.is_none_or(|own| own >= *level))
                .map(|(level, grade)| (*level, format!("{grade} ")));
            for (level, grade) in plain.chain(better) {
                let mut uses = vec![format!("{grade}{orb}")];
                uses.extend(omen.clone());
                orbs.extend(self.sum_up(uses, &self.outcomes(places, removes, only, level)));
            }
        };
        add(removes, None, None);
        if orb == "Exalted Orb" {
            let free = |side| self.count(side) < places[usize::from(side == Side::Suffix)];
            if free(Side::Prefix) && free(Side::Suffix) {
                for side in [Side::Prefix, Side::Suffix] {
                    let omen = format!("Omen of {} Exaltation", omen(side));
                    add(removes, Some(side), Some(omen));
                }
            }
        }
        if removes == Removes::AnyOne {
            add(
                Removes::LowestLevel,
                None,
                Some("Omen of Whittling".to_owned()),
            );
        }
        orbs.extend(self.forgemarks(places));
        (orbs, families)
    }

    /// The marks of the league: they turn an affix of the player's choice into a random one.
    fn forgemarks(&self, places: [usize; 2]) -> Vec<OrbOdds> {
        if !takes_a_mark(self.item) {
            return Vec::new();
        }
        let levels = std::iter::once(0).chain(HIGH_ORB_LEVELS.map(|(level, _)| level));
        forgemarks(&self.item.kind)
            .iter()
            .zip(levels)
            .filter(|(_, level)| self.item.item_level.is_none_or(|own| own >= *level))
            .filter_map(|(mark, level)| {
                let outcomes = self.outcomes(places, Removes::Chosen, None, level);
                self.sum_up(vec![(*mark).to_owned()], &outcomes)
            })
            .collect()
    }

    fn count(&self, side: Side) -> usize {
        self.item.affixes.iter().filter(|a| a.side == side).count()
    }

    /// Every result of an orb that adds an affix of at least `min_level`, on `only` one side
    /// or on any. The chances add up to 1, unless nothing can come.
    fn outcomes(
        &self,
        places: [usize; 2],
        removes: Removes,
        only: Option<Side>,
        min_level: u32,
    ) -> Vec<Outcome<'a>> {
        let removed: Vec<Option<&CraftAffix>> = match removes {
            Removes::Nothing => vec![None],
            Removes::Chosen => {
                let view = View {
                    item: self.item,
                    base: self.base,
                    weights: self.weights,
                };
                view.weakest(None).map(Some).into_iter().collect()
            }
            _ => {
                let free: Vec<_> = self.item.affixes.iter().filter(|a| !a.fractured).collect();
                let lowest = free.iter().filter_map(|a| a.level).min();
                free.into_iter()
                    .filter(|a| removes == Removes::AnyOne || a.level == lowest)
                    .map(Some)
                    .collect()
            }
        };
        #[allow(clippy::cast_precision_loss)] // six affixes at most
        let share = 1.0 / removed.len().max(1) as f64;
        let mut all = Vec::new();
        for gone in removed {
            let stays = |a: &&CraftAffix| gone.is_none_or(|gone| !std::ptr::eq(gone, *a));
            let left: Vec<&CraftAffix> = self.item.affixes.iter().filter(stays).collect();
            let drawn = self.pool.draw(&left, places, only, min_level);
            all.extend(drawn.into_iter().map(|(added, chance)| Outcome {
                chance: share * chance,
                added,
                removed: gone,
            }));
        }
        all
    }

    fn sum_up(&self, uses: Vec<String>, outcomes: &[Outcome]) -> Option<OrbOdds> {
        if outcomes.is_empty() {
            return None;
        }
        let removes = outcomes.iter().any(|o| o.removed.is_some());
        let (mut odds, mut worse) = (OrbOdds::default(), 0.0);
        for Outcome {
            chance,
            added,
            removed,
        } in outcomes
        {
            let lost = removed.map_or_else(ModGain::default, |a| a.gain.clone());
            let change = ModGain {
                damage: added.gain.damage - lost.damage,
                survival: added.gain.survival - lost.survival,
                ..ModGain::default()
            };
            odds.damage += chance * change.damage;
            odds.survival += chance * change.survival;
            let value = worth(&change, self.base, self.weights);
            // Losing what the numbers do not show, or what gear needs, is never a success.
            if lost.needed || not_measured(&lost) || value <= -HELPS {
                worse += chance;
            } else if value >= HELPS {
                odds.better += chance;
            }
        }
        odds.uses = uses;
        odds.worse = removes.then_some(worse);
        odds.tries = tries(odds.better);
        Some(odds)
    }
}

fn tries(chance: f64) -> Option<u32> {
    if chance <= 0.0 {
        return None;
    }
    if chance >= CONFIDENCE {
        return Some(1);
    }
    let count = ((1.0 - CONFIDENCE).ln() / (1.0 - chance).ln()).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // positive; caps if huge
    Some(count as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Stats {
        Stats {
            combined_dps: 100.0,
            total_ehp: 100.0,
            ..Stats::default()
        }
    }

    fn roll(name: &str, side: Side, level: u32, survival: f64) -> CraftRoll {
        CraftRoll {
            name: name.to_owned(),
            side,
            level,
            group: name.to_owned(),
            family: name.to_owned(),
            gain: ModGain {
                survival,
                ..ModGain::default()
            },
        }
    }

    fn affix(name: &str, side: Side, level: u32, survival: f64) -> CraftAffix {
        CraftAffix {
            gain: ModGain {
                text: name.to_owned(),
                survival,
                ..ModGain::default()
            },
            side,
            level: Some(level),
            group: Some(name.to_owned()),
            ..CraftAffix::default()
        }
    }

    fn rare(places: usize, affixes: Vec<CraftAffix>) -> CraftItem {
        CraftItem {
            rarity: "RARE".to_owned(),
            item_level: Some(80),
            can_be_rare: true,
            certain: true,
            max_prefix: places,
            max_suffix: places,
            affixes,
            rolls: vec![
                roll("life", Side::Prefix, 60, 20.0),
                roll("mana", Side::Prefix, 60, 0.0),
                roll("fire", Side::Suffix, 60, 10.0),
                roll("light", Side::Suffix, 10, 0.0),
            ],
            ..CraftItem::default()
        }
    }

    /// "life" is three times rarer than the others.
    #[allow(clippy::unnecessary_wraps)] // the shape craft_odds asks for
    fn weight(roll: &CraftRoll) -> Option<f64> {
        Some(if roll.name == "life" { 100.0 } else { 300.0 })
    }

    fn odds(item: &CraftItem) -> CraftOdds {
        craft_odds(item, weight, &base(), &Weights::default()).expect("odds")
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn an_exalted_orb_draws_among_what_fits() {
        let odds = odds(&rare(1, vec![affix("mana", Side::Prefix, 60, 0.0)]));
        // The prefix place is taken: only "fire" and "light" are left, even.
        let plain = &odds.orbs[0];
        assert_eq!(plain.uses, ["Exalted Orb"]);
        assert!(
            close(plain.better, 0.5) && close(plain.survival, 5.0),
            "{plain:?}"
        );
        assert_eq!((plain.worse, plain.tries), (None, Some(3)));
        assert!(close(odds.families["fire"], 0.5) && !odds.families.contains_key("life"));
        assert_eq!(odds.orbs.len(), 3, "no omen when only one side is free");
    }

    #[test]
    fn an_omen_keeps_to_one_side() {
        let odds = odds(&rare(1, Vec::new()));
        let find = |omen: &str| {
            let uses = ["Exalted Orb".to_owned(), omen.to_owned()];
            odds.orbs
                .iter()
                .find(|o| o.uses == uses)
                .expect("omen")
                .better
        };
        assert!(close(odds.orbs[0].better, 0.4));
        assert!(close(find("Omen of Sinistral Exaltation"), 0.25));
        assert!(close(find("Omen of Dextral Exaltation"), 0.5));
    }

    #[test]
    fn a_dearer_orb_leaves_out_low_tiers_but_never_a_whole_kind() {
        let mut item = rare(1, vec![affix("mana", Side::Prefix, 60, 0.0)]);
        item.rolls.push(CraftRoll {
            level: 1,
            gain: ModGain::default(),
            ..roll("fire", Side::Suffix, 1, 0.0)
        });
        let odds = odds(&item);
        assert!(close(odds.orbs[0].better, 1.0 / 3.0));
        // "fire" of level 1 is out; "light" has no higher tier, so it stays.
        assert_eq!(odds.orbs[2].uses, ["Perfect Exalted Orb"]);
        assert!(close(odds.orbs[2].better, 0.5));
        item.item_level = Some(40);
        assert_eq!(
            super::tests::odds(&item).orbs.len(),
            2,
            "Perfect needs level 50"
        );
    }

    #[test]
    fn a_chaos_orb_can_make_things_worse() {
        let item = rare(
            1,
            vec![
                affix("life", Side::Prefix, 60, 20.0),
                affix("light", Side::Suffix, 10, 0.0),
            ],
        );
        let odds = odds(&item);
        let plain = &odds.orbs[0];
        assert_eq!(plain.uses, ["Chaos Orb"]);
        // Half the time "life" goes: "life" 1/4 (same), "mana" 3/4 (worse). Otherwise
        // "light" goes: "fire" or "light" again, even.
        assert!(close(plain.better, 0.25), "{plain:?}");
        assert!(plain.worse.is_some_and(|w| close(w, 0.375)));
        assert!(close(plain.survival, 0.5 * (0.75 * -20.0) + 0.5 * 5.0));
        // Whittling always removes "light", the lowest.
        let whittling = odds.orbs.iter().find(|o| o.uses.len() == 2).expect("omen");
        assert!(close(whittling.better, 0.5) && whittling.worse == Some(0.0));
    }

    #[test]
    fn a_fractured_affix_never_goes_and_a_hidden_value_is_a_loss() {
        let mut item = rare(
            1,
            vec![
                affix("life", Side::Prefix, 60, 20.0),
                affix("Movement Speed", Side::Suffix, 10, 0.0),
            ],
        );
        item.affixes[0].fractured = true;
        let plain = &odds(&item).orbs[0];
        assert_eq!((plain.better, plain.worse), (0.0, Some(1.0)));
        assert_eq!(plain.tries, None);
    }

    #[test]
    fn a_regal_orb_opens_new_places() {
        let item = CraftItem {
            rarity: "MAGIC".to_owned(),
            ..rare(
                1,
                vec![
                    affix("mana", Side::Prefix, 60, 0.0),
                    affix("light", Side::Suffix, 10, 0.0),
                ],
            )
        };
        let odds = odds(&item);
        assert_eq!(odds.orbs[0].uses, ["Regal Orb"]);
        assert!(close(odds.orbs[0].better, 1.0));
    }

    #[test]
    fn no_answer_without_enough_weights_or_a_sure_reading() {
        let ask = |item: &CraftItem, known: usize| {
            let names: Vec<_> = item
                .rolls
                .iter()
                .take(known)
                .map(|r| r.name.clone())
                .collect();
            let weight = |r: &CraftRoll| names.contains(&r.name).then_some(100.0);
            craft_odds(item, weight, &base(), &Weights::default())
        };
        let mut item = rare(1, Vec::new());
        item.rolls.push(roll("cold", Side::Suffix, 1, 0.0));
        assert_eq!(ask(&item, 3), None);
        assert_eq!(ask(&item, 4).expect("80%").not_measured, 1);
        for spoil in [
            |i: &mut CraftItem| i.certain = false,
            |i: &mut CraftItem| i.locked = Some("corrupted".to_owned()),
            |i: &mut CraftItem| i.unread = vec!["?".to_owned()],
        ] {
            let mut spoiled = item.clone();
            spoil(&mut spoiled);
            assert_eq!(ask(&spoiled, 5), None);
        }
    }

    #[test]
    fn tries_follow_the_chance() {
        assert_eq!(tries(0.0), None);
        assert_eq!(tries(0.01), Some(161));
        assert_eq!(tries(0.5), Some(3));
        assert_eq!(tries(0.9), Some(1));
    }
}
