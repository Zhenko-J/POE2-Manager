//! What a freshly installed app needs: Path of Building 2, which is never shipped with it, and its
//! own new versions (ADR-0017).

use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};

use poe2_assistant::{find_pob, reject_network_path};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt as _;

use crate::{SETUP_WAIT, Shared, pictures::PobFolder, slot::Slot, win};

/// Folder PoB2's installer proposes, in the player's `AppData\Roaming`.
const USUAL_FOLDER: &str = "Path of Building Community (PoE2)";
/// Public half of the key the new versions are signed with, given by the release build. Without it
/// (a build made from the sources) the app never looks for a new version.
const UPDATE_KEY: Option<&str> = option_env!("POE2_UPDATE_KEY");
const UPDATES: &str =
    "https://github.com/Zhenko-J/POE2-Manager/releases/latest/download/latest.json";

/// PoB2's folder: the one asked for this run, then the one of the settings, then the usual ones.
/// When none has it, the first of them, so that the engine says which folder is missing.
#[must_use]
pub fn pob_folder(asked: Option<PathBuf>, saved: Option<&str>) -> PathBuf {
    if let Some(asked) = asked {
        return asked;
    }
    let usual = env::var_os("APPDATA").map(|data| PathBuf::from(data).join(USUAL_FOLDER));
    let places: Vec<PathBuf> = [saved.map(PathBuf::from), win::installed_pob(), usual]
        .into_iter()
        .flatten()
        .collect();
    places
        .iter()
        .find_map(|place| find_pob(place))
        .or_else(|| places.first().cloned())
        .unwrap_or_else(|| PathBuf::from(USUAL_FOLDER))
}

/// What the page needs to know of the installation.
#[derive(Debug, Serialize)]
pub struct Setup {
    version: String,
    pob: String,
    pob_found: bool,
    /// Whether this copy of the app can look for new versions.
    updates: bool,
    /// The player's choice.
    look_for_updates: bool,
}

type Settings<'a> = tauri::State<'a, Slot<Arc<Shared>>>;

fn shared(slot: &Slot<Arc<Shared>>) -> Result<Arc<Shared>, String> {
    slot.wait(SETUP_WAIT)
        .ok_or_else(|| "The app is still starting: try again in a few seconds".to_owned())
}

/// Version, PoB2's folder, updates.
#[tauri::command]
pub async fn get_setup(
    app: AppHandle,
    pob: tauri::State<'_, PobFolder>,
    slot: Settings<'_>,
) -> Result<Setup, String> {
    Ok(Setup {
        version: app.package_info().version.to_string(),
        pob: pob.0.display().to_string(),
        pob_found: find_pob(&pob.0).is_some(),
        updates: UPDATE_KEY.is_some_and(|key| !key.is_empty()),
        look_for_updates: shared(slot.inner())?.settings.look_for_updates(),
    })
}

/// Remembers where PoB2 is, then starts the app again: the engine reads its folder once. An empty
/// `folder` looks again in the usual places.
#[tauri::command]
pub async fn set_pob_folder(
    app: AppHandle,
    folder: String,
    slot: Settings<'_>,
) -> Result<(), String> {
    let folder = folder.trim().trim_matches('"');
    let saved = if folder.is_empty() {
        if find_pob(&pob_folder(None, None)).is_none() {
            return Err("Path of Building 2 was not found in its usual places".to_owned());
        }
        None
    } else {
        reject_network_path(folder).map_err(|error| error.to_string())?;
        // The player may well point at the program itself.
        let place = Path::new(folder);
        let place = if place.is_file() {
            place.parent().unwrap_or(place)
        } else {
            place
        };
        if find_pob(place).is_none() {
            return Err("Path of Building 2 is not in this folder".to_owned());
        }
        Some(place.display().to_string())
    };
    shared(slot.inner())?
        .settings
        .set_pob_folder(saved)
        .map_err(|error| format!("{error:#}"))?;
    app.request_restart();
    Ok(())
}

/// Opens the page PoB2 is downloaded from.
#[tauri::command]
pub fn open_pob_page() -> Result<(), String> {
    win::open_pob_page()
}

/// Turns the look for a new version at each start on or off.
#[tauri::command]
pub async fn set_look_for_updates(on: bool, slot: Settings<'_>) -> Result<(), String> {
    shared(slot.inner())?
        .settings
        .set_look_for_updates(on)
        .map_err(|error| format!("{error:#}"))
}

async fn find_update(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let Some(key) = UPDATE_KEY.filter(|key| !key.is_empty()) else {
        return Err("This copy was built from the sources: it does not update itself".to_owned());
    };
    let address = UPDATES
        .parse()
        .map_err(|error| format!("address of the new versions: {error}"))?;
    let updater = app
        .updater_builder()
        .pubkey(key)
        .endpoints(vec![address])
        .and_then(tauri_plugin_updater::UpdaterBuilder::build)
        .map_err(|error| error.to_string())?;
    updater
        .check()
        .await
        .map_err(|error| format!("The new versions could not be read: {error}"))
}

/// The newer version, if there is one.
#[tauri::command]
pub async fn look_for_update(app: AppHandle) -> Result<Option<String>, String> {
    Ok(find_update(&app).await?.map(|update| update.version))
}

/// Downloads the newer version, checks its signature, installs it and starts it.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    if win::game_is_open() {
        return Err("Close the game first: the app stops while it updates".to_owned());
    }
    let Some(update) = find_update(&app).await? else {
        return Err("This is already the latest version".to_owned());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|error| format!("The new version could not be installed: {error}"))?;
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_asked_for_wins_then_the_first_that_has_pob() {
        let folder = env::temp_dir().join(format!("poe2-setup-{}", std::process::id()));
        let sources = folder.join("clone").join("src");
        std::fs::create_dir_all(sources.join("Modules")).expect("folder");
        std::fs::write(sources.join("Launch.lua"), "").expect("file");

        let asked = pob_folder(Some(PathBuf::from("C:/asked")), Some("C:/saved"));
        let saved = pob_folder(None, folder.join("clone").to_str());

        assert_eq!(asked, PathBuf::from("C:/asked"));
        assert_eq!(saved, sources);
        std::fs::remove_dir_all(&folder).expect("cleanup");
    }
}
