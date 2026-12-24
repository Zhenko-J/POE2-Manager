//! PoE2 market prices through the public poe.ninja economy API.
//!
//! - module `parse`: JSON → domain types ([`League`], [`CurrencyOverview`],
//!   [`ItemOverview`]), tested on recorded real responses.
//! - module `client`: polite HTTP requests (descriptive User-Agent, TTL cache,
//!   conditional ETag requests), the transport being injectable to
//!   test without a network.
//!
//! - module `trade`: asking prices of the trade site, an option that is off by default
//!   (ADR-0005), and the prefilled search link that needs no request.
//!
//! - module `affix_odds`: how often each affix comes, estimates read from PoE2DB when the
//!   player asks (ADR-0010).
//!
//! Out of scope (ADR-0002): no trade automation, no call to the poe.ninja profiles API
//! (forbidden to third parties).

mod affix_odds;
mod client;
mod listing;
mod model;
mod ninja_build;
mod parse;
mod pictures;
mod pobb;
mod rate;
mod trade;

pub use affix_odds::{AffixWeight, affix_page, fetch_affix_weights, parse_affix_weights};
pub use client::{DEFAULT_USER_AGENT, HttpResponse, NinjaClient, Transport, UreqTransport};
pub use listing::{ListedMod, Listing, ModSource};
pub use model::{CurrencyOverview, CurrencyPrice, ItemOverview, ItemPrice, League};
pub use ninja_build::{fetch_ninja_build, ninja_build_id_from_link};
pub use parse::{parse_currency_overview, parse_item_overview, parse_leagues};
pub use pictures::{
    MAX_PICTURE_BYTES, PictureTransport, RANK_MARKS, fetch_picture, fetch_picture_index,
    fetch_portrait, picture_url,
};
pub use pobb::{MAX_POBB_BYTES, fetch_pobb_build, pobb_id_from_link};
pub use trade::{
    AskingPrice, TRADE_SEARCH_PREFIX, TradeCheck, TradeClient, TradeError, TradeResponse,
    TradeTransport, trade_search_url,
};

/// Errors of the market module.
#[derive(Debug, thiserror::Error)]
pub enum MarketError {
    /// JSON response of unexpected shape (the API may have changed).
    #[error(
        "unreadable poe.ninja response ({what}): {source}. The API is not versioned, check its documentation."
    )]
    Parse {
        /// Kind of data read.
        what: &'static str,
        /// Original JSON error.
        source: serde_json::Error,
    },
    /// Readable but absurd data (negative price, division by zero).
    #[error("invalid market data: {0}")]
    InvalidData(String),
    /// Currency missing from the response.
    #[error("unknown currency: \"{0}\"")]
    UnknownCurrency(String),
    /// 404: league or category unknown to poe.ninja.
    #[error("404 on {url}: unknown league or category (see `leagues()` and the poe.ninja docs)")]
    NotFound {
        /// Requested URL.
        url: String,
    },
    /// The site has no build at this address.
    #[error("no build at {url}")]
    NoSuchBuild {
        /// Requested URL.
        url: String,
    },
    /// A pobb.in build id with characters outside `[A-Za-z0-9_-]` or longer than 32.
    #[error("invalid pobb.in build id {0:?}: expected 1 to 32 letters, digits, `-` or `_`")]
    InvalidPobbId(String),
    /// Nothing was sent: poe.ninja refused or did not answer a moment ago.
    #[error("poe.ninja is left alone for {seconds} more seconds: {reason}")]
    Paused {
        /// Seconds before a request is possible.
        seconds: u64,
        /// What happened.
        reason: String,
    },
    /// Network failure or unexpected HTTP status.
    #[error("request to {url} failed: {reason}")]
    Http {
        /// Requested URL.
        url: String,
        /// Readable cause.
        reason: String,
    },
}
