//! Commands of the Guide tab and of its panel, and the thread that follows the game's log.

use std::{path::Path, sync::Arc, thread, time::Duration};

use poe2_guide::Campaign;
use tauri::{AppHandle, Emitter as _, LogicalSize, Manager as _, PhysicalPosition};

use crate::{
    guide_files::{GuideAnswer, GuideStore, Place},
    win,
};

/// Label of the panel shown over the game, declared in `tauri.conf.json`.
pub const PANEL_LABEL: &str = "guide";
/// Event the pages reload the guide on.
const UPDATED: &str = "guide-updated";
/// How often the panel looks whether the game is in front.
const LOOK: Duration = Duration::from_millis(500);
/// The log is read once in this many looks.
const LOOKS_PER_READING: u32 = 2;
/// Space between the panel and the edge of the game, in pixels.
const MARGIN: i32 = 16;
const PANEL_WIDTH: f64 = 330.0;
const PANEL_HEIGHTS: (f64, f64) = (40.0, 900.0);

type Store<'a> = tauri::State<'a, Arc<GuideStore>>;

/// Does `work`, which reads or writes files, away from the window, then tells every page.
async fn change(
    app: AppHandle,
    store: Store<'_>,
    work: impl FnOnce(&GuideStore) -> anyhow::Result<()> + Send + 'static,
) -> Result<GuideAnswer, String> {
    let store = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || {
        work(&store).map_err(|error| format!("{error:#}"))?;
        store.poll();
        tell(&app);
        Ok(store.answer())
    })
    .await
    .map_err(|error| format!("the guide stopped: {error}"))?
}

fn tell(app: &AppHandle) {
    if let Err(error) = app.emit(UPDATED, ()) {
        eprintln!("cannot notify the windows: {error}");
    }
}

/// The guide, as it is.
#[tauri::command]
pub async fn get_guide(store: Store<'_>) -> Result<GuideAnswer, String> {
    let store = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || store.answer())
        .await
        .map_err(|error| format!("the guide stopped: {error}"))
}

/// Turns the guide on, once the player agreed to have the log read, or off.
#[tauri::command]
pub async fn set_guide(app: AppHandle, on: bool, store: Store<'_>) -> Result<GuideAnswer, String> {
    change(app, store, move |store| store.set_on(on)).await
}

/// Chooses the log, or the folder of the game; empty: the one found.
#[tauri::command]
pub async fn set_guide_log(
    app: AppHandle,
    path: String,
    store: Store<'_>,
) -> Result<GuideAnswer, String> {
    change(app, store, move |store| {
        let typed = path.trim().trim_matches('"');
        store.set_log((!typed.is_empty()).then(|| Path::new(typed)))
    })
    .await
}

/// Shows the panel over the game, or not.
#[tauri::command]
pub async fn set_guide_panel(
    app: AppHandle,
    on: bool,
    place: Place,
    store: Store<'_>,
) -> Result<GuideAnswer, String> {
    change(app, store, move |store| store.set_panel(on, place)).await
}

/// Ticks or unticks a bonus.
#[tauri::command]
pub async fn tick_guide_bonus(
    app: AppHandle,
    bonus: String,
    taken: bool,
    store: Store<'_>,
) -> Result<GuideAnswer, String> {
    change(app, store, move |store| {
        store.change(|progress| progress.tick(&bonus, taken, Campaign::get()))
    })
    .await
}

/// Chooses the character being played.
#[tauri::command]
pub async fn choose_guide_run(
    app: AppHandle,
    number: u32,
    store: Store<'_>,
) -> Result<GuideAnswer, String> {
    change(app, store, move |store| {
        store.change(|progress| {
            progress.choose(number);
        })
    })
    .await
}

/// Forgets a character, or all of them.
#[tauri::command]
pub async fn forget_guide_run(
    app: AppHandle,
    number: Option<u32>,
    store: Store<'_>,
) -> Result<GuideAnswer, String> {
    change(app, store, move |store| match number {
        Some(number) => store.change(|progress| progress.forget(number)),
        None => store.erase(),
    })
    .await
}

/// Gives the panel the height of what it shows, so that it hides nothing more of the game.
#[tauri::command]
pub async fn fit_guide_panel(app: AppHandle, height: f64) -> Result<(), String> {
    let (least, most) = PANEL_HEIGHTS;
    let height = if height.is_finite() {
        height.clamp(least, most)
    } else {
        least
    };
    match app.get_webview_window(PANEL_LABEL) {
        Some(panel) => panel
            .set_size(LogicalSize::new(PANEL_WIDTH, height))
            .map_err(|error| error.to_string()),
        None => Ok(()),
    }
}

/// Follows the log, and shows the panel while the game is in front.
pub fn follow(app: AppHandle, store: Arc<GuideStore>) {
    thread::spawn(move || {
        let mut looks = 0_u32;
        let mut shown = false;
        loop {
            if looks.is_multiple_of(LOOKS_PER_READING) && store.poll() {
                tell(&app);
            }
            looks = looks.wrapping_add(1);
            match show_panel(&app, &store, shown) {
                Ok(now) => shown = now,
                Err(error) => eprintln!("cannot show the guide over the game: {error}"),
            }
            thread::sleep(LOOK);
        }
    });
}

/// Shows, moves, hides or closes the panel; returns whether it is shown.
fn show_panel(app: &AppHandle, store: &GuideStore, shown: bool) -> tauri::Result<bool> {
    let panel = app.get_webview_window(PANEL_LABEL);
    if !store.panel_wanted() {
        // A window that is never seen would still cost memory while playing.
        if let Some(panel) = panel {
            panel.destroy()?;
        }
        return Ok(false);
    }
    let Some(panel) = panel else {
        let windows = &app.config().app.windows;
        if let Some(window) = windows.iter().find(|window| window.label == PANEL_LABEL) {
            tauri::WebviewWindowBuilder::from_config(app, window)?.build()?;
        }
        return Ok(false);
    };
    let Some((place, game)) = store.panel_place().zip(win::game_in_front()) else {
        if shown {
            panel.hide()?;
        }
        return Ok(false);
    };
    let size = panel.outer_size()?;
    let (width, height) = (
        i32::try_from(size.width).unwrap_or(0),
        i32::try_from(size.height).unwrap_or(0),
    );
    let (x, y) = corner(place, &game, width, height);
    if panel.outer_position()? != PhysicalPosition::new(x, y) {
        panel.set_position(PhysicalPosition::new(x, y))?;
    }
    if !shown {
        panel.show()?;
    }
    Ok(true)
}

/// Where a panel of this size starts inside the window of the game.
fn corner(place: Place, game: &win::Frame, width: i32, height: i32) -> (i32, i32) {
    let x = match place {
        Place::TopLeft | Place::MiddleLeft => game.left + MARGIN,
        Place::TopRight | Place::MiddleRight => game.right - width - MARGIN,
    };
    let y = match place {
        Place::TopLeft | Place::TopRight => game.top + MARGIN,
        Place::MiddleLeft | Place::MiddleRight => (game.top + game.bottom - height) / 2,
    };
    (x, y.max(game.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_stays_inside_the_game() {
        let game = win::Frame {
            left: 100,
            top: 50,
            right: 1100,
            bottom: 850,
        };
        assert_eq!(corner(Place::TopLeft, &game, 300, 200), (116, 66));
        assert_eq!(corner(Place::TopRight, &game, 300, 200), (784, 66));
        assert_eq!(corner(Place::MiddleLeft, &game, 300, 200), (116, 350));
        assert_eq!(corner(Place::MiddleRight, &game, 300, 900), (784, 50));
    }
}
