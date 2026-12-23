//! Estimated chances of the Craft tab: off until the player turns them on (ADR-0010). The
//! page of each kind of item is read once a week at most and kept in the app's data folder.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use anyhow::Result;
use poe2_assistant::chances::ChanceReport;
use poe2_market::{AffixWeight, Transport, UreqTransport, fetch_affix_weights};

use crate::{
    Shared, ask_engine, craft_commands::wanted_text, engine::Request, kept::write_whole,
    settings::SettingsStore, slot::Slot, upgrade_commands::Goal,
};

/// Folder of the pages read, in the app's data folder.
pub const CHANCES_FOLDER: &str = "affix-estimates";
const PAGE_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Pause after a failed download, so that clicking on items does not repeat it.
const RETRY_AFTER: Duration = Duration::from_secs(120);

/// Reads and keeps the estimates.
pub struct Estimates<T> {
    folder: PathBuf,
    transport: T,
    paused_until: HashMap<String, Instant>,
}

/// The estimates the commands share.
pub type SharedEstimates = Arc<Mutex<Estimates<UreqTransport>>>;

impl<T: Transport> Estimates<T> {
    /// Keeps the pages in `folder`. Nothing is read or downloaded yet.
    pub fn new(folder: PathBuf, transport: T) -> Self {
        Self {
            folder,
            transport,
            paused_until: HashMap::new(),
        }
    }

    /// Estimates of `page`: on disk if recent, else downloaded, else the old ones.
    fn of(&mut self, page: &str) -> Result<Vec<AffixWeight>> {
        let file = self.folder.join(page).with_extension("json");
        let kept: Option<Vec<AffixWeight>> = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        let recent = fs::metadata(&file)
            .and_then(|data| data.modified())
            .is_ok_and(|date| {
                SystemTime::now()
                    .duration_since(date)
                    .is_ok_and(|age| age < PAGE_AGE)
            });
        if let (true, Some(kept)) = (recent, &kept) {
            return Ok(kept.clone());
        }
        let paused = self
            .paused_until
            .get(page)
            .is_some_and(|until| Instant::now() < *until);
        let fetched = if paused {
            Err(anyhow::anyhow!("try again in a few minutes"))
        } else {
            fetch_affix_weights(&self.transport, page).map_err(anyhow::Error::from)
        };
        match fetched {
            Ok(estimates) => {
                write_whole(&file, &serde_json::to_vec(&estimates)?)?;
                Ok(estimates)
            }
            Err(error) => {
                if !paused {
                    self.paused_until
                        .insert(page.to_owned(), Instant::now() + RETRY_AFTER);
                }
                kept.ok_or(error)
            }
        }
    }
}

/// Averages for an item, given as to `get_craft_advice`.
#[tauri::command]
pub async fn get_craft_chances(
    text: Option<String>,
    slot_name: Option<String>,
    goal: Goal,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    estimates: tauri::State<'_, SharedEstimates>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<ChanceReport, String> {
    if !store.craft_chances() {
        return Err("The estimated chances are turned off".to_owned());
    }
    let slot = slot.inner().clone();
    let text = wanted_text(text, &slot)?;
    let pool = ask_engine(slot, move |reply| Request::CraftPool {
        text,
        slot: slot_name,
        focus: goal.into(),
        reply,
    })
    .await?;
    let page = match pool.page() {
        Ok(page) => page,
        Err(report) => return Ok(report),
    };
    let read = read_estimates(Arc::clone(&estimates), page).await?;
    Ok(pool.report(&read))
}

/// Estimates of `page`, read or downloaded outside the interface.
pub(crate) async fn read_estimates(
    estimates: SharedEstimates,
    page: String,
) -> Result<Vec<AffixWeight>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        estimates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .of(&page)
            .map_err(|error| format!("The estimates cannot be read for now: {error:#}"))
    })
    .await
    .map_err(|error| format!("estimate request failed: {error}"))?
}

/// Whether the estimated chances are shown.
#[tauri::command]
pub fn get_craft_chances_setting(store: tauri::State<'_, Arc<SettingsStore>>) -> bool {
    store.craft_chances()
}

/// Shows or hides the estimated chances.
#[tauri::command]
pub fn set_craft_chances_setting(
    on: bool,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    store
        .set_craft_chances(on)
        .map_err(|error| format!("{error:#}"))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use poe2_market::{HttpResponse, MarketError};

    use super::*;

    const PAGE: &str = r#"new ModsView({"normal":[{"Name":"Tested","Level":"8","ModGenerationTypeID":"1","DropChance":"300"}]})"#;

    struct Site {
        status: Cell<u16>,
        calls: Cell<u32>,
    }

    impl Transport for &Site {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            unreachable!("pages are read with a size limit")
        }

        fn get_capped(&self, _: &str, _: usize) -> Result<HttpResponse, MarketError> {
            self.calls.set(self.calls.get() + 1);
            Ok(HttpResponse {
                status: self.status.get(),
                etag: None,
                body: PAGE.to_owned(),
            })
        }
    }

    #[test]
    fn a_page_is_read_once_and_a_failure_is_not_repeated() {
        let folder = std::env::temp_dir().join(format!("poe2-estimates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let site = Site {
            status: Cell::new(503),
            calls: Cell::new(0),
        };

        let mut estimates = Estimates::new(folder.clone(), &site);
        assert!(estimates.of("Rings").is_err() && estimates.of("Rings").is_err());
        assert_eq!(site.calls.get(), 1, "paused after a failure");

        site.status.set(200);
        assert_eq!(estimates.of("Belts").expect("page")[0].weight, Some(300));
        let mut restarted = Estimates::new(folder.clone(), &site);
        assert_eq!(restarted.of("Belts").expect("kept").len(), 1);
        assert_eq!(site.calls.get(), 2, "kept on disk");
        let _ = fs::remove_dir_all(&folder);
    }
}
