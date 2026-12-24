//! Prices of what a picture of the game shows: an item is known by its picture and by the
//! number written on it, nothing else (ADR-0015).

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use poe2_market::{NinjaClient, Transport};

use crate::market::{
    DEAR_CURRENCY, EXCHANGE_CATEGORIES, PriceLine, SMALL_CURRENCY, UNIQUE_CATEGORIES, amount,
    present,
};

/// Beyond this ratio, two prices of the same picture are worth telling apart.
const SAME: f64 = 1.15;

/// Prices, in exalted orbs, between which one item is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// The least it is worth.
    pub low: f64,
    /// The most.
    pub high: f64,
}

impl Span {
    /// Of two possible items.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    /// Whether both ends say the same to a player.
    #[must_use]
    pub fn is_exact(self) -> bool {
        self.high <= self.low * SAME
    }
}

/// What one name is worth.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedPrice {
    /// Name of the currency, or of the unique.
    pub name: String,
    /// A unique with several versions has several prices.
    pub span: Span,
    /// The rolls of a unique change its price.
    pub unique: bool,
}

/// Every price of a league.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenPrices {
    /// One for each name.
    pub items: Vec<NamedPrice>,
    /// Exalted orbs for one unit of the dear currency.
    pub large: f64,
    /// Name of that currency.
    large_name: String,
}

/// Prices of everything poe.ninja lists.
///
/// # Errors
///
/// Network failure, or no exchange rate between the currencies.
pub fn screen_prices<T: Transport>(
    client: &mut NinjaClient<T>,
    league: &str,
) -> Result<ScreenPrices> {
    let rates = client.currency(league, "Currency")?;
    let rate = rates
        .convert(1.0, &rates.primary, SMALL_CURRENCY)
        .context("poe.ninja gives no rate for the Exalted Orb")?;
    // Not always the currency of the values: the Standard league counts in exalted orbs.
    let (large, large_name) = match rates.convert(1.0, DEAR_CURRENCY, SMALL_CURRENCY) {
        Ok(divine) => (divine, DEAR_CURRENCY.to_owned()),
        Err(_) => (rate, rates.primary.clone()),
    };
    let mut items: BTreeMap<String, NamedPrice> = BTreeMap::new();
    let mut add = |name: String, value: f64, unique: bool| {
        let value = value * rate;
        let span = Span {
            low: value,
            high: value,
        };
        items
            .entry(name.clone())
            .and_modify(|known| known.span = known.span.or(span))
            .or_insert(NamedPrice { name, span, unique });
    };
    for category in EXCHANGE_CATEGORIES {
        if let Some(overview) = present(category, client.currency(league, category))? {
            for price in overview.prices() {
                add(price.name.clone(), price.value, false);
            }
        }
    }
    for category in UNIQUE_CATEGORIES {
        let overview = present(category, client.items(league, category))?;
        for item in overview.map(|overview| overview.items).unwrap_or_default() {
            add(item.name, item.value, true);
        }
    }
    Ok(ScreenPrices {
        items: items.into_values().collect(),
        large,
        large_name,
    })
}

/// The better versions of an orb have its picture, with II or III written on it.
const VERSIONS: [&str; 2] = ["Greater ", "Perfect "];

/// The names of `group`, which share a picture, that `version` leaves possible.
#[must_use]
pub fn of_version<'a>(group: &[&'a NamedPrice], version: u8) -> Vec<&'a NamedPrice> {
    let wanted = usize::from(version).checked_sub(2);
    let prefix = |name: &str| VERSIONS.iter().position(|one| name.starts_with(one));
    // Where no name of the group is a better version, the strokes mean something else.
    if group.iter().all(|one| prefix(&one.name).is_none()) {
        return group.to_vec();
    }
    let kept: Vec<_> = group
        .iter()
        .copied()
        .filter(|one| prefix(&one.name) == wanted)
        .collect();
    if kept.is_empty() {
        group.to_vec()
    } else {
        kept
    }
}

/// The span of a group of possible names.
#[must_use]
pub fn span_of(group: &[&NamedPrice]) -> Option<Span> {
    group.iter().map(|one| one.span).reduce(Span::or)
}

impl ScreenPrices {
    /// The price of the item called `name`.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<&NamedPrice> {
        self.items.iter().find(|item| item.name == name)
    }

    /// A price in the words of an item checked with the key.
    #[must_use]
    pub fn line(&self, exalted: f64, detail: &str) -> PriceLine {
        let large = exalted / self.large;
        let headline = if self.large > 1.0 && large >= 1.0 {
            format!("{} {}", amount(large), self.large_name)
        } else {
            format!("{} {SMALL_CURRENCY}", amount(exalted))
        };
        PriceLine {
            exalted: Some(exalted),
            divine: (self.large_name == DEAR_CURRENCY).then_some(large),
            ..PriceLine::known(&headline, detail)
        }
    }

    /// `3.2 div`, `14 ex`: short enough to be written on an item.
    #[must_use]
    pub fn short(&self, exalted: f64) -> String {
        let number = |value: f64| {
            if value >= 9.95 {
                format!("{value:.0}")
            } else if value >= 0.095 {
                format!("{value:.1}")
            } else {
                format!("{value:.2}")
            }
        };
        if exalted < 0.005 {
            "< 0.01 ex".to_owned()
        } else if self.large > 1.0 && exalted >= self.large {
            let unit: String = self.large_name.chars().take(3).collect();
            format!("{} {unit}", number(exalted / self.large))
        } else {
            format!("{} ex", number(exalted))
        }
    }

    /// The same for a span, `1.5–11 ex`: `~` when the player has to look at the item.
    #[must_use]
    pub fn short_span(&self, span: Span, count: f64, rolls: bool) -> String {
        let (low, high) = (span.low * count, span.high * count);
        if !span.is_exact() {
            let (low, high) = (self.short(low), self.short(high));
            // The currency once, when it is the same.
            let unit = high.rsplit_once(' ').map_or("", |(_, unit)| unit);
            let low = low.strip_suffix(unit).map_or(low.as_str(), str::trim_end);
            return format!("{low}–{high}");
        }
        let sign = if rolls { "~" } else { "" };
        format!("{sign}{}", self.short(low))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, value: f64) -> NamedPrice {
        NamedPrice {
            name: name.to_owned(),
            span: Span {
                low: value,
                high: value,
            },
            unique: false,
        }
    }

    fn prices() -> ScreenPrices {
        ScreenPrices {
            items: Vec::new(),
            large: 200.0,
            large_name: "divine".to_owned(),
        }
    }

    #[test]
    fn a_price_is_short_and_in_the_currency_players_think_in() {
        let prices = prices();
        for (value, text) in [
            (0.001, "< 0.01 ex"),
            (0.02, "0.02 ex"),
            (0.5, "0.5 ex"),
            (14.4, "14 ex"),
            (199.0, "199 ex"),
            (640.0, "3.2 div"),
            (4000.0, "20 div"),
        ] {
            assert_eq!(prices.short(value), text);
        }
    }

    /// The same prices for every category: `currency` is what poe.ninja counts in.
    struct Everywhere(&'static str);

    impl Transport for Everywhere {
        fn get(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> Result<poe2_market::HttpResponse, poe2_market::MarketError> {
            Ok(poe2_market::HttpResponse {
                status: 200,
                etag: None,
                body: self.0.to_owned(),
            })
        }
    }

    #[test]
    fn a_large_price_is_in_divine_orbs_whatever_the_league_counts_in() {
        let in_divine = r#"{"core":{"primary":"divine"},"items":[
            {"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"},{"id":"chaos","name":"Chaos Orb"}],
            "lines":[{"id":"divine","name":"Divine Orb","primaryValue":1.0},{"id":"exalted","name":"Exalted Orb","primaryValue":0.05},
                {"id":"chaos","name":"Chaos Orb","primaryValue":0.2}]}"#;
        let in_exalted = r#"{"core":{"primary":"exalted"},"items":[
            {"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"},{"id":"chaos","name":"Chaos Orb"}],
            "lines":[{"id":"divine","name":"Divine Orb","primaryValue":20.0},{"id":"exalted","name":"Exalted Orb","primaryValue":1.0},
                {"id":"chaos","name":"Chaos Orb","primaryValue":4.0}]}"#;
        for answers in [in_divine, in_exalted] {
            let mut client = NinjaClient::new(Everywhere(answers));
            let prices = screen_prices(&mut client, "L").expect("prices");
            let chaos = prices.named("Chaos Orb").expect("chaos").span;

            assert!((chaos.low - 4.0).abs() < 1e-9 && chaos.is_exact());
            assert!((prices.large - 20.0).abs() < 1e-9);
            assert_eq!(prices.short(chaos.low * 220.0), "44 div");
            let line = prices.line(chaos.low * 220.0, "");
            assert_eq!(line.headline, "44 divine");
            assert!((line.divine.expect("divine") - 44.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_price_is_also_said_in_words() {
        let prices = prices();
        let line = prices.line(640.0, "poe.ninja");
        assert_eq!(line.headline, "3.2 divine");
        assert_eq!((line.exalted, line.divine), (Some(640.0), Some(3.2)));
        assert_eq!(prices.line(14.4, "").headline, "14 exalted");
    }

    #[test]
    fn the_strokes_tell_the_versions_of_an_orb_apart() {
        let group = [
            named("Chaos Orb", 1.0),
            named("Greater Chaos Orb", 5.0),
            named("Perfect Chaos Orb", 90.0),
        ];
        let group: Vec<&NamedPrice> = group.iter().collect();

        for (version, name) in [
            (1, "Chaos Orb"),
            (2, "Greater Chaos Orb"),
            (3, "Perfect Chaos Orb"),
        ] {
            let kept = of_version(&group, version);
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].name, name);
        }
    }

    #[test]
    fn names_nothing_tells_apart_give_a_span() {
        let group = [
            named("Uncut Skill Gem (Level 1)", 0.1),
            named("Uncut Skill Gem (Level 19)", 40.0),
        ];
        let group: Vec<&NamedPrice> = group.iter().collect();

        let kept = of_version(&group, 3);
        let span = span_of(&kept).expect("span");

        assert!(!span.is_exact());
        assert_eq!(prices().short_span(span, 1.0, false), "0.1–40 ex");
        assert_eq!(prices().short_span(span, 10.0, false), "1.0 ex–2.0 div");
        assert_eq!(span_of(&[]), None);
    }

    #[test]
    fn a_unique_is_only_about_this_price() {
        let one = named("Doom Loop", 3.0).span;
        assert_eq!(prices().short_span(one, 1.0, true), "~3.0 ex");
        assert_eq!(prices().short_span(one, 10.0, false), "30 ex");
    }
}
