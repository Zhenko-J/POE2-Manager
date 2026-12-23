//! Diagnosis of a character from its [`Stats`].
//!
//! No game formula here (ADR-0001): the values come from PoB2.
//! This crate only applies named thresholds to say what is wrong.

mod change;
mod craft;
mod item;
mod orb_odds;
mod ranking;
mod recipe;
mod ways;

pub use change::{
    Change, ChangePlan, ChangeWay, Choice, ChoiceTier, Use, Wanted, choices, open_sides,
    plan_change,
};
pub use craft::{CraftPlan, CraftStep, helps, not_measured, plan_craft, worth};
pub use item::{
    ItemComparison, ItemHeader, ItemParseError, Rarity, Verdict, compare_item, is_unidentified,
    level_alert, parse_item_header, required_level, stack_size,
};
pub use orb_odds::{CraftOdds, OrbOdds, WeightOf, craft_odds};
pub use ranking::{Candidate, Focus, Ranked, Weights, rank, score};
pub use recipe::{RecipeStep, how_it_was_made, make_one_like_it};
pub(crate) use ways::takes_a_mark;
pub use ways::{CraftWay, other_ways};

use poe2_model::{CharacterInfo, Stats};

/// Base cap of elemental resistances, in %. PoB2 names its outputs
/// `…ResistOver75`: this is the reference cap. A cap raised by mods makes the
/// alert conservative (never a false shortfall), not wrong.
pub(crate) const RESIST_BASELINE_CAP: f64 = 75.0;
/// Below this threshold (in %), a missing elemental resistance is critical.
const RESIST_CRITICAL_BELOW: f64 = 50.0;

/// Severity of an alert, from the strongest to the weakest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Fix first.
    Critical,
    /// Should be fixed.
    Warning,
}

/// A diagnostic alert.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    /// Severity.
    pub severity: Severity,
    /// Actionable message, in English.
    pub message: String,
}

/// Diagnoses `stats`: alerts sorted from the most to the least severe
/// (at equal severity, detection order: resistances, attributes, Spirit).
///
/// # Example
///
/// ```
/// use poe2_advisor::diagnose;
/// use poe2_model::Stats;
///
/// // An empty character has 0% resistances: alerts expected.
/// assert!(!diagnose(&Stats::default()).is_empty());
/// ```
#[must_use]
pub fn diagnose(stats: &Stats) -> Vec<Alert> {
    let mut alerts = Vec::new();
    check_resistances(stats, &mut alerts);
    check_attributes(stats, &mut alerts);
    check_spirit(stats, &mut alerts);
    // `sort_by_key` is stable: detection order is kept at equal severity.
    alerts.sort_by_key(|alert| alert.severity);
    alerts
}

/// Alert for a build made on an older passive tree than the newest one PoB2 knows.
///
/// PoB2 computes it with today's game data: the numbers differ from what the author saw, and
/// permanent quest rewards (Spirit, resistances…), which recent trees hold as nodes, are missing.
#[must_use]
pub fn outdated_tree_alert(info: &CharacterInfo) -> Option<Alert> {
    if info.tree_version == info.current_tree_version {
        return None;
    }
    let readable = |version: &str| version.replace('_', ".");
    Some(Alert {
        severity: Severity::Warning,
        message: format!(
            "This build was made for passive tree {} (current: {}): its damage, Spirit and \
             resistances are not reliable, and quest rewards may be missing. Use an up-to-date build.",
            readable(&info.tree_version),
            readable(&info.current_tree_version)
        ),
    })
}

fn check_resistances(stats: &Stats, alerts: &mut Vec<Alert>) {
    let r = &stats.resistances;
    for (name, value) in [
        ("Fire", r.fire),
        ("Cold", r.cold),
        ("Lightning", r.lightning),
    ] {
        let missing = RESIST_BASELINE_CAP - value;
        if missing > 0.0 {
            let severity = if value < RESIST_CRITICAL_BELOW {
                Severity::Critical
            } else {
                Severity::Warning
            };
            alerts.push(Alert {
                severity,
                message: format!(
                    "{name} Resistance at {value:.0}%: {missing:.0}% short of the {RESIST_BASELINE_CAP:.0}% cap. \
                     Add {name} Resistance on gear or the tree."
                ),
            });
        }
    }
    if r.chaos < 0.0 {
        alerts.push(Alert {
            severity: Severity::Warning,
            message: format!(
                "Chaos Resistance is negative ({:.0}%): you take extra chaos damage.",
                r.chaos
            ),
        });
    }
}

fn check_attributes(stats: &Stats, alerts: &mut Vec<Alert>) {
    let have = &stats.attributes;
    let need = &stats.required_attributes;
    for (name, have, need) in [
        ("Strength", have.strength, need.strength),
        ("Dexterity", have.dexterity, need.dexterity),
        ("Intelligence", have.intelligence, need.intelligence),
    ] {
        let missing = need - have;
        if missing > 0.0 {
            alerts.push(Alert {
                severity: Severity::Critical,
                message: format!(
                    "Missing {missing:.0} {name} ({have:.0} of {need:.0} required): \
                     a piece of gear or a gem cannot be used."
                ),
            });
        }
    }
}

fn check_spirit(stats: &Stats, alerts: &mut Vec<Alert>) {
    if stats.spirit_unreserved < 0.0 {
        alerts.push(Alert {
            severity: Severity::Critical,
            message: format!(
                "Spirit over-reserved by {:.0}: remove an aura or a companion, or gain more Spirit.",
                -stats.spirit_unreserved
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{Attributes, Resistances};

    use super::*;

    /// Healthy character: resistances at cap, enough attributes, free Spirit.
    fn healthy() -> Stats {
        Stats {
            resistances: Resistances {
                fire: 75.0,
                cold: 75.0,
                lightning: 75.0,
                chaos: 0.0,
            },
            attributes: Attributes {
                strength: 100.0,
                dexterity: 100.0,
                intelligence: 100.0,
            },
            required_attributes: Attributes {
                strength: 80.0,
                dexterity: 0.0,
                intelligence: 100.0,
            },
            spirit: 100.0,
            spirit_unreserved: 20.0,
            ..Stats::default()
        }
    }

    #[test]
    fn warns_only_when_the_build_uses_an_older_tree() {
        let mut info = CharacterInfo {
            tree_version: "1_0".to_owned(),
            current_tree_version: "1_0".to_owned(),
            ..CharacterInfo::default()
        };
        assert_eq!(outdated_tree_alert(&info), None);

        info.tree_version = "0_3".to_owned();
        let alert = outdated_tree_alert(&info).expect("alert");
        assert_eq!(alert.severity, Severity::Warning);
        assert!(alert.message.contains("0.3"), "{}", alert.message);
        assert!(alert.message.contains("1.0"), "{}", alert.message);
    }

    #[test]
    fn a_healthy_character_has_no_alert() {
        assert_eq!(diagnose(&healthy()), Vec::new());
    }

    #[test]
    fn reports_a_resistance_under_the_cap_with_the_shortfall() {
        let mut stats = healthy();
        stats.resistances.fire = 60.0;
        let alerts = diagnose(&stats);

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, Severity::Warning);
        assert!(alerts[0].message.contains("Fire"), "{}", alerts[0].message);
        assert!(alerts[0].message.contains("15"), "{}", alerts[0].message);
    }

    #[test]
    fn a_very_low_resistance_is_critical() {
        let mut stats = healthy();
        stats.resistances.cold = -60.0;
        let alerts = diagnose(&stats);

        assert_eq!(alerts[0].severity, Severity::Critical);
        assert!(alerts[0].message.contains("Cold"));
    }

    #[test]
    fn a_resistance_above_the_cap_is_not_an_alert() {
        let mut stats = healthy();
        stats.resistances.lightning = 90.0;

        assert_eq!(diagnose(&stats), Vec::new());
    }

    #[test]
    fn chaos_resistance_alerts_only_when_negative() {
        let mut stats = healthy();
        stats.resistances.chaos = 0.0;
        assert_eq!(diagnose(&stats), Vec::new());

        stats.resistances.chaos = -30.0;
        let alerts = diagnose(&stats);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, Severity::Warning);
        assert!(alerts[0].message.contains("Chaos"));
    }

    #[test]
    fn reports_an_attribute_too_low_for_the_gear() {
        let mut stats = healthy();
        stats.attributes.intelligence = 7.0;
        stats.required_attributes.intelligence = 72.0;
        let alerts = diagnose(&stats);

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, Severity::Critical);
        assert!(alerts[0].message.contains("Intelligence"));
        assert!(alerts[0].message.contains("65"), "{}", alerts[0].message);
    }

    #[test]
    fn reports_over_reserved_spirit() {
        let mut stats = healthy();
        stats.spirit_unreserved = -15.0;
        let alerts = diagnose(&stats);

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, Severity::Critical);
        assert!(alerts[0].message.contains("Spirit"));
        assert!(alerts[0].message.contains("15"));
    }

    #[test]
    fn sorts_alerts_from_most_to_least_severe() {
        let mut stats = healthy();
        stats.resistances.fire = 70.0; // warning
        stats.spirit_unreserved = -5.0; // critical
        let alerts = diagnose(&stats);

        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].severity, Severity::Critical);
        assert_eq!(alerts[1].severity, Severity::Warning);
    }
}
