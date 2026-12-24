//! Commands of the "Prices" settings: league, trade price search (ADR-0005) and the one on hover (ADR-0022).

use std::sync::{Arc, mpsc};

use crate::{
    SETUP_WAIT, Shared,
    prices::{PriceOptions, PriceRequest},
    settings::SettingsStore,
    slot::Slot,
};

const NO_PRICES: &str = "Prices are turned off for this run (--no-prices)";

/// The price settings, as the page shows them.
#[derive(serde::Serialize)]
pub struct PriceSettings {
    /// League chosen by the player; `None`: the current one.
    league: Option<String>,
    /// Whether the trade site is asked for magic and rare items.
    trade_search: bool,
    /// Whether it is also asked when the mouse rests on one, in the stash mode.
    hover_search: bool,
}

/// The price thread, once the app has started.
pub fn prices(slot: &Slot<Arc<Shared>>) -> Result<mpsc::Sender<PriceRequest>, String> {
    slot.wait(SETUP_WAIT)
        .ok_or("The app is still starting: try again in a few seconds")?
        .prices
        .clone()
        .ok_or_else(|| NO_PRICES.to_owned())
}

/// The remembered price settings.
#[tauri::command]
pub fn get_price_settings(store: tauri::State<'_, Arc<SettingsStore>>) -> PriceSettings {
    let PriceOptions {
        league,
        trade_search,
        hover_search,
    } = store.prices();
    PriceSettings {
        league,
        trade_search,
        hover_search,
    }
}

/// Active leagues, from poe.ninja.
#[tauri::command]
pub async fn get_leagues(slot: tauri::State<'_, Slot<Arc<Shared>>>) -> Result<Vec<String>, String> {
    let slot = slot.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, answer) = mpsc::channel();
        let stopped = |_| "The price search stopped: restart the app".to_owned();
        prices(&slot)?
            .send(PriceRequest::Leagues(reply))
            .map_err(|_| stopped(mpsc::RecvError))?;
        answer.recv().map_err(stopped)?
    })
    .await
    .map_err(|error| format!("league request failed: {error}"))?
}

/// Applies and remembers the price settings. Returns a warning when they apply to this run
/// but could not be saved. `hover_search` left out is off: nobody accepted it.
#[tauri::command]
pub async fn set_price_settings(
    league: Option<String>,
    trade_search: bool,
    hover_search: Option<bool>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Option<String>, String> {
    let options = PriceOptions {
        league: league.filter(|name| !name.trim().is_empty()),
        trade_search,
        // Without the first one, the second has nothing to search with.
        hover_search: trade_search && hover_search.unwrap_or(false),
    };
    prices(slot.inner())?
        .send(PriceRequest::Configure(options.clone()))
        .map_err(|_| "The price search stopped: restart the app".to_owned())?;
    Ok(store.set_prices(options.clone()).err().map(|error| {
        store.keep_prices_in_memory(options);
        format!("In use now, but could not be remembered for the next run: {error:#}")
    }))
}
