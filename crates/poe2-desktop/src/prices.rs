//! Price thread: looks prices up off the PoB2 thread, so that a slow network never delays the
//! verdict.
//!
//! poe.ninja prices named items. Magic and rare items can only be priced from the trade site. It is
//! asked only when the player turned that on, one search per key press or click (ADR-0005,
//! ADR-0011); otherwise the answer carries just a link the player can open. A second option, off too,
//! searches by itself the item the mouse rests on in the stash mode (ADR-0022). Every search goes
//! through the same client: the same limits, and a refusal stops them all.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
    sync::mpsc::{self, Sender},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use poe2_advisor::{ItemHeader, Rarity};
use poe2_assistant::{
    market::{PriceLine, pick_league, reference_price},
    trade::{FEW_LISTINGS, SimilarSearch, similar_search, trade_price_line, usual_range},
};
use poe2_market::{
    CurrencyOverview, DEFAULT_USER_AGENT, MarketError, NinjaClient, TradeCheck, TradeClient,
    TradeError, TradeTransport, Transport, UreqTransport, trade_search_url,
};
use poe2_model::TradeItem;

use crate::hover_search::{FRESH, Found};

/// An item whose search failed is not searched again by the mouse alone before, in seconds.
const FAILED: u64 = 300;

/// What to look up for one item.
#[derive(Debug, Clone, PartialEq)]
pub enum PriceJob {
    /// An item poe.ninja may list by name, and the size of the stack.
    Reference(ItemHeader, Option<u32>),
    /// A magic or rare item: only similar listings tell its price.
    Similar(TradeItem),
    /// One of these uniques: the item is not identified.
    OneOf(Vec<ItemHeader>),
}

/// The player's choices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PriceOptions {
    /// League; `None`: the current one.
    pub league: Option<String>,
    /// Ask the trade site for magic and rare items.
    pub trade_search: bool,
    /// Ask it by itself for the item the mouse rests on, in the stash mode.
    pub hover_search: bool,
}

impl PriceOptions {
    /// Whether the player accepted both searches: the one on hover is nothing without the first.
    #[must_use]
    pub fn on_hover(&self) -> bool {
        self.trade_search && self.hover_search
    }
}

/// Answer to one job.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceAnswer {
    /// The price, or why there is none.
    pub line: PriceLine,
    /// Search the player can open in the browser.
    pub search_url: Option<String>,
    /// Price of each item of [`PriceJob::OneOf`], in words.
    pub each: Vec<String>,
}

/// Request sent to the price thread.
pub enum PriceRequest {
    /// Price the item of key press number `.0`.
    Price(u64, PriceJob),
    /// Price an item poe.ninja lists by name, for the stash list. Never the trade site: it is
    /// asked only by a key press on the item (ADR-0005).
    Reference(ItemHeader, Option<u32>, Sender<Result<PriceLine, String>>),
    /// Price currencies, essences and omens by name, for the crafting advice (poe.ninja only).
    Materials(
        Vec<String>,
        Sender<Result<BTreeMap<String, PriceLine>, String>>,
    ),
    /// Names of the active leagues.
    Leagues(Sender<Result<Vec<String>, String>>),
    /// Link that opens this search on the trade site, in the player's league.
    Link(serde_json::Value, Sender<Result<String, String>>),
    /// Search the trade site for the Market tab, or read the next listings (`more`). Only on a
    /// click of the player.
    Check {
        query: serde_json::Value,
        more: bool,
        reply: Sender<Result<Checked, Halt>>,
    },
    /// Search the item the mouse rests on in the stash mode, unless it was done (ADR-0022).
    Hover {
        /// Text of the item, which says whether it was searched already.
        text: String,
        item: TradeItem,
        /// Whether the mouse is still on it: asked at the last moment.
        is_wanted: Box<dyn Fn() -> bool + Send>,
        reply: Sender<Found>,
    },
    /// Change the options.
    Configure(PriceOptions),
}

/// Listings read for the Market tab.
#[derive(Debug)]
pub struct Checked {
    /// What was read.
    pub check: TradeCheck,
    /// League searched.
    pub league: String,
    /// Exchange rates, when poe.ninja answers.
    pub rates: Option<CurrencyOverview>,
}

/// Why the Market tab got no listing.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Halt {
    /// The reason, ready to show.
    pub message: String,
    /// Seconds before asking again is possible (0: at once).
    pub wait: u64,
}

impl From<String> for Halt {
    fn from(message: String) -> Self {
        Self { message, wait: 0 }
    }
}

struct Prices<N: Transport, T: TradeTransport> {
    ninja: NinjaClient<N>,
    trade: TradeClient<T>,
    options: PriceOptions,
    /// What the mouse alone had searched: the answer, and until when it is given again.
    hovered: HashMap<String, (u64, PriceLine)>,
}

impl<N: Transport, T: TradeTransport> Prices<N, T> {
    fn answer(&mut self, job: &PriceJob, now: u64) -> PriceAnswer {
        let outcome = match job {
            PriceJob::Reference(header, stack) => self.reference(header, *stack),
            PriceJob::Similar(item) => self.similar(item, now),
            PriceJob::OneOf(headers) => self.one_of(headers),
        };
        outcome.unwrap_or_else(|error| PriceAnswer {
            line: PriceLine::unknown("Price unavailable", &reason(&error)),
            search_url: None,
            each: Vec::new(),
        })
    }

    /// An unidentified unique: what each possible one is worth, and the best of them. The line
    /// has no value to add up, because the item may be the cheapest one.
    fn one_of(&mut self, headers: &[ItemHeader]) -> Result<PriceAnswer> {
        let mut lines = Vec::new();
        for header in headers {
            lines.push(self.reference(header, None)?.line);
        }
        let worth = |line: &PriceLine| line.exalted.unwrap_or(-1.0);
        let best = lines
            .iter()
            .filter(|line| line.exalted.is_some())
            .max_by(|a, b| worth(a).total_cmp(&worth(b)));
        Ok(PriceAnswer {
            line: match best {
                Some(best) => PriceLine::known(
                    &format!("Up to {}", best.headline),
                    "Asking prices once identified. Nobody knows how often each one drops",
                ),
                None => PriceLine::unknown("No known price", "none of them is listed on poe.ninja"),
            },
            search_url: None,
            each: lines
                .into_iter()
                .map(|line| match line.exalted {
                    Some(_) => line.headline,
                    None => "no price".to_owned(),
                })
                .collect(),
        })
    }

    fn league(&mut self) -> Result<String> {
        pick_league(&mut self.ninja, self.options.league.clone())
    }

    fn reference(&mut self, header: &ItemHeader, stack: Option<u32>) -> Result<PriceAnswer> {
        let league = self.league()?;
        let found = reference_price(&mut self.ninja, &league, header, stack)?;
        Ok(PriceAnswer {
            line: found.unwrap_or_else(|| {
                PriceLine::unknown(
                    "No known price",
                    &format!("not listed on poe.ninja, {league}"),
                )
            }),
            search_url: None,
            each: Vec::new(),
        })
    }

    /// The first failure stops: the next names would most likely fail the same way.
    fn materials(&mut self, names: Vec<String>) -> Result<BTreeMap<String, PriceLine>> {
        names
            .into_iter()
            .map(|name| {
                let header = ItemHeader {
                    item_class: None,
                    rarity: Rarity::Other("Currency".to_owned()),
                    name: name.clone(),
                    base_type: None,
                };
                Ok((name, self.reference(&header, None)?.line))
            })
            .collect()
    }

    fn check(&mut self, query: &serde_json::Value, more: bool, now: u64) -> Result<Checked, Halt> {
        if !self.options.trade_search {
            return Err("the trade price search is off (Settings)".to_owned().into());
        }
        let league = self.league().map_err(|error| format!("{error:#}"))?;
        let found = if more {
            self.trade.more(&league, query, now)
        } else {
            self.trade.check(&league, query, now)
        };
        let check = found.map_err(|error| Halt {
            message: error.to_string(),
            wait: match error {
                TradeError::Paused { seconds } | TradeError::Refused { seconds } => seconds,
                TradeError::Old | TradeError::Rejected(_) | TradeError::Market(_) => 0,
            },
        })?;
        Ok(Checked {
            check,
            rates: self.ninja.currency(&league, "Currency").ok(),
            league,
        })
    }

    fn similar(&mut self, item: &TradeItem, now: u64) -> Result<PriceAnswer> {
        let Some(search) = similar_search(item) else {
            return Ok(PriceAnswer {
                line: PriceLine::unknown("No known price", "nothing to search on this item"),
                search_url: None,
                each: Vec::new(),
            });
        };
        let league = self.league()?;
        let line = if self.options.trade_search {
            self.usual(&league, &search, now)
                .unwrap_or_else(|error| refused(&error))
        } else {
            // Nothing to say: the card offers the search on the site.
            PriceLine::unknown("", "")
        };
        Ok(PriceAnswer {
            line,
            search_url: Some(trade_search_url(&league, &search.query)),
            each: Vec::new(),
        })
    }

    /// What is usually asked for similar items, in few words. One search.
    fn usual(
        &mut self,
        league: &str,
        search: &SimilarSearch,
        now: u64,
    ) -> Result<PriceLine, TradeError> {
        let check = self.trade.sample(league, &search.query, now)?;
        let rates = self.ninja.currency(league, "Currency").ok();
        let line = trade_price_line(&check, &search.criteria, league, rates.as_ref());
        let detail = if check.total == 0 {
            String::new()
        } else {
            let asked = check.cheapest();
            let range = rates.as_ref().and_then(|rates| usual_range(&asked, rates));
            let range = range.map_or_else(String::new, |range| format!(", {range}"));
            let is_few = !asked.is_empty() && asked.len() < FEW_LISTINGS;
            let few = if is_few { ", too few to be sure" } else { "" };
            format!("{} similar for sale{range}{few}", check.total)
        };
        Ok(PriceLine { detail, ..line })
    }

    /// The price of the item the mouse rests on. It is searched once: the answer is then given
    /// again, and a failure is not tried again before a while.
    fn hover(
        &mut self,
        text: &str,
        item: &TradeItem,
        is_wanted: &dyn Fn() -> bool,
        now: u64,
    ) -> Found {
        if !self.options.on_hover() {
            return Found::Dropped;
        }
        self.hovered.retain(|_, (until, _)| now < *until);
        if let Some((_, line)) = self.hovered.get(text) {
            return Found::Line(line.clone());
        }
        let Some(search) = similar_search(item) else {
            let nothing = "nothing to search on this item";
            return Found::Line(PriceLine::unknown("No known price", nothing));
        };
        let league = match self.league() {
            Ok(league) => league,
            Err(error) => {
                return Found::Line(PriceLine::unknown("Price unavailable", &reason(&error)));
            }
        };
        // The mouse may have left while something else was looked up.
        if !is_wanted() {
            return Found::Dropped;
        }
        let (line, kept) = match self.usual(&league, &search, now) {
            Ok(line) => (line, FRESH),
            Err(TradeError::Paused { seconds } | TradeError::Refused { seconds }) => {
                return Found::Later(seconds);
            }
            Err(error) => (refused(&error), FAILED),
        };
        self.hovered
            .insert(text.to_owned(), (now + kept, line.clone()));
        Found::Line(line)
    }

    fn configure(&mut self, options: PriceOptions) {
        if options.league != self.options.league {
            self.hovered.clear();
        }
        self.options = options;
    }
}

/// Why the trade site gave no price.
fn refused(error: &TradeError) -> PriceLine {
    if let TradeError::Market(error) = error {
        eprintln!("no price: {error}");
        return PriceLine::unknown("No price", "the trade site does not answer");
    }
    PriceLine::unknown("No price", &error.to_string())
}

/// Why there is no price, in a few words: the addresses and the codes go to the report.
fn reason(error: &anyhow::Error) -> String {
    let market = error.chain().find_map(|cause| cause.downcast_ref());
    let said = match market {
        // A league that does not exist any more, and so on.
        None => return format!("{error:#}"),
        Some(MarketError::Http { .. } | MarketError::Paused { .. }) => "poe.ninja does not answer",
        Some(_) => "",
    };
    eprintln!("no price: {error:#}");
    said.to_owned()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Spawns the price thread. `on_price` receives each answer with its key press number.
/// `pause_file` remembers a pause asked by the trade site, so that restarting the app
/// does not send requests during it.
///
/// # Errors
///
/// The thread cannot be created.
pub fn spawn(
    options: PriceOptions,
    pause_file: PathBuf,
    on_price: impl Fn(u64, PriceAnswer) + Send + 'static,
) -> Result<Sender<PriceRequest>> {
    let (tx, rx) = mpsc::channel::<PriceRequest>();
    thread::Builder::new()
        .name("poe2-prices".to_owned())
        .spawn(move || {
            let paused_until = fs::read_to_string(&pause_file)
                .ok()
                .and_then(|text| text.trim().parse().ok())
                .unwrap_or(0);
            let mut prices = Prices {
                ninja: NinjaClient::new(UreqTransport::default()),
                trade: TradeClient::new(
                    UreqTransport::without_redirects(DEFAULT_USER_AGENT),
                    paused_until,
                ),
                options,
                hovered: HashMap::new(),
            };
            for request in rx {
                let before = prices.trade.paused_until();
                match request {
                    PriceRequest::Price(press, job) => {
                        on_price(press, prices.answer(&job, unix_now()));
                    }
                    PriceRequest::Check { query, more, reply } => {
                        let _ = reply.send(prices.check(&query, more, unix_now()));
                    }
                    PriceRequest::Leagues(reply) => {
                        let leagues = prices
                            .ninja
                            .leagues()
                            .map(|list| list.into_iter().map(|league| league.id).collect())
                            .map_err(|error| error.to_string());
                        // A dropped receiver means the page stopped waiting.
                        let _ = reply.send(leagues);
                    }
                    PriceRequest::Reference(header, stack, reply) => {
                        let line = prices
                            .reference(&header, stack)
                            .map(|answer| answer.line)
                            .map_err(|error| format!("{error:#}"));
                        let _ = reply.send(line);
                    }
                    PriceRequest::Materials(names, reply) => {
                        let lines = prices
                            .materials(names)
                            .map_err(|error| format!("{error:#}"));
                        let _ = reply.send(lines);
                    }
                    PriceRequest::Link(query, reply) => {
                        let link = prices
                            .league()
                            .map(|league| trade_search_url(&league, &query))
                            .map_err(|error| format!("{error:#}"));
                        let _ = reply.send(link);
                    }
                    PriceRequest::Hover {
                        text,
                        item,
                        is_wanted,
                        reply,
                    } => {
                        let _ = reply.send(prices.hover(&text, &item, &is_wanted, unix_now()));
                    }
                    PriceRequest::Configure(options) => prices.configure(options),
                }
                let after = prices.trade.paused_until();
                if after != before
                    && let Err(error) = fs::write(&pause_file, after.to_string())
                {
                    eprintln!("cannot remember the trade site pause: {error}");
                }
            }
        })
        .context("creating the price thread")?;
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use poe2_assistant::market::PriceState;
    use poe2_market::{HttpResponse, MarketError, TRADE_SEARCH_PREFIX, TradeResponse};
    use poe2_model::TradeMod;

    use super::*;

    struct Ninja;

    impl Transport for Ninja {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            let body = if url.ends_with("/leagues") {
                r#"[{"id":"Now","name":"Now"}]"#
            } else {
                r#"{"core":{"primary":"divine"},"items":[{"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"}],
                "lines":[{"id":"divine","primaryValue":1.0},{"id":"exalted","primaryValue":0.01}]}"#
            };
            Ok(HttpResponse {
                status: 200,
                etag: None,
                body: body.to_owned(),
            })
        }
    }

    /// Counts what reaches the trade site.
    #[derive(Clone, Default)]
    struct Trade(Rc<Cell<usize>>);

    impl TradeTransport for Trade {
        fn send(&self, _: &str, json: Option<&str>) -> Result<TradeResponse, MarketError> {
            self.0.set(self.0.get() + 1);
            let body = if json.is_some() {
                r#"{"id":"q","result":["a"],"total":1}"#
            } else {
                r#"{"result":[{"listing":{"price":{"amount":5,"currency":"exalted"}}}]}"#
            };
            Ok(TradeResponse {
                status: 200,
                headers: Vec::new(),
                body: body.to_owned(),
            })
        }
    }

    fn prices(trade_search: bool) -> (Prices<Ninja, Trade>, Trade) {
        let trade = Trade::default();
        let prices = Prices {
            ninja: NinjaClient::new(Ninja),
            trade: TradeClient::new(trade.clone(), 0),
            options: PriceOptions {
                league: None,
                trade_search,
                hover_search: trade_search,
            },
            hovered: HashMap::new(),
        };
        (prices, trade)
    }

    fn ring(value: f64) -> TradeItem {
        TradeItem {
            category: Some("accessory.ring".to_owned()),
            mods: vec![TradeMod {
                ids: vec!["explicit.stat_1".to_owned()],
                value: Some(value),
                ..TradeMod::default()
            }],
            ..TradeItem::default()
        }
    }

    fn rare() -> PriceJob {
        PriceJob::Similar(ring(50.0))
    }

    #[test]
    fn with_the_option_off_the_trade_site_is_never_asked_but_the_link_is_there() {
        let (mut prices, trade) = prices(false);

        let answer = prices.answer(&rare(), 1_000);

        assert_eq!(trade.0.get(), 0);
        assert_eq!(answer.line.state, PriceState::Unknown);
        assert_eq!(answer.line.headline, "", "the link says it all");
        let url = answer.search_url.expect("link");
        assert!(url.starts_with(TRADE_SEARCH_PREFIX), "{url}");
        assert!(url.contains("/Now?q="), "{url}");
    }

    /// A trade site that does not answer.
    struct Silent;
    impl TradeTransport for Silent {
        fn send(&self, url: &str, _: Option<&str>) -> Result<TradeResponse, MarketError> {
            Err(MarketError::Http {
                url: url.to_owned(),
                reason: "io: refused (os error 10061)".to_owned(),
            })
        }
    }

    #[test]
    fn a_trade_site_that_does_not_answer_is_said_beside_the_link() {
        let mut prices = Prices {
            ninja: NinjaClient::new(Ninja),
            trade: TradeClient::new(Silent, 0),
            options: PriceOptions {
                trade_search: true,
                ..PriceOptions::default()
            },
            hovered: HashMap::new(),
        };

        let answer = prices.answer(&rare(), 1_000);

        assert_eq!(answer.line.headline, "No price");
        assert_eq!(answer.line.detail, "the trade site does not answer");
        assert!(answer.search_url.is_some());
    }

    #[test]
    fn without_a_network_the_card_says_it_in_a_few_words() {
        let http = MarketError::Http {
            url: "https://poe.ninja/x".to_owned(),
            reason: "io: refused (os error 10061)".to_owned(),
        };
        let error = anyhow::Error::from(http).context("list of leagues");
        assert_eq!(reason(&error), "poe.ninja does not answer");
        let league = anyhow::anyhow!("the league `Old` is over");
        assert_eq!(reason(&league), "the league `Old` is over");
    }

    #[test]
    fn with_the_option_on_one_press_is_one_search_and_one_page() {
        let (mut prices, trade) = prices(true);

        let answer = prices.answer(&rare(), 1_000);

        assert_eq!(trade.0.get(), 2);
        assert_eq!(answer.line.headline, "about 5.0 exalted");
        assert!(answer.search_url.is_some());
    }

    #[test]
    fn the_market_tab_asks_nothing_while_the_option_is_off() {
        let query = serde_json::json!({});
        let (mut prices, trade) = self::prices(false);
        assert!(prices.check(&query, false, 1_000).is_err());
        assert_eq!(trade.0.get(), 0);

        let (mut prices, trade) = self::prices(true);
        let found = prices.check(&query, false, 1_000).expect("listings");
        assert_eq!((found.check.listings.len(), trade.0.get()), (1, 2));
        assert!(prices.check(&query, true, 1_001).is_ok());
        assert_eq!(trade.0.get(), 2, "everything was read already");
    }

    #[test]
    fn the_market_tab_is_told_how_long_to_wait() {
        let (mut prices, _) = self::prices(true);
        for n in 0..2 {
            let query = serde_json::json!({ "n": n });
            assert!(prices.check(&query, false, 1_000).is_ok());
        }

        let halt = prices
            .check(&serde_json::json!({"n": 3}), false, 1_000)
            .expect_err("paused");

        assert!(halt.wait > 0 && halt.message.contains("paused"), "{halt:?}");
    }

    #[test]
    fn crafting_materials_are_priced_by_name_and_never_on_the_trade_site() {
        let (mut prices, trade) = prices(true);

        let lines = prices
            .materials(vec!["Exalted Orb".to_owned(), "Omen of Nothing".to_owned()])
            .expect("prices");

        assert_eq!(lines["Exalted Orb"].state, PriceState::Known);
        assert_eq!(lines["Omen of Nothing"].state, PriceState::Unknown);
        assert_eq!(trade.0.get(), 0);
    }

    #[test]
    fn an_unidentified_unique_is_worth_up_to_the_best_one_and_adds_nothing_to_the_total() {
        let (mut prices, trade) = prices(true);
        let named = |name: &str| ItemHeader {
            item_class: None,
            rarity: Rarity::Other("Currency".to_owned()),
            name: name.to_owned(),
            base_type: None,
        };
        let job = PriceJob::OneOf(vec![named("Exalted Orb"), named("X"), named("Divine Orb")]);

        let answer = prices.answer(&job, 1_000);

        assert_eq!(answer.each[1], "no price");
        assert_eq!(answer.line.headline, format!("Up to {}", answer.each[2]));
        assert_eq!((answer.line.exalted, trade.0.get()), (None, 0));
    }

    #[test]
    fn a_named_item_never_reaches_the_trade_site() {
        let (mut prices, trade) = prices(true);
        let header =
            poe2_advisor::parse_item_header("Rarity: Currency\nExalted Orb").expect("header");

        let answer = prices.answer(&PriceJob::Reference(header, Some(200)), 1_000);

        assert_eq!(answer.line.headline, "2.0 divine");
        assert_eq!(trade.0.get(), 0);
    }

    /// One search is two requests: the list, then a page of it.
    const ONE_SEARCH: usize = 2;

    #[test]
    fn the_item_the_mouse_rests_on_is_searched_once() {
        let (mut prices, trade) = prices(true);

        let found = prices.hover("a ring", &ring(50.0), &|| true, 1_000);
        let Found::Line(line) = &found else {
            panic!("{found:?}")
        };
        assert_eq!(line.headline, "about 5.0 exalted");
        assert_eq!(trade.0.get(), ONE_SEARCH);

        // Long after the client has forgotten its answer.
        let again = prices.hover("a ring", &ring(50.0), &|| true, 1_000 + FRESH - 1);
        assert_eq!((again, trade.0.get()), (found, ONE_SEARCH));

        prices.hover("a ring", &ring(50.0), &|| true, 1_000 + FRESH);
        assert_eq!(trade.0.get(), 2 * ONE_SEARCH);
    }

    #[test]
    fn a_mouse_that_left_or_a_mode_that_stopped_sends_nothing() {
        let (mut prices, trade) = prices(true);
        let found = prices.hover("a ring", &ring(50.0), &|| false, 1_000);
        assert_eq!((found, trade.0.get()), (Found::Dropped, 0));
    }

    #[test]
    fn the_consent_given_for_the_key_is_not_one_for_the_mouse() {
        for (trade_search, hover_search) in [(true, false), (false, true), (false, false)] {
            let (mut prices, trade) = prices(true);
            prices.configure(PriceOptions {
                league: None,
                trade_search,
                hover_search,
            });
            let found = prices.hover("a ring", &ring(50.0), &|| true, 1_000);
            assert_eq!((found, trade.0.get()), (Found::Dropped, 0));
        }
    }

    #[test]
    fn the_mouse_and_the_key_share_one_allowance_and_then_nothing_is_sent() {
        let (mut prices, trade) = prices(true);
        let mut sent = 0;
        let mut later = None;
        for n in 0..10 {
            let item = ring(50.0 + 10.0 * f64::from(n));
            if n % 2 == 0 {
                prices.answer(&PriceJob::Similar(item), 1_000);
            } else if let Found::Later(seconds) =
                prices.hover(&n.to_string(), &item, &|| true, 1_000)
            {
                later = Some(seconds);
            }
            sent = sent.max(trade.0.get());
        }
        assert!(sent <= 5 * ONE_SEARCH, "{sent} requests at once");
        let seconds = later.expect("the allowance of a moment is small");

        // Nothing was asked for it: once it is possible, the same item is searched.
        let before = trade.0.get();
        let found = prices.hover("9", &ring(140.0), &|| true, 1_000 + seconds);
        assert!(matches!(found, Found::Line(_)), "{found:?}");
        assert_eq!(trade.0.get(), before + ONE_SEARCH);
    }

    /// A trade site that refuses, and counts.
    #[derive(Clone, Default)]
    struct Closed(Rc<Cell<usize>>, u16);
    impl TradeTransport for Closed {
        fn send(&self, _: &str, _: Option<&str>) -> Result<TradeResponse, MarketError> {
            self.0.set(self.0.get() + 1);
            Ok(TradeResponse {
                status: self.1,
                headers: Vec::new(),
                body: String::new(),
            })
        }
    }

    fn on_hover<T: TradeTransport>(site: T) -> Prices<Ninja, T> {
        Prices {
            ninja: NinjaClient::new(Ninja),
            trade: TradeClient::new(site, 0),
            options: PriceOptions {
                league: None,
                trade_search: true,
                hover_search: true,
            },
            hovered: HashMap::new(),
        }
    }

    #[test]
    fn a_refusal_stops_every_search_for_a_while() {
        for status in [403, 429] {
            let site = Closed(Rc::default(), status);
            let mut prices = on_hover(site.clone());
            let first = prices.hover("a ring", &ring(50.0), &|| true, 1_000);
            assert!(matches!(first, Found::Later(1..)), "{status}: {first:?}");
            for n in 0..20 {
                let found = prices.hover(&n.to_string(), &ring(f64::from(n)), &|| true, 1_010);
                assert!(matches!(found, Found::Later(1..)), "{status}: {found:?}");
            }
            prices.answer(&rare(), 1_010); // the key neither
            assert_eq!(site.0.get(), 1, "{status}");
        }
    }

    #[test]
    fn a_site_that_does_not_answer_is_not_asked_again_at_each_rest() {
        let mut prices = on_hover(Silent);
        let first = prices.hover("a ring", &ring(50.0), &|| true, 1_000);
        let Found::Line(line) = &first else {
            panic!("{first:?}")
        };
        assert_eq!(line.detail, "the trade site does not answer");
        assert_eq!(prices.hovered["a ring"].0, 1_000 + FAILED);
    }
}
