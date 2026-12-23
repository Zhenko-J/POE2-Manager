//! Commands of the Market tab: the player's item beside the cheapest listings (ADR-0005).
//!
//! The trade site is asked only by `run_price_check`, on a click: one search and one page, or
//! one more page. Ticking a mod and moving a value ask nothing.

use std::sync::{Arc, Mutex, PoisonError, mpsc};

use poe2_assistant::price_check::{NOTHING_TO_SEARCH, Offer, PriceCard, PricedItem, Ticked};
use poe2_market::Listing;
use poe2_model::TradeItem;

use crate::{
    Shared, ask_engine,
    craft_commands::wanted_text,
    engine::{Request, VerdictView},
    price_commands::prices,
    prices::{Checked, Halt, PriceRequest},
    settings::SettingsStore,
    slot::Slot,
    stash_commands::open_search,
};

const STOPPED: &str = "The price search stopped: restart the app";
const NO_ITEM: &str = "Pick an item first";

/// The item being priced and the listings read for it.
#[derive(Default)]
pub struct Counter(Mutex<Option<Priced>>);

struct Priced {
    item: PricedItem,
    listings: Vec<Listing>,
}

impl Counter {
    fn with<T>(&self, read: impl FnOnce(&mut Priced) -> T) -> Result<T, String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .map(read)
            .ok_or_else(|| NO_ITEM.to_owned())
    }
}

/// The listings read so far.
#[derive(serde::Serialize)]
pub struct Board {
    /// Cheapest first.
    offers: Vec<Offer>,
    /// Number of listings that match on the site.
    total: u64,
    /// Listings found and not read yet.
    unread: usize,
    league: String,
}

/// The player's item as criteria to tick: `text`, or the last one checked in the game when
/// absent. Nothing is asked of the trade site.
#[tauri::command]
pub async fn open_price_check(
    text: Option<String>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    counter: tauri::State<'_, Counter>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<PriceCard, String> {
    let slot = slot.inner().clone();
    let text = wanted_text(text, &slot)?;
    let copied = text.clone();
    let described = ask_engine(slot, move |reply| Request::TradeItem { text, reply }).await;
    // Its own refusal says more than PoB2's: a currency, an unidentified item.
    let item = match described {
        Ok(item) => PricedItem::new(&copied, item)?,
        Err(error) => {
            return Err(PricedItem::new(&copied, TradeItem::default())
                .err()
                .filter(|own| own != NOTHING_TO_SEARCH)
                .unwrap_or(error));
        }
    };
    let skipped = item
        .category()
        .map(|category| store.price_skips(category))
        .unwrap_or_default();
    let card = item.card(&skipped);
    *counter.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Priced {
        item,
        listings: Vec::new(),
    });
    Ok(card)
}

/// Remembers which mods the player looks at on this kind of item. Failing to write it is no
/// reason to refuse the search.
fn remember(item: &PricedItem, ticked: &[Ticked], store: &SettingsStore) {
    if let Some(category) = item.category() {
        let (kept, skipped) = item.choices(ticked);
        if let Err(error) = store.set_price_skips(category, &kept, skipped) {
            eprintln!("cannot remember the mods to price: {error:#}");
        }
    }
}

/// Searches the trade site for listings with everything in `ticked` (`more`: reads the next
/// ones of the same search).
#[tauri::command]
pub async fn run_price_check(
    ticked: Vec<Ticked>,
    may_miss: bool,
    more: bool,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    counter: tauri::State<'_, Counter>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Board, Halt> {
    let item = counter.with(|priced| priced.item.clone())?;
    let query = item.query(&ticked, may_miss)?;
    remember(&item, &ticked, &store);
    let slot = slot.inner().clone();
    let found = tauri::async_runtime::spawn_blocking(move || -> Result<Checked, Halt> {
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Check { query, more, reply })
            .map_err(|_| STOPPED.to_owned())?;
        answer.recv().map_err(|_| STOPPED.to_owned())?
    })
    .await
    .map_err(|error| format!("price request failed: {error}"))??;
    let offers = found
        .check
        .listings
        .iter()
        .map(|one| item.offer(one, found.rates.as_ref()))
        .collect();
    counter.with(|priced| {
        // The player may have picked another item meanwhile.
        if priced.item == item {
            priced.listings = found.check.listings;
        }
    })?;
    Ok(Board {
        offers,
        total: found.check.total,
        unread: found.check.unread,
        league: found.league,
    })
}

/// What one listing would change on the live character. Nothing is asked of the trade site.
#[tauri::command]
pub async fn measure_listing(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    counter: tauri::State<'_, Counter>,
) -> Result<Option<VerdictView>, String> {
    let text = counter
        .with(|priced| {
            let one = priced.listings.iter().find(|one| one.id == id)?;
            Some(priced.item.text_of(one))
        })?
        .ok_or("This listing is not shown any more")?;
    let (message, _) = ask_engine(slot.inner().clone(), move |reply| Request::Recheck {
        text,
        reply,
    })
    .await?;
    Ok(message.verdict)
}

/// Opens the search with these criteria in the player's browser. The app sends nothing.
#[tauri::command]
pub async fn open_price_search(
    ticked: Vec<Ticked>,
    may_miss: bool,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    counter: tauri::State<'_, Counter>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    let item = counter.with(|priced| priced.item.clone())?;
    let query = item.query(&ticked, may_miss)?;
    remember(&item, &ticked, &store);
    open_search(slot.inner().clone(), query, None).await
}
