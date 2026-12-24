//! poe.ninja prices of uniques and exchange items: search by name and league choice.
//!
//! Shared by the `poe2 price` / `poe2 item` commands and by the overlay.

use anyhow::{Context, Result, bail};
use poe2_advisor::{ItemHeader, Rarity};
use poe2_market::{CurrencyOverview, ItemPrice, MarketError, NinjaClient, Transport};
use serde::Serialize;

/// Categories of the currency exchange (poe.ninja documentation, read on 2026-12-22).
pub(crate) const EXCHANGE_CATEGORIES: [&str; 15] = [
    "Currency",
    "Runes",
    "Essences",
    "Ritual",
    "SoulCores",
    "Idols",
    "UncutGems",
    "Fragments",
    "Delirium",
    "Breach",
    "Expedition",
    "Abyss",
    "Verisium",
    "Forgemarks",
    "LineageSupportGems",
];
/// Words of an item name that tell its exchange category: only saves requests, the other
/// categories are searched next.
const EXCHANGE_HINTS: [(&str, &str); 23] = [
    ("Uncut ", "UncutGems"),
    ("Essence", "Essences"),
    ("Omen ", "Ritual"),
    ("Soul Core", "SoulCores"),
    ("Idol", "Idols"),
    ("Catalyst", "Breach"),
    ("Liquid ", "Delirium"),
    ("Flux", "Expedition"),
    ("Alloy", "Verisium"),
    ("Key", "Fragments"),
    ("Collarbone", "Abyss"),
    ("Rib", "Abyss"),
    ("Jawbone", "Abyss"),
    ("Cranium", "Abyss"),
    ("Bloodvial", "Forgemarks"),
    ("Bloodstone", "Forgemarks"),
    ("Sanguar ", "Forgemarks"),
    (" Iron", "Forgemarks"),
    (" Hide", "Forgemarks"),
    ("Vermilion Gold", "Forgemarks"),
    ("Auric Gold", "Forgemarks"),
    ("Eternal Gold", "Forgemarks"),
    ("Rune", "Runes"),
];
/// Item classes that tell the category of a unique; same remark.
const UNIQUE_HINTS: [(&str, &str); 17] = [
    ("Amulets", "UniqueAccessories"),
    ("Rings", "UniqueAccessories"),
    ("Belts", "UniqueAccessories"),
    ("Body Armours", "UniqueArmours"),
    ("Helmets", "UniqueArmours"),
    ("Gloves", "UniqueArmours"),
    ("Boots", "UniqueArmours"),
    ("Shields", "UniqueArmours"),
    ("Bucklers", "UniqueArmours"),
    ("Foci", "UniqueArmours"),
    ("Quivers", "UniqueArmours"),
    ("Jewels", "UniqueJewels"),
    ("Charms", "UniqueCharms"),
    ("Life Flasks", "UniqueFlasks"),
    ("Mana Flasks", "UniqueFlasks"),
    ("Relics", "UniqueSanctumRelics"),
    ("Tablet", "UniqueTablets"),
];
/// Currency shown when a price is under one unit of the reference currency.
pub(crate) const SMALL_CURRENCY: &str = "exalted";

/// Currency of the large sums. poe.ninja counts in it, or in the small one where it is cheap.
pub(crate) const DEAR_CURRENCY: &str = "divine";

/// Unique item categories queried by `poe2 price`.
pub const UNIQUE_CATEGORIES: [&str; 8] = [
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueSanctumRelics",
    "UniqueTablets",
];

/// The requested league, otherwise the current league (first of the list).
pub fn pick_league<T: Transport>(
    client: &mut NinjaClient<T>,
    league: Option<String>,
) -> Result<String> {
    if let Some(league) = league {
        return Ok(league);
    }
    client
        .leagues()
        .context("list of leagues")?
        .into_iter()
        .next()
        .map(|l| l.id)
        .context("poe.ninja returned no league: pass --league")
}

/// Looks up a unique by name in every category; returns the item and the
/// unit of its price. An unknown category (404) is skipped: the order of the
/// list must not decide the result. Other errors are fatal.
pub fn find_price<T: Transport>(
    client: &mut NinjaClient<T>,
    league: &str,
    name: &str,
) -> Result<(ItemPrice, String)> {
    for category in UNIQUE_CATEGORIES {
        match client.items(league, category) {
            Ok(items) => {
                if let Some(item) = items.find(name) {
                    return Ok((item.clone(), items.primary.clone()));
                }
            }
            Err(MarketError::NotFound { .. }) => {
                eprintln!("category {category} missing from league {league}, ignored");
            }
            Err(error) => {
                return Err(error).with_context(|| format!("item prices ({category})"));
            }
        }
    }
    bail!("\"{name}\" not found among the uniques of league {league} (exact English name expected)")
}

/// How sure the price shown is (CSS class of the overlay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PriceState {
    /// Being looked up.
    Loading,
    /// A price was found.
    Known,
    /// No price, and why.
    Unknown,
}

/// The price of an item, in words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceLine {
    /// State.
    pub state: PriceState,
    /// The price itself, or that there is none.
    pub headline: String,
    /// Source, number of listings, league; or the reason.
    pub detail: String,
    /// The price in exalted orbs, to sort and add up; the lowest when it is a range.
    pub exalted: Option<f64>,
    /// The same in divine orbs, for large sums.
    pub divine: Option<f64>,
}

impl PriceLine {
    fn new(state: PriceState, headline: &str, detail: &str) -> Self {
        Self {
            state,
            headline: headline.to_owned(),
            detail: detail.to_owned(),
            exalted: None,
            divine: None,
        }
    }

    /// The same line with its `value`, in the reference currency of `rates`.
    #[must_use]
    pub fn worth(mut self, value: f64, rates: &CurrencyOverview) -> Self {
        self.exalted = rates.convert(value, &rates.primary, SMALL_CURRENCY).ok();
        self.divine = rates.convert(value, &rates.primary, DEAR_CURRENCY).ok();
        self
    }

    /// A lookup in progress.
    #[must_use]
    pub fn loading() -> Self {
        Self::new(PriceState::Loading, "Looking for the price…", "")
    }

    /// A price.
    #[must_use]
    pub fn known(headline: &str, detail: &str) -> Self {
        Self::new(PriceState::Known, headline, detail)
    }

    /// No price, with the reason.
    #[must_use]
    pub fn unknown(headline: &str, detail: &str) -> Self {
        Self::new(PriceState::Unknown, headline, detail)
    }

    /// One line of text, for the command line.
    #[must_use]
    pub fn text(&self) -> String {
        if self.detail.is_empty() {
            self.headline.clone()
        } else {
            format!("{} ({})", self.headline, self.detail)
        }
    }
}

/// `value` (in the reference currency of `rates`) in the currency players think in: divine
/// from 1 up, exalted below.
#[must_use]
pub fn format_value(value: f64, rates: &CurrencyOverview) -> String {
    if rates.primary != DEAR_CURRENCY
        && let Ok(dear) = rates.convert(value, &rates.primary, DEAR_CURRENCY)
        && dear >= 1.0
    {
        return format!("{} {DEAR_CURRENCY}", amount(dear));
    }
    if value < 1.0
        && let Ok(small) = rates.convert(value, &rates.primary, SMALL_CURRENCY)
    {
        return format!("{} {SMALL_CURRENCY}", amount(small));
    }
    format!("{} {}", amount(value), rates.primary)
}

pub(crate) fn amount(value: f64) -> String {
    // 9.95 already rounds to "10.0".
    if value >= 9.95 {
        format!("{value:.0}")
    } else if value >= 1.0 {
        format!("{value:.1}")
    } else if value >= 0.01 {
        format!("{value:.2}")
    } else {
        "less than 0.01".to_owned()
    }
}

/// `first` moved to the front of `all`: the likely category is asked first.
fn likely_first<const N: usize>(
    all: [&'static str; N],
    first: Option<&'static str>,
) -> Vec<&'static str> {
    first
        .into_iter()
        .chain(all.into_iter().filter(|c| Some(*c) != first))
        .collect()
}

fn hint<const N: usize>(
    hints: &[(&str, &'static str); N],
    matches: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    hints
        .iter()
        .find(|(word, _)| matches(word))
        .map(|(_, category)| *category)
}

/// `Ok(None)` for a category the league does not have (404).
pub(crate) fn present<R>(category: &str, result: Result<R, MarketError>) -> Result<Option<R>> {
    match result {
        Ok(found) => Ok(Some(found)),
        Err(MarketError::NotFound { .. }) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("poe.ninja prices ({category})")),
    }
}

/// Whether poe.ninja can price this item at all. Rares, magic and normal gear cannot;
/// an unidentified unique hides its name (its text gives only the base type).
#[must_use]
pub fn has_reference_price(header: &ItemHeader) -> bool {
    match header.rarity {
        Rarity::Unique => header.base_type.is_some(),
        Rarity::Other(_) => true,
        Rarity::Normal | Rarity::Magic | Rarity::Rare => false,
    }
}

/// poe.ninja price of the item described by `header`, for a stack of `stack`; `Ok(None)`
/// when poe.ninja does not list it.
///
/// # Errors
///
/// Network failure or unreadable answer.
pub fn reference_price<T: Transport>(
    client: &mut NinjaClient<T>,
    league: &str,
    header: &ItemHeader,
    stack: Option<u32>,
) -> Result<Option<PriceLine>> {
    if header.rarity == Rarity::Unique {
        return unique_price(client, league, header);
    }
    let gem = header.rarity == Rarity::Other("Gem".to_owned());
    // One missing category says nothing of the league.
    let mut some_category = gem;
    let categories = if gem {
        // Cut gems have no rate, except the lineage supports.
        vec!["LineageSupportGems"]
    } else {
        likely_first(
            EXCHANGE_CATEGORIES,
            hint(&EXCHANGE_HINTS, |word| header.name.contains(word)).or(Some("Currency")),
        )
    };
    for category in categories {
        let Some(overview) = present(category, client.currency(league, category))? else {
            continue;
        };
        some_category = true;
        let Some(price) = overview.find(&header.name).cloned() else {
            continue;
        };
        let rates = client.currency(league, "Currency")?;
        let count = stack.unwrap_or(1);
        let headline = format_value(price.value * f64::from(count), &rates);
        let each = if count > 1 {
            format!(
                "stack of {count}, {} each, ",
                format_value(price.value, &rates)
            )
        } else {
            String::new()
        };
        let line = PriceLine::known(&headline, &format!("{each}poe.ninja, {league}"));
        return Ok(Some(line.worth(price.value * f64::from(count), &rates)));
    }
    known_league(some_category, league)
}

/// Not listed; an error when poe.ninja has nothing at all on the league.
fn known_league(some_category: bool, league: &str) -> Result<Option<PriceLine>> {
    if !some_category {
        bail!("poe.ninja has no price for the league {league}: choose another one in Settings");
    }
    Ok(None)
}

fn unique_price<T: Transport>(
    client: &mut NinjaClient<T>,
    league: &str,
    header: &ItemHeader,
) -> Result<Option<PriceLine>> {
    let class = header.item_class.as_deref().unwrap_or_default();
    let base = header.base_type.as_deref().map(without_superior);
    let mut some_category = false;
    for category in likely_first(UNIQUE_CATEGORIES, hint(&UNIQUE_HINTS, |word| word == class)) {
        let Some(overview) = present(category, client.items(league, category))? else {
            continue;
        };
        some_category = true;
        let named: Vec<&ItemPrice> = overview
            .items
            .iter()
            .filter(|item| item.name.eq_ignore_ascii_case(&header.name))
            .collect();
        // The same unique can exist on several bases; prefer the copied one.
        let same_base: Vec<&ItemPrice> = named
            .iter()
            .copied()
            .filter(|item| Some(item.base_type.as_str()) == base)
            .collect();
        let found = if same_base.is_empty() {
            named
        } else {
            same_base
        };
        let Some(first) = found.first() else { continue };
        let low = found.iter().map(|i| i.value).fold(first.value, f64::min);
        let high = found.iter().map(|i| i.value).fold(first.value, f64::max);
        let listings: u64 = found.iter().filter_map(|i| i.listing_count).sum();
        let rates = client.currency(league, "Currency")?;
        let lowest = low;
        let (low, high) = (format_value(low, &rates), format_value(high, &rates));
        let headline = if low == high {
            low
        } else {
            format!("{low} to {high}, depending on the version")
        };
        let line = PriceLine::known(
            &headline,
            &format!("{listings} listings, poe.ninja, {league}"),
        );
        return Ok(Some(line.worth(lowest, &rates)));
    }
    known_league(some_category, league)
}

/// The base of an item of quality.
pub(crate) fn without_superior(base: &str) -> &str {
    base.strip_prefix("Superior ").unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use poe2_advisor::parse_item_header;

    use super::*;

    const CURRENCY: &str = include_str!("../../poe2-market/tests/fixtures/currency.json");
    const UNIQUES: &str = include_str!("../../poe2-market/tests/fixtures/unique_accessories.json");
    const RUNES: &str = r#"{"core":{"primary":"divine"},"items":[{"id":"r","name":"Body Rune"}],
        "lines":[{"id":"r","primaryValue":0.03242}]}"#;

    /// Answers known categories, 404 for the others, and records what was asked.
    #[derive(Clone, Default)]
    struct Categories {
        known: Vec<(&'static str, String)>,
        asked: Rc<RefCell<Vec<String>>>,
    }

    impl Transport for Categories {
        fn get(
            &self,
            url: &str,
            _: Option<&str>,
        ) -> Result<poe2_market::HttpResponse, MarketError> {
            let category = url.rsplit("type=").next().unwrap_or_default().to_owned();
            let body = self.known.iter().find(|(name, _)| *name == category);
            self.asked.borrow_mut().push(category.clone());
            Ok(poe2_market::HttpResponse {
                status: if body.is_some() { 200 } else { 404 },
                etag: None,
                body: body.map(|(_, b)| b.clone()).unwrap_or_default(),
            })
        }
    }

    fn market(known: &[(&'static str, &str)]) -> Categories {
        Categories {
            known: known.iter().map(|(n, b)| (*n, (*b).to_owned())).collect(),
            asked: Rc::default(),
        }
    }

    fn header(text: &str) -> ItemHeader {
        parse_item_header(text).expect("header")
    }

    #[test]
    fn a_stack_of_currency_shows_its_total_and_unit_price() {
        let market = market(&[("Currency", CURRENCY)]);
        let mut client = NinjaClient::new(market.clone());
        let divine = header("Item Class: Stackable Currency\nRarity: Currency\nDivine Orb");

        let line = reference_price(&mut client, "L", &divine, Some(3))
            .expect("lookup")
            .expect("listed");

        assert_eq!(line.headline, "3.0 divine");
        assert_eq!(line.detail, "stack of 3, 1.0 divine each, poe.ninja, L");
        assert_eq!(
            *market.asked.borrow(),
            ["Currency"],
            "one request is enough"
        );
    }

    #[test]
    fn a_rune_is_found_in_its_category_first_and_shown_in_exalted() {
        let market = market(&[("Currency", CURRENCY), ("Runes", RUNES)]);
        let mut client = NinjaClient::new(market.clone());

        let line = reference_price(
            &mut client,
            "L",
            &header("Rarity: Currency\nBody Rune"),
            None,
        )
        .expect("lookup")
        .expect("listed");

        assert_eq!(line.headline, "10 exalted");
        assert_eq!(*market.asked.borrow(), ["Runes", "Currency"]);
    }

    #[test]
    fn a_unique_is_searched_from_its_item_class() {
        let market = market(&[("Currency", CURRENCY), ("UniqueAccessories", UNIQUES)]);
        let mut client = NinjaClient::new(market.clone());
        let belt = header("Item Class: Belts\nRarity: Unique\nMageblood\nUtility Belt\n--------");

        let line = reference_price(&mut client, "L", &belt, None)
            .expect("lookup")
            .expect("listed");

        assert!(line.headline.ends_with("divine"), "{line:?}");
        assert!(line.detail.contains("listings"), "{line:?}");
        assert_eq!(*market.asked.borrow(), ["UniqueAccessories", "Currency"]);
    }

    #[test]
    fn versions_of_a_unique_at_different_prices_give_a_range() {
        let versions = r#"{"core":{"primary":"divine"},"lines":[
            {"name":"Twin","baseType":"Ruby","primaryValue":2,"listingCount":3},
            {"name":"Twin","baseType":"Ruby","primaryValue":40,"listingCount":1},
            {"name":"Twin","baseType":"Emerald","primaryValue":900,"listingCount":1}]}"#;
        let mut client = NinjaClient::new(market(&[
            ("Currency", CURRENCY),
            ("UniqueJewels", versions),
        ]));

        let line = reference_price(
            &mut client,
            "L",
            &header("Item Class: Jewels\nRarity: Unique\nTwin\nRuby"),
            None,
        )
        .expect("lookup")
        .expect("listed");

        assert_eq!(
            line.headline,
            "2.0 divine to 40 divine, depending on the version"
        );
        assert!(line.detail.starts_with("4 listings"), "{line:?}");
    }

    #[test]
    fn an_unlisted_item_is_none_and_a_cut_gem_costs_one_request() {
        let market = market(&[("Currency", CURRENCY)]);
        let mut client = NinjaClient::new(market.clone());

        let gem = reference_price(&mut client, "L", &header("Rarity: Gem\nSpark"), None);
        assert_eq!(gem.expect("lookup"), None);
        assert_eq!(market.asked.borrow().len(), 1);

        let scroll = reference_price(&mut client, "L", &header("Rarity: Currency\nNope"), None);
        assert_eq!(scroll.expect("lookup"), None);

        let gone = self::market(&[]);
        for text in ["Rarity: Currency\nChaos Orb", "Rarity: Unique\nA\nB"] {
            let mut client = NinjaClient::new(gone.clone());
            let error = reference_price(&mut client, "Gone", &header(text), None);
            assert!(error.is_err_and(|error| error.to_string().contains("Gone")));
        }
    }

    #[test]
    fn only_named_items_have_a_reference_price() {
        assert!(has_reference_price(&header("Rarity: Unique\nA\nB")));
        assert!(has_reference_price(&header("Rarity: Currency\nChaos Orb")));
        assert!(!has_reference_price(&header(
            "Rarity: Unique\nSapphire Ring"
        )));
        assert!(!has_reference_price(&header("Rarity: Rare\nA\nB")));
    }

    #[test]
    fn a_price_is_in_divine_orbs_from_one_up_whatever_the_league_counts_in() {
        let rates = |primary: &str, divine: f64, exalted: f64| {
            poe2_market::parse_currency_overview(&format!(
                r#"{{"core":{{"primary":"{primary}"}},"items":[{{"id":"divine","name":"Divine Orb"}},{{"id":"exalted","name":"Exalted Orb"}}],
                "lines":[{{"id":"divine","primaryValue":{divine}}},{{"id":"exalted","primaryValue":{exalted}}}]}}"#
            ))
            .expect("rates")
        };
        let (in_divine, in_exalted) = (rates("divine", 1.0, 0.05), rates("exalted", 20.0, 1.0));

        assert_eq!(format_value(44.0, &in_divine), "44 divine");
        assert_eq!(format_value(880.0, &in_exalted), "44 divine");
        assert_eq!(format_value(0.2, &in_divine), "4.0 exalted");
        assert_eq!(format_value(4.0, &in_exalted), "4.0 exalted");
        assert_eq!(format_value(0.5, &in_exalted), "0.50 exalted");
    }

    /// Fake transport: one response per requested category (`type=`).
    struct ByCategory(Vec<(&'static str, u16, &'static str)>);

    impl Transport for ByCategory {
        fn get(
            &self,
            url: &str,
            _if_none_match: Option<&str>,
        ) -> Result<poe2_market::HttpResponse, MarketError> {
            let (_, status, body) = self
                .0
                .iter()
                .find(|(category, _, _)| url.ends_with(&format!("type={category}")))
                .expect("category not expected by the test");
            Ok(poe2_market::HttpResponse {
                status: *status,
                etag: None,
                body: (*body).to_owned(),
            })
        }
    }

    #[test]
    fn find_price_skips_a_missing_category_and_finds_the_item_in_the_next() {
        let uniques = include_str!("../../poe2-market/tests/fixtures/unique_accessories.json");
        let mut table: Vec<_> = UNIQUE_CATEGORIES
            .iter()
            .map(|c| (*c, 404_u16, ""))
            .collect();
        table
            .iter_mut()
            .find(|(c, _, _)| *c == "UniqueAccessories")
            .expect("category")
            .1 = 200;
        table
            .iter_mut()
            .find(|(c, _, _)| *c == "UniqueAccessories")
            .expect("category")
            .2 = uniques;
        let mut client = NinjaClient::new(ByCategory(table));

        let (item, unit) = find_price(&mut client, "Standard", "Mageblood").expect("found");

        assert_eq!(item.name, "Mageblood");
        assert_eq!(unit, "divine");
    }

    #[test]
    fn find_price_fails_clearly_on_an_error_other_than_404() {
        let table = UNIQUE_CATEGORIES
            .iter()
            .map(|c| (*c, 503_u16, ""))
            .collect();
        let mut client = NinjaClient::new(ByCategory(table));

        let error = find_price(&mut client, "Standard", "Mageblood").expect_err("503");

        assert!(format!("{error:#}").contains("503"), "{error:#}");
    }
}
