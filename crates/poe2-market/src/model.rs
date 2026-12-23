//! Market types: leagues, currency prices, item prices.
//!
//! All values are expressed in the **reference currency** of the
//! response (`primary`, the divine at the time of writing), never as a number
//! of items: this is the poe.ninja convention.

use std::collections::BTreeMap;

use crate::MarketError;

/// A PoE2 league (`id` to pass to the other requests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct League {
    /// Identifier, used in the requests.
    pub id: String,
    /// Readable name.
    pub name: String,
}

/// Price of a currency.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrencyPrice {
    /// poe.ninja identifier (`divine`, `exalted`, `chaos`…).
    pub id: String,
    /// Readable name ("Divine Orb").
    pub name: String,
    /// Value of one unit, in the reference currency.
    pub value: f64,
    /// Traded volume, in the reference currency.
    pub volume: f64,
}

/// Prices of all the currencies of a category.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrencyOverview {
    /// Reference currency (`divine`).
    pub primary: String,
    prices: BTreeMap<String, CurrencyPrice>,
}

impl CurrencyOverview {
    /// Builds an overview; reserved for the parser.
    pub(crate) fn new(primary: String, prices: Vec<CurrencyPrice>) -> Self {
        let prices = prices.into_iter().map(|p| (p.id.clone(), p)).collect();
        Self { primary, prices }
    }

    /// Price of a currency by identifier.
    #[must_use]
    pub fn price(&self, id: &str) -> Option<&CurrencyPrice> {
        self.prices.get(id)
    }

    /// All the currencies, sorted by identifier.
    pub fn prices(&self) -> impl Iterator<Item = &CurrencyPrice> {
        self.prices.values()
    }

    /// Price of a currency by exact name (case-insensitive), as written on the item.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&CurrencyPrice> {
        self.prices
            .values()
            .find(|price| price.name.eq_ignore_ascii_case(name))
    }

    /// Converts `amount` units of `from` into units of `to`.
    ///
    /// # Errors
    ///
    /// - [`MarketError::UnknownCurrency`] if one of the currencies is missing;
    /// - [`MarketError::InvalidData`] if the price of `to` is zero (division impossible).
    ///
    /// # Example
    ///
    /// ```
    /// # use poe2_market::parse_currency_overview;
    /// # fn main() -> Result<(), poe2_market::MarketError> {
    /// let json = r#"{"core":{"primary":"divine"},"items":[
    ///   {"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"}],
    ///  "lines":[{"id":"divine","primaryValue":1.0},{"id":"exalted","primaryValue":0.01}]}"#;
    /// let overview = parse_currency_overview(json)?;
    /// // 1 divine is worth 100 exalted in this example.
    /// assert_eq!(overview.convert(1.0, "divine", "exalted")?, 100.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Result<f64, MarketError> {
        let from_value = self.value_of(from)?;
        let to_value = self.value_of(to)?;
        if to_value <= 0.0 {
            return Err(MarketError::InvalidData(format!(
                "the price of \"{to}\" is zero: conversion impossible"
            )));
        }
        Ok(amount * from_value / to_value)
    }

    fn value_of(&self, id: &str) -> Result<f64, MarketError> {
        self.price(id)
            .map(|p| p.value)
            .ok_or_else(|| MarketError::UnknownCurrency(id.to_owned()))
    }
}

/// Estimated price of a unique item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemPrice {
    /// Item name ("Mageblood").
    pub name: String,
    /// Base type ("Utility Belt"), empty if absent.
    pub base_type: String,
    /// Estimated value, in the reference currency.
    pub value: f64,
    /// Number of listings behind the price, if provided.
    pub listing_count: Option<u64>,
}

/// Prices of the items of a category.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemOverview {
    /// Reference currency of the values.
    pub primary: String,
    /// Items, in the order of the response.
    pub items: Vec<ItemPrice>,
}

impl ItemOverview {
    /// Price of an item by exact name (case-insensitive).
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&ItemPrice> {
        self.items
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(name))
    }
}
