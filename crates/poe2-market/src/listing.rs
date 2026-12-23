//! One listing of the trade site: the item for sale and its price. The seller is never read.

use serde::Deserialize;

use crate::trade::AskingPrice;

/// An item for sale. Everything is written by the site, in English.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    /// Id of the listing.
    pub id: String,
    /// Price; `None`: the seller gave none.
    pub price: Option<AskingPrice>,
    /// When it was listed (ISO 8601).
    pub listed: Option<String>,
    /// Name of a rare or unique item; empty for a magic one.
    pub name: String,
    /// Type line: the base, with the affix names of a magic item.
    pub type_line: String,
    /// Rarity (`Magic`, `Rare`…).
    pub rarity: String,
    /// Item level.
    pub item_level: Option<u32>,
    /// Quality, in percent.
    pub quality: Option<u32>,
    /// Number of sockets for runes.
    pub sockets: usize,
    /// Nothing can change it any more.
    pub corrupted: bool,
    /// Its mods, in the order of the card.
    pub mods: Vec<ListedMod>,
    /// Total properties by filter id (`ar`, `ev`, `es`, `dps`…).
    pub properties: Vec<(String, f64)>,
}

/// Where a mod comes from: how the game marks it on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSource {
    /// Enchantment.
    Enchant,
    /// Rune in a socket.
    Rune,
    /// Implicit of the base.
    Implicit,
    /// Prefix, suffix, or mod of a unique.
    Explicit,
}

/// One mod of a listed item.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedMod {
    /// Where it comes from.
    pub source: ModSource,
    /// Text, as on the card.
    pub text: String,
    /// Trade stat id (`explicit.stat_…`).
    pub stat: Option<String>,
    /// Tiers of the affixes it adds up (`P1`, `S3`…).
    pub tiers: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct FetchDto {
    /// Read one by one: a line of a shape unknown today must not lose the others.
    result: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct LineDto {
    #[serde(default)]
    id: String,
    listing: SaleDto,
    #[serde(default)]
    item: ItemDto,
}

#[derive(Deserialize)]
struct SaleDto {
    #[serde(default)]
    price: Option<PriceDto>,
    #[serde(default)]
    indexed: Option<String>,
}

#[derive(Deserialize)]
struct PriceDto {
    #[serde(default)]
    amount: f64,
    #[serde(default)]
    currency: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ItemDto {
    name: String,
    type_line: String,
    rarity: Option<String>,
    ilvl: Option<u32>,
    corrupted: bool,
    sockets: Vec<serde_json::Value>,
    properties: Vec<PropertyDto>,
    enchant_mods: Vec<ModDto>,
    rune_mods: Vec<ModDto>,
    implicit_mods: Vec<ModDto>,
    explicit_mods: Vec<ModDto>,
    extended: ExtendedDto,
}

#[derive(Deserialize)]
struct PropertyDto {
    #[serde(default)]
    name: String,
    #[serde(default)]
    values: Vec<serde_json::Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExtendedDto {
    ar: Option<f64>,
    ev: Option<f64>,
    es: Option<f64>,
    ward: Option<f64>,
    dps: Option<f64>,
}

/// The site has written mods both ways.
#[derive(Deserialize)]
#[serde(untagged)]
enum ModDto {
    Text(String),
    Full {
        description: String,
        #[serde(default)]
        hash: Option<String>,
        #[serde(default)]
        mods: Vec<AffixDto>,
    },
}

#[derive(Deserialize)]
struct AffixDto {
    #[serde(default)]
    tier: Option<String>,
}

impl FetchDto {
    pub(crate) fn listings(self) -> Vec<Listing> {
        self.result
            .into_iter()
            .filter_map(|line| serde_json::from_value(line).ok())
            .map(listing)
            .collect()
    }
}

fn listing(line: LineDto) -> Listing {
    let LineDto { id, listing, item } = line;
    let quality = item
        .properties
        .iter()
        .find(|one| plain(&one.name).starts_with("Quality"))
        .and_then(|one| one.values.first()?.get(0)?.as_str())
        .and_then(|text| text.trim_matches(['+', '%']).parse().ok());
    let mods = [
        (ModSource::Enchant, item.enchant_mods),
        (ModSource::Rune, item.rune_mods),
        (ModSource::Implicit, item.implicit_mods),
        (ModSource::Explicit, item.explicit_mods),
    ];
    let ExtendedDto {
        ar,
        ev,
        es,
        ward,
        dps,
    } = item.extended;
    Listing {
        id,
        price: listing
            .price
            .filter(|p| p.amount.is_finite() && p.amount > 0.0 && !p.currency.is_empty())
            .map(|p| AskingPrice {
                amount: p.amount,
                currency: p.currency,
            }),
        listed: listing.indexed,
        name: plain(&item.name),
        type_line: plain(&item.type_line),
        rarity: item.rarity.unwrap_or_default(),
        item_level: item.ilvl.filter(|level| *level > 0),
        quality,
        sockets: item.sockets.len(),
        corrupted: item.corrupted,
        mods: mods
            .into_iter()
            .flat_map(|(source, list)| list.into_iter().map(move |one| listed_mod(source, one)))
            .collect(),
        properties: [
            ("ar", ar),
            ("ev", ev),
            ("es", es),
            ("ward", ward),
            ("dps", dps),
        ]
        .into_iter()
        .filter_map(|(id, value)| Some((id.to_owned(), value?)))
        .collect(),
    }
}

fn listed_mod(source: ModSource, one: ModDto) -> ListedMod {
    match one {
        ModDto::Text(text) => ListedMod {
            source,
            text: plain(&text),
            stat: None,
            tiers: Vec::new(),
        },
        ModDto::Full {
            description,
            hash,
            mods,
        } => ListedMod {
            source,
            text: plain(&description),
            stat: hash.map(|id| id.strip_prefix("stat.").unwrap_or(&id).to_owned()),
            tiers: mods.into_iter().filter_map(|affix| affix.tier).collect(),
        },
    }
}

/// Text without the site's links: `[Resistances|Cold Resistance]` reads `Cold Resistance`,
/// `[Physical]` reads `Physical`.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((link, next)) = after.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push_str(link.rsplit_once('|').map_or(link, |(_, shown)| shown));
        rest = next;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape of a real answer of 2026-12-23, with made-up items.
    const PAGE: &str = include_str!("../tests/fixtures/trade-listings.json");

    fn page() -> Vec<Listing> {
        serde_json::from_str::<FetchDto>(PAGE)
            .expect("page")
            .listings()
    }

    #[test]
    fn a_listing_gives_the_item_as_its_card_shows_it() {
        let listings = page();
        let bow = &listings[0];

        assert_eq!(listings.len(), 2, "a sold item comes as null");
        assert_eq!(
            (bow.name.as_str(), bow.rarity.as_str()),
            ("Test Song", "Rare")
        );
        assert_eq!(bow.type_line, "Warmonger Bow");
        assert_eq!((bow.item_level, bow.quality), (Some(79), Some(20)));
        assert_eq!((bow.sockets, bow.corrupted), (2, true));
        assert_eq!(bow.properties, vec![("dps".to_owned(), 309.0)]);
        assert_eq!(bow.listed.as_deref(), Some("2026-12-23T12:05:46Z"));
        let sources: Vec<_> = bow.mods.iter().map(|one| one.source).collect();
        assert_eq!(
            sources,
            [
                ModSource::Rune,
                ModSource::Implicit,
                ModSource::Explicit,
                ModSource::Explicit
            ]
        );
        let physical = &bow.mods[2];
        assert_eq!(physical.text, "133% increased Physical Damage");
        assert_eq!(physical.stat.as_deref(), Some("explicit.stat_1509134228"));
        assert_eq!(physical.tiers, ["P5", "P5"]);
    }

    #[test]
    fn mods_written_as_plain_text_are_read_too() {
        let ring = &page()[1];

        assert_eq!(ring.price, None);
        assert_eq!(ring.mods[0].text, "+21% to Cold Resistance");
        assert_eq!(ring.mods[0].stat, None);
    }

    #[test]
    fn links_are_reduced_to_the_words_shown() {
        assert_eq!(plain("+1 to [A|B c] and [D]"), "+1 to B c and D");
        assert_eq!(plain("no end [here"), "no end [here");
    }
}
