//! Commands of the Upgrades tab.

use std::sync::Arc;

use poe2_advisor::Focus;
use poe2_assistant::upgrade::SlotReport;

use crate::{Shared, ask_engine, engine::Request, slot::Slot, stash_commands::open_search};

/// What the player wants most, as the page names it.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    /// Damage and survival alike.
    Balanced,
    /// Damage first.
    Damage,
    /// Survival first.
    Survival,
}

impl From<Goal> for Focus {
    fn from(goal: Goal) -> Self {
        match goal {
            Goal::Balanced => Self::Balanced,
            Goal::Damage => Self::Damage,
            Goal::Survival => Self::Defence,
        }
    }
}

/// What would improve one slot of the live character.
#[tauri::command]
pub async fn get_slot_upgrades(
    slot_name: String,
    goal: Goal,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<SlotReport, String> {
    ask_engine(slot.inner().clone(), move |reply| Request::Upgrades {
        slot: slot_name,
        focus: goal.into(),
        reply,
    })
    .await
}

/// Opens a search of the Upgrades tab in the player's browser.
#[tauri::command]
pub async fn open_upgrade_search(
    query: serde_json::Value,
    max_exalted: Option<f64>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<(), String> {
    open_search(slot.inner().clone(), query, max_exalted).await
}
