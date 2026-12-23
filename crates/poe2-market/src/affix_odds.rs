//! How often each affix comes, as estimated by the community and published by PoE2DB.
//!
//! The game does not publish these numbers. PoE2DB shares its content for non-commercial use
//! only: nothing of it is kept in this repository or shipped with the app. Each player's app
//! reads the page of the item it needs, once a week, when the player has asked for it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{MarketError, Transport};

const SOURCE: &str = "https://poe2db.tw/us/";
/// Largest page accepted (about 0.7 MB on 2026-12-23).
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
/// What comes before the data in the page.
const MARKER: &str = "new ModsView(";

/// One affix of a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AffixWeight {
    /// Name of the affix (`of the Lynx`).
    pub name: String,
    /// Prefix, or suffix.
    pub prefix: bool,
    /// Item level it asks for: with the name and the side, it tells the affix apart.
    pub level: u32,
    /// How often it comes, compared with the others; `None`: nobody has measured it.
    pub weight: Option<u32>,
}

/// Name of the page about items of this class; `None` for those without one.
/// `kind` and `attributes` as PoB2 gives them (`Body Armour`, `str_int`).
#[must_use]
pub fn affix_page(kind: &str, attributes: &str) -> Option<String> {
    let plural = match kind {
        "Body Armour" => "Body_Armours",
        "Helmet" => "Helmets",
        "Gloves" => "Gloves",
        "Boots" => "Boots",
        "Shield" => {
            return Some(
                match attributes {
                    "str" => "Tower_Shields",
                    "dex" => "Bucklers",
                    "str_dex" => "Targes",
                    "str_int" => "Crest_Shields",
                    _ => return None,
                }
                .to_owned(),
            );
        }
        other => {
            return Some(
                match other {
                    "Amulet" => "Amulets",
                    "Belt" => "Belts",
                    "Bow" => "Bows",
                    "Claw" => "Claws",
                    "Crossbow" => "Crossbows",
                    "Dagger" => "Daggers",
                    "Flail" => "Flails",
                    "Focus" => "Foci",
                    "One Hand Axe" => "One_Hand_Axes",
                    "One Hand Mace" => "One_Hand_Maces",
                    "One Hand Sword" => "One_Hand_Swords",
                    "Quiver" => "Quivers",
                    "Ring" => "Rings",
                    "Sceptre" => "Sceptres",
                    "Spear" => "Spears",
                    "Staff" => "Staves",
                    "Talisman" => "Talismans",
                    "Trap" => "Traps",
                    "Two Hand Axe" => "Two_Hand_Axes",
                    "Two Hand Mace" => "Two_Hand_Maces",
                    "Two Hand Sword" => "Two_Hand_Swords",
                    "Wand" => "Wands",
                    "Warstaff" => "Quarterstaves",
                    _ => return None,
                }
                .to_owned(),
            );
        }
    };
    (!attributes.is_empty()).then(|| format!("{plural}_{attributes}"))
}

/// Downloads the affixes of `page` (see [`affix_page`]).
///
/// # Errors
///
/// Network failure, or a page that no longer has the expected shape.
pub fn fetch_affix_weights<T: Transport>(
    transport: &T,
    page: &str,
) -> Result<Vec<AffixWeight>, MarketError> {
    let url = format!("{SOURCE}{page}");
    let response = transport.get_capped(&url, MAX_PAGE_BYTES)?;
    if response.status != 200 {
        return Err(MarketError::Http {
            url,
            reason: format!("status {}", response.status),
        });
    }
    let affixes = parse_affix_weights(&response.body);
    if affixes.is_empty() {
        return Err(MarketError::InvalidData(format!(
            "no affix found on {url}: the page may have changed"
        )));
    }
    Ok(affixes)
}

/// Affixes of a page; empty when it has none.
#[must_use]
pub fn parse_affix_weights(page: &str) -> Vec<AffixWeight> {
    let Some(start) = page.find(MARKER) else {
        return Vec::new();
    };
    // The data is one JSON value in the middle of a script: read it and leave the rest.
    let mut values =
        serde_json::Deserializer::from_str(&page[start + MARKER.len()..]).into_iter::<Value>();
    let Some(Ok(data)) = values.next() else {
        return Vec::new();
    };
    data["normal"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some(AffixWeight {
                name: entry["Name"].as_str()?.to_owned(),
                prefix: match number(&entry["ModGenerationTypeID"])? {
                    1 => true,
                    2 => false,
                    _ => return None,
                },
                level: number(&entry["Level"])?,
                // The game's own files only say 1, "can come": such a 1 is not a measure.
                weight: number(&entry["DropChance"]).filter(|weight| *weight > 1),
            })
        })
        .collect()
}

/// The page writes numbers either way, `5` or `"5"`.
fn number(value: &Value) -> Option<u32> {
    match value {
        Value::String(text) => text.parse().ok(),
        other => other.as_u64().and_then(|n| u32::try_from(n).ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HttpResponse;

    // Invented values, in the shape of the real page.
    const PAGE: &str = r#"<script>$(function(){new ModsView({"baseitem":{"href":"Rings"},"normal":[
        {"Name":"Tested","Level":"8","ModGenerationTypeID":"1","DropChance":"300","str":"<b>x</b>"},
        {"Name":"of Tests","Level":"20","ModGenerationTypeID":"2","DropChance":1,"str":"y"},
        {"Name":"Odd","Level":"1","ModGenerationTypeID":"5","DropChance":"9","str":"z"}]});});</script>"#;

    struct Page(u16, &'static str);

    impl Transport for Page {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            unreachable!("pages are read with a size limit")
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            assert_eq!(url, "https://poe2db.tw/us/Rings");
            Ok(HttpResponse {
                status: self.0,
                etag: None,
                body: self.1.to_owned(),
            })
        }
    }

    #[test]
    fn a_page_gives_the_weights_and_says_which_are_not_measured() {
        let read = fetch_affix_weights(&Page(200, PAGE), "Rings").expect("page");
        assert_eq!(read.len(), 2);
        assert_eq!(
            read[0],
            AffixWeight {
                name: "Tested".to_owned(),
                prefix: true,
                level: 8,
                weight: Some(300)
            }
        );
        assert_eq!((read[1].prefix, read[1].weight), (false, None));
    }

    #[test]
    fn a_changed_or_missing_page_is_an_error() {
        assert!(fetch_affix_weights(&Page(200, "<html></html>"), "Rings").is_err());
        assert!(fetch_affix_weights(&Page(200, "new ModsView({oops"), "Rings").is_err());
        assert!(fetch_affix_weights(&Page(404, ""), "Rings").is_err());
    }

    #[test]
    fn each_class_has_its_page() {
        let page = |kind, attributes| affix_page(kind, attributes);
        assert_eq!(page("Gloves", "int").as_deref(), Some("Gloves_int"));
        assert_eq!(
            page("Body Armour", "str_dex").as_deref(),
            Some("Body_Armours_str_dex")
        );
        assert_eq!(page("Shield", "dex").as_deref(), Some("Bucklers"));
        assert_eq!(page("Warstaff", "").as_deref(), Some("Quarterstaves"));
        assert_eq!(page("Jewel", ""), None);
        assert_eq!(page("Gloves", ""), None);
    }
}
