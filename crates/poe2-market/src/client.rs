//! Polite HTTP client for the poe.ninja economy API.
//!
//! Rules followed (poe.ninja documentation, read on 2026-12-20):
//! descriptive User-Agent, cache (data changes about every hour for PoE2),
//! conditional `If-None-Match` requests. The client only serves the "economy"
//! endpoints: the profiles API is forbidden to third parties. The transport is
//! injectable: tests never touch the network (golden rule of the project).

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::{
    CurrencyOverview, ItemOverview, League, MarketError, TradeResponse, parse_currency_overview,
    parse_item_overview, parse_leagues,
};

/// Root of the PoE2 economy API.
const BASE_URL: &str = "https://poe.ninja/poe2/api/economy";
/// Validity duration of a cached response. Mirrors the `max-age=600` announced
/// by poe.ninja; the source data is only refreshed about every hour anyway.
const DEFAULT_TTL: Duration = Duration::from_secs(600);
/// poe.ninja blocks insistent clients.
const PAUSE_AFTER_REFUSAL: Duration = Duration::from_secs(300);
/// Being offline must not mean one long wait per item.
const PAUSE_AFTER_FAILURE: Duration = Duration::from_secs(20);
/// Maximum duration of a request, connection and read included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Redirects followed by the default transport (ureq's default value).
const DEFAULT_MAX_REDIRECTS: u32 = 10;
/// Largest trade site answer read (ten listings are about 50 KB).
const MAX_TRADE_BYTES: u64 = 2 * 1024 * 1024;
/// Default User-Agent: identifies the tool without personal data.
/// poe.ninja also asks for a contact: add it via [`UreqTransport::new`].
pub const DEFAULT_USER_AGENT: &str = "poe2-manager/0.1 (personal non-commercial tool)";

/// Minimal HTTP response, independent of the transport library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Value of the `ETag` header, if present.
    pub etag: Option<String>,
    /// Response body (empty for a 304).
    pub body: String,
}

/// Injectable HTTP transport.
pub trait Transport {
    /// Executes a `GET`, with `If-None-Match` if `if_none_match` is given.
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] on a network failure. An error HTTP status
    /// is **not** a transport error: it is returned in the response.
    fn get(&self, url: &str, if_none_match: Option<&str>) -> Result<HttpResponse, MarketError>;

    /// Executes a `GET` whose body must not exceed `max_bytes`, without conditional
    /// headers.
    ///
    /// There is deliberately no useful default: reading the whole body and rejecting it
    /// afterwards would not be a cap, so a transport that cannot stop reading early must
    /// say so. The default refuses; [`UreqTransport`] stops reading at the limit, and test
    /// transports must enforce the limit themselves.
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] on a network failure, when the body is over the limit, or
    /// (default implementation) because the transport does not support a capped read.
    fn get_capped(&self, url: &str, max_bytes: usize) -> Result<HttpResponse, MarketError> {
        let _ = max_bytes;
        Err(MarketError::Http {
            url: url.to_owned(),
            reason: "this transport does not support a capped read".to_owned(),
        })
    }
}

/// Real transport, based on `ureq` (native system TLS).
#[derive(Debug)]
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    /// Creates a transport that announces itself with `user_agent`.
    #[must_use]
    pub fn new(user_agent: &str) -> Self {
        Self::with_redirects(user_agent, DEFAULT_MAX_REDIRECTS)
    }

    /// A transport that never follows a redirect: a 3xx answer is returned as is (and
    /// refused by the callers that want a 200). Used for pobb.in, where the host must
    /// stay the one in the URL (ureq 3.6: `max_redirects(0)` returns the response).
    #[must_use]
    pub fn without_redirects(user_agent: &str) -> Self {
        Self::with_redirects(user_agent, 0)
    }

    fn with_redirects(user_agent: &str, max_redirects: u32) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            // System roots (Windows store): the embedded WebPki roots
            // are refused by schannel ("unable to find any user-specified roots").
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .max_redirects(max_redirects)
            // The 304/404 statuses are handled by the client, not by ureq.
            .http_status_as_error(false)
            .tls_config(tls)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new(DEFAULT_USER_AGENT)
    }
}

impl UreqTransport {
    /// One `GET`; the body is read up to `max_bytes` (`None`: ureq's own default limit).
    fn request(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        max_bytes: Option<usize>,
    ) -> Result<HttpResponse, MarketError> {
        let http_error = |reason: String| MarketError::Http {
            url: url.to_owned(),
            reason,
        };
        let mut request = self.agent.get(url);
        if let Some(etag) = if_none_match {
            request = request.header("If-None-Match", etag);
        }
        let mut response = request.call().map_err(|e| http_error(e.to_string()))?;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = match max_bytes {
            Some(limit) => response
                .body_mut()
                .with_config()
                .limit(u64::try_from(limit).unwrap_or(u64::MAX))
                .read_to_string(),
            None => response.body_mut().read_to_string(),
        }
        .map_err(|e| http_error(e.to_string()))?;
        Ok(HttpResponse { status, etag, body })
    }
}

impl UreqTransport {
    /// One request to the trade site: `POST` of `json` if given, otherwise `GET`. Every
    /// header is returned, because the site states its limits there.
    pub(crate) fn send_trade(
        &self,
        url: &str,
        json: Option<&str>,
    ) -> Result<TradeResponse, MarketError> {
        let http_error = |error: ureq::Error| MarketError::Http {
            url: url.to_owned(),
            reason: error.to_string(),
        };
        let mut response = match json {
            Some(body) => self
                .agent
                .post(url)
                .header("Content-Type", "application/json")
                .send(body),
            None => self.agent.get(url).call(),
        }
        .map_err(http_error)?;
        Ok(TradeResponse {
            status: response.status().as_u16(),
            headers: response
                .headers()
                .iter()
                .filter_map(|(name, value)| {
                    Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
                })
                .collect(),
            body: response
                .body_mut()
                .with_config()
                .limit(MAX_TRADE_BYTES)
                .read_to_string()
                .map_err(http_error)?,
        })
    }
}

impl crate::PictureTransport for UreqTransport {
    fn get_bytes(&self, url: &str, max_bytes: u64) -> Result<(u16, Vec<u8>), MarketError> {
        let http_error = |error: ureq::Error| MarketError::Http {
            url: url.to_owned(),
            reason: error.to_string(),
        };
        let mut response = self.agent.get(url).call().map_err(http_error)?;
        let body = response
            .body_mut()
            .with_config()
            .limit(max_bytes)
            .read_to_vec()
            .map_err(http_error)?;
        Ok((response.status().as_u16(), body))
    }
}

impl Transport for UreqTransport {
    fn get(&self, url: &str, if_none_match: Option<&str>) -> Result<HttpResponse, MarketError> {
        self.request(url, if_none_match, None)
    }

    fn get_capped(&self, url: &str, max_bytes: usize) -> Result<HttpResponse, MarketError> {
        self.request(url, None, Some(max_bytes))
    }
}

#[derive(Debug)]
struct CacheEntry {
    fetched: Instant,
    etag: Option<String>,
    /// `None`: poe.ninja does not have it (404).
    body: Option<String>,
}

impl CacheEntry {
    fn answer(&self, url: &str) -> Result<String, MarketError> {
        self.body.clone().ok_or_else(|| MarketError::NotFound {
            url: url.to_owned(),
        })
    }
}

/// Client of the poe.ninja prices for PoE2, with an in-memory cache.
#[derive(Debug)]
pub struct NinjaClient<T: Transport> {
    transport: T,
    ttl: Duration,
    cache: HashMap<String, CacheEntry>,
    /// No request before this moment, and why.
    paused: Option<(Instant, String)>,
}

impl<T: Transport> NinjaClient<T> {
    /// Creates a client on `transport`, with the default TTL (10 minutes).
    #[must_use]
    pub fn new(transport: T) -> Self {
        Self::with_ttl(transport, DEFAULT_TTL)
    }

    /// Creates a client with an explicit TTL.
    #[must_use]
    pub fn with_ttl(transport: T, ttl: Duration) -> Self {
        Self {
            transport,
            ttl,
            cache: HashMap::new(),
            paused: None,
        }
    }

    /// Active PoE2 leagues; the first is the current temporary league.
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] (network, status) or [`MarketError::Parse`].
    pub fn leagues(&mut self) -> Result<Vec<League>, MarketError> {
        let url = format!("{BASE_URL}/leagues");
        self.parsed(&url, parse_leagues)
    }

    /// Currency prices of a category (`Currency`, `Fragments`, `Runes`…).
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] (network, status, unknown league) or
    /// [`MarketError::Parse`] / [`MarketError::InvalidData`].
    pub fn currency(&mut self, league: &str, kind: &str) -> Result<CurrencyOverview, MarketError> {
        let url = overview_url("exchange/current/overview", league, kind);
        self.parsed(&url, parse_currency_overview)
    }

    /// Prices of the unique items of a category (`UniqueArmours`…).
    ///
    /// # Errors
    ///
    /// Same errors as [`NinjaClient::currency`].
    pub fn items(&mut self, league: &str, kind: &str) -> Result<ItemOverview, MarketError> {
        let url = overview_url("stash/current/item/overview", league, kind);
        self.parsed(&url, parse_item_overview)
    }

    /// Fetches `url` and reads it with `parse`. An unreadable response is removed from the
    /// cache: otherwise a format error would be served again until the TTL expires.
    fn parsed<R>(
        &mut self,
        url: &str,
        parse: fn(&str) -> Result<R, MarketError>,
    ) -> Result<R, MarketError> {
        let body = self.fetch(url)?;
        parse(&body).inspect_err(|_| {
            self.cache.remove(url);
        })
    }

    /// Body of `url`, from the cache if fresh, otherwise revalidated (ETag).
    fn fetch(&mut self, url: &str) -> Result<String, MarketError> {
        if let Some(entry) = self.cache.get(url)
            && entry.fetched.elapsed() < self.ttl
        {
            return entry.answer(url);
        }
        if let Some((until, reason)) = &self.paused {
            let left = until.saturating_duration_since(Instant::now()).as_secs();
            if left > 0 {
                return Err(MarketError::Paused {
                    seconds: left,
                    reason: reason.clone(),
                });
            }
            self.paused = None;
        }
        let stale_etag = self.cache.get(url).and_then(|e| e.etag.clone());
        let failed = |reason: String| MarketError::Http {
            url: url.to_owned(),
            reason,
        };
        let response = match self.transport.get(url, stale_etag.as_deref()) {
            Ok(response) => response,
            Err(error) => {
                self.pause(PAUSE_AFTER_FAILURE, "it could not be reached");
                return Err(error);
            }
        };
        match response.status {
            200 | 404 => {
                let entry = CacheEntry {
                    fetched: Instant::now(),
                    etag: response.etag,
                    body: (response.status == 200).then_some(response.body),
                };
                let answer = entry.answer(url);
                self.cache.insert(url.to_owned(), entry);
                answer
            }
            304 => {
                let entry = self
                    .cache
                    .get_mut(url)
                    .ok_or_else(|| failed("304 received without a cached response".to_owned()))?;
                entry.fetched = Instant::now();
                entry.answer(url)
            }
            429 => {
                self.pause(PAUSE_AFTER_REFUSAL, "it asked for fewer requests");
                Err(failed(
                    "429: too many requests, poe.ninja is left alone for five minutes".to_owned(),
                ))
            }
            status => {
                if status >= 500 {
                    self.pause(PAUSE_AFTER_FAILURE, "it did not answer");
                }
                Err(failed(format!("HTTP status {status}")))
            }
        }
    }

    /// Sends nothing for `time`: the next requests would most likely fail the same way.
    fn pause(&mut self, time: Duration, reason: &str) {
        self.paused = Some((Instant::now() + time, reason.to_owned()));
    }
}

fn overview_url(path: &str, league: &str, kind: &str) -> String {
    format!(
        "{BASE_URL}/{path}?league={}&type={}",
        percent_encode(league),
        percent_encode(kind)
    )
}

/// Percent-encoding of a parameter value (RFC 3986, unreserved characters kept).
pub(crate) fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    const LEAGUES: &str = include_str!("../tests/fixtures/leagues.json");

    /// Recorded call: URL and value of `If-None-Match`.
    type Call = (String, Option<String>);

    /// Fake transport: scripted responses, recorded calls.
    #[derive(Clone, Default)]
    struct Fake {
        responses: Rc<RefCell<Vec<HttpResponse>>>,
        calls: Rc<RefCell<Vec<Call>>>,
    }

    impl Fake {
        fn with(responses: Vec<HttpResponse>) -> Self {
            Self {
                responses: Rc::new(RefCell::new(responses)),
                calls: Rc::default(),
            }
        }
    }

    impl Transport for Fake {
        fn get(&self, url: &str, inm: Option<&str>) -> Result<HttpResponse, MarketError> {
            self.calls
                .borrow_mut()
                .push((url.to_owned(), inm.map(str::to_owned)));
            Ok(self.responses.borrow_mut().remove(0))
        }
    }

    fn ok(body: &str, etag: Option<&str>) -> HttpResponse {
        HttpResponse {
            status: 200,
            etag: etag.map(str::to_owned),
            body: body.to_owned(),
        }
    }

    fn status(code: u16) -> HttpResponse {
        HttpResponse {
            status: code,
            etag: None,
            body: String::new(),
        }
    }

    #[test]
    fn encodes_spaces_and_reserved_characters_of_league_names() {
        assert_eq!(
            percent_encode("Conquerors of Wraeclast"),
            "Conquerors%20of%20Wraeclast"
        );
        assert_eq!(percent_encode("a&b=c/é"), "a%26b%3Dc%2F%C3%A9");
        assert_eq!(percent_encode("Standard-1.0_~"), "Standard-1.0_~");
    }

    #[test]
    fn builds_the_overview_url_with_league_and_category() {
        let url = overview_url("exchange/current/overview", "Early Access", "Currency");

        assert_eq!(
            url,
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Early%20Access&type=Currency"
        );
    }

    #[test]
    fn serves_the_second_read_from_the_cache_without_a_request() {
        let fake = Fake::with(vec![ok(LEAGUES, Some("W/1"))]);
        let mut client = NinjaClient::new(fake.clone());

        let first = client.leagues().expect("first read");
        let second = client.leagues().expect("second read");

        assert_eq!(first, second);
        assert_eq!(fake.calls.borrow().len(), 1, "a single network request");
    }

    #[test]
    fn a_refusal_or_a_missing_league_is_not_asked_again() {
        for (code, asked_again) in [(429, false), (503, false), (404, false), (400, true)] {
            let fake = Fake::with(vec![status(code), ok(LEAGUES, None)]);
            let mut client = NinjaClient::new(fake.clone());
            assert!(client.currency("Gone", "Currency").is_err());
            let again = client.currency("Gone", "Currency").expect_err("still none");
            assert_eq!(
                fake.calls.borrow().len() == 2,
                asked_again,
                "{code}: {again}"
            );
        }

        // A category that is missing says nothing of the others.
        let fake = Fake::with(vec![status(404), ok(LEAGUES, None)]);
        let mut client = NinjaClient::new(fake);
        assert!(client.currency("L", "Runes").is_err());
        assert!(client.leagues().is_ok());
    }

    #[test]
    fn revalidates_with_the_etag_and_reuses_the_cache_on_304() {
        let fake = Fake::with(vec![ok(LEAGUES, Some("W/1")), status(304)]);
        let mut client = NinjaClient::with_ttl(fake.clone(), Duration::ZERO);

        let first = client.leagues().expect("first read");
        let second = client.leagues().expect("revalidation");

        assert_eq!(first, second);
        let calls = fake.calls.borrow();
        assert_eq!(calls[0].1, None);
        assert_eq!(calls[1].1.as_deref(), Some("W/1"));
    }

    #[test]
    fn explains_an_unknown_league_on_404_and_refuses_other_statuses() {
        let fake = Fake::with(vec![status(404), status(503)]);
        let mut client = NinjaClient::new(fake);

        let err404 = client.currency("Nope", "Currency").expect_err("404");
        assert!(
            err404.to_string().contains("unknown league or category"),
            "{err404}"
        );

        let err503 = client.currency("Nope2", "Currency").expect_err("503");
        assert!(err503.to_string().contains("503"), "{err503}");
    }

    #[test]
    fn does_not_cache_an_unreadable_response_and_explains_429() {
        let fake = Fake::with(vec![ok("{}", None), ok(LEAGUES, None), status(429)]);
        let mut client = NinjaClient::new(fake.clone());

        assert!(matches!(client.leagues(), Err(MarketError::Parse { .. })));
        assert!(
            client.leagues().is_ok(),
            "the unreadable response must not be served again"
        );
        assert_eq!(fake.calls.borrow().len(), 2);

        let err = client.items("L", "UniqueFlasks").expect_err("429");
        assert!(err.to_string().contains("too many requests"), "{err}");
    }

    #[test]
    fn a_304_without_cache_is_an_error_not_a_panic() {
        let mut client = NinjaClient::new(Fake::with(vec![status(304)]));

        assert!(matches!(client.leagues(), Err(MarketError::Http { .. })));
    }
}
