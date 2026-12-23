//! Price check of the main window: the player's item turned into criteria to tick, and the
//! listings read on the trade site measured against them (ADR-0005).
//!
//! One search is enough to try many criteria: every listing carries its value for each of
//! them, so the page sorts again without asking anything.

use std::{collections::BTreeSet, fmt::Write as _};

use poe2_advisor::{ItemHeader, Rarity, parse_item_header};
use poe2_market::{AskingPrice, CurrencyOverview, ListedMod, Listing, ModSource};
use poe2_model::{TradeItem, TradeMod};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::trade::{Kind, Wanted, asked, build_query, lowest, may_miss, value_of};

/// Names of the totals the trade site can filter.
const TOTALS: [(&str, &str); 5] = [
    ("ar", "Armour"),
    ("ev", "Evasion Rating"),
    ("es", "Energy Shield"),
    ("ward", "Runic Ward"),
    ("dps", "Damage per second"),
];
/// Refusal of an item with nothing the trade site can filter.
pub const NOTHING_TO_SEARCH: &str = "Nothing to search on this item";
/// Runes that only work for one class: the character sheet must not count them.
const CLASS_ONLY: &str = "Bonded:";

/// The item being priced.
#[derive(Debug, Clone, PartialEq)]
pub struct PricedItem {
    header: ItemHeader,
    item: TradeItem,
}

/// What the page shows of the player's item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceCard {
    /// Name.
    pub name: String,
    /// Base type, when it is not in the name.
    pub base: Option<String>,
    /// `normal`, `magic`, `rare` or `unique`.
    pub rarity: &'static str,
    /// What can be asked of a listing, in the order of the item.
    pub criteria: Vec<Criterion>,
    /// Mods the trade site cannot filter.
    pub unmatched: u32,
    /// Whether a listing may miss one ticked mod, to begin with.
    pub may_miss: bool,
}

/// One thing a listing can be asked to have.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Criterion {
    /// Name used to remember the player's choice.
    pub key: String,
    /// Text of the mod, or name of the total.
    pub text: String,
    /// Whether this is a total of the item (armour, damage…): never one of those that may miss.
    pub total: bool,
    /// Value on the player's item.
    pub value: Option<f64>,
    /// Lowest value accepted, to begin with; `None`: the mod only has to be there.
    pub min: Option<f64>,
    /// Whether it is ticked, to begin with.
    pub on: bool,
}

/// A criterion ticked by the player.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Ticked {
    /// Place in [`PriceCard::criteria`].
    pub index: usize,
    /// Lowest value accepted.
    pub min: Option<f64>,
}

/// A listing, measured against every criterion.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    /// Id of the listing.
    pub id: String,
    /// Name.
    pub name: String,
    /// Base type, when it is not in the name.
    pub base: Option<String>,
    /// `normal`, `magic`, `rare` or `unique`.
    pub rarity: &'static str,
    /// Item level.
    pub item_level: Option<u32>,
    /// Nothing can change it any more.
    pub corrupted: bool,
    /// When it was listed (ISO 8601).
    pub listed: Option<String>,
    /// Price as the seller wrote it.
    pub price: Option<Price>,
    /// Value for each criterion, in its order; `None`: the item does not have it.
    pub values: Vec<Option<f64>>,
    /// Mods of the item.
    pub mods: Vec<OfferMod>,
}

/// A price, in the seller's currency and in ours.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Price {
    /// Amount asked.
    pub amount: f64,
    /// Name of the currency ("Exalted Orb"), or its short name when nobody prices it.
    pub currency: String,
    /// The same in words ("30 exalted").
    pub text: String,
    /// The same in the reference currency, to sort; `None`: unknown rate.
    pub worth: Option<f64>,
}

/// One mod of a listing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OfferMod {
    /// Text.
    pub text: String,
    /// `enchant`, `rune`, `implicit` or `explicit`.
    pub source: &'static str,
    /// Tiers of its affixes ("P1 + P5").
    pub tier: String,
    /// The criterion it answers.
    pub criterion: Option<usize>,
}

impl PricedItem {
    /// `text`: the item copied from the game, in English; `item`: the same, as PoB2 describes
    /// it for the trade site.
    ///
    /// # Errors
    ///
    /// Why the trade site cannot be searched for this item, ready to show.
    pub fn new(text: &str, item: TradeItem) -> Result<Self, String> {
        let mut header = check(text)?;
        if !matches!(header.rarity, Rarity::Rare | Rarity::Unique) {
            // Their base is in the name: PoB2 puts something else on the next line.
            header.base_type = None;
        }
        let known = header.rarity == Rarity::Unique || item.category.is_some();
        let empty = item.mods.is_empty() && item.properties.is_empty();
        if !known || (empty && header.rarity != Rarity::Unique) {
            return Err(NOTHING_TO_SEARCH.to_owned());
        }
        Ok(Self { header, item })
    }

    /// Kind of item the choices are remembered for; `None` for a unique, whose mods are always
    /// the same.
    #[must_use]
    pub fn category(&self) -> Option<&str> {
        match self.header.rarity {
            Rarity::Unique => None,
            _ => self.item.category.as_deref(),
        }
    }

    /// The criteria, with those the player left out last time (`skipped`) not ticked.
    #[must_use]
    pub fn card(&self, skipped: &BTreeSet<String>) -> PriceCard {
        // Copies of a unique only differ by their rolls: all of them are shown first.
        let unique = self.header.rarity == Rarity::Unique;
        let on = |key: &str| !unique && !skipped.contains(key);
        let totals = self.item.properties.iter().map(|(id, value)| Criterion {
            on: on(id),
            key: id.clone(),
            text: total_name(id).to_owned(),
            total: true,
            value: Some(*value),
            min: Some(lowest(*value)),
        });
        let mods = self.item.mods.iter().map(|one| {
            let key = mod_key(one);
            Criterion {
                on: on(&key),
                key,
                text: one.text.clone(),
                total: false,
                value: one.value.filter(|_| !one.is_option),
                min: one.value.filter(|_| !one.is_option).map(lowest),
            }
        });
        let mut criteria: Vec<Criterion> = totals.chain(mods).collect();
        if !unique && criteria.iter().all(|one| !one.on) {
            for one in &mut criteria {
                one.on = true;
            }
        }
        let ticked = criteria.iter().filter(|one| one.on && !one.total).count();
        PriceCard {
            name: self.header.name.clone(),
            base: self.header.base_type.clone(),
            rarity: rarity_class(&self.header.rarity),
            criteria,
            unmatched: self.item.unmatched,
            may_miss: may_miss(ticked) > 0,
        }
    }

    /// The search for listings with everything in `ticked`, one mod missing at most when
    /// `may_miss`.
    ///
    /// # Errors
    ///
    /// Nothing ticked on an item that is not a unique, or a criterion that does not exist.
    pub fn query(&self, ticked: &[Ticked], may_miss: bool) -> Result<Value, String> {
        let totals = self.item.properties.len();
        let (mut properties, mut mods) = (Vec::new(), Vec::new());
        for Ticked { index, min } in ticked {
            if min.is_some_and(|min| !min.is_finite()) {
                return Err("This value is not a number".to_owned());
            }
            if let Some((id, value)) = self.item.properties.get(*index) {
                properties.push((id.as_str(), min.unwrap_or_else(|| lowest(*value))));
            } else if let Some(one) = self.item.mods.get(index - totals) {
                mods.push(Wanted { one, min: *min });
            } else {
                return Err("Unknown mod".to_owned());
            }
        }
        let kind = if self.header.rarity == Rarity::Unique {
            Kind::Unique {
                name: &self.header.name,
                base: self
                    .header
                    .base_type
                    .as_deref()
                    .map(crate::market::without_superior),
            }
        } else {
            if ticked.is_empty() {
                return Err("Tick at least one line of your item".to_owned());
            }
            Kind::Similar(self.item.category.as_deref().unwrap_or_default())
        };
        let missing = usize::from(may_miss && mods.len() > 1);
        Ok(build_query(&kind, &mods, missing, &properties))
    }

    /// Keys of the criteria: those in `ticked`, then the others.
    #[must_use]
    pub fn choices(&self, ticked: &[Ticked]) -> (Vec<String>, Vec<String>) {
        let (mut kept, mut left_out) = (Vec::new(), Vec::new());
        for (index, key) in self.keys().enumerate() {
            if ticked.iter().any(|one| one.index == index) {
                kept.push(key);
            } else {
                left_out.push(key);
            }
        }
        (kept, left_out)
    }

    fn keys(&self) -> impl Iterator<Item = String> + '_ {
        let totals = self.item.properties.iter().map(|(id, _)| id.clone());
        totals.chain(self.item.mods.iter().map(mod_key))
    }

    /// `listing` measured against the criteria.
    #[must_use]
    pub fn offer(&self, listing: &Listing, rates: Option<&CurrencyOverview>) -> Offer {
        let totals = self.item.properties.iter().map(|(id, _)| {
            listing
                .properties
                .iter()
                .find(|(known, _)| known == id)
                .map(|(_, value)| *value)
        });
        let mods = self.item.mods.iter().map(|one| value_on(one, listing));
        let first_mod = self.item.properties.len();
        let named = !listing.name.is_empty();
        Offer {
            id: listing.id.clone(),
            name: if named {
                listing.name.clone()
            } else {
                listing.type_line.clone()
            },
            base: named.then(|| listing.type_line.clone()),
            rarity: listed_rarity(&listing.rarity),
            item_level: listing.item_level,
            corrupted: listing.corrupted,
            listed: listing.listed.clone(),
            price: listing.price.as_ref().map(|price| priced(price, rates)),
            values: totals.chain(mods).collect(),
            mods: listing
                .mods
                .iter()
                .map(|line| OfferMod {
                    text: line.text.clone(),
                    source: source_name(line.source),
                    tier: line.tiers.join(" + "),
                    criterion: self
                        .item
                        .mods
                        .iter()
                        .position(|one| answers(one, line))
                        .map(|index| first_mod + index),
                })
                .collect(),
        }
    }

    /// `listing` as the game would copy it, so that PoB2 can try it on the character.
    #[must_use]
    pub fn text_of(&self, listing: &Listing) -> String {
        let mut text = String::new();
        if let Some(class) = &self.header.item_class {
            let _ = writeln!(text, "Item Class: {class}");
        }
        let _ = writeln!(text, "Rarity: {}", listing.rarity);
        if !listing.name.is_empty() {
            let _ = writeln!(text, "{}", listing.name);
        }
        let _ = writeln!(text, "{}", listing.type_line);
        let mut block = |lines: Vec<String>| {
            if !lines.is_empty() {
                let _ = write!(text, "--------\n{}\n", lines.join("\n"));
            }
        };
        block(
            listing
                .quality
                .map(|quality| format!("Quality: +{quality}% (augmented)"))
                .into_iter()
                .collect(),
        );
        if listing.sockets > 0 {
            block(vec![format!(
                "Sockets: {}",
                vec!["S"; listing.sockets].join(" ")
            )]);
        }
        block(
            listing
                .item_level
                .map(|level| format!("Item Level: {level}"))
                .into_iter()
                .collect(),
        );
        for (source, mark) in [
            (ModSource::Enchant, " (enchant)"),
            (ModSource::Rune, " (rune)"),
            (ModSource::Implicit, " (implicit)"),
            (ModSource::Explicit, ""),
        ] {
            block(
                listing
                    .mods
                    .iter()
                    .filter(|one| one.source == source && !one.text.starts_with(CLASS_ONLY))
                    .flat_map(|one| one.text.lines())
                    .map(|line| format!("{line}{mark}"))
                    .collect(),
            );
        }
        if listing.corrupted {
            block(vec!["Corrupted".to_owned()]);
        }
        text
    }
}

/// Leaves out of `item` what the player no longer looks at, unless nothing would be left.
#[must_use]
pub fn without_skipped(mut item: TradeItem, skipped: &BTreeSet<String>) -> TradeItem {
    let keeps_mod = |one: &TradeMod| !skipped.contains(&mod_key(one));
    let keeps_total = |(id, _): &(String, f64)| !skipped.contains(id);
    if item.mods.iter().any(keeps_mod) || item.properties.iter().any(keeps_total) {
        item.mods.retain(keeps_mod);
        item.properties.retain(keeps_total);
    }
    item
}

/// Refuses what the trade site search is not for.
fn check(text: &str) -> Result<ItemHeader, String> {
    let header = parse_item_header(text).map_err(|error| error.to_string())?;
    if matches!(header.rarity, Rarity::Other(_)) {
        return Err("Currency and other exchange items are priced from poe.ninja: check them in the game with your overlay key".to_owned());
    }
    if text
        .lines()
        .any(|line| line.trim().starts_with("Unidentified"))
    {
        return Err("Identify this item first: its mods are hidden".to_owned());
    }
    Ok(header)
}

/// What two items with the same mod share, whatever their values.
fn mod_key(one: &TradeMod) -> String {
    one.ids.first().cloned().unwrap_or_else(|| one.text.clone())
}

fn total_name(id: &str) -> &str {
    TOTALS
        .iter()
        .find(|(known, _)| *known == id)
        .map_or(id, |(_, name)| name)
}

fn rarity_class(rarity: &Rarity) -> &'static str {
    match rarity {
        Rarity::Magic => "magic",
        Rarity::Rare => "rare",
        Rarity::Unique => "unique",
        Rarity::Normal | Rarity::Other(_) => "normal",
    }
}

fn listed_rarity(rarity: &str) -> &'static str {
    match rarity {
        "Magic" => "magic",
        "Rare" => "rare",
        "Unique" => "unique",
        _ => "normal",
    }
}

fn source_name(source: ModSource) -> &'static str {
    match source {
        ModSource::Enchant => "enchant",
        ModSource::Rune => "rune",
        ModSource::Implicit => "implicit",
        ModSource::Explicit => "explicit",
    }
}

fn priced(price: &AskingPrice, rates: Option<&CurrencyOverview>) -> Price {
    Price {
        amount: price.amount,
        currency: rates
            .and_then(|rates| rates.price(&price.currency))
            .map_or_else(|| price.currency.clone(), |known| known.name.clone()),
        text: asked(price, rates),
        worth: rates.and_then(|rates| value_of(price, rates)),
    }
}

/// Whether `line` is the mod `one`. The site gives crafted and desecrated affixes ids of
/// their own, and finds them all the same when it is asked for the ordinary one.
fn answers(one: &TradeMod, line: &ListedMod) -> bool {
    one.ids.iter().any(|id| {
        let Some((kind, wanted)) = id.split_once('.') else {
            return false;
        };
        let same_kind = kind == source_name(line.source);
        let same_stat = line
            .stat
            .as_deref()
            .and_then(|stat| stat.split_once('.'))
            .is_some_and(|(_, found)| found == wanted);
        same_kind && (same_stat || (one.is_option && one.text.eq_ignore_ascii_case(&line.text)))
    })
}

/// Value of the mod `one` on a listing, counted as on the player's item; `None`: not there.
fn value_on(one: &TradeMod, listing: &Listing) -> Option<f64> {
    listing
        .mods
        .iter()
        .filter(|line| answers(one, line))
        .map(|line| match one.value {
            Some(mine) if !one.is_option => {
                let value = same_number(&line.text, &one.text, mine);
                // "10% reduced" against "10% increased": the same mod the other way round.
                if lowers(&one.text) == lowers(&line.text) {
                    value
                } else {
                    -value
                }
            }
            _ => 1.0,
        })
        .reduce(|a, b| a + b)
}

fn lowers(text: &str) -> bool {
    text.split_whitespace()
        .any(|word| matches!(word, "reduced" | "less"))
}

/// The number of `text` that stands for `mine`, the value of the same mod written as `own`:
/// "Every 3 seconds, … 20% of maximum Life" counts for its 20.
fn same_number(text: &str, own: &str, mine: f64) -> f64 {
    let place = numbers_in(own)
        .iter()
        .position(|number| (number.abs() - mine.abs()).abs() < 0.01)
        .unwrap_or_default();
    let numbers = numbers_in(text);
    if let Some(number) = numbers.get(place).or(numbers.first()) {
        return *number;
    }
    // Written in letters: "an additional Arrow", "Always Poison on Hit".
    let has = |wanted: &str| text.split_whitespace().any(|word| word == wanted);
    if has("additional") {
        1.0
    } else if has("Always") {
        100.0
    } else {
        mine // the same mod, without any number to compare
    }
}

/// The numbers of a mod, in order; the middle for a range ("Adds 10 to 20").
fn numbers_in(text: &str) -> Vec<f64> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let number = |word: &str| -> Option<f64> {
        let digits = word.trim_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '+');
        digits.trim_start_matches('+').parse().ok()
    };
    let mut numbers = Vec::new();
    let mut place = 0;
    while let Some(word) = words.get(place) {
        place += 1;
        let Some(first) = number(word) else { continue };
        let last = match words.get(place..place + 2) {
            Some(["to", next]) => number(next),
            _ => None,
        };
        if last.is_some() {
            place += 2;
        }
        numbers.push(last.map_or(first, |last| f64::midpoint(first, last)));
    }
    numbers
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = "Item Class: Rings\nRarity: Rare\nDoom Loop\nSapphire Ring\n--------\nItem Level: 60\n--------\n+55 to maximum Life";

    fn one(id: &str, text: &str, value: f64) -> TradeMod {
        TradeMod {
            ids: vec![id.to_owned()],
            value: Some(value),
            text: text.to_owned(),
            ..TradeMod::default()
        }
    }

    fn ring() -> PricedItem {
        PricedItem::new(
            RING,
            TradeItem {
                category: Some("accessory.ring".to_owned()),
                mods: vec![
                    one("explicit.stat_1", "+55 to maximum Life", 55.0),
                    one("explicit.stat_2", "+38% to Fire Resistance", 38.0),
                ],
                properties: vec![("es".to_owned(), 50.0)],
                unmatched: 0,
            },
        )
        .expect("ring")
    }

    fn line(source: ModSource, stat: &str, text: &str) -> ListedMod {
        ListedMod {
            source,
            text: text.to_owned(),
            stat: Some(stat.to_owned()),
            tiers: vec!["P1".to_owned()],
        }
    }

    fn skipped(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn the_card_forgets_nothing_and_unticks_what_was_left_out() {
        let card = ring().card(&skipped(&["explicit.stat_2"]));

        let shown: Vec<_> = card
            .criteria
            .iter()
            .map(|one| (one.text.as_str(), one.on, one.min))
            .collect();
        assert_eq!(
            shown,
            [
                ("Energy Shield", true, Some(40.0)),
                ("+55 to maximum Life", true, Some(44.0)),
                ("+38% to Fire Resistance", false, Some(31.0)),
            ]
        );
        assert!(!card.may_miss);
        let all = skipped(&["es", "explicit.stat_1", "explicit.stat_2"]);
        assert!(
            ring().card(&all).criteria.iter().all(|one| one.on),
            "with nothing left, everything counts again"
        );
    }

    #[test]
    fn the_search_asks_only_for_what_is_ticked() {
        let ticked = [
            Ticked {
                index: 0,
                min: Some(45.0),
            },
            Ticked {
                index: 2,
                min: Some(20.0),
            },
        ];
        let query = ring().query(&ticked, true).expect("query");

        let stats = &query["query"]["stats"][0];
        assert_eq!(stats["filters"].as_array().map(Vec::len), Some(1));
        assert_eq!(stats["filters"][0]["id"], "explicit.stat_2");
        assert_eq!(stats["filters"][0]["value"]["min"], 20.0);
        assert_eq!(stats["value"]["min"], 1, "a single mod may not miss");
        let filters = &query["query"]["filters"];
        assert_eq!(filters["equipment_filters"]["filters"]["es"]["min"], 45.0);
        assert!(ring().query(&[], false).is_err());
        let absent = [Ticked {
            index: 9,
            min: None,
        }];
        assert!(ring().query(&absent, false).is_err());
    }

    #[test]
    fn a_unique_is_searched_by_name_with_nothing_ticked() {
        let text = "Item Class: Belts\nRarity: Unique\nHeadhunter\nSuperior Heavy Belt\n--------\nItem Level: 80";
        let item = TradeItem {
            mods: vec![one("explicit.stat_1", "+50 to maximum Life", 50.0)],
            ..TradeItem::default()
        };
        let belt = PricedItem::new(text, item).expect("unique");

        assert!(
            belt.card(&BTreeSet::new())
                .criteria
                .iter()
                .all(|one| !one.on)
        );
        assert_eq!(belt.category(), None);
        let query = belt.query(&[], false).expect("query");
        assert_eq!(query["query"]["name"], "Headhunter");
        assert_eq!(query["query"]["type"], "Heavy Belt");
    }

    #[test]
    fn a_magic_item_has_no_second_name() {
        let text = "Rarity: MAGIC\nThawing Charm of the Doctor\nUnique ID: 7a8c";
        let item = TradeItem {
            category: Some("flask.charm".to_owned()),
            mods: vec![one("explicit.stat_1", "Recover 47 Life", 47.0)],
            ..TradeItem::default()
        };

        let card = PricedItem::new(text, item)
            .expect("magic")
            .card(&BTreeSet::new());

        assert_eq!((card.base, card.rarity), (None, "magic"));
    }

    #[test]
    fn a_listing_is_measured_against_each_criterion() {
        let listing = Listing {
            rarity: "Rare".to_owned(),
            name: "Other Loop".to_owned(),
            type_line: "Ruby Ring".to_owned(),
            mods: vec![
                line(
                    ModSource::Implicit,
                    "implicit.stat_2",
                    "+30% to Fire Resistance",
                ),
                line(
                    ModSource::Explicit,
                    "desecrated.stat_1",
                    "+90 to maximum Life",
                ),
            ],
            ..Listing::default()
        };
        let offer = ring().offer(&listing, None);

        assert_eq!(
            offer.values,
            [None, Some(90.0), None],
            "an implicit is not the explicit asked for; a desecrated affix is"
        );
        assert_eq!(offer.mods[0].criterion, None);
        assert_eq!(offer.mods[1].criterion, Some(1));
    }

    #[test]
    fn values_are_read_as_the_trade_site_counts_them() {
        assert_eq!(numbers_in("Adds 10 to 20 Fire Damage"), [15.0]);
        assert_eq!(numbers_in("+106 to maximum Life"), [106.0]);
        assert_eq!(
            numbers_in("20% chance to Freeze for 4 seconds"),
            [20.0, 4.0]
        );
        assert_eq!(numbers_in("1.5% of Damage Leeched"), [1.5]);
        assert!(numbers_in("Cannot be Frozen").is_empty());
        for (listed, own, mine, value) in [
            (
                "fire an additional Arrow",
                "fire an additional Arrow",
                1.0,
                1.0,
            ),
            (
                "fire 2 additional Arrows",
                "fire an additional Arrow",
                1.0,
                2.0,
            ),
            (
                "fire an additional Arrow",
                "fire 2 additional Arrows",
                2.0,
                1.0,
            ),
            (
                "Always Poison on Hit",
                "25% chance to Poison on Hit",
                25.0,
                100.0,
            ),
            ("Cannot be Frozen", "Cannot be Frozen", 1.0, 1.0),
            (
                "Every 3 seconds, Recover 18% of maximum Life",
                "Every 3 seconds, Recover 20% of maximum Life",
                20.0,
                18.0,
            ),
            ("+7 to maximum Life", "+55 to maximum Life", 55.0, 7.0),
        ] {
            assert_eq!(same_number(listed, own, mine), value, "{listed}");
        }
        let reduced = one("explicit.stat_1", "10% reduced Mana Cost", 10.0);
        let listing = Listing {
            mods: vec![line(
                ModSource::Explicit,
                "explicit.stat_1",
                "8% increased Mana Cost",
            )],
            ..Listing::default()
        };
        assert_eq!(value_on(&reduced, &listing), Some(-8.0));
    }

    #[test]
    fn a_listing_is_written_as_the_game_copies_an_item() {
        let listing = Listing {
            rarity: "Rare".to_owned(),
            name: "Other Loop".to_owned(),
            type_line: "Ruby Ring".to_owned(),
            item_level: Some(70),
            sockets: 2,
            corrupted: true,
            mods: vec![
                line(ModSource::Rune, "rune.stat_9", "+5 to Strength"),
                line(ModSource::Rune, "rune.stat_8", "Bonded: +9 to Strength"),
                line(
                    ModSource::Explicit,
                    "explicit.stat_1",
                    "+90 to maximum Life",
                ),
            ],
            ..Listing::default()
        };

        assert_eq!(
            ring().text_of(&listing),
            "Item Class: Rings\nRarity: Rare\nOther Loop\nRuby Ring\n--------\nSockets: S S\n--------\nItem Level: 70\n--------\n+5 to Strength (rune)\n--------\n+90 to maximum Life\n--------\nCorrupted\n"
        );
    }

    #[test]
    fn what_cannot_be_searched_says_why() {
        let priced = |text: &str| PricedItem::new(text, TradeItem::default());

        assert!(priced("Rarity: Currency\nExalted Orb").is_err_and(|e| e.contains("poe.ninja")));
        assert!(
            priced("Rarity: Rare\nRuby Ring\n--------\nUnidentified")
                .is_err_and(|e| e.contains("Identify"))
        );
        assert!(priced(RING).is_err());
    }

    #[test]
    fn the_overlay_follows_the_choices_of_the_player() {
        let item = ring().item;

        let kept = without_skipped(item.clone(), &skipped(&["explicit.stat_1"]));
        assert_eq!((kept.mods.len(), kept.properties.len()), (1, 1));
        let all = skipped(&["es", "explicit.stat_1", "explicit.stat_2"]);
        assert_eq!(without_skipped(item.clone(), &all), item);
    }
}
