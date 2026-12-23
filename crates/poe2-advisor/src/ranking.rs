//! Ranking of candidates (items) by score gain against the current build.
//!
//! The score is a **presentation heuristic**, not a game formula
//! (ADR-0001): the base values (DPS, EHP, resistances, attributes) come
//! from PoB2, here they are only combined with readable weights.

use poe2_model::Stats;

use crate::RESIST_BASELINE_CAP;

/// Floor of the relative denominators: prevents a near-zero base DPS or EHP
/// (empty build) from blowing up the score.
const MIN_BASE: f64 = 1.0;
/// Weights of the favoured axis, the secondary axis and the balance (`Focus`).
const MAJOR_WEIGHT: f64 = 2.0;
const MINOR_WEIGHT: f64 = 0.5;
const EVEN_WEIGHT: f64 = 1.0;
/// Penalty (in score points per 100 missing points) of an elemental
/// resistance below the cap.
const RESISTANCE_PENALTY: f64 = 0.5;
/// Penalty of an unmet attribute or Spirit requirement: the item or gem is
/// unusable, so heavier than a missing resistance.
const REQUIREMENT_PENALTY: f64 = 2.0;

/// Orientation of the advice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// Damage first.
    Damage,
    /// Survivability first.
    Defence,
    /// Both equally.
    Balanced,
}

/// Score weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    /// Weight of the relative combined DPS.
    pub damage: f64,
    /// Weight of the relative EHP.
    pub defence: f64,
}

impl Weights {
    /// Weights matching an orientation.
    #[must_use]
    pub fn for_focus(focus: Focus) -> Self {
        match focus {
            Focus::Damage => Self {
                damage: MAJOR_WEIGHT,
                defence: MINOR_WEIGHT,
            },
            Focus::Defence => Self {
                damage: MINOR_WEIGHT,
                defence: MAJOR_WEIGHT,
            },
            Focus::Balanced => Self {
                damage: EVEN_WEIGHT,
                defence: EVEN_WEIGHT,
            },
        }
    }
}

impl Default for Weights {
    fn default() -> Self {
        Self::for_focus(Focus::Balanced)
    }
}

/// Elemental resistance points missing below the base cap.
fn resistance_deficit(stats: &Stats) -> f64 {
    let r = &stats.resistances;
    [r.fire, r.cold, r.lightning]
        .iter()
        .map(|value| (RESIST_BASELINE_CAP - value).max(0.0))
        .sum()
}

/// Attribute points missing for the gear, plus over-reserved Spirit.
fn requirement_shortfall(stats: &Stats) -> f64 {
    let have = &stats.attributes;
    let need = &stats.required_attributes;
    [
        need.strength - have.strength,
        need.dexterity - have.dexterity,
        need.intelligence - have.intelligence,
        -stats.spirit_unreserved,
    ]
    .iter()
    .map(|missing| missing.max(0.0))
    .sum()
}

/// Score of `stats`, relative to `base` (the current build). Higher = better;
/// only the difference between two scores computed with the same `base` is meaningful.
#[must_use]
pub fn score(stats: &Stats, base: &Stats, weights: &Weights) -> f64 {
    // A base under the floor (build without a skill: DPS ~0) makes the ratio
    // absurd: the term is then neutralised, defence and penalties decide.
    let relative = |value: f64, reference: f64| {
        if reference < MIN_BASE {
            0.0
        } else {
            value / reference
        }
    };
    weights.damage * relative(stats.combined_dps, base.combined_dps)
        + weights.defence * relative(stats.total_ehp, base.total_ehp)
        - RESISTANCE_PENALTY * resistance_deficit(stats) / 100.0
        - REQUIREMENT_PENALTY * requirement_shortfall(stats) / 100.0
}

/// An evaluated item: the build stats **with** the item equipped.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Item name.
    pub name: String,
    /// Build stats with the item.
    pub stats: Stats,
    /// Price in the reference currency (divine), if known.
    pub price: Option<f64>,
}

/// Ranked candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    /// Item name.
    pub name: String,
    /// Score gain against the current build (negative = regression).
    pub gain: f64,
    /// Change in combined DPS.
    pub damage_delta: f64,
    /// Change in EHP.
    pub defence_delta: f64,
    /// Price in the reference currency, if known.
    pub price: Option<f64>,
}

/// Ranks `candidates` from best to worst gain, against `base`.
///
/// With `budget` (same unit as the prices), only items with a **known** price
/// at or under the budget remain: an item without a price cannot be said to
/// respect the budget. At equal gain, the input order is kept.
#[must_use]
pub fn rank(
    base: &Stats,
    candidates: Vec<Candidate>,
    weights: &Weights,
    budget: Option<f64>,
) -> Vec<Ranked> {
    let base_score = score(base, base, weights);
    let mut ranked: Vec<Ranked> = candidates
        .into_iter()
        .filter(|c| match (budget, c.price) {
            (None, _) => true,
            (Some(limit), Some(price)) => price <= limit,
            (Some(_), None) => false,
        })
        .map(|c| Ranked {
            gain: score(&c.stats, base, weights) - base_score,
            damage_delta: c.stats.combined_dps - base.combined_dps,
            defence_delta: c.stats.total_ehp - base.total_ehp,
            price: c.price,
            name: c.name,
        })
        .collect();
    // A non-finite gain (NaN from a PoB2 0/0) must never rank first.
    ranked.retain(|r| r.gain.is_finite());
    ranked.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    ranked
}

#[cfg(test)]
mod tests {
    use poe2_model::{Attributes, Resistances};

    use super::*;

    fn base() -> Stats {
        Stats {
            combined_dps: 100.0,
            total_ehp: 1000.0,
            resistances: Resistances {
                fire: 75.0,
                cold: 75.0,
                lightning: 75.0,
                chaos: 0.0,
            },
            ..Stats::default()
        }
    }

    fn candidate(name: &str, stats: Stats, price: Option<f64>) -> Candidate {
        Candidate {
            name: name.to_owned(),
            stats,
            price,
        }
    }

    #[test]
    fn ranks_from_the_best_gain_to_the_worst() {
        let mut best = base();
        best.combined_dps = 200.0;
        let mut worst = base();
        worst.combined_dps = 50.0;
        let ranked = rank(
            &base(),
            vec![
                candidate("worst", worst, None),
                candidate("best", best, None),
            ],
            &Weights::default(),
            None,
        );

        assert_eq!(ranked[0].name, "best");
        assert!(ranked[0].gain > 0.0);
        assert!(ranked[1].gain < 0.0, "a regression has a negative gain");
        assert_eq!(ranked[0].damage_delta, 100.0);
    }

    #[test]
    fn the_focus_changes_the_ranking() {
        let mut damage = base();
        damage.combined_dps = 300.0;
        let mut survival = base();
        survival.total_ehp = 3000.0;
        let candidates = vec![
            candidate("damage", damage, None),
            candidate("survival", survival, None),
        ];

        let d = rank(
            &base(),
            candidates.clone(),
            &Weights::for_focus(Focus::Damage),
            None,
        );
        let s = rank(
            &base(),
            candidates,
            &Weights::for_focus(Focus::Defence),
            None,
        );

        assert_eq!(d[0].name, "damage");
        assert_eq!(s[0].name, "survival");
    }

    #[test]
    fn an_item_that_drops_a_resistance_is_penalised() {
        let mut hole = base();
        hole.combined_dps = 110.0;
        hole.resistances.fire = 15.0;
        let ranked = rank(
            &base(),
            vec![candidate("trou", hole, None)],
            &Weights::default(),
            None,
        );

        assert!(ranked[0].gain < 0.0, "gain {}", ranked[0].gain);
    }

    #[test]
    fn an_item_unusable_for_lack_of_an_attribute_is_heavily_penalised() {
        let mut heavy = base();
        heavy.combined_dps = 150.0;
        heavy.attributes = Attributes::default();
        heavy.required_attributes.strength = 100.0;
        let ranked = rank(
            &base(),
            vec![candidate("lourd", heavy, None)],
            &Weights::default(),
            None,
        );

        assert!(ranked[0].gain < 0.0, "gain {}", ranked[0].gain);
    }

    #[test]
    fn the_budget_excludes_items_too_expensive_or_without_price() {
        let mut good = base();
        good.combined_dps = 200.0;
        let ranked = rank(
            &base(),
            vec![
                candidate("dear", good, Some(50.0)),
                candidate("affordable", good, Some(5.0)),
                candidate("at_the_limit", good, Some(10.0)),
                candidate("no_price", good, None),
            ],
            &Weights::default(),
            Some(10.0),
        );

        let names: Vec<_> = ranked.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["affordable", "at_the_limit"]);
    }

    #[test]
    fn a_base_without_damage_lets_defence_decide() {
        let empty = Stats {
            total_ehp: 1000.0,
            ..Stats::default()
        };
        let big_damage = Stats {
            combined_dps: 5000.0,
            total_ehp: 1000.0,
            ..Stats::default()
        };
        let sturdy = Stats {
            combined_dps: 0.0,
            total_ehp: 3000.0,
            ..Stats::default()
        };
        let ranked = rank(
            &empty,
            vec![
                candidate("big_damage", big_damage, None),
                candidate("sturdy", sturdy, None),
            ],
            &Weights::default(),
            None,
        );

        assert_eq!(ranked[0].name, "sturdy");
    }

    #[test]
    fn drops_a_non_finite_gain_and_keeps_order_on_equal_gains() {
        let nan = Stats {
            combined_dps: f64::NAN,
            ..base()
        };
        let ranked = rank(
            &base(),
            vec![
                candidate("nan", nan, None),
                candidate("a", base(), None),
                candidate("b", base(), None),
            ],
            &Weights::default(),
            None,
        );

        let names: Vec<_> = ranked.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn an_empty_base_build_does_not_blow_up_the_score() {
        let empty = Stats::default();
        let candidate_stats = Stats {
            combined_dps: 10.0,
            ..Stats::default()
        };
        let ranked = rank(
            &empty,
            vec![candidate("x", candidate_stats, None)],
            &Weights::default(),
            None,
        );

        assert!(ranked[0].gain.is_finite());
        assert!(ranked[0].gain < 100.0);
    }
}
