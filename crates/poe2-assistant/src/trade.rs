//! Trade site search for items similar to a copied one (ADR-0005).
//!
//! The filters come from PoB2 ([`TradeItem`]); this module only decides how close a
//! listing must be to count as similar, and words the answer.

use poe2_market::{AskingPrice, CurrencyOverview, TradeCheck};
use poe2_model::{TradeItem, TradeMod};
use serde_json::{Map, Value, json};

use crate::market::{PriceLine, format_value};

/// A similar item has each value at least this close to the copied item's.
const VALUE_TOLERANCE: f64 = 0.2;
/// From this many mods on, a similar item may miss one of them: a rare with six matching
/// mods is nearly unique and would find nothing.
const MODS_BEFORE_ONE_MAY_MISS: usize = 4;
/// Below this number of priced listings the price is shown as uncertain.
pub const FEW_LISTINGS: usize = 5;

/// A search ready to send or to open, with the words that describe it.
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarSearch {
    /// Query in the trade site's format.
    pub query: Value,
    /// What "similar" means here ("5 of 6 mods, values within 20%").
    pub criteria: String,
}

/// Builds the search for items similar to `item`; `None` when nothing identifies it
/// enough (no category, or neither mod nor property).
#[must_use]
pub fn similar_search(item: &TradeItem) -> Option<SimilarSearch> {
    let category = item.category.as_deref()?;
    let total = item.mods.len();
    if total == 0 && item.properties.is_empty() {
        return None;
    }
    let may_miss = may_miss(total);
    let mods: Vec<Wanted> = item
        .mods
        .iter()
        .map(|one| Wanted {
            one,
            min: one.value.map(lowest),
        })
        .collect();
    let properties: Vec<(&str, f64)> = item
        .properties
        .iter()
        .map(|(id, value)| (id.as_str(), lowest(*value)))
        .collect();
    Some(SimilarSearch {
        query: build_query(&Kind::Similar(category), &mods, may_miss, &properties),
        criteria: criteria(total, may_miss, item.unmatched),
    })
}

/// How many of `mods` a similar item may miss.
pub(crate) fn may_miss(mods: usize) -> usize {
    usize::from(mods >= MODS_BEFORE_ONE_MAY_MISS)
}

/// What kind of item is searched.
pub(crate) enum Kind<'a> {
    /// Any magic or rare item of this category.
    Similar(&'a str),
    /// Copies of a unique.
    Unique {
        name: &'a str,
        base: Option<&'a str>,
    },
}

/// A mod to find, with the lowest value accepted.
pub(crate) struct Wanted<'a> {
    pub one: &'a TradeMod,
    /// Ignored when the mod has no amount.
    pub min: Option<f64>,
}

/// The search in the trade site's format, cheapest first.
pub(crate) fn build_query(
    kind: &Kind<'_>,
    mods: &[Wanted<'_>],
    may_miss: usize,
    properties: &[(&str, f64)],
) -> Value {
    // One group for everything. An ambiguous mod adds each of its ids; an item carries only
    // one of them, so it still counts once. A group of its own would be the exact wording,
    // but the site then answers nothing at all (checked on 2026-12-22).
    let mut stats = Vec::new();
    if !mods.is_empty() {
        let filters: Vec<Value> = mods.iter().flat_map(filters_from).collect();
        stats.push(json!({
            "type": "count",
            "value": { "min": mods.len() - may_miss },
            "filters": filters,
        }));
    }
    let mut groups = Map::new();
    if let Kind::Similar(category) = kind {
        // A unique with the same mods is worth something else.
        groups.insert(
            "type_filters".to_owned(),
            json!({ "filters": {
                "category": { "option": category },
                "rarity": { "option": "nonunique" },
            } }),
        );
    }
    if !properties.is_empty() {
        let filters: Map<String, Value> = properties
            .iter()
            .map(|(id, min)| ((*id).to_owned(), json!({ "min": min })))
            .collect();
        groups.insert(
            "equipment_filters".to_owned(),
            json!({ "filters": filters }),
        );
    }
    // "securable" is instant buyout: a price nobody honours does not count.
    let mut query = json!({
        "status": { "option": "securable" },
        "stats": stats,
        "filters": groups,
    });
    if let Kind::Unique { name, base } = kind {
        query["name"] = json!(name);
        if let Some(base) = base {
            query["type"] = json!(base);
        }
    }
    json!({ "query": query, "sort": { "price": "asc" } })
}

fn criteria(total: usize, may_miss: usize, unmatched: u32) -> String {
    let mods = match (total, may_miss) {
        (0, _) => "same type".to_owned(),
        (n, 0) => format!("same {n} mod{}", if n == 1 { "" } else { "s" }),
        (n, missing) => format!("{} of {n} mods", n - missing),
    };
    let ignored = if unmatched > 0 {
        format!(", {unmatched} mod(s) not searchable")
    } else {
        String::new()
    };
    format!(
        "{mods}, values within {:.0}%{ignored}",
        VALUE_TOLERANCE * 100.0
    )
}

/// The smallest value still similar to `value` (a penalty may be a little worse).
pub(crate) fn lowest(value: f64) -> f64 {
    let bound = value - value.abs() * VALUE_TOLERANCE;
    if value.fract() == 0.0 {
        // A whole number stays one: "at least 5.6" means "at least 6".
        return (bound - 1e-9).ceil();
    }
    // Two decimals are enough for every mod, and keep the link short.
    (bound * 100.0).floor() / 100.0
}

/// The filters that find `one` at a similar value or better.
pub(crate) fn filters(one: &TradeMod) -> Vec<Value> {
    filters_from(&Wanted {
        one,
        min: one.value.map(lowest),
    })
}

fn filters_from(wanted: &Wanted<'_>) -> Vec<Value> {
    let one = wanted.one;
    one.ids
        .iter()
        .map(|id| match (one.value, wanted.min) {
            (Some(value), _) if one.is_option => {
                json!({ "id": id, "value": { "min": value, "max": value } })
            }
            (Some(_), Some(min)) if one.inverted => {
                json!({ "id": id, "value": { "max": -min } })
            }
            (Some(_), Some(min)) => json!({ "id": id, "value": { "min": min } }),
            _ => json!({ "id": id }),
        })
        .collect()
}

/// Prices this many times below or above the middle one are left out: a mistake, a trap, or a
/// seller who does not sell.
const ABSURD: f64 = 3.0;

/// What is usually asked for similar items.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usual {
    /// The middle price, in the reference currency of the rates.
    pub value: f64,
    /// Lowest and highest prices, the absurd ones left out.
    pub range: (f64, f64),
}

/// The middle one of `count` prices in order; the lower one of two: the dearest offer is not the usual one.
fn middle_of(count: usize) -> usize {
    count.saturating_sub(1) / 2
}

/// The usual price of `prices`, the absurd ones left out. `None`: none can be converted.
#[must_use]
pub fn usual_price(prices: &[AskingPrice], rates: &CurrencyOverview) -> Option<Usual> {
    let mut values: Vec<f64> = prices.iter().filter_map(|p| value_of(p, rates)).collect();
    values.sort_by(f64::total_cmp);
    let middle = |values: &[f64]| values.get(middle_of(values.len())).copied();
    let first = middle(&values)?;
    values.retain(|value| (first / ABSURD..=first * ABSURD).contains(value));
    Some(Usual {
        value: middle(&values)?,
        range: (*values.first()?, *values.last()?),
    })
}

/// What most sellers ask, in words; `None`: all the same, or nothing can be converted.
#[must_use]
pub fn usual_range(prices: &[AskingPrice], rates: &CurrencyOverview) -> Option<String> {
    let (low, high) = usual_price(prices, rates)?.range;
    let (low, high) = (format_value(low, rates), format_value(high, rates));
    (low != high).then(|| format!("asked {low} to {high}"))
}

/// Words the result of a check: the usual price, because the very cheapest is often a mistake or
/// a flawed item.
#[must_use]
pub fn trade_price_line(
    check: &TradeCheck,
    criteria: &str,
    league: &str,
    rates: Option<&CurrencyOverview>,
) -> PriceLine {
    let prices = check.cheapest();
    let Some(cheapest) = prices.first() else {
        return PriceLine::unknown(
            if check.total == 0 {
                "No similar item for sale"
            } else {
                "Offers without a price"
            },
            &format!("trade site, {criteria}, {league}"),
        );
    };
    let few = if prices.len() < FEW_LISTINGS {
        "few listings, uncertain: "
    } else {
        ""
    };
    let line = PriceLine::known(
        &format!("about {}", typical(&prices, rates)),
        &format!(
            "{few}cheapest {}, {} similar for sale ({criteria}). Asking prices, {league}",
            asked(cheapest, rates),
            check.total,
        ),
    );
    match rates.and_then(|rates| Some((usual_price(&prices, rates)?, rates))) {
        Some((usual, rates)) => line.worth(usual.value, rates),
        None => line,
    }
}

pub(crate) fn asked(price: &AskingPrice, rates: Option<&CurrencyOverview>) -> String {
    rates
        .and_then(|rates| value_of(price, rates).map(|value| format_value(value, rates)))
        .unwrap_or_else(|| format!("{} {}", price.amount, price.currency))
}

pub(crate) fn value_of(price: &AskingPrice, rates: &CurrencyOverview) -> Option<f64> {
    rates
        .convert(price.amount, &price.currency, &rates.primary)
        .ok()
}

/// The usual price. Without exchange rates the site's own order is used: it
/// sorts by value across currencies.
fn typical(prices: &[AskingPrice], rates: Option<&CurrencyOverview>) -> String {
    if let Some(rates) = rates
        && let Some(usual) = usual_price(prices, rates)
    {
        return format_value(usual.value, rates);
    }
    asked(&prices[middle_of(prices.len())], None)
}

#[cfg(test)]
mod tests {
    use poe2_market::{Listing, parse_currency_overview};

    use super::*;

    fn one(id: &str, value: f64) -> TradeMod {
        TradeMod {
            ids: vec![id.to_owned()],
            value: Some(value),
            ..TradeMod::default()
        }
    }

    fn ring(mods: Vec<TradeMod>) -> TradeItem {
        TradeItem {
            category: Some("accessory.ring".to_owned()),
            mods,
            ..TradeItem::default()
        }
    }

    fn rates() -> CurrencyOverview {
        parse_currency_overview(
            r#"{"core":{"primary":"divine"},"items":[{"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"}],
            "lines":[{"id":"divine","primaryValue":1.0},{"id":"exalted","primaryValue":0.01}]}"#,
        )
        .expect("rates")
    }

    fn ex(amount: f64) -> Listing {
        Listing {
            price: Some(AskingPrice {
                amount,
                currency: "exalted".to_owned(),
            }),
            ..Listing::default()
        }
    }

    #[test]
    fn a_rich_rare_may_miss_one_mod_and_a_poor_one_none() {
        let six = similar_search(&ring((0..6).map(|i| one(&format!("m{i}"), 10.0)).collect()))
            .expect("search");
        let two = similar_search(&ring(vec![one("a", 10.0), one("b", 10.0)])).expect("search");

        assert_eq!(six.query["query"]["stats"][0]["value"]["min"], 5);
        assert_eq!(six.criteria, "5 of 6 mods, values within 20%");
        assert_eq!(two.query["query"]["stats"][0]["value"]["min"], 2);
        assert_eq!(two.criteria, "same 2 mods, values within 20%");
        assert_eq!(
            six.query["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "accessory.ring"
        );
    }

    #[test]
    fn values_leave_a_margin_on_the_right_side() {
        let inverted = TradeMod {
            inverted: true,
            ..one("neg", 10.0)
        };
        let choice = TradeMod {
            is_option: true,
            ..one("opt", 3.0)
        };
        let search = similar_search(&ring(vec![
            one("plus", 50.0),
            one("minus", -10.0),
            inverted,
            choice,
        ]))
        .expect("search");
        let filters = &search.query["query"]["stats"][0]["filters"];

        assert_eq!(filters[0]["value"], json!({ "min": 40.0 }));
        assert_eq!(filters[1]["value"], json!({ "min": -12.0 }));
        assert_eq!(filters[2]["value"], json!({ "max": -8.0 }));
        assert_eq!(filters[3]["value"], json!({ "min": 3.0, "max": 3.0 }));
    }

    #[test]
    fn an_ambiguous_mod_counts_once_in_the_single_group() {
        let ambiguous = TradeMod {
            ids: vec!["x".to_owned(), "y".to_owned()],
            ..one("", 5.0)
        };
        let search = similar_search(&ring(vec![one("a", 1.0), ambiguous])).expect("search");
        let stats = search.query["query"]["stats"].as_array().expect("groups");

        assert_eq!(stats.len(), 1, "several groups give no result on the site");
        assert_eq!(stats[0]["value"]["min"], 2);
        assert_eq!(stats[0]["filters"].as_array().expect("ids").len(), 3);
    }

    #[test]
    fn a_weapon_is_also_searched_by_its_total_damage() {
        let mut bow = ring(vec![one("a", 1.0)]);
        bow.properties = vec![("dps".to_owned(), 200.0)];
        let search = similar_search(&bow).expect("search");

        assert_eq!(
            search.query["query"]["filters"]["equipment_filters"]["filters"]["dps"]["min"],
            160.0
        );
    }

    #[test]
    fn nothing_to_search_gives_no_search() {
        assert_eq!(similar_search(&ring(Vec::new())), None);
        let mut unknown = ring(vec![one("a", 1.0)]);
        unknown.category = None;
        assert_eq!(similar_search(&unknown), None);
    }

    #[test]
    fn the_price_is_the_median_and_says_it_is_an_asking_price() {
        let mut check = TradeCheck {
            total: 57,
            listings: vec![ex(1.0), ex(20.0), ex(30.0), ex(40.0), ex(250.0)],
            unread: 52,
        };
        let line = trade_price_line(&check, "same 2 mods", "Standard", Some(&rates()));

        assert_eq!(line.headline, "about 30 exalted");
        assert!(
            line.detail.starts_with("cheapest 1.0 exalted, 57 similar"),
            "{line:?}"
        );
        assert!(line.detail.contains("Asking prices"), "{line:?}");

        check.listings.truncate(2);
        let line = trade_price_line(&check, "same 2 mods", "Standard", None);
        assert_eq!(
            line.headline, "about 1 exalted",
            "no rates: the site's order"
        );
        assert!(line.detail.contains("uncertain"), "{line:?}");
    }

    #[test]
    fn absurd_prices_are_left_out_of_the_usual_one() {
        let prices: Vec<AskingPrice> = [0.1, 1.0, 9.0, 10.0, 12.0, 15.0, 900.0, 5000.0]
            .into_iter()
            .filter_map(|amount| ex(amount).price)
            .collect();
        let rates = rates();
        let one = value_of(&prices[1], &rates).expect("rate");

        let usual = usual_price(&prices, &rates).expect("a price");

        let said = [usual.value, usual.range.0, usual.range.1].map(|v| (v / one).round());
        assert_eq!(said.map(|v| v as i32), [10, 9, 15]);
        assert_eq!(usual_price(&[], &rates), None);
        // Of two offers, the dearest is not the usual one.
        let two = [prices[1].clone(), prices[6].clone()];
        let usual = usual_price(&two, &rates).expect("a price");
        assert!((usual.value - one).abs() < 1e-9, "{usual:?}");
    }

    #[test]
    fn no_listing_is_said_plainly() {
        let line = trade_price_line(&TradeCheck::default(), "same 2 mods", "Standard", None);

        assert_eq!(line.headline, "No similar item for sale");
    }
}
