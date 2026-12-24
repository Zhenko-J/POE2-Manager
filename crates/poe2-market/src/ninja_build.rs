//! Fetch of a build shared on poe.ninja ("poe.ninja/poe2/pob/<id>").
//!
//! Same rules as `pobb`: one `GET` when the user asks, fixed host, checked id, capped body.
//! The address is the one PoB2 itself uses to import these links. Character pages are not
//! read: poe.ninja's profile service is off limits (ARCHITECTURE.md).

use crate::{
    MarketError, Transport,
    pobb::{Scheme, fetch_code, is_valid_id, split_link},
};

const NINJA_HOST: &str = "poe.ninja";

/// The build id of a `https://poe.ninja/poe2/pob/<id>` link, or of the `pob2://poeninja/<id>` of
/// its Open button; `None` for any other text.
///
/// ```
/// # use poe2_market::ninja_build_id_from_link;
/// assert_eq!(ninja_build_id_from_link("https://poe.ninja/poe2/pob/1a2b3"), Some("1a2b3".to_owned()));
/// assert_eq!(ninja_build_id_from_link("https://poe.ninja/poe2/builds/x"), None);
/// ```
#[must_use]
pub fn ninja_build_id_from_link(text: &str) -> Option<String> {
    let (scheme, host, path) = split_link(text)?;
    let path = path.trim_end_matches('/');
    let id = match scheme {
        Scheme::Web if host.eq_ignore_ascii_case(NINJA_HOST) => {
            let id = path.strip_prefix("poe2/pob/")?;
            id.strip_prefix("raw/").unwrap_or(id)
        }
        Scheme::Pob if host.eq_ignore_ascii_case("poeninja") => path,
        _ => return None,
    };
    is_valid_id(id).then(|| id.to_owned())
}

/// Downloads the PoB2 build code of the poe.ninja build `id`.
///
/// # Errors
///
/// [`MarketError::Http`]: `id` is not valid, or same failures as
/// [`fetch_pobb_build`](crate::fetch_pobb_build).
pub fn fetch_ninja_build<T: Transport>(transport: &T, id: &str) -> Result<String, MarketError> {
    let url = format!("https://{NINJA_HOST}/poe2/pob/raw/{id}");
    if !is_valid_id(id) {
        return Err(MarketError::Http {
            url,
            reason: "invalid build id".to_owned(),
        });
    }
    fetch_code(transport, &url, NINJA_HOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shared_builds_are_recognised() {
        for link in [
            "https://poe.ninja/poe2/pob/1a2b3",
            " poe.ninja/poe2/pob/1a2b3/ ",
            "https://poe.ninja/poe2/pob/raw/1a2b3",
            "https://poe.ninja/poe2/pob/1a2b3?x=1#y",
            "http://poe.ninja/poe2/pob/1a2b3",
            "pob2://poeninja/1a2b3",
        ] {
            assert_eq!(
                ninja_build_id_from_link(link).as_deref(),
                Some("1a2b3"),
                "{link}"
            );
        }
        for link in [
            "pob2://poe.ninja/poe2/pob/1a2b3",
            "https://poe.ninja.evil.com/poe2/pob/1a2b3",
            "https://poe.ninja/pob/1a2b3",
            "https://poe.ninja/poe2/pob/a/b",
            "https://poe.ninja/poe2/pob/",
            "https://poe.ninja/poe2/profile/someone/character/x",
        ] {
            assert_eq!(ninja_build_id_from_link(link), None, "{link}");
        }
    }
}
