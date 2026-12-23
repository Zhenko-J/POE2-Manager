//! Commands of the Craft tab. Advice only: nothing is ever done in the game (ADR-0002).

use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError, mpsc},
};

use poe2_assistant::{craft::CraftReport, market::PriceLine};

use crate::{
    SETUP_WAIT, Shared, ask_engine, engine::Request, price_commands::prices, prices::PriceRequest,
    slot::Slot, upgrade_commands::Goal,
};

/// Names one request may ask the price of: a plan never has more.
const MAX_MATERIALS: usize = 60;

/// Advice for an item: `text`, or the last one checked in the game when absent.
/// `slot_name`: where it is worn, for a worn item.
#[tauri::command]
pub async fn get_craft_advice(
    text: Option<String>,
    slot_name: Option<String>,
    goal: Goal,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<CraftReport, String> {
    let slot = slot.inner().clone();
    let text = wanted_text(text, &slot)?;
    ask_engine(slot, move |reply| Request::Craft {
        text,
        slot: slot_name,
        focus: goal.into(),
        reply,
    })
    .await
}

/// The item to work on, in English: `text`, or the last one checked in the game when absent.
pub(crate) fn wanted_text(
    text: Option<String>,
    slot: &Slot<Arc<Shared>>,
) -> Result<String, String> {
    match text {
        Some(text) => Ok(poe2_lang::to_english(&text).text),
        None => last_checked(slot),
    }
}

fn last_checked(slot: &Slot<Arc<Shared>>) -> Result<String, String> {
    let shared = slot
        .wait(SETUP_WAIT)
        .ok_or("The app is still starting: try again in a few seconds")?;
    let shown = shared.shown.lock().unwrap_or_else(PoisonError::into_inner);
    if shown.item_text.is_empty() {
        return Err(
            "No item checked yet: hover one in the game and press your overlay key".to_owned(),
        );
    }
    Ok(shown.item_text.clone())
}

/// Prices of currencies, essences and omens from poe.ninja. The trade site is not asked.
#[tauri::command]
pub async fn get_material_prices(
    names: Vec<String>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<BTreeMap<String, PriceLine>, String> {
    if names.len() > MAX_MATERIALS {
        return Err("Too many names".to_owned());
    }
    let slot = slot.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        const STOPPED: &str = "The price search stopped: restart the app";
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Materials(names, reply))
            .map_err(|_| STOPPED.to_owned())?;
        answer.recv().map_err(|_| STOPPED.to_owned())?
    })
    .await
    .map_err(|error| format!("price request failed: {error}"))?
}
