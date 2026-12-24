//! Commands of the Stash tab.

use std::sync::{Arc, mpsc};

use poe2_advisor::{parse_item_header, stack_size};
use poe2_assistant::{
    market::{PriceState, has_reference_price},
    price_check::NOTHING_TO_SEARCH,
    trade::similar_search,
    upgrade::with_budget,
};

use crate::{
    Shared, ask_engine,
    engine::Request,
    price_commands::prices,
    prices::PriceRequest,
    settings::SettingsStore,
    slot::Slot,
    stash::{StashItem, StashStore},
    stash_tabs::StashTab,
    win,
};

const GONE: &str = "This item is no longer in the list";
const PRICES_STOPPED: &str = "The price search stopped: restart the app";

/// An item as the page shows it.
#[derive(serde::Serialize)]
pub struct ShownItem {
    #[serde(flatten)]
    item: StashItem,
    /// Its price is being searched: the mouse rests on it in the game.
    waiting: bool,
}

/// The list as the page shows it.
#[derive(serde::Serialize)]
pub struct StashView {
    /// The items, the last added first.
    items: Vec<ShownItem>,
    /// The tabs seen in the game, the first seen first.
    tabs: Vec<StashTab>,
    /// Whether checked items are added.
    saving: bool,
}

/// The saved items. Does not wait for the engine, which can be busy for seconds.
#[tauri::command]
pub fn get_stash(
    store: tauri::State<'_, Arc<SettingsStore>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> StashView {
    let searched = stash.searched();
    let shown = |mut item: StashItem| {
        // Before what its comparison says: it is about what could be read.
        item.notes.splice(0..0, item.warning());
        ShownItem {
            waiting: searched.as_ref() == Some(&item.id),
            item,
        }
    };
    StashView {
        items: stash.items().into_iter().map(shown).collect(),
        tabs: stash.tabs(),
        saving: store.save_items(),
    }
}

/// The live character: an item compared with another one must be compared again.
#[tauri::command]
pub async fn get_build_id(slot: tauri::State<'_, Slot<Arc<Shared>>>) -> Result<String, String> {
    ask_engine(slot.inner().clone(), Request::BuildId).await
}

/// Turns the saving of checked items on or off.
#[tauri::command]
pub fn set_stash_saving(
    on: bool,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    store
        .set_save_items(on)
        .map_err(|error| format!("{error:#}"))
}

/// Forgets a tab the player no longer has, and its items.
#[tauri::command]
pub fn remove_stash_tab(
    id: String,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    stash.remove_tab(&id).map_err(|error| format!("{error:#}"))
}

/// Removes one item, or everything (`id` absent), the tabs too.
#[tauri::command]
pub fn remove_from_stash(
    id: Option<String>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    stash
        .remove(id.as_deref())
        .map_err(|error| format!("{error:#}"))
}

/// Compares one item again with the live character.
#[tauri::command]
pub async fn recheck_stash_item(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let (message, build) = ask_engine(slot.inner().clone(), move |reply| Request::Recheck {
        text,
        reply,
    })
    .await?;
    stash
        .set_verdict(&id, &message, &build)
        .map_err(|error| format!("{error:#}"))
}

/// Reads the price of one item again on poe.ninja. Returns whether poe.ninja has one:
/// magic and rare items are priced only by the player being on them in the game (ADR-0005, ADR-0022).
#[tauri::command]
pub async fn reprice_stash_item(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<bool, String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let header = parse_item_header(&text).map_err(|error| error.to_string())?;
    if !has_reference_price(&header) {
        return Ok(false);
    }
    let (slot, stash) = (slot.inner().clone(), Arc::clone(stash.inner()));
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Reference(header, stack_size(&text), reply))
            .map_err(|_| PRICES_STOPPED.to_owned())?;
        let line = answer.recv().map_err(|_| PRICES_STOPPED.to_owned())??;
        stash
            .set_price(&id, &line)
            .map(|()| line.state == PriceState::Known)
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("price request failed: {error}"))?
}

/// Opens the search of similar items in the player's browser.
#[tauri::command]
pub async fn open_stash_search(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let item = ask_engine(slot.inner().clone(), move |reply| Request::TradeItem {
        text,
        reply,
    })
    .await?;
    let search = similar_search(&item).ok_or(NOTHING_TO_SEARCH)?;
    open_search(slot.inner().clone(), search.query, None).await
}

/// Opens `query` on the trade site, in the player's browser and league. The app itself
/// sends nothing there; the link can only lead to the trade site.
pub async fn open_search(
    slot: Slot<Arc<Shared>>,
    query: serde_json::Value,
    max_exalted: Option<f64>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Link(with_budget(query, max_exalted), reply))
            .map_err(|_| PRICES_STOPPED.to_owned())?;
        let url = answer.recv().map_err(|_| PRICES_STOPPED.to_owned())??;
        win::open_trade_search(&url)
    })
    .await
    .map_err(|error| format!("search request failed: {error}"))?
}
