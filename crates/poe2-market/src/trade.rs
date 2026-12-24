//! Asking prices from the official trade site (ADR-0005, ADR-0011, ADR-0022: options, off by default).
//!
//! `api/trade2` is the trade site's own, undocumented API; GGG has not approved this use.
//! So this client is deliberately modest: one check is one search plus one page of
//! listings (one more page each time the player asks), nothing repeats by itself, half of the announced limits is left to the
//! player's browser, and a refusal stops everything for a while. It never sends a cookie.
//! [`trade_search_url`] needs none of it: it only builds a link for the browser.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use crate::{
    Listing, MarketError,
    client::{UreqTransport, percent_encode},
    listing::FetchDto,
    rate::{REFUSAL_PAUSE, RateGuard},
};

const SITE: &str = "https://www.pathofexile.com";
/// Start of every link built by [`trade_search_url`].
pub const TRADE_SEARCH_PREFIX: &str = "https://www.pathofexile.com/trade2/search/poe2/";
/// Limits the site announced on 2026-12-18, used until its first answer.
const SEARCH_RULES: &str = "5:10:60,15:60:300,30:300:1800,600:21600:3600";
const FETCH_RULES: &str = "12:4:10,16:12:300,50:300:300,1000:21600:1800";
/// Listings read at a time: the most one `fetch` request accepts.
const LISTINGS_READ: usize = 10;
/// How long the answer to an identical check is reused, in seconds.
const CACHE_TTL: u64 = 300;
/// Longest reason of the site shown to the player.
const MAX_REASON_CHARS: usize = 160;

/// Answer of the trade site.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TradeResponse {
    /// HTTP status.
    pub status: u16,
    /// Headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// Body.
    pub body: String,
}

impl TradeResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Injectable transport of the trade site (tests never touch the network).
pub trait TradeTransport {
    /// Sends one request: a `POST` of `json` if given, otherwise a `GET`.
    ///
    /// # Errors
    ///
    /// [`MarketError::Http`] on a network failure; an error status is returned as is.
    fn send(&self, url: &str, json: Option<&str>) -> Result<TradeResponse, MarketError>;
}

impl TradeTransport for UreqTransport {
    fn send(&self, url: &str, json: Option<&str>) -> Result<TradeResponse, MarketError> {
        self.send_trade(url, json)
    }
}

/// Why a check gave no price.
#[derive(Debug, thiserror::Error)]
pub enum TradeError {
    /// Nothing was sent: the limits leave no room, or a refusal is still recent.
    #[error("trade search paused, try again in {}", readable_wait(*.seconds))]
    Paused {
        /// Seconds before a check is possible.
        seconds: u64,
    },
    /// The site refused (403, 429, 503, or a page instead of data).
    #[error("the trade site refused the search: paused for {}", readable_wait(*.seconds))]
    Refused {
        /// Seconds before a check is possible.
        seconds: u64,
    },
    /// The listings read so far are too old to be followed by the next ones.
    #[error("this search is more than five minutes old: search again")]
    Old,
    /// The site did not accept this search.
    #[error("the trade site did not accept the search: {0}")]
    Rejected(String),
    /// Network failure.
    #[error(transparent)]
    Market(#[from] MarketError),
}

/// One listing's price, as the seller wrote it.
#[derive(Debug, Clone, PartialEq)]
pub struct AskingPrice {
    /// Amount.
    pub amount: f64,
    /// Currency id, the same ids as poe.ninja (`exalted`, `divine`…).
    pub currency: String,
}

/// Result of a price check.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TradeCheck {
    /// Number of listings that match.
    pub total: u64,
    /// The cheapest listings read so far, cheapest first.
    pub listings: Vec<Listing>,
    /// Listings found and not read: [`TradeClient::more`] reads the next ones.
    pub unread: usize,
}

impl TradeCheck {
    /// Prices of the listings read, cheapest first.
    #[must_use]
    pub fn cheapest(&self) -> Vec<AskingPrice> {
        self.listings
            .iter()
            .filter_map(|one| one.price.clone())
            .collect()
    }
}

/// A search already sent: what was read, and what is left to read.
#[derive(Debug)]
struct Kept {
    at: u64,
    search: String,
    ids: Vec<String>,
    check: TradeCheck,
}

/// Client of the trade site. Call it only for a key press or a click of the player, or for the item their mouse
/// rests on when they accepted that (ADR-0022).
#[derive(Debug)]
pub struct TradeClient<T: TradeTransport> {
    transport: T,
    search: RateGuard,
    fetch: RateGuard,
    cache: HashMap<String, Kept>,
}

impl<T: TradeTransport> TradeClient<T> {
    /// A client that sends nothing before `paused_until` (Unix seconds; 0: no pause), the
    /// value of [`TradeClient::paused_until`] saved by the previous run.
    #[must_use]
    pub fn new(transport: T, paused_until: u64) -> Self {
        let mut client = Self {
            transport,
            search: RateGuard::new(SEARCH_RULES),
            fetch: RateGuard::new(FETCH_RULES),
            cache: HashMap::new(),
        };
        client.pause(paused_until);
        client
    }

    /// End of the longest pause asked by the site, in Unix seconds (0: none).
    #[must_use]
    pub fn paused_until(&self) -> u64 {
        self.search.paused_until().max(self.fetch.paused_until())
    }

    /// Searches `league` with `query` (the site's own JSON) and reads the cheapest
    /// listings: two requests at most. `now` is in Unix seconds.
    ///
    /// # Errors
    ///
    /// [`TradeError`]: paused, refused, rejected, or network failure.
    pub fn check(
        &mut self,
        league: &str,
        query: &Value,
        now: u64,
    ) -> Result<TradeCheck, TradeError> {
        let (key, body) = self.key(league, query, now);
        self.search(key, &body, league, now, |ids| ids)
    }

    /// The same two requests, to know what is usually asked: the listings read are taken here and
    /// there among all those the site names (a hundred at most), not only the cheapest.
    ///
    /// # Errors
    ///
    /// Those of [`TradeClient::check`].
    pub fn sample(
        &mut self,
        league: &str,
        query: &Value,
        now: u64,
    ) -> Result<TradeCheck, TradeError> {
        let (key, body) = self.key(league, query, now);
        // Apart from the same search read from the cheapest: `more` would not follow it.
        let key = format!("sample {key}");
        self.search(key, &body, league, now, |ids| spread(ids, LISTINGS_READ))
    }

    fn search(
        &mut self,
        key: String,
        body: &str,
        league: &str,
        now: u64,
        choose: impl FnOnce(Vec<String>) -> Vec<String>,
    ) -> Result<TradeCheck, TradeError> {
        if let Some(kept) = self.cache.get(&key) {
            return Ok(kept.check.clone());
        }
        // Both requests must fit, otherwise the search would be spent for nothing.
        let seconds = self.wait(now);
        if seconds > 0 {
            return Err(TradeError::Paused { seconds });
        }

        let url = format!("{SITE}/api/trade2/search/poe2/{}", percent_encode(league));
        let found: SearchDto = self.request(Policy::Search, &url, Some(body), now)?;
        let mut kept = Kept {
            at: now,
            search: found.id,
            ids: choose(found.result.into_iter().filter(|id| is_token(id)).collect()),
            check: TradeCheck {
                total: found.total,
                ..TradeCheck::default()
            },
        };
        self.read_page(&mut kept, now)?;
        let check = kept.check.clone();
        self.cache.insert(key, kept);
        Ok(check)
    }

    /// Reads the next listings of a search made less than five minutes ago: one request.
    /// An older search has to be made again: its next listings would follow others.
    ///
    /// # Errors
    ///
    /// [`TradeError::Old`], and those of [`TradeClient::check`]; what was read before is kept.
    pub fn more(
        &mut self,
        league: &str,
        query: &Value,
        now: u64,
    ) -> Result<TradeCheck, TradeError> {
        let (key, _) = self.key(league, query, now);
        let Some(mut kept) = self.cache.remove(&key) else {
            return Err(TradeError::Old);
        };
        let seconds = self.fetch.wait(now);
        let read = if seconds > 0 && !kept.ids.is_empty() {
            Err(TradeError::Paused { seconds })
        } else {
            self.read_page(&mut kept, now)
        };
        let check = kept.check.clone();
        self.cache.insert(key, kept);
        read.map(|()| check)
    }

    /// Seconds before a check is possible (0: now).
    #[must_use]
    pub fn wait(&self, now: u64) -> u64 {
        self.search.wait(now).max(self.fetch.wait(now))
    }

    /// Name of a search in the cache, with its body. Old answers are forgotten.
    fn key(&mut self, league: &str, query: &Value, now: u64) -> (String, String) {
        self.cache
            .retain(|_, kept| kept.at <= now && now - kept.at < CACHE_TTL);
        let body = query.to_string();
        (format!("{league}\n{body}"), body)
    }

    fn read_page(&mut self, kept: &mut Kept, now: u64) -> Result<(), TradeError> {
        let page = kept.ids.len().min(LISTINGS_READ);
        if page > 0 {
            let url = format!(
                "{SITE}/api/trade2/fetch/{}?query={}",
                kept.ids[..page].join(","),
                percent_encode(&kept.search)
            );
            let read: FetchDto = self.request(Policy::Fetch, &url, None, now)?;
            kept.ids.drain(..page);
            kept.check.listings.extend(read.listings());
        }
        kept.check.unread = kept.ids.len();
        Ok(())
    }

    fn pause(&mut self, until: u64) {
        self.search.pause(until);
        self.fetch.pause(until);
    }

    fn request<R: for<'a> Deserialize<'a>>(
        &mut self,
        policy: Policy,
        url: &str,
        json: Option<&str>,
        now: u64,
    ) -> Result<R, TradeError> {
        let guard = match policy {
            Policy::Search => &mut self.search,
            Policy::Fetch => &mut self.fetch,
        };
        guard.record_sent(now);
        let response = self.transport.send(url, json)?;
        guard.learn(now, response.status, |name| response.header(name));
        match response.status {
            200 => {
                if let Ok(value) = serde_json::from_str(&response.body) {
                    return Ok(value);
                }
                // A challenge page, or an API that changed: insisting would not help.
                self.pause(now + REFUSAL_PAUSE);
            }
            429 => {
                let until = guard.paused_until();
                self.pause(until);
            }
            403 | 503 => {
                let retry = response
                    .header("retry-after")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                self.pause(now.saturating_add(retry.max(REFUSAL_PAUSE)));
            }
            status => {
                return Err(TradeError::Rejected(
                    refusal_reason(&response.body).unwrap_or_else(|| format!("HTTP {status}")),
                ));
            }
        }
        Err(TradeError::Refused {
            seconds: self.paused_until().saturating_sub(now),
        })
    }
}

#[derive(Clone, Copy)]
enum Policy {
    Search,
    Fetch,
}

/// Link that opens `query` on the trade site, in the player's own browser. Nothing is sent.
#[must_use]
pub fn trade_search_url(league: &str, query: &Value) -> String {
    format!(
        "{TRADE_SEARCH_PREFIX}{}?q={}",
        percent_encode(league),
        percent_encode(&query.to_string())
    )
}

/// `wanted` of `all`, at the same distance from one another, the first and the last included.
fn spread(all: Vec<String>, wanted: usize) -> Vec<String> {
    let last = all.len().saturating_sub(1);
    if all.len() <= wanted || wanted < 2 {
        return all;
    }
    let is_chosen = |at: usize| (0..wanted).any(|step| step * last / (wanted - 1) == at);
    let mut at = 0..;
    all.into_iter()
        .filter(|_| at.next().is_some_and(is_chosen))
        .collect()
}

/// Listing ids come from the site and go back into a URL path: only plain characters.
fn is_token(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn readable_wait(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min", seconds.div_ceil(60))
    }
}

/// The site's own explanation (`{"error":{"message":…}}`), on one bounded line.
fn refusal_reason(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let message = value.pointer("/error/message")?.as_str()?;
    Some(
        message
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_REASON_CHARS)
            .collect(),
    )
}

#[derive(Deserialize)]
struct SearchDto {
    id: String,
    result: Vec<String>,
    #[serde(default)]
    total: u64,
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use serde_json::json;

    use super::*;

    const NOW: u64 = 1_800_000_000;
    const SEARCH: &str = r#"{"id":"Qk3/+==","complexity":4,"result":["a1","b2"],"total":57}"#;
    const LISTINGS: &str = r#"{"result":[
        {"id":"a1","listing":{"price":{"type":"~b/o","amount":5,"currency":"exalted"}},"item":{}},
        null,
        {"id":"odd","listing":{"price":{"amount":null}},"item":{}},
        {"id":"b2","listing":{"price":null},"item":{}},
        {"id":"c3","listing":{"price":{"type":"~b/o","amount":1.5,"currency":"divine"}},"item":{}}
    ]}"#;

    /// URL and body of a request.
    type Call = (String, Option<String>);

    #[derive(Clone, Default)]
    struct Fake {
        answers: Rc<RefCell<Vec<TradeResponse>>>,
        calls: Rc<RefCell<Vec<Call>>>,
    }

    impl Fake {
        fn with(answers: Vec<TradeResponse>) -> Self {
            Self {
                answers: Rc::new(RefCell::new(answers)),
                calls: Rc::default(),
            }
        }

        fn count(&self) -> usize {
            self.calls.borrow().len()
        }
    }

    impl TradeTransport for Fake {
        fn send(&self, url: &str, json: Option<&str>) -> Result<TradeResponse, MarketError> {
            self.calls
                .borrow_mut()
                .push((url.to_owned(), json.map(str::to_owned)));
            Ok(self.answers.borrow_mut().remove(0))
        }
    }

    fn answer(status: u16, body: &str) -> TradeResponse {
        TradeResponse {
            status,
            headers: Vec::new(),
            body: body.to_owned(),
        }
    }

    #[test]
    fn one_check_is_one_search_and_one_page_then_the_cache_answers() {
        let fake = Fake::with(vec![answer(200, SEARCH), answer(200, LISTINGS)]);
        let mut client = TradeClient::new(fake.clone(), 0);
        let query = json!({"query": {}});

        let check = client.check("A B", &query, NOW).expect("prices");
        let again = client.check("A B", &query, NOW + 299).expect("cached");

        assert_eq!(check, again);
        assert_eq!(check.total, 57);
        assert_eq!(
            check.cheapest().len(),
            2,
            "listings without a price are left out"
        );
        assert_eq!(check.cheapest()[1].currency, "divine");
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].0,
            "https://www.pathofexile.com/api/trade2/search/poe2/A%20B"
        );
        assert_eq!(calls[0].1.as_deref(), Some(r#"{"query":{}}"#));
        assert_eq!(
            calls[1].0,
            "https://www.pathofexile.com/api/trade2/fetch/a1,b2?query=Qk3%2F%2B%3D%3D"
        );
    }

    #[test]
    fn a_sample_is_one_page_taken_all_along_the_list() {
        let ids: Vec<String> = (0..100).map(|n| format!("id{n}")).collect();
        let found = json!({"id": "q", "result": ids, "total": 400}).to_string();
        let fake = Fake::with(vec![answer(200, &found), answer(200, LISTINGS)]);
        let mut client = TradeClient::new(fake.clone(), 0);
        let query = json!({"query": {}});

        client.sample("A", &query, NOW).expect("prices");
        client.sample("A", &query, NOW + 1).expect("cached");

        assert_eq!(fake.count(), 2);
        let read = fake.calls.borrow()[1].0.clone();
        assert!(
            read.contains("/fetch/id0,id11,id22,id33,id44,id55,id66,id77,id88,id99?"),
            "{read}"
        );
        assert!(
            matches!(client.more("A", &query, NOW + 2), Err(TradeError::Old)),
            "the next cheapest do not follow a sample"
        );
    }

    fn twelve_found() -> String {
        let ids: Vec<String> = (0..12).map(|n| format!("id{n}")).collect();
        json!({"id": "q", "result": ids, "total": 40}).to_string()
    }

    #[test]
    fn more_reads_only_the_next_page_of_the_same_search() {
        let fake = Fake::with(vec![
            answer(200, &twelve_found()),
            answer(200, LISTINGS),
            answer(200, LISTINGS),
        ]);
        let mut client = TradeClient::new(fake.clone(), 0);

        let first = client.check("L", &json!({}), NOW).expect("first");
        let second = client.more("L", &json!({}), NOW + 5).expect("second");
        let end = client.more("L", &json!({}), NOW + 5).expect("nothing left");

        assert_eq!((first.unread, second.unread), (2, 0));
        assert_eq!(second.listings.len(), 2 * first.listings.len());
        assert_eq!(end, second);
        assert_eq!(fake.count(), 3, "nothing is asked once everything is read");
        assert!(matches!(
            client.more("L", &json!({}), NOW + 400),
            Err(TradeError::Old)
        ));
        assert_eq!(fake.count(), 3);
        assert!(fake.calls.borrow()[2].0.contains("/fetch/id10,id11?"));
    }

    #[test]
    fn a_refused_page_keeps_what_was_read() {
        let fake = Fake::with(vec![
            answer(200, &twelve_found()),
            answer(200, LISTINGS),
            answer(403, ""),
        ]);
        let mut client = TradeClient::new(fake.clone(), 0);
        let first = client.check("L", &json!({}), NOW).expect("first");

        assert!(client.more("L", &json!({}), NOW + 5).is_err());
        assert_eq!(client.wait(NOW + 5), 300);
        assert_eq!(client.check("L", &json!({}), NOW + 6).expect("kept"), first);
        assert_eq!(fake.count(), 3);
    }

    #[test]
    fn no_match_costs_a_single_request() {
        let fake = Fake::with(vec![answer(200, r#"{"id":"x","result":[],"total":0}"#)]);
        let mut client = TradeClient::new(fake.clone(), 0);

        let check = client.check("L", &json!({}), NOW).expect("empty");

        assert_eq!(check, TradeCheck::default());
        assert_eq!(fake.count(), 1);
    }

    #[test]
    fn a_refusal_stops_the_next_checks_without_any_request() {
        for refusal in [
            answer(403, ""),
            answer(503, ""),
            answer(200, "<html>challenge</html>"),
        ] {
            let fake = Fake::with(vec![refusal]);
            let mut client = TradeClient::new(fake.clone(), 0);

            assert!(matches!(
                client.check("L", &json!({}), NOW),
                Err(TradeError::Refused { seconds: 300 })
            ));
            assert!(matches!(
                client.check("L", &json!({"other": 1}), NOW + 100),
                Err(TradeError::Paused { seconds: 200 })
            ));
            assert_eq!(fake.count(), 1);
        }
    }

    #[test]
    fn a_429_obeys_retry_after_and_the_pause_survives_a_restart() {
        let mut limited = answer(429, "");
        limited.headers = vec![("retry-after".to_owned(), "900".to_owned())];
        let mut client = TradeClient::new(Fake::with(vec![limited]), 0);
        assert!(client.check("L", &json!({}), NOW).is_err());

        let restarted = Fake::default();
        let mut client = TradeClient::new(restarted.clone(), client.paused_until());

        assert!(matches!(
            client.check("L", &json!({}), NOW + 60),
            Err(TradeError::Paused { seconds: 840 })
        ));
        assert_eq!(restarted.count(), 0);
    }

    #[test]
    fn a_rejected_search_says_why_and_does_not_pause() {
        let body = r#"{"error":{"code":2,"message":"Invalid query"}}"#;
        let mut client = TradeClient::new(Fake::with(vec![answer(400, body)]), 0);

        let error = client.check("L", &json!({}), NOW).expect_err("400");

        assert!(error.to_string().contains("Invalid query"), "{error}");
        assert_eq!(client.paused_until(), 0);
    }

    #[test]
    fn repeated_presses_stay_under_half_of_the_announced_limits() {
        let answers = (0..20)
            .map(|_| answer(200, r#"{"id":"x","result":[],"total":0}"#))
            .collect();
        let fake = Fake::with(answers);
        let mut client = TradeClient::new(fake.clone(), 0);

        for press in 0..20 {
            let _ = client.check("L", &json!({ "n": press }), NOW);
        }

        assert_eq!(fake.count(), 2, "5 per 10 s announced: 2 used");
    }

    #[test]
    fn the_browser_link_carries_the_whole_query() {
        let url = trade_search_url("A B", &json!({"query": {"type": "Ruby"}}));

        assert_eq!(
            url,
            "https://www.pathofexile.com/trade2/search/poe2/A%20B?q=%7B%22query%22%3A%7B%22type%22%3A%22Ruby%22%7D%7D"
        );
    }
}
