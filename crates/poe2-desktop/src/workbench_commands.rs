//! Workbench of the Craft tab: the player changes an item on its card, on a copy. Advice only:
//! nothing is ever done in the game (ADR-0002).

use std::sync::{Arc, Mutex, PoisonError};

use poe2_advisor::Focus;
use poe2_assistant::{
    chances::CraftPool,
    workbench::{ChangeView, Wish, Workbench},
};
use poe2_market::AffixWeight;

use crate::{
    Shared, ask_engine,
    chances::{SharedEstimates, read_estimates},
    craft_commands::wanted_text,
    engine::Request,
    settings::SettingsStore,
    slot::Slot,
    upgrade_commands::Goal,
};

/// The item last measured, so that each change is answered at once.
#[derive(Default)]
pub struct Measured(Mutex<Option<(Asked, Arc<CraftPool>)>>);

#[derive(Clone, PartialEq)]
struct Asked {
    text: String,
    slot: Option<String>,
    focus: Focus,
}

impl Measured {
    fn get(&self, asked: &Asked) -> Option<Arc<CraftPool>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(kept, _)| kept == asked)
            .map(|(_, pool)| Arc::clone(pool))
    }

    fn keep(&self, asked: Asked, pool: Arc<CraftPool>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((asked, pool));
    }
}

async fn measure(
    asked: Asked,
    slot: Slot<Arc<Shared>>,
    measured: &Measured,
) -> Result<Arc<CraftPool>, String> {
    let Asked {
        text,
        slot: worn,
        focus,
    } = asked.clone();
    let pool = ask_engine(slot, move |reply| Request::CraftPool {
        text,
        slot: worn,
        focus,
        reply,
    })
    .await?;
    let pool = Arc::new(pool);
    measured.keep(asked, Arc::clone(&pool));
    Ok(pool)
}

/// The estimates for this item, when the player asked for them. Without them the ways are the
/// same: a page that cannot be read is no reason to refuse.
async fn estimates_for(
    pool: &CraftPool,
    estimates: &SharedEstimates,
    store: &SettingsStore,
) -> Option<Vec<AffixWeight>> {
    if !store.craft_chances() {
        return None;
    }
    let page = pool.page().ok()?;
    read_estimates(Arc::clone(estimates), page)
        .await
        .inspect_err(|error| eprintln!("workbench without estimates: {error}"))
        .ok()
}

/// What can be changed on an item, given as to `get_craft_advice`. Always measured again: the
/// character may have changed.
#[tauri::command]
pub async fn open_workbench(
    text: Option<String>,
    slot_name: Option<String>,
    goal: Goal,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    measured: tauri::State<'_, Measured>,
    estimates: tauri::State<'_, SharedEstimates>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Workbench, String> {
    let slot = slot.inner().clone();
    let asked = Asked {
        text: wanted_text(text, &slot)?,
        slot: slot_name,
        focus: goal.into(),
    };
    let pool = measure(asked, slot, &measured).await?;
    let known = estimates_for(&pool, &estimates, &store).await;
    Ok(pool.workbench(known.as_deref()))
}

/// How to make one change, and the item once it is done.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri hands over each state on its own
pub async fn plan_craft_change(
    text: Option<String>,
    slot_name: Option<String>,
    goal: Goal,
    wish: Wish,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    measured: tauri::State<'_, Measured>,
    estimates: tauri::State<'_, SharedEstimates>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<ChangeView, String> {
    let slot = slot.inner().clone();
    let asked = Asked {
        text: wanted_text(text, &slot)?,
        slot: slot_name,
        focus: goal.into(),
    };
    let pool = match measured.get(&asked) {
        Some(pool) => pool,
        None => measure(asked.clone(), slot, &measured).await?,
    };
    let known = estimates_for(&pool, &estimates, &store).await;
    Ok(pool.plan(&asked.text, &wish, known.as_deref()))
}
