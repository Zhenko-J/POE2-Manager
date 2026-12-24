//! Commands of the Guide tab and of its panel, and the thread that follows the game's log.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use poe2_guide::Campaign;
use tauri::{AppHandle, Emitter as _, Manager as _, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::{
    guide_files::{GuideAnswer, GuideStore, Place},
    overlay::set_shown,
    place::zoom,
    win,
};

/// Label of the panel shown over the game, declared in `tauri.conf.json`.
pub const PANEL_LABEL: &str = "guide";
/// Event the pages reload the guide on.
const UPDATED: &str = "guide-updated";
/// How often the panel looks whether the game is in front, and the cursor on one of its boxes.
const LOOK: Duration = Duration::from_millis(60);
/// The log is read once in this many looks: about each second.
const LOOKS_PER_READING: u32 = 16;
/// Space between the panel and the edge of the game, in pixels of the page.
const MARGIN: f64 = 16.0;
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

/// A box to tick: left, top, width and height, in pixels of the page.
type Tick = (f64, f64, f64, f64);

/// What the page of the panel drew last.
#[derive(Debug, Default)]
pub struct Drawn(Mutex<(f64, Vec<Tick>)>);

impl Drawn {
    fn get(&self) -> std::sync::MutexGuard<'_, (f64, Vec<Tick>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The panel takes the height of what it shows, so that it hides nothing more of the game, and
/// only its boxes take the clicks.
#[tauri::command]
pub fn fit_guide_panel(height: f64, ticks: Vec<Tick>, drawn: tauri::State<'_, Drawn>) {
    let (least, most) = PANEL_HEIGHTS;
    let height = if height.is_finite() {
        height.clamp(least, most)
    } else {
        least
    };
    *drawn.get() = (height, ticks);
}

/// Follows the log, and shows the panel while the game is in front.
pub fn follow(app: AppHandle, store: Arc<GuideStore>) {
    thread::spawn(move || {
        let mut looks = 0_u32;
        let mut shown = None;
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

/// Where the panel is, in pixels of the screen, and how many make one of its page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown {
    corner: (i32, i32),
    size: (u32, u32),
    pixels: f64,
}

/// Shows, moves, hides or closes the panel; returns where it is, `None`: not shown.
fn show_panel(
    app: &AppHandle,
    store: &GuideStore,
    shown: Option<Shown>,
) -> tauri::Result<Option<Shown>> {
    let panel = app.get_webview_window(PANEL_LABEL);
    if !store.panel_wanted() {
        // A window that is never seen would still cost memory while playing.
        if let Some(panel) = panel {
            panel.destroy()?;
        }
        return Ok(None);
    }
    let Some(panel) = panel else {
        let windows = &app.config().app.windows;
        if let Some(window) = windows.iter().find(|window| window.label == PANEL_LABEL) {
            let panel = tauri::WebviewWindowBuilder::from_config(app, window)?.build()?;
            panel.set_ignore_cursor_events(true)?;
        }
        return Ok(None);
    };
    let Some((place, game)) = store.panel_place().zip(win::game_drawing()) else {
        if shown.is_some() {
            set_shown(&panel, false);
        }
        return Ok(None);
    };
    let (height, ticks) = app.state::<Drawn>().get().clone();
    if height <= 0.0 {
        return Ok(None); // nothing drawn yet
    }
    let middle = (
        f64::from(game.left + game.right) / 2.0,
        f64::from(game.top + game.bottom) / 2.0,
    );
    let scale = app
        .monitor_from_point(middle.0, middle.1)?
        .map_or(1.0, |monitor| monitor.scale_factor());
    let larger = zoom(f64::from(game.bottom - game.top), scale);
    let now = stand(place, &game, height, scale * larger);
    if shown != Some(now) {
        panel.set_zoom(larger)?;
        // The place first: on another screen, Windows changes the size for the scale it has there.
        panel.set_position(PhysicalPosition::new(now.corner.0, now.corner.1))?;
        panel.set_size(PhysicalSize::new(now.size.0, now.size.1))?;
    }
    if shown.is_none() {
        set_shown(&panel, true);
    }
    let_boxes_be_ticked(app, &panel, &now, &ticks);
    Ok(Some(now))
}

/// The game gets every click on the panel but those on a box to tick.
fn let_boxes_be_ticked(app: &AppHandle, panel: &WebviewWindow, shown: &Shown, ticks: &[Tick]) {
    let Ok(cursor) = app.cursor_position() else {
        return;
    };
    let on_a_box = ticks
        .iter()
        .any(|tick| is_inside(shown, tick, (cursor.x, cursor.y)));
    match panel.hwnd() {
        Ok(hwnd) => win::let_clicks_through(hwnd.0, !on_a_box),
        Err(error) => eprintln!("cannot reach the panel: {error}"),
    }
}

/// Whether a place of the screen is on a box of the panel.
fn is_inside(shown: &Shown, tick: &Tick, cursor: (f64, f64)) -> bool {
    let (left, top, width, height) = *tick;
    let x = (cursor.0 - f64::from(shown.corner.0)) / shown.pixels - left;
    let y = (cursor.1 - f64::from(shown.corner.1)) / shown.pixels - top;
    (0.0..width).contains(&x) && (0.0..height).contains(&y)
}

/// Where a panel `height` pixels of its page high stands inside the game, each of them being
/// `pixels` of the screen.
fn stand(place: Place, game: &win::Frame, height: f64, pixels: f64) -> Shown {
    let (width, height) = (
        (PANEL_WIDTH * pixels).round() as i32,
        (height * pixels).ceil() as i32,
    );
    let margin = (MARGIN * pixels).round() as i32;
    let x = match place {
        Place::TopLeft | Place::MiddleLeft => game.left + margin,
        Place::TopRight | Place::MiddleRight => game.right - width - margin,
    };
    let y = match place {
        Place::TopLeft | Place::TopRight => game.top + margin,
        Place::MiddleLeft | Place::MiddleRight => (game.top + game.bottom - height) / 2,
    };
    Shown {
        corner: (x, y.max(game.top)),
        size: (width.unsigned_abs(), height.unsigned_abs()),
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: win::Frame = win::Frame {
        left: 100,
        top: 50,
        right: 1100,
        bottom: 850,
    };

    #[test]
    fn the_panel_stays_inside_the_game() {
        let corner = |place, height| stand(place, &GAME, height, 1.0).corner;
        assert_eq!(corner(Place::TopLeft, 200.0), (116, 66));
        assert_eq!(corner(Place::TopRight, 200.0), (754, 66));
        assert_eq!(corner(Place::MiddleLeft, 200.0), (116, 350));
        assert_eq!(corner(Place::MiddleRight, 900.0), (754, 50));
        let larger = stand(Place::TopRight, &GAME, 100.0, 1.5);
        assert_eq!((larger.corner, larger.size), ((581, 74), (495, 150)));
    }

    #[test]
    fn only_a_box_takes_the_clicks() {
        let shown = stand(Place::TopLeft, &GAME, 200.0, 2.0);
        assert_eq!(shown.corner, (132, 82));
        let tick = (10.0, 40.0, 20.0, 20.0);
        assert!(is_inside(&shown, &tick, (152.0, 162.0)), "its first pixel");
        assert!(is_inside(&shown, &tick, (191.0, 201.0)));
        assert!(!is_inside(&shown, &tick, (193.0, 170.0)), "the text beside");
        assert!(!is_inside(&shown, &tick, (160.0, 100.0)), "the title");
    }
}
