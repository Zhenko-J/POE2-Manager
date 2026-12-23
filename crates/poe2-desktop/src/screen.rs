//! Prices drawn over the game: one key press, one picture of the game's window, read on this
//! computer and dropped (ADR-0015). Off until the player chooses a key for it.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use poe2_assistant::{
    market::pick_league,
    screen_prices::{NamedPrice, ScreenPrices, Span, of_version, screen_prices, span_of},
};
use poe2_market::{NinjaClient, UreqTransport};
use poe2_screen::{Finder, Found, Known, Picture, Written, read_count, read_version};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, PhysicalPosition, PhysicalSize};

use crate::{
    army::ArmyAnswer,
    keys::{Action, Keys},
    pictures::SharedPictures,
    settings::SettingsStore,
    win,
};

/// Label of the window over the game, declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "prices";
/// Event the window redraws on.
const UPDATED: &str = "screen-prices-updated";
/// Event the settings page follows the preparation with.
const STATE: &str = "screen-prices-state";
/// poe.ninja refreshes its prices about every hour.
const PRICES_LAST: Duration = Duration::from_secs(30 * 60);
/// Prices older than this are said to be.
const PRICES_OLD: Duration = Duration::from_secs(2 * 3600);
/// The prices leave by themselves after this long.
const SHOWN: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_millis(50);
/// Sides of a picture of one case, in the game's files.
const CASE_PIXELS: usize = 104;
/// Left edge of the inventory from the right of the window, for a window 1080 pixels high.
const INVENTORY: f32 = 660.0;

/// How ready the app is to read the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Readiness {
    /// No key chosen: nothing is read nor downloaded.
    #[default]
    Off,
    /// Prices and pictures are on their way.
    Preparing {
        /// Pictures ready.
        done: usize,
        /// Pictures needed; 0 while the prices are read.
        total: usize,
    },
    /// The key works.
    Ready {
        /// Pictures known.
        pictures: usize,
        /// League of the prices.
        league: String,
    },
    /// Why not.
    Failed {
        /// In words.
        reason: String,
    },
}

/// Everything needed to read a screen.
struct Tools {
    finder: Finder,
    /// Names that share each picture, as places in the prices.
    names: Vec<Vec<usize>>,
    prices: ScreenPrices,
    league: String,
    /// League chosen in the settings when they were read.
    chosen: Option<String>,
    made: Instant,
}

/// A price and the item it is written on, in pixels of the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Label {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    text: String,
    /// `high`, `some` or `low`: how much the eye should stop there.
    worth: &'static str,
    /// The price is for one: the number of the stack could not be read.
    each: bool,
}

/// What a part of the screen is worth.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Total {
    /// `inventory` or `tab`.
    place: &'static str,
    text: String,
    items: usize,
    /// Something in it could not be counted whole.
    at_least: bool,
}

/// What the window over the game shows.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ScreenView {
    labels: Vec<Label>,
    totals: Vec<Total>,
    league: String,
    /// Age of the prices, when they are old: the last readings failed.
    hours: Option<u64>,
    /// Said instead of the prices.
    note: Option<String>,
    /// The battle to come, when the key of the army was pressed.
    army: Option<ArmyAnswer>,
    /// Troops whose number could not be read.
    unread: usize,
}

impl ScreenView {
    /// Only a sentence.
    pub fn note(text: String) -> Self {
        Self {
            note: Some(text),
            ..Self::default()
        }
    }

    /// Only the battle.
    pub fn army(army: ArmyAnswer, unread: usize) -> Self {
        Self {
            army: Some(army),
            unread,
            ..Self::default()
        }
    }
}

/// State shared by the key, the window and the settings page.
#[derive(Default)]
pub struct Screen {
    readiness: Mutex<Readiness>,
    tools: Mutex<Option<Arc<Tools>>>,
    preparing: AtomicBool,
    view: Mutex<ScreenView>,
    /// Number of the last display; 0 in `shown`: nothing is shown.
    display: AtomicU64,
    shown: AtomicU64,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Prepares or forgets everything, after the key was chosen or removed.
pub fn keys_changed(app: &AppHandle) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    let keys = Arc::clone(&app.state::<Arc<Keys>>());
    if keys.label(Action::Prices).is_some() {
        if locked(&screen.tools).is_none() {
            prepare(app);
        }
    } else {
        *locked(&screen.tools) = None;
        tell(app, &screen, Readiness::Off);
        if keys.label(Action::Army).is_none()
            && let Some(window) = app.get_webview_window(WINDOW_LABEL)
        {
            // A window that is never seen would still cost memory while playing.
            if let Err(error) = window.destroy() {
                eprintln!("cannot close the prices: {error}");
            }
        }
    }
}

fn tell(app: &AppHandle, screen: &Screen, readiness: Readiness) {
    locked(&screen.readiness).clone_from(&readiness);
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, STATE, readiness) {
        eprintln!("cannot notify the main window: {error}");
    }
}

/// Reads the prices and the pictures in the background, once at a time.
fn prepare(app: &AppHandle) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    if screen.preparing.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        let result = make_tools(&app, &screen);
        screen.preparing.store(false, Ordering::SeqCst);
        // The key may have been removed meanwhile.
        if app.state::<Arc<Keys>>().label(Action::Prices).is_none() {
            return;
        }
        match result {
            Ok(tools) => {
                let ready = Readiness::Ready {
                    pictures: tools.names.len(),
                    league: tools.league.clone(),
                };
                *locked(&screen.tools) = Some(Arc::new(tools));
                tell(&app, &screen, ready);
            }
            Err(error) => {
                let reason = format!("{error:#}");
                eprintln!("prices on the screen: {reason}");
                // Old prices are better than none.
                if locked(&screen.tools).is_none() {
                    tell(&app, &screen, Readiness::Failed { reason });
                }
            }
        }
    });
}

fn make_tools(app: &AppHandle, screen: &Screen) -> Result<Tools> {
    let first = locked(&screen.tools).is_none();
    let say = |done, total| {
        if first {
            tell(app, screen, Readiness::Preparing { done, total });
        }
    };
    say(0, 0);
    let chosen = app.state::<Arc<SettingsStore>>().prices().league;
    let mut client = NinjaClient::new(UreqTransport::default());
    let league = pick_league(&mut client, chosen.clone())?;
    let prices = screen_prices(&mut client, &league)?;
    let pictures = Arc::clone(&app.state::<SharedPictures>());
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (place, item) in prices.items.iter().enumerate() {
        if let Some(path) = locked(&pictures).path_of(&item.name)? {
            groups.entry(path).or_default().push(place);
        }
    }
    let total = groups.len();
    let (mut known, mut names) = (Vec::with_capacity(total), Vec::with_capacity(total));
    for (done, group) in groups.into_values().enumerate() {
        if done.is_multiple_of(10) {
            say(done, total);
        }
        let name = [prices.items[group[0]].name.clone()];
        // Locked for one picture only: the pages ask for theirs meanwhile.
        let Some(bytes) = locked(&pictures).picture(&name)? else {
            continue;
        };
        let Ok(picture) = Picture::from_webp(&bytes) else {
            continue;
        };
        let cases = |pixels: usize| u8::try_from((pixels / CASE_PIXELS).max(1));
        known.push(Known {
            id: names.len(),
            cases: (cases(picture.width)?, cases(picture.height)?),
            picture,
        });
        names.push(group);
    }
    anyhow::ensure!(!known.is_empty(), "no picture of any priced item");
    Ok(Tools {
        finder: Finder::new(&known),
        names,
        prices,
        league,
        chosen,
        made: Instant::now(),
    })
}

/// Key press: shows the prices, or hides them.
pub fn on_press(app: &AppHandle) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    let Some(frame) = win::game_drawing() else {
        return;
    };
    let shared = Arc::clone(&screen);
    present(app, frame, move |app| look(app, &shared, frame));
}

/// Shows over the game what `work` answers, or hides what is shown.
pub fn present(
    app: &AppHandle,
    frame: win::Frame,
    work: impl FnOnce(&AppHandle) -> ScreenView + Send + 'static,
) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    if screen.shown.swap(0, Ordering::SeqCst) != 0 {
        hide(app);
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        let view = work(&app);
        *locked(&screen.view) = view;
        if let Err(error) = show(&app, &screen, frame) {
            eprintln!("cannot show the prices: {error}");
        }
    });
}

/// One picture of the game, read at once.
fn look(app: &AppHandle, screen: &Screen, frame: win::Frame) -> ScreenView {
    let note = ScreenView::note;
    let Some(tools) = locked(&screen.tools).clone() else {
        prepare(app);
        return note(match &*locked(&screen.readiness) {
            Readiness::Failed { reason } => format!("No prices: {reason}"),
            Readiness::Preparing { done, total } if *total > 0 => {
                format!("Getting ready: {done} of {total} pictures")
            }
            _ => "Getting ready: reading the prices".to_owned(),
        });
    };
    let chosen = app.state::<Arc<SettingsStore>>().prices().league;
    if tools.chosen != chosen {
        *locked(&screen.tools) = None; // the prices of another league are wrong ones
        prepare(app);
        return note("Getting ready: reading the prices".to_owned());
    }
    let age = tools.made.elapsed();
    if age > PRICES_LAST {
        prepare(app);
    }
    match picture_of(app, frame) {
        Ok(picture) => ScreenView {
            hours: (age > PRICES_OLD).then_some(age.as_secs() / 3600),
            ..read(&tools, &picture)
        },
        Err(error) => note(error),
    }
}

/// One picture of the game, without the windows of the app that stand over it: what they hide
/// would be missing from the prices.
///
/// # Errors
///
/// Those of [`win::picture_of`].
pub fn picture_of(app: &AppHandle, frame: win::Frame) -> Result<Picture, String> {
    /// The windows change on their own thread, then Windows draws the screen again.
    const DRAWN_AGAIN: Duration = Duration::from_millis(60);
    let ours: Vec<_> = [crate::WINDOW_LABEL, crate::guide_commands::PANEL_LABEL]
        .into_iter()
        .filter_map(|label| app.get_webview_window(label))
        .filter(|window| window.is_visible().unwrap_or(false))
        .collect();
    let leave_out = |out: bool| {
        for window in &ours {
            if let Err(error) = window.set_content_protected(out) {
                eprintln!("cannot leave a window out of the picture: {error}");
            }
        }
    };
    if !ours.is_empty() {
        leave_out(true);
        thread::sleep(DRAWN_AGAIN);
    }
    let picture = win::picture_of(frame);
    leave_out(false);
    picture
}

/// Whether what was found is an item: the game's own drawings look like some of them.
fn is_item(found: &Found, written: Written) -> bool {
    match written {
        // A number is written on every stack.
        Written::Count(_) | Written::Unclear => {
            found.alike >= 0.80
                || (found.alike >= 0.76 && found.ahead >= 0.12)
                || (found.alike >= 0.70 && found.ahead >= 0.16)
        }
        Written::Nothing => found.alike >= 0.87 && found.ahead >= 0.05,
    }
}

fn read(tools: &Tools, picture: &Picture) -> ScreenView {
    let case = Finder::case(picture.height);
    let inventory = picture.width as f32 - INVENTORY * picture.height as f32 / 1080.0;
    let mut labels = Vec::new();
    let mut sums: HashMap<&'static str, (f64, usize, bool)> = HashMap::new();
    for found in tools.finder.find(picture, 1.0) {
        let corner = (found.left, found.top);
        let written = read_count(picture, corner, case);
        if !is_item(&found, written) {
            continue;
        }
        let version = read_version(picture, corner, case);
        let Some((span, rolls)) = price(tools, &found, version) else {
            continue;
        };
        let (count, each) = match written {
            Written::Count(count) => (f64::from(count), false),
            Written::Unclear => (1.0, true),
            // Every stack has a number: one was missed.
            Written::Nothing => (1.0, !rolls),
        };
        let place = if found.left >= inventory {
            "inventory"
        } else {
            "tab"
        };
        let sum = sums.entry(place).or_default();
        sum.0 += span.low * count;
        sum.1 += 1;
        sum.2 |= each || !span.is_exact();
        labels.push(Label {
            left: found.left,
            top: found.top,
            width: found.width,
            height: found.height,
            text: tools.prices.short_span(span, count, rolls),
            worth: match span.low * count {
                value if value >= 50.0 => "high",
                value if value >= 1.0 => "some",
                _ => "low",
            },
            each,
        });
    }
    let totals = ["tab", "inventory"]
        .into_iter()
        .filter_map(|place| {
            let (value, items, at_least) = *sums.get(place)?;
            Some(Total {
                place,
                text: tools.prices.short(value),
                items,
                at_least,
            })
        })
        .collect();
    ScreenView {
        note: labels
            .is_empty()
            .then(|| "No item with a known price here".to_owned()),
        labels,
        totals,
        league: tools.league.clone(),
        ..ScreenView::default()
    }
}

/// The price of one, and whether its rolls change it.
fn price(tools: &Tools, found: &Found, version: u8) -> Option<(Span, bool)> {
    let group = |id: usize| -> Vec<&NamedPrice> {
        let places = tools.names.get(id).into_iter().flatten();
        places.map(|place| &tools.prices.items[*place]).collect()
    };
    let named = of_version(&group(found.id), version);
    let span = span_of(&named)?;
    // Two pictures as likely as each other: say both prices.
    let span = found
        .rival
        .and_then(|id| span_of(&of_version(&group(id), version)))
        .map_or(span, |other| span.or(other));
    Some((span, named.iter().any(|one| one.unique)))
}

fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL)
        && let Err(error) = window.hide()
    {
        eprintln!("cannot hide the prices: {error}");
    }
}

/// Shows the window over the game until the player moves on.
fn show(app: &AppHandle, screen: &Arc<Screen>, frame: win::Frame) -> Result<()> {
    let window = if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        window
    } else {
        let windows = &app.config().app.windows;
        let config = windows
            .iter()
            .find(|window| window.label == WINDOW_LABEL)
            .context("the window of the prices is not declared")?;
        let window = tauri::WebviewWindowBuilder::from_config(app, config)?.build()?;
        window.set_ignore_cursor_events(true)?;
        window
    };
    let side = |pixels: i32| u32::try_from(pixels).unwrap_or(1);
    window.set_position(PhysicalPosition::new(frame.left, frame.top))?;
    window.set_size(PhysicalSize::new(
        side(frame.right - frame.left),
        side(frame.bottom - frame.top),
    ))?;
    app.emit_to(WINDOW_LABEL, UPDATED, ())?;
    window.show()?;
    let number = screen.display.fetch_add(1, Ordering::SeqCst) + 1;
    screen.shown.store(number, Ordering::SeqCst);
    let start = Instant::now();
    // A click moves items: the prices would then be written on the wrong ones.
    while screen.shown.load(Ordering::SeqCst) == number {
        if win::is_moving_on() || win::game_in_front().is_none() || start.elapsed() > SHOWN {
            let ours = &screen.shown;
            if ours
                .compare_exchange(number, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                window.hide()?;
            }
            break;
        }
        thread::sleep(LOOK);
    }
    Ok(())
}

/// What the window over the game shows.
#[tauri::command]
pub fn get_screen_view(screen: tauri::State<'_, Arc<Screen>>) -> ScreenView {
    locked(&screen.view).clone()
}

/// How ready the app is to read the screen.
#[tauri::command]
pub fn get_screen_state(screen: tauri::State<'_, Arc<Screen>>) -> Readiness {
    locked(&screen.readiness).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(alike: f32, ahead: f32) -> Found {
        Found {
            id: 0,
            rival: None,
            left: 0.0,
            top: 0.0,
            width: 1.0,
            height: 1.0,
            alike,
            ahead,
        }
    }

    #[test]
    fn a_drawing_of_the_game_is_not_an_item() {
        // Measured on real screenshots: signs of the map, of a skill, of a button.
        for (alike, ahead) in [(0.86, 0.01), (0.84, 0.0), (0.79, 0.08)] {
            assert!(!is_item(&found(alike, ahead), Written::Nothing));
        }
        assert!(!is_item(&found(0.79, 0.09), Written::Count(3)));
        // An orb with a number over half of it, a rune close to another one, a ring.
        assert!(!is_item(&found(0.67, 0.12), Written::Unclear));
        assert!(is_item(&found(0.77, 0.27), Written::Count(496)));
        assert!(is_item(&found(0.71, 0.19), Written::Unclear));
        assert!(is_item(&found(0.84, 0.01), Written::Count(27)));
        assert!(is_item(&found(0.88, 0.20), Written::Nothing));
    }
}
