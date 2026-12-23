//! The target build the user follows: where its text comes from.
//!
//! The user pastes a PoB2 build code (or build XML), a link to a build shared on pobb.in or
//! poe.ninja, or the path of a game `.build` file (what Mobalytics exports). For the pages
//! the app does not read, the error says what to copy from them. A link is downloaded here, through `poe2-market` (the only crate doing HTTP), and only because
//! the caller asked: nothing in this module runs on its own.

use std::path::Path;

use anyhow::{Context, Result, bail};
use poe2_build_io::{build_xml_from_text, parse_game_build};
use poe2_market::{
    DEFAULT_USER_AGENT, Transport, UreqTransport, fetch_ninja_build, fetch_pobb_build,
    ninja_build_id_from_link, pobb_id_from_link,
};

use crate::{
    game_build::{is_game_text, read_game_text},
    local_path::reject_network_path,
};

/// Sites recognised without `https://` in front.
const HOSTS: [&str; 4] = ["pobb.in", "poe.ninja", "mobalytics.gg", "maxroll.gg"];

/// The host of a pasted link, lower case and without `www.`; `None` when the text is not a
/// link: it neither starts with `http` nor with one of [`HOSTS`]. A build code never
/// contains a dot.
fn link_host(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let address = lower.split_once("://").map_or(lower.as_str(), |(_, a)| a);
    let host = address.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    (lower.starts_with("http") || HOSTS.contains(&host)).then(|| host.to_owned())
}

/// Downloads the build of a link, or says what to do instead. Only builds their site hands
/// out as a code are downloaded; pages are never read (docs/research/2026-12-22-build-links.md).
fn download<T: Transport>(link: &str, host: &str, transport: &T) -> Result<String> {
    if let Some(id) = pobb_id_from_link(link) {
        return fetch_pobb_build(transport, &id)
            .with_context(|| format!("downloading pobb.in/{id}"));
    }
    if let Some(id) = ninja_build_id_from_link(link) {
        return fetch_ninja_build(transport, &id)
            .with_context(|| format!("downloading poe.ninja/poe2/pob/{id}"));
    }
    match host {
        "poe.ninja" => bail!(
            "This poe.ninja page is not a shared build. Copy the character's Path of Building code there and paste it here"
        ),
        "mobalytics.gg" => bail!(
            "Mobalytics pages are not read. Export the build there (.build file) and paste the file's path here, or paste its PoB2 code"
        ),
        "maxroll.gg" => bail!(
            "Maxroll does not let apps read its pages. Copy the build's PoB2 code there, if it has one, and paste it here"
        ),
        _ => bail!(
            "This link is not supported: use https://pobb.in/<id>, https://poe.ninja/poe2/pob/<id> or a PoB2 code"
        ),
    }
}

/// The path of a `.build` file, when that is what was pasted (Windows' "Copy as path" adds
/// quotes).
fn game_file(text: &str) -> Option<&Path> {
    let path = text.trim_matches('"').trim();
    let is_file = !path.contains(['\n', '<', '{']) && path.to_ascii_lowercase().ends_with(".build");
    is_file.then(|| Path::new(path))
}

/// A target build ready to load into PoB2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    /// What the user pasted, trimmed: the code, the link, or the path. This is what is remembered
    /// and shown back in the field.
    pub source: String,
    /// The build text to load: a build code or XML (downloaded for a link), or the content
    /// of a `.build` file.
    pub code: String,
}

/// Turns what the user pasted into a loadable build.
///
/// A link must lead to a build shared on pobb.in or poe.ninja; a text ending in `.build` is
/// the path of a file; anything else is taken as a build code, XML, or `.build` content.
///
/// # Errors
///
/// Empty text, a link the app does not read (the message says what to copy instead), a
/// failed download (the cause says why: unknown build, network, size), an unreadable file,
/// or text that is not a readable build.
pub fn resolve_target<T: Transport>(pasted: &str, transport: &T) -> Result<ResolvedTarget> {
    let text = pasted.trim();
    if text.is_empty() {
        bail!("paste a PoB2 build code, a build link or the path of a .build file");
    }
    let host = link_host(text);
    let code = if let Some(host) = &host {
        download(text, host, transport)?
    } else if let Some(path) = game_file(text) {
        reject_network_path(text)?;
        read_game_text(path)?
    } else {
        text.to_owned()
    };
    if host.is_none() && is_game_text(&code) {
        parse_game_build(&code).context("this is not a readable .build file")?;
    } else {
        build_xml_from_text(&code).with_context(|| match &host {
            Some(host) => format!("the {host} build is not a readable PoB2 build"),
            None => "this text is not a readable PoB2 build code".to_owned(),
        })?;
    }
    Ok(ResolvedTarget {
        source: text.to_owned(),
        code,
    })
}

/// [`resolve_target`] over the real network, for the app. A link is downloaded
/// here, so call it only when the user asked for it (they clicked Load).
///
/// # Errors
///
/// Same as [`resolve_target`].
pub fn resolve_target_online(pasted: &str) -> Result<ResolvedTarget> {
    resolve_target(
        pasted,
        &UreqTransport::without_redirects(DEFAULT_USER_AGENT),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use poe2_market::{HttpResponse, MarketError};

    use super::*;

    const BUILD: &str = "<PathOfBuilding2><Build/></PathOfBuilding2>";

    struct Fake {
        body: String,
        status: u16,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn answering(status: u16, body: &str) -> Self {
            Self {
                body: body.to_owned(),
                status,
                calls: RefCell::default(),
            }
        }
    }

    impl Transport for Fake {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            self.calls.borrow_mut().push(url.to_owned());
            Ok(HttpResponse {
                status: self.status,
                etag: None,
                body: self.body.clone(),
            })
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            self.get(url, None)
        }
    }

    #[test]
    fn downloads_a_pobb_link_and_keeps_the_link_as_the_source() {
        let fake = Fake::answering(200, BUILD);

        let target = resolve_target("  https://pobb.in/abc123 \n", &fake).expect("target");

        assert_eq!(target.source, "https://pobb.in/abc123");
        assert_eq!(target.code, BUILD);
        assert_eq!(*fake.calls.borrow(), ["https://pobb.in/abc123/raw"]);
    }

    #[test]
    fn takes_pasted_xml_as_is_without_any_request() {
        let fake = Fake::answering(500, "");

        let target = resolve_target(BUILD, &fake).expect("target");

        assert_eq!(target.code, BUILD);
        assert_eq!(target.source, BUILD);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn refuses_foreign_links_without_any_request() {
        let fake = Fake::answering(200, BUILD);

        for link in [
            "https://example.com/abc123",
            "http://pobb.in/abc123",
            "https://pobb.in/a/b/c",
        ] {
            let error = resolve_target(link, &fake).expect_err(link);
            assert!(
                format!("{error:#}").contains("pobb.in"),
                "{link}: {error:#}"
            );
        }
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn a_build_text_that_merely_mentions_pobb_in_is_not_a_link() {
        let fake = Fake::answering(200, BUILD);

        let error = resolve_target(
            "<PathOfBuilding2><!-- see pobb.in/x --></PathOfBuilding2>",
            &fake,
        );

        assert!(error.is_ok(), "{error:?}");
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn takes_a_bare_pobb_host_as_a_link() {
        let fake = Fake::answering(200, BUILD);

        resolve_target("WWW.pobb.in/abc", &fake).expect("link");

        assert_eq!(*fake.calls.borrow(), ["https://pobb.in/abc/raw"]);
    }

    #[test]
    fn downloads_a_build_shared_on_poe_ninja() {
        let fake = Fake::answering(200, BUILD);

        let target = resolve_target("https://poe.ninja/poe2/pob/1a2b3", &fake).expect("target");

        assert_eq!(target.code, BUILD);
        assert_eq!(
            *fake.calls.borrow(),
            ["https://poe.ninja/poe2/pob/raw/1a2b3"]
        );
    }

    #[test]
    fn pages_the_app_does_not_read_say_what_to_copy_without_any_request() {
        let fake = Fake::answering(200, BUILD);

        for (link, advice) in [
            (
                "https://poe.ninja/poe2/builds/league/character/a/b",
                "Path of Building code",
            ),
            ("https://mobalytics.gg/poe-2/builds/some-build", ".build"),
            ("https://maxroll.gg/poe2/build-guides/x", "PoB2 code"),
            ("www.maxroll.gg/poe2/pob/abc", "PoB2 code"),
        ] {
            let error = resolve_target(link, &fake).expect_err(link);
            let first = format!("{error:#}");
            assert!(first.contains(advice), "{link}: {first}");
            assert!(first.len() <= 200, "the page cuts longer messages: {first}");
        }
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn takes_the_path_or_the_content_of_a_build_file() {
        let fake = Fake::answering(500, "");
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../poe2-build-io/tests/fixtures/live-witch-infernalist.build"
        );

        let from_path = resolve_target(&format!("\"{path}\""), &fake).expect("path");
        let pasted = resolve_target(&from_path.code, &fake).expect("content");

        assert!(from_path.source.contains("live-witch"));
        assert_eq!(pasted.code, from_path.code.trim());
        assert!(resolve_target("C:/no/such.build", &fake).is_err());
        assert!(resolve_target("{\"name\":", &fake).is_err());
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn refuses_empty_text_and_text_that_is_not_a_build() {
        let fake = Fake::answering(200, BUILD);

        assert!(resolve_target("   ", &fake).is_err());
        let error = resolve_target("this is not a build!", &fake).expect_err("not a build");
        assert!(format!("{error:#}").contains("build"), "{error:#}");
    }

    #[test]
    fn refuses_a_downloaded_text_that_is_not_a_build() {
        let error = resolve_target("https://pobb.in/abc", &Fake::answering(200, "???"))
            .expect_err("garbage");

        assert!(format!("{error:#}").contains("pobb.in build"), "{error:#}");
    }

    #[test]
    fn reports_a_missing_pobb_build() {
        let error =
            resolve_target("https://pobb.in/gone", &Fake::answering(404, "")).expect_err("404");

        assert!(format!("{error:#}").contains("not found"), "{error:#}");
    }
}
