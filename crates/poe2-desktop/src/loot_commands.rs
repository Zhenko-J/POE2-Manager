//! Commands of the Loot filter tab. Prices come from poe.ninja only, when the player asks.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use poe2_assistant::{
    loot::{LootPlan, Priced, Sorted, loot_prices},
    market::pick_league,
};
use poe2_filter::{COLOURS, Filter, Look, SHAPES};
use poe2_market::{NinjaClient, UreqTransport};

use crate::{
    loot_files::{LootStore, Made, Source},
    settings::SettingsStore,
};

/// poe.ninja refreshes its prices about every hour.
const PRICES_LAST: Duration = Duration::from_secs(30 * 60);
/// Longest text taken from the page.
const MAX_TEXT: usize = 200;
/// Names offered while the player types.
const FOUND: usize = 12;
const MAX_TIERS: usize = 8;
const MAX_PERSONAL: usize = 1_000;

/// Prices already read, kept apart from the price thread: reading them all takes seconds, and
/// an item checked in the game must not wait for it.
#[derive(Default)]
pub struct LootPrices(Mutex<Option<Known>>);

#[derive(Clone)]
struct Known {
    /// League chosen in the settings when they were read.
    chosen: Option<String>,
    league: String,
    items: Arc<Vec<Priced>>,
    read: Instant,
}

/// The tab, as the page shows it.
#[derive(serde::Serialize)]
pub struct LootView {
    folder: String,
    /// Whether the folder exists.
    found: bool,
    sources: Vec<Source>,
    sounds: Vec<String>,
    plan: LootPlan,
    made: Option<Made>,
    colours: Vec<&'static str>,
    shapes: Vec<&'static str>,
}

/// A rule of the player's filter.
#[derive(serde::Serialize)]
pub struct RuleView {
    key: String,
    note: String,
    hidden: bool,
    look: Look,
    /// An item it matches, to show the look on.
    sample: String,
    conditions: Vec<String>,
}

/// Items by price.
#[derive(serde::Serialize)]
pub struct Piles {
    league: String,
    sorted: Sorted,
}

/// A base type, to choose by name.
#[derive(serde::Serialize)]
pub struct FoundBase {
    shown: String,
    english: String,
}

fn said(error: &anyhow::Error) -> String {
    format!("{error:#}")
}

fn view(store: &LootStore) -> LootView {
    let folder = store.folder().unwrap_or_default();
    LootView {
        found: folder.is_dir(),
        folder: folder.to_string_lossy().into_owned(),
        sources: store.sources(),
        sounds: store.sounds(),
        plan: store.plan(),
        made: store.made(),
        colours: COLOURS.to_vec(),
        shapes: SHAPES.to_vec(),
    }
}

/// Runs `work`, which reads files or the network, away from the window.
async fn away<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("the loot filter stopped: {error}"))?
}

fn check(plan: &LootPlan) -> Result<(), String> {
    let numbers = plan.tiers.iter().map(|tier| tier.from);
    let bad = |value: f64| !value.is_finite() || value < 0.0;
    if plan.tiers.len() > MAX_TIERS || plan.personal.len() > MAX_PERSONAL {
        return Err("Too many items chosen".to_owned());
    }
    if numbers.chain([plan.hide_below]).any(bad) {
        return Err("This value is not a number".to_owned());
    }
    // One unknown name and the game refuses the whole filter.
    match plan
        .personal
        .iter()
        .find(|one| poe2_lang::base_class(&one.name).is_none())
    {
        Some(unknown) => Err(format!(
            "The game has no item of this name: {}",
            unknown.name
        )),
        None => Ok(()),
    }
}

/// The prices, read again when they are old or the league has changed.
fn prices(known: &LootPrices, chosen: Option<String>) -> Result<Known, String> {
    let mut known = known.0.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = &*known
        && known.chosen == chosen
        && known.read.elapsed() < PRICES_LAST
    {
        return Ok(known.clone());
    }
    let mut client = NinjaClient::new(UreqTransport::default());
    let league = pick_league(&mut client, chosen.clone()).map_err(|error| said(&error))?;
    let items = loot_prices(&mut client, &league, |name| {
        poe2_lang::base_class(name).map(str::to_owned)
    })
    .map_err(|error| said(&error))?;
    let fresh = Known {
        chosen,
        league,
        items: Arc::new(items),
        read: Instant::now(),
    };
    *known = Some(fresh.clone());
    Ok(fresh)
}

/// The filters found, and the player's choices.
#[tauri::command]
pub async fn get_loot_filter(store: tauri::State<'_, Arc<LootStore>>) -> Result<LootView, String> {
    let store = Arc::clone(&store);
    away(move || Ok(view(&store))).await
}

/// Looks for the filters in another folder; empty: the one of the game.
#[tauri::command]
pub async fn set_loot_folder(
    folder: String,
    store: tauri::State<'_, Arc<LootStore>>,
) -> Result<LootView, String> {
    let store = Arc::clone(&store);
    away(move || {
        let folder = folder.trim().trim_matches('"');
        let folder = (!folder.is_empty()).then(|| PathBuf::from(folder));
        store.set_folder(folder).map_err(|error| said(&error))?;
        Ok(view(&store))
    })
    .await
}

/// Remembers the player's choices. The filter itself is not written.
#[tauri::command]
pub async fn save_loot_plan(
    plan: LootPlan,
    store: tauri::State<'_, Arc<LootStore>>,
) -> Result<(), String> {
    check(&plan)?;
    let store = Arc::clone(&store);
    away(move || store.set_plan(plan).map_err(|error| said(&error))).await
}

/// The rules of the filter `source`, as its author wrote them.
#[tauri::command]
pub async fn get_loot_rules(
    source: String,
    store: tauri::State<'_, Arc<LootStore>>,
) -> Result<Vec<RuleView>, String> {
    let store = Arc::clone(&store);
    away(move || {
        let text = store.read_source(&source).map_err(|error| said(&error))?;
        let rules = Filter::parse(&text);
        Ok(rules
            .rules()
            .iter()
            .map(|rule| RuleView {
                key: rule.key.clone(),
                note: rule.note.clone(),
                hidden: rule.hidden,
                look: rule.look.clone(),
                sample: rule
                    .first_name("BaseType")
                    .or_else(|| rule.first_name("Class"))
                    .unwrap_or_default()
                    .to_owned(),
                conditions: rule
                    .conditions
                    .iter()
                    .map(|(keyword, value)| format!("{keyword} {value}"))
                    .collect(),
            })
            .collect())
    })
    .await
}

/// Which look each item gets with these choices.
#[tauri::command]
pub async fn sort_loot(
    plan: LootPlan,
    known: tauri::State<'_, Arc<LootPrices>>,
    settings: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Piles, String> {
    check(&plan)?;
    let (known, league) = (Arc::clone(&known), settings.prices().league);
    away(move || {
        let known = prices(&known, league)?;
        Ok(Piles {
            sorted: plan.sort(&known.items),
            league: known.league,
        })
    })
    .await
}

/// Writes the copy in the folder of the filters, with the prices of now.
#[tauri::command]
pub async fn write_loot_filter(
    plan: LootPlan,
    store: tauri::State<'_, Arc<LootStore>>,
    known: tauri::State<'_, Arc<LootPrices>>,
    settings: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Made, String> {
    check(&plan)?;
    let (store, known, league) = (
        Arc::clone(&store),
        Arc::clone(&known),
        settings.prices().league,
    );
    away(move || {
        let work = || -> anyhow::Result<Made> {
            store.set_plan(plan.clone())?;
            let source = plan
                .source
                .as_deref()
                .map(|id| store.read_source(id))
                .transpose()?;
            // Without prices the player's own choices still make a filter.
            let (items, about) = if plan.exchange || plan.uniques {
                let known = prices(&known, league).map_err(anyhow::Error::msg)?;
                let about = format!("Prices from poe.ninja, {}", known.league);
                (known.items, about)
            } else {
                (Arc::default(), "No price used".to_owned())
            };
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            let text = plan.write(source.as_deref(), &items, &about);
            store.write_copy(plan.source.as_deref(), &text, now)
        };
        work().map_err(|error| said(&error))
    })
    .await
}

/// Base types whose name contains these words, in the player's language or in English.
#[tauri::command]
pub async fn find_loot_names(language: String, words: String) -> Result<Vec<FoundBase>, String> {
    if words.len() > MAX_TEXT {
        return Err("Too many words".to_owned());
    }
    away(move || {
        Ok(poe2_lang::find_bases(&language, &words, FOUND)
            .into_iter()
            .map(|base| FoundBase {
                shown: base.shown,
                english: base.english,
            })
            .collect())
    })
    .await
}

#[cfg(test)]
mod tests {
    use poe2_assistant::loot::Personal;

    use super::*;

    #[test]
    fn a_plan_the_game_would_refuse_is_stopped() {
        let named = |name: &str| LootPlan {
            personal: vec![Personal {
                name: name.to_owned(),
                unique: false,
                tier: None,
            }],
            ..LootPlan::default()
        };

        assert_eq!(check(&LootPlan::default()), Ok(()));
        assert_eq!(check(&named("Divine Orb")), Ok(()));
        assert!(check(&named("Divine Orbz")).is_err());
        let negative = LootPlan {
            hide_below: -1.0,
            ..LootPlan::default()
        };
        assert!(check(&negative).is_err());
    }
}
