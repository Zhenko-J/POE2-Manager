//! What would improve each gear slot, and the trade search to find it.
//!
//! PoB2 measures the mods and writes the weighted search ([`SlotUpgrades`]); this module
//! puts the numbers in proportion to the build and trims the search so that it fits in a link.

use std::collections::HashSet;

use poe2_advisor::{ItemComparison, not_measured};
use poe2_model::{ExampleItem, ModGain, SlotUpgrades, Stats, TradeItem};
use serde::Serialize;
use serde_json::{Value, json};

use crate::trade::filters;

/// Mods shown for a slot.
const MODS_SHOWN: usize = 10;
/// Mods kept in the search, the most useful first. Windows opens links of about 2,000
/// characters; the next mods weigh little anyway.
const MODS_SEARCHED: usize = 15;
/// Affixes of the example a found item may miss: half of them still matches thousands of
/// cheap items, all of them matches none.
const EXAMPLE_MAY_MISS: usize = 2;
/// Smallest change worth showing for a mod, in percent of the build.
const VISIBLE_PERCENT: f64 = 0.05;

/// Advice for one slot, ready to show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotReport {
    /// Slot name (`Ring 1`).
    pub slot: String,
    /// Mods to look for, the most useful first.
    pub mods: Vec<ModView>,
    /// Weighted search: the best items for this build first. The site refuses it to visitors
    /// who are not signed in ("Query is too complex", checked on 2026-12-22). To open with
    /// [`with_budget`]; `None` when no mod helps.
    pub query: Option<Value>,
    /// Simpler search that needs no account: items with all the affixes of the example but two.
    pub simple_query: Option<Value>,
    /// What a decent rare would bring; `None` for an empty slot.
    pub example: Option<ExampleView>,
    /// What the best rare the character can wear would bring: what to aim for.
    pub best: Option<ExampleView>,
    /// [`SlotReport::simple_query`] for the best rare: few listings, and dear ones.
    pub best_query: Option<Value>,
}

/// A mod and its effect, in percent of the build.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModView {
    /// Text, with the middle value.
    pub text: String,
    /// Change in damage per second (`None`: the build has none).
    pub damage: Option<f64>,
    /// Change in effective hit points.
    pub survival: Option<f64>,
    /// What the two numbers do not say.
    pub note: Option<&'static str>,
}

/// The example item in place of the worn one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExampleView {
    /// Its affixes, with what each one brings.
    pub mods: Vec<ModView>,
    /// Gain in score: what slots are ranked by.
    pub gain: f64,
    /// Change in damage per second, in percent.
    pub damage: Option<f64>,
    /// Change in effective hit points, in percent.
    pub survival: Option<f64>,
    /// Problems the swap would create.
    pub problems: Vec<String>,
}

/// A made-up item once PoB2 wore it: the comparison with the build, and the item in the
/// trade site's terms.
pub type Tried<'a> = Option<(&'a ItemComparison, &'a TradeItem)>;

/// Puts PoB2's answer in proportion to `base`. `example` and `best` are the results of
/// wearing the two items of `found`.
#[must_use]
pub fn slot_report(
    slot: &str,
    found: &SlotUpgrades,
    example: Tried<'_>,
    best: Tried<'_>,
    base: &Stats,
) -> SlotReport {
    let query = found.query.as_deref().and_then(search);
    let similar = |tried: Tried<'_>| {
        query
            .as_ref()
            .zip(tried)
            .and_then(|(query, (_, item))| simple_search(query, item))
    };
    SlotReport {
        simple_query: similar(example),
        best_query: similar(best),
        slot: slot.to_owned(),
        mods: mods(&found.mods, base),
        example: example_view(found.example.as_ref(), example, base),
        best: example_view(found.best.as_ref(), best, base),
        query,
    }
}

fn example_view(item: Option<&ExampleItem>, tried: Tried<'_>, base: &Stats) -> Option<ExampleView> {
    let (item, (comparison, _)) = item.zip(tried)?;
    Some(ExampleView {
        mods: item.mods.iter().map(|gain| mod_view(gain, base)).collect(),
        gain: comparison.gain,
        damage: percent(comparison.damage_delta, base.combined_dps),
        survival: percent(comparison.defence_delta, base.total_ehp),
        problems: comparison
            .new_alerts
            .iter()
            .map(|alert| alert.message.clone())
            .collect(),
    })
}

/// A mod with its effect in percent of the build.
pub(crate) fn mod_view(gain: &ModGain, base: &Stats) -> ModView {
    ModView {
        text: gain.text.clone(),
        damage: percent(gain.damage, base.combined_dps),
        survival: percent(gain.survival, base.total_ehp),
        note: if gain.needed {
            Some("needed to use your gear or gems")
        } else if not_measured(gain) {
            Some("useful, but not in these numbers")
        } else {
            None
        },
    }
}

fn percent(delta: f64, base: f64) -> Option<f64> {
    (base > 0.0 && delta.is_finite()).then(|| delta / base * 100.0)
}

fn mods(found: &[ModGain], base: &Stats) -> Vec<ModView> {
    // The trade site has several ids for some mods: the player needs to read it once.
    let mut known = HashSet::new();
    found
        .iter()
        .map(|gain| mod_view(gain, base))
        .filter(|view| {
            let visible = |change: Option<f64>| change.is_some_and(|v| v.abs() >= VISIBLE_PERCENT);
            visible(view.damage) || visible(view.survival)
        })
        .filter(|view| known.insert(without_numbers(&view.text)))
        .take(MODS_SHOWN)
        .collect()
}

fn without_numbers(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_ascii_digit() && *c != '.')
        .collect()
}

/// PoB2's query, trimmed: the weighted group only, its best mods, rounded weights, best
/// listings first.
fn search(json: &str) -> Option<Value> {
    let mut query: Value = serde_json::from_str(json).ok()?;
    let group = query["stats"]
        .as_array()?
        .iter()
        .find(|group| group["type"] == "weight")?;
    let filters: Vec<Value> = group["filters"]
        .as_array()?
        .iter()
        // An id with an option (`…|7`) is the special line of a unique, never on a rare.
        .filter(|filter| !filter["id"].as_str().is_some_and(|id| id.contains('|')))
        .take(MODS_SEARCHED)
        .filter_map(|filter| {
            let weight = filter["value"]["weight"].as_f64()?;
            Some(json!({ "id": filter["id"], "value": { "weight": rounded(weight) } }))
        })
        .collect();
    if filters.is_empty() {
        return None;
    }
    let least = group["value"]["min"].as_f64().unwrap_or(0.0).max(0.0);
    query["stats"] =
        json!([{ "type": "weight", "value": { "min": least.floor() }, "filters": filters }]);
    Some(json!({ "query": query, "sort": { "statgroup.0": "desc" } }))
}

/// Same category and level as `weighted`, with all the affixes of `example` but two.
fn simple_search(weighted: &Value, example: &TradeItem) -> Option<Value> {
    let affixes: Vec<_> = example
        .mods
        .iter()
        .filter(|one| one.ids.iter().any(|id| id.starts_with("explicit.")))
        .collect();
    if affixes.is_empty() {
        return None;
    }
    let mut query = weighted["query"].clone();
    query["stats"] = json!([{
        "type": "count",
        "value": { "min": affixes.len().saturating_sub(EXAMPLE_MAY_MISS).max(1) },
        "filters": affixes.into_iter().flat_map(filters).collect::<Vec<_>>(),
    }]);
    Some(json!({ "query": query, "sort": { "price": "asc" } }))
}

/// Three significant digits: weights go from hundredths to hundreds.
fn rounded(weight: f64) -> f64 {
    if weight == 0.0 {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation)] // an exponent fits
    let digits = 2 - weight.abs().log10().floor() as i32;
    let scale = 10_f64.powi(digits);
    (weight * scale).round() / scale
}

/// `query` limited to `max_exalted`, in exalted orbs or their value in another currency.
#[must_use]
pub fn with_budget(mut query: Value, max_exalted: Option<f64>) -> Value {
    if let Some(max) = max_exalted.filter(|max| max.is_finite() && *max > 0.0) {
        query["query"]["filters"]["trade_filters"] =
            json!({ "filters": { "price": { "max": max } } });
    }
    query
}

#[cfg(test)]
mod tests {
    use poe2_advisor::Verdict;
    use poe2_model::TradeMod;

    use super::*;

    fn base() -> Stats {
        Stats {
            combined_dps: 1000.0,
            total_ehp: 5000.0,
            ..Stats::default()
        }
    }

    fn gain(text: &str, damage: f64, survival: f64) -> ModGain {
        ModGain {
            text: text.to_owned(),
            damage,
            survival,
            needed: false,
        }
    }

    fn pob_query(count: usize) -> String {
        let filters: Vec<Value> = (0..count)
            .map(|n| json!({ "id": format!("explicit.stat_33725242{n:02}"), "value": { "weight": 1.234_567 } }))
            .collect();
        json!({
            "filters": { "type_filters": { "filters": { "category": { "option": "accessory.ring" } } } },
            "stats": [
                { "type": "weight", "value": { "min": 24.06 }, "filters": filters },
                { "type": "and", "filters": [] },
                { "type": "not", "filters": [] },
            ],
            "status": { "option": "securable" },
        })
        .to_string()
    }

    #[test]
    fn effects_are_a_share_of_the_build_and_each_mod_is_read_once() {
        let found = SlotUpgrades {
            mods: vec![
                gain("+26% to Fire Resistance", 0.0, 500.0),
                gain("+25% to Fire Resistance", 0.0, 480.0),
                gain("+2 to Level of all Minion Skills", 100.0, 0.0),
                gain("+1 to Accuracy Rating", 0.0, 0.1),
            ],
            ..SlotUpgrades::default()
        };

        let report = slot_report("Ring 1", &found, None, None, &base());

        assert_eq!(report.mods.len(), 2, "{:?}", report.mods);
        assert_eq!(report.mods[0].survival, Some(10.0));
        assert_eq!(report.mods[1].damage, Some(10.0));
        assert!(report.query.is_none() && report.example.is_none());
    }

    #[test]
    fn a_build_without_damage_shows_no_percentage_for_it() {
        let found = SlotUpgrades {
            mods: vec![gain("+50 to maximum Life", 0.0, 250.0)],
            ..SlotUpgrades::default()
        };
        let base = Stats {
            combined_dps: 0.0,
            ..base()
        };

        let report = slot_report("Belt", &found, None, None, &base);

        assert_eq!(report.mods[0].damage, None);
    }

    #[test]
    fn the_example_and_the_best_item_say_what_each_affix_brings() {
        let item = |survival| {
            Some(ExampleItem {
                text: String::new(),
                mods: vec![gain("+70 to maximum Life", 0.0, survival)],
            })
        };
        let found = SlotUpgrades {
            example: item(500.0),
            best: item(1000.0),
            ..SlotUpgrades::default()
        };
        let comparison = ItemComparison {
            verdict: Verdict::Upgrade,
            gain: 0.2,
            damage_delta: 50.0,
            defence_delta: 1000.0,
            new_alerts: Vec::new(),
            resolved_alerts: Vec::new(),
        };

        let affixes = TradeItem::default();

        let tried = Some((&comparison, &affixes));
        let report = slot_report("Ring 1", &found, tried, tried, &base());
        let example = report.example.expect("example");

        assert_eq!(example.mods[0].text, "+70 to maximum Life");
        assert_eq!(example.mods[0].survival, Some(10.0));
        assert_eq!(report.best.expect("best").mods[0].survival, Some(20.0));
        assert_eq!(example.damage, Some(5.0));
        assert_eq!(example.survival, Some(20.0));
    }

    #[test]
    fn the_search_keeps_the_best_mods_and_fits_in_a_link() {
        let query = search(&pob_query(40)).expect("query");
        let stats = query["query"]["stats"].as_array().expect("groups");

        assert_eq!(stats.len(), 1);
        assert_eq!(
            stats[0]["filters"].as_array().expect("mods").len(),
            MODS_SEARCHED
        );
        assert_eq!(stats[0]["filters"][0]["value"]["weight"], 1.23);
        assert_eq!(query["sort"]["statgroup.0"], "desc");
        let url = poe2_market::trade_search_url(
            "Conquerors of Wraeclast",
            &with_budget(query, Some(250.0)),
        );
        assert!(url.len() < 2000, "{} characters", url.len());
    }

    #[test]
    fn the_simple_search_lets_two_affixes_miss() {
        let weighted = search(&pob_query(5)).expect("query");
        let one = |id: &str| TradeMod {
            ids: vec![id.to_owned()],
            value: Some(10.0),
            ..TradeMod::default()
        };
        let example = TradeItem {
            mods: vec![
                one("implicit.stat_1"),
                one("explicit.stat_2"),
                one("explicit.stat_3"),
                one("explicit.stat_4"),
            ],
            ..TradeItem::default()
        };

        let simple = simple_search(&weighted, &example).expect("query");

        let group = &simple["query"]["stats"][0];
        assert_eq!(group["type"], "count");
        assert_eq!(group["value"]["min"], 1);
        assert_eq!(group["filters"].as_array().expect("mods").len(), 3);
        assert_eq!(simple["query"]["filters"], weighted["query"]["filters"]);
        assert!(simple_search(&weighted, &TradeItem::default()).is_none());
    }

    #[test]
    fn the_special_lines_of_uniques_are_not_searched() {
        let query = pob_query(2).replace("explicit.stat_3372524201", "explicit.stat_264262054|7");

        let query = search(&query).expect("query");

        assert_eq!(
            query["query"]["stats"][0]["filters"]
                .as_array()
                .expect("mods")
                .len(),
            1
        );
    }

    #[test]
    fn an_unusable_search_is_left_out() {
        assert!(search("not json").is_none());
        assert!(search(&pob_query(0)).is_none());
    }

    #[test]
    fn only_a_real_budget_limits_the_price() {
        let query = search(&pob_query(1)).expect("query");

        assert_eq!(with_budget(query.clone(), None), query);
        assert_eq!(with_budget(query.clone(), Some(0.0)), query);
        let limited = with_budget(query, Some(50.0));
        assert_eq!(
            limited["query"]["filters"]["trade_filters"]["filters"]["price"]["max"],
            50.0
        );
    }

    #[test]
    fn weights_keep_three_significant_digits() {
        assert_eq!(rounded(0.041_284), 0.0413);
        assert_eq!(rounded(214.98), 215.0);
        assert_eq!(rounded(0.0), 0.0);
    }
}
