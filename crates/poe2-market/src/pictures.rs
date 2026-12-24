//! Item pictures, from the public RePoE export of the game files.
//!
//! The pictures belong to Grinding Gear Games: none is kept in this repository or shipped
//! with the app. Each player's app downloads those it shows, once.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{MarketError, Transport};

/// Where the pictures of the items come from.
const SOURCE: &str = "https://repoe-fork.github.io/poe2/";
/// Where the portraits of the troops come from: the export above does not have them.
const PORTRAITS: &str = "https://cdn.poe2db.tw/image/";
const PORTRAITS_FOLDER: &str = "Art/2DArt/UIImages/InGame/Conquerors/Portraits/";
/// The marks the game draws on the portraits of the troops that have a rank.
pub const RANK_MARKS: [&str; 2] = [
    "Art/2DArt/UIImages/InGame/Conquerors/IconRankVeteran",
    "Art/2DArt/UIImages/InGame/Conquerors/IconRankElite",
];
/// Largest list accepted (about 9 MB on 2026-12-23).
const MAX_LIST_BYTES: usize = 40 * 1024 * 1024;
/// Largest picture accepted.
pub const MAX_PICTURE_BYTES: u64 = 3 * 1024 * 1024;

/// Downloads pictures. Apart from [`Transport`], which only reads text.
pub trait PictureTransport {
    /// Status and body of a `GET`, refused over `max_bytes`.
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] on a network failure or a body over the limit.
    fn get_bytes(&self, url: &str, max_bytes: u64) -> Result<(u16, Vec<u8>), MarketError>;
}

#[derive(Deserialize)]
struct Entry {
    name: Option<String>,
    visual_identity: Option<Identity>,
}

#[derive(Deserialize)]
struct Identity {
    dds_file: Option<String>,
}

/// Where the picture of each item is: name of the base or unique → path.
///
/// # Errors
///
/// Network failure or a list of unexpected shape.
pub fn fetch_picture_index<T: Transport>(
    transport: &T,
) -> Result<BTreeMap<String, String>, MarketError> {
    let mut index = BTreeMap::new();
    for list in ["base_items.json", "uniques.json"] {
        let url = format!("{SOURCE}{list}");
        let response = transport.get_capped(&url, MAX_LIST_BYTES)?;
        if response.status != 200 {
            return Err(MarketError::Http {
                url,
                reason: format!("status {}", response.status),
            });
        }
        let entries: BTreeMap<String, Entry> =
            serde_json::from_str(&response.body).map_err(|source| MarketError::Parse {
                what: "list of item pictures",
                source,
            })?;
        for entry in entries.into_values() {
            let path = entry.visual_identity.and_then(|identity| identity.dds_file);
            if let (Some(name), Some(path)) = (entry.name, path)
                && picture_url(&path).is_some()
            {
                // Several versions of one base share a name: any of them is recognisable.
                index.entry(name).or_insert(path);
            }
        }
    }
    Ok(index)
}

/// Address of the picture at `path`; `None` for a path that is not an item picture.
#[must_use]
pub fn picture_url(path: &str) -> Option<String> {
    let inside = path.strip_prefix("Art/2DItems/")?.strip_suffix(".dds")?;
    let plain = inside.split('/').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b' ' | b'\''))
    });
    plain.then(|| {
        let inside = inside.replace(' ', "%20").replace('\'', "%27");
        format!("{SOURCE}Art/2DItems/{inside}.webp")
    })
}

/// Downloads the picture at `path` (WebP). `None`: the source does not have it.
///
/// # Errors
///
/// Network failure, or an answer that is not a picture.
pub fn fetch_picture<T: PictureTransport>(
    transport: &T,
    path: &str,
) -> Result<Option<Vec<u8>>, MarketError> {
    match picture_url(path) {
        Some(url) => download(transport, url),
        None => Ok(None),
    }
}

/// Downloads the portrait of a troop, or one of [`RANK_MARKS`] (WebP), by its path in the game's
/// files. `None`: the source does not have it.
///
/// # Errors
///
/// Network failure, or an answer that is not a picture.
pub fn fetch_portrait<T: PictureTransport>(
    transport: &T,
    path: &str,
) -> Result<Option<Vec<u8>>, MarketError> {
    let plain = path.strip_prefix(PORTRAITS_FOLDER).is_some_and(|inside| {
        inside.split('/').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    });
    if !plain && !RANK_MARKS.contains(&path) {
        return Ok(None);
    }
    download(transport, format!("{PORTRAITS}{path}.webp"))
}

fn download<T: PictureTransport>(
    transport: &T,
    url: String,
) -> Result<Option<Vec<u8>>, MarketError> {
    let (status, body) = transport.get_bytes(&url, MAX_PICTURE_BYTES)?;
    match status {
        200 if body.starts_with(b"RIFF") && body.get(8..12) == Some(b"WEBP") => Ok(Some(body)),
        404 => Ok(None),
        status => Err(MarketError::Http {
            url,
            reason: format!("status {status}, not a picture"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HttpResponse;

    struct Lists;

    impl Transport for Lists {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            unreachable!("lists are read with a size limit")
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            let body = if url.ends_with("uniques.json") {
                r#"{"1":{"name":"Atsak's Sight","visual_identity":{"dds_file":"Art/2DItems/Armours/Helmets/Uniques/A.dds"}}}"#
            } else {
                r#"{"a":{"name":"Sapphire Ring","visual_identity":{"dds_file":"Art/2DItems/Rings/S.dds"}},
                    "b":{"name":"Sapphire Ring","visual_identity":{"dds_file":"Art/2DItems/Rings/T.dds"}},
                    "c":{"name":"Odd","visual_identity":{"dds_file":"../secret.dds"}},
                    "d":{"name":"Nothing","visual_identity":null}}"#
            };
            Ok(HttpResponse {
                status: 200,
                etag: None,
                body: body.to_owned(),
            })
        }
    }

    struct Answer(u16, &'static [u8]);

    impl PictureTransport for Answer {
        fn get_bytes(&self, _: &str, _: u64) -> Result<(u16, Vec<u8>), MarketError> {
            Ok((self.0, self.1.to_vec()))
        }
    }

    #[test]
    fn the_index_names_bases_and_uniques_and_leaves_odd_paths_out() {
        let index = fetch_picture_index(&Lists).expect("index");

        let names: Vec<_> = index.keys().map(String::as_str).collect();
        assert_eq!(names, ["Atsak's Sight", "Sapphire Ring"]);
        assert_eq!(index["Sapphire Ring"], "Art/2DItems/Rings/S.dds");
    }

    #[test]
    fn an_address_stays_in_the_item_pictures() {
        assert_eq!(
            picture_url("Art/2DItems/Rings/Kaom's Way.dds").as_deref(),
            Some("https://repoe-fork.github.io/poe2/Art/2DItems/Rings/Kaom%27s%20Way.webp")
        );
        for path in [
            "Art/2DItems/../x.dds",
            "Art/2DItems//x.dds",
            "x.dds",
            "Art/2DItems/x?.dds",
        ] {
            assert_eq!(picture_url(path), None, "{path}");
        }
    }

    #[test]
    fn only_portraits_and_the_marks_of_the_ranks_are_asked_for() {
        let is_asked = |path: &str| {
            let answer = fetch_portrait(&Answer(200, b"RIFF0000WEBPVP8 "), path);
            answer.expect("no failure").is_some()
        };

        assert!(is_asked(&format!(
            "{PORTRAITS_FOLDER}Karui/LargePortraitWarrior"
        )));
        assert!(RANK_MARKS.into_iter().all(is_asked));
        for path in ["", "Karui", "../secret", "IconRankElite2"] {
            let path = format!("Art/2DArt/UIImages/InGame/Conquerors/{path}");
            assert!(!is_asked(&path), "{path}");
        }
        assert!(!is_asked(&format!("{PORTRAITS_FOLDER}../IconRankElite")));
    }

    #[test]
    fn only_a_picture_is_accepted() {
        const PATH: &str = "Art/2DItems/Rings/S.dds";
        let fetch = |status, body| fetch_picture(&Answer(status, body), PATH);

        assert!(fetch(200, b"RIFF0000WEBPVP8 ").expect("picture").is_some());
        assert!(fetch(404, b"no").expect("missing").is_none());
        assert!(fetch(200, b"<html>").is_err());
        assert!(fetch(500, b"").is_err());
    }
}
