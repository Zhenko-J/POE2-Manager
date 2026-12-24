//! Reading of the poe.ninja JSON responses.
//!
//! "Parse, don't validate": the JSON is converted into domain types at
//! the boundary; unknown fields are ignored (the API may grow),
//! absurd values (negative, non-finite) are refused.

use serde::Deserialize;

use crate::{
    MarketError,
    model::{CurrencyOverview, CurrencyPrice, ItemOverview, ItemPrice, League},
};

#[derive(Deserialize)]
struct LeagueDto {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct CoreDto {
    primary: String,
}

#[derive(Deserialize)]
struct CurrencyDto {
    core: Option<CoreDto>,
    #[serde(default)]
    items: Vec<CurrencyMetaDto>,
    lines: Vec<CurrencyLineDto>,
}

#[derive(Deserialize)]
struct CurrencyMetaDto {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct CurrencyLineDto {
    id: String,
    #[serde(rename = "primaryValue")]
    primary_value: f64,
    #[serde(rename = "volumePrimaryValue", default)]
    volume: f64,
}

#[derive(Deserialize)]
struct ItemsDto {
    core: Option<CoreDto>,
    lines: Vec<ItemLineDto>,
}

#[derive(Deserialize)]
struct ItemLineDto {
    name: String,
    #[serde(rename = "baseType", default)]
    base_type: String,
    #[serde(rename = "primaryValue")]
    primary_value: f64,
    #[serde(rename = "listingCount", default)]
    listing_count: Option<u64>,
}

fn parse<'a, T: Deserialize<'a>>(what: &'static str, json: &'a str) -> Result<T, MarketError> {
    serde_json::from_str(json).map_err(|source| MarketError::Parse { what, source })
}

/// The currency of the values. A category with nothing for sale comes as `{"lines":[]}`, without it.
fn primary(what: &str, core: Option<CoreDto>, empty: bool) -> Result<String, MarketError> {
    match core {
        Some(core) => Ok(core.primary),
        None if empty => Ok(String::new()),
        None => Err(MarketError::InvalidData(format!(
            "{what} without the currency of their prices"
        ))),
    }
}

fn check_value(what: &str, value: f64) -> Result<f64, MarketError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(MarketError::InvalidData(format!(
            "invalid value for \"{what}\": {value}"
        )))
    }
}

/// Reads the list of leagues (`/poe2/api/economy/leagues`).
///
/// # Errors
///
/// [`MarketError::Parse`] if the JSON does not have the expected shape.
pub fn parse_leagues(json: &str) -> Result<Vec<League>, MarketError> {
    let leagues: Vec<LeagueDto> = parse("leagues", json)?;
    Ok(leagues
        .into_iter()
        .map(|l| League {
            id: l.id,
            name: l.name,
        })
        .collect())
}

/// Reads a currency overview (`exchange/current/overview`).
///
/// A currency missing from the names list keeps its identifier as its name.
///
/// # Errors
///
/// - [`MarketError::Parse`] if the JSON does not have the expected shape;
/// - [`MarketError::InvalidData`] if a price is negative or non-finite.
pub fn parse_currency_overview(json: &str) -> Result<CurrencyOverview, MarketError> {
    let dto: CurrencyDto = parse("currencies", json)?;
    let names: std::collections::HashMap<&str, &str> = dto
        .items
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str()))
        .collect();
    let prices = dto
        .lines
        .iter()
        .map(|line| {
            Ok(CurrencyPrice {
                id: line.id.clone(),
                name: names
                    .get(line.id.as_str())
                    .map_or_else(|| line.id.clone(), |n| (*n).to_owned()),
                value: check_value(&line.id, line.primary_value)?,
                // The volume is secondary: an absurd value must not
                // invalidate all the prices.
                volume: if line.volume.is_finite() && line.volume >= 0.0 {
                    line.volume
                } else {
                    0.0
                },
            })
        })
        .collect::<Result<Vec<_>, MarketError>>()?;
    let primary = primary("currencies", dto.core, prices.is_empty())?;
    Ok(CurrencyOverview::new(primary, prices))
}

/// Reads an item overview (`stash/current/item/overview`).
///
/// # Errors
///
/// - [`MarketError::Parse`] if the JSON does not have the expected shape;
/// - [`MarketError::InvalidData`] if a price is negative or non-finite.
pub fn parse_item_overview(json: &str) -> Result<ItemOverview, MarketError> {
    let dto: ItemsDto = parse("items", json)?;
    let items = dto
        .lines
        .into_iter()
        .map(|line| {
            Ok(ItemPrice {
                value: check_value(&line.name, line.primary_value)?,
                name: line.name,
                base_type: line.base_type,
                listing_count: line.listing_count,
            })
        })
        .collect::<Result<Vec<_>, MarketError>>()?;
    Ok(ItemOverview {
        primary: primary("items", dto.core, items.is_empty())?,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAGUES: &str = include_str!("../tests/fixtures/leagues.json");
    const CURRENCY: &str = include_str!("../tests/fixtures/currency.json");
    const UNIQUES: &str = include_str!("../tests/fixtures/unique_accessories.json");

    #[test]
    fn reads_the_leagues_and_the_first_is_the_current_one() {
        let leagues = parse_leagues(LEAGUES).expect("leagues");

        assert_eq!(leagues.len(), 6);
        assert_eq!(leagues[0].id, "Conquerors of Wraeclast");
        assert_eq!(leagues[2].id, "Standard");
    }

    #[test]
    fn reads_the_currencies_with_their_names() {
        let overview = parse_currency_overview(CURRENCY).expect("currencies");

        assert_eq!(overview.primary, "divine");
        assert_eq!(overview.price("divine").expect("divine").name, "Divine Orb");
        assert_eq!(overview.price("divine").expect("divine").value, 1.0);
        assert!(overview.price("exalted").expect("exalted").value < 0.01);
        assert!(overview.prices().count() > 40);
    }

    #[test]
    fn converts_a_divine_into_exalted_at_the_recorded_rate() {
        let overview = parse_currency_overview(CURRENCY).expect("currencies");
        let exalted = overview
            .convert(1.0, "divine", "exalted")
            .expect("conversion");

        // Fixture of 2026-12-20: 1 divine = 1 / 0.003242 ≈ 308.4 exalted.
        assert!((exalted - 308.4).abs() < 0.5, "got {exalted}");
        let round_trip = overview
            .convert(exalted, "exalted", "divine")
            .expect("way back");
        assert!((round_trip - 1.0).abs() < 1e-9);
    }

    #[test]
    fn refuses_an_unknown_currency_and_a_zero_price() {
        let overview = parse_currency_overview(CURRENCY).expect("currencies");

        assert!(matches!(
            overview.convert(1.0, "divine", "unknown"),
            Err(MarketError::UnknownCurrency(id)) if id == "unknown"
        ));

        let json = r#"{"core":{"primary":"divine"},"items":[],
            "lines":[{"id":"divine","primaryValue":1},{"id":"zero","primaryValue":0}]}"#;
        let zero = parse_currency_overview(json).expect("currencies");
        assert!(matches!(
            zero.convert(1.0, "divine", "zero"),
            Err(MarketError::InvalidData(_))
        ));
    }

    #[test]
    fn refuses_a_negative_price_and_badly_shaped_json() {
        let negative = r#"{"core":{"primary":"divine"},"items":[],
            "lines":[{"id":"x","primaryValue":-1}]}"#;

        assert!(matches!(
            parse_currency_overview(negative),
            Err(MarketError::InvalidData(_))
        ));
        assert!(matches!(
            parse_currency_overview("{}"),
            Err(MarketError::Parse {
                what: "currencies",
                ..
            })
        ));
    }

    #[test]
    fn a_category_with_nothing_for_sale_is_empty_not_unreadable() {
        let empty = r#"{"lines":[]}"#;

        assert!(parse_item_overview(empty).expect("items").items.is_empty());
        let currencies = parse_currency_overview(empty).expect("currencies");
        assert_eq!(currencies.prices().count(), 0);
        assert!(matches!(
            parse_item_overview(r#"{"lines":[{"name":"x","primaryValue":1}]}"#),
            Err(MarketError::InvalidData(_))
        ));
    }

    #[test]
    fn reads_the_uniques_and_finds_an_item_ignoring_case() {
        let overview = parse_item_overview(UNIQUES).expect("items");
        let mageblood = overview.find("mageblood").expect("Mageblood");

        assert_eq!(overview.primary, "divine");
        assert_eq!(overview.items.len(), 5);
        assert_eq!(mageblood.base_type, "Utility Belt");
        assert!(mageblood.value > 100.0);
        assert!(mageblood.listing_count.is_some());
        assert!(overview.find("does not exist").is_none());
    }
}
