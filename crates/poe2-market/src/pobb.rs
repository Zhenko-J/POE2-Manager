//! Fetch of a build shared on pobb.in, the site where PoB2 builds are published.
//!
//! This is a user-initiated, single `GET` of `https://pobb.in/<id>/raw`, which answers
//! with the PoB2 build code as plain text. The host is fixed, the id is validated
//! (`[A-Za-z0-9_-]{1,32}`) before it enters the URL, the body is capped and the
//! transport carries the project's descriptive User-Agent. Callers fetch only when the
//! user asks for it (ADR-0002: nothing here runs on a timer or in a loop).

use crate::{MarketError, Transport};

/// Host of the only site this module talks to.
const POBB_HOST: &str = "pobb.in";
/// The same site under its `www.` name: accepted in a pasted link, never requested.
const POBB_WWW_HOST: &str = "www.pobb.in";
/// Longest build id accepted.
const MAX_ID_LEN: usize = 32;
/// Largest build code accepted, in bytes. A real code is tens of kilobytes.
pub const MAX_POBB_BYTES: usize = 2 * 1024 * 1024;

/// The build id of a pobb.in link (`https://pobb.in/<id>`, `pobb.in/<id>`, the same with a
/// trailing `/` or `/raw`, or the `pob2://pobbin/<id>` of its Open button), or `None` when `text`
/// is not such a link. An `http://` link is fine: the request itself is always over https.
///
/// ```
/// # use poe2_market::pobb_id_from_link;
/// assert_eq!(pobb_id_from_link("https://pobb.in/djU9v4DTRxOE"), Some("djU9v4DTRxOE".to_owned()));
/// assert_eq!(pobb_id_from_link("https://example.com/djU9v4DTRxOE"), None);
/// ```
#[must_use]
pub fn pobb_id_from_link(text: &str) -> Option<String> {
    let (scheme, host, path) = split_link(text)?;
    let hosts: &[&str] = match scheme {
        Scheme::Web => &[POBB_HOST, POBB_WWW_HOST],
        Scheme::Pob => &["pobbin"],
    };
    if !hosts.iter().any(|known| host.eq_ignore_ascii_case(known)) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let id = path.strip_suffix("/raw").unwrap_or(path);
    is_valid_id(id).then(|| id.to_owned())
}

/// How a link to a build starts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scheme {
    /// `https://`, `http://` or nothing.
    Web,
    /// `pob2://`, which opens Path of Building 2.
    Pob,
}

/// The start, the host and the path of a link, without its `?…` and `#…`.
pub(crate) fn split_link(text: &str) -> Option<(Scheme, &str, &str)> {
    let text = text.trim();
    let (scheme, address) = match text.split_once("://") {
        None => (Scheme::Web, text),
        Some((name, address)) => match name.to_ascii_lowercase().as_str() {
            "https" | "http" => (Scheme::Web, address),
            "pob2" => (Scheme::Pob, address),
            _ => return None,
        },
    };
    let (host, path) = address.split_once('/')?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    Some((scheme, host, path))
}

pub(crate) fn is_valid_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Downloads the PoB2 build code of the pobb.in build `id`.
///
/// # Errors
///
/// [`MarketError::InvalidPobbId`] when `id` is not `[A-Za-z0-9_-]{1,32}`;
/// [`MarketError::NoSuchBuild`] when the build does not exist;
/// [`MarketError::Http`] on a network failure, a body over [`MAX_POBB_BYTES`], an empty
/// body, a redirect (the transport must not follow redirects, see
/// `UreqTransport::without_redirects`), or any other status than 200.
pub fn fetch_pobb_build<T: Transport>(transport: &T, id: &str) -> Result<String, MarketError> {
    if !is_valid_id(id) {
        return Err(MarketError::InvalidPobbId(id.to_owned()));
    }
    fetch_code(
        transport,
        &format!("https://{POBB_HOST}/{id}/raw"),
        POBB_HOST,
    )
}

/// One capped `GET` of a build code at `url`, on `host` (named in the errors).
pub(crate) fn fetch_code<T: Transport>(
    transport: &T,
    url: &str,
    host: &str,
) -> Result<String, MarketError> {
    let response = transport.get_capped(url, MAX_POBB_BYTES)?;
    let http_error = |reason: String| MarketError::Http {
        url: url.to_owned(),
        reason,
    };
    match response.status {
        200 => {}
        404 => {
            return Err(MarketError::NoSuchBuild {
                url: url.to_owned(),
            });
        }
        300..=399 => {
            return Err(http_error(format!(
                "{host} answered with a redirect (HTTP {}): refused, the host must stay {host}",
                response.status
            )));
        }
        status => return Err(http_error(format!("HTTP status {status}"))),
    }
    if response.body.len() > MAX_POBB_BYTES {
        return Err(http_error(format!(
            "response larger than {MAX_POBB_BYTES} bytes, refused"
        )));
    }
    let code = response.body.trim();
    if code.is_empty() {
        return Err(http_error(format!("{host} answered with an empty build")));
    }
    Ok(code.to_owned())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::HttpResponse;

    /// Transport that records the URLs and answers with one scripted response.
    struct Fake {
        response: HttpResponse,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn answering(status: u16, body: &str) -> Self {
            Self {
                response: HttpResponse {
                    status,
                    etag: None,
                    body: body.to_owned(),
                },
                calls: RefCell::default(),
            }
        }
    }

    impl Transport for Fake {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            self.calls.borrow_mut().push(url.to_owned());
            Ok(self.response.clone())
        }

        fn get_capped(&self, url: &str, max_bytes: usize) -> Result<HttpResponse, MarketError> {
            let response = self.get(url, None)?;
            if response.body.len() > max_bytes {
                return Err(MarketError::Http {
                    url: url.to_owned(),
                    reason: format!("response larger than {max_bytes} bytes, refused"),
                });
            }
            Ok(response)
        }
    }

    /// A transport that only knows the plain `get`: the capped read must be refused.
    struct Uncapped;

    impl Transport for Uncapped {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            unreachable!("a capped read must not fall back to an uncapped one")
        }
    }

    #[test]
    fn refuses_a_transport_that_cannot_cap_the_body() {
        let error = fetch_pobb_build(&Uncapped, "abc").expect_err("uncapped");

        assert!(error.to_string().contains("capped"), "{error}");
    }

    #[test]
    fn refuses_a_redirect_instead_of_trusting_where_it_goes() {
        let error = fetch_pobb_build(&Fake::answering(302, ""), "abc").expect_err("302");

        assert!(error.to_string().contains("redirect"), "{error}");
    }

    #[test]
    fn reads_the_www_name_of_the_site_in_a_pasted_link() {
        assert_eq!(
            pobb_id_from_link("https://www.pobb.in/abc").as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn fetches_the_raw_code_from_the_fixed_host() {
        let fake = Fake::answering(200, "eNrtvQ...\n");

        let code = fetch_pobb_build(&fake, "djU9v4DTRxOE").expect("code");

        assert_eq!(code, "eNrtvQ...");
        assert_eq!(*fake.calls.borrow(), ["https://pobb.in/djU9v4DTRxOE/raw"]);
    }

    #[test]
    fn refuses_an_id_that_could_change_the_url_without_any_request() {
        let fake = Fake::answering(200, "code");
        let too_long = "a".repeat(33);

        for id in [
            "", "a/b", "..", "a?x=1", "a b", "a#b", "é", "a:8080", &too_long,
        ] {
            let error = fetch_pobb_build(&fake, id).expect_err(id);
            assert!(
                matches!(error, MarketError::InvalidPobbId(_)),
                "{id}: {error}"
            );
        }
        assert!(fake.calls.borrow().is_empty(), "no request for a bad id");
    }

    #[test]
    fn accepts_the_longest_id_and_the_dash_and_underscore() {
        let fake = Fake::answering(200, "code");

        fetch_pobb_build(&fake, &"a_-Z9".repeat(6)).expect("30 characters");
        fetch_pobb_build(&fake, &"a".repeat(32)).expect("32 characters");
    }

    #[test]
    fn says_the_build_does_not_exist_on_a_404_and_refuses_other_statuses() {
        let missing = fetch_pobb_build(&Fake::answering(404, ""), "gone").expect_err("404");
        assert!(
            matches!(missing, MarketError::NoSuchBuild { .. }),
            "{missing}"
        );

        let broken = fetch_pobb_build(&Fake::answering(503, ""), "id").expect_err("503");
        assert!(broken.to_string().contains("503"), "{broken}");
    }

    #[test]
    fn refuses_an_empty_body_and_a_body_over_the_cap() {
        let empty = fetch_pobb_build(&Fake::answering(200, "  \n"), "id").expect_err("empty");
        assert!(empty.to_string().contains("empty"), "{empty}");

        let huge = "x".repeat(MAX_POBB_BYTES + 1);
        let big = fetch_pobb_build(&Fake::answering(200, &huge), "id").expect_err("big");
        assert!(big.to_string().contains("larger"), "{big}");
    }

    #[test]
    fn reads_the_id_of_the_accepted_link_shapes() {
        for link in [
            "https://pobb.in/abc_DEF-12",
            "  https://pobb.in/abc_DEF-12/  ",
            "https://pobb.in/abc_DEF-12/raw",
            "pobb.in/abc_DEF-12",
            "https://POBB.IN/abc_DEF-12?x=1#top",
            "HTTP://pobb.in/abc_DEF-12",
            "pob2://pobbin/abc_DEF-12",
        ] {
            assert_eq!(
                pobb_id_from_link(link).as_deref(),
                Some("abc_DEF-12"),
                "{link}"
            );
        }
    }

    #[test]
    fn rejects_other_hosts_schemes_and_malformed_links() {
        for link in [
            "https://pobb.in.evil.com/abc",
            "https://evil.com/pobb.in/abc",
            "ftp://pobb.in/abc",
            "pob2://pobb.in/abc",
            "https://pobbin/abc",
            "https://pobb.in/",
            "https://pobb.in/a/b",
            "https://pobb.in/a b",
            "https://user@pobb.in/abc",
            "eNrtvQ",
            "",
        ] {
            assert_eq!(pobb_id_from_link(link), None, "{link}");
        }
    }
}
