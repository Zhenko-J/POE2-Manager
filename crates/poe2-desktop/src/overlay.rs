//! The card of an item over the game: where it stands, how large it is and when it leaves.
//!
//! The page measures what it shows and asks for that height ([`fit_card`]): the window is then no
//! larger than the card, and shown only once it is drawn. Where it goes: module `place`.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter as _, Manager as _, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::{
    engine::Message,
    place::{Area, beside, kept_inside, zoom},
    win,
};

/// Label of the overlay window declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "overlay";
/// Event the page draws a card on.
const REPORT: &str = "report";
/// The card leaves by itself this long after its last change.
const READING: Duration = Duration::from_secs(12);
/// The same while the verdict or the price is awaited: the first one starts the engine.
const WAITING: Duration = Duration::from_secs(90);
const LOOK: Duration = Duration::from_millis(50);
/// Width of the card in pixels of its page, as in `tauri.conf.json`.
const WIDTH: f64 = 400.0;
/// Heights the page can ask for.
const HEIGHTS: (f64, f64) = (30.0, 900.0);
/// Height kept free under the start of the card: it grows when the price arrives, and what is
/// being read must not move.
const ROOM: f64 = 330.0;

/// The key press a card is about.
#[derive(Debug, Clone, Copy)]
struct Spot {
    cursor: (f64, f64),
    /// Where the game draws; `None`: a card asked without the game (`--demo-item`).
    game: Option<Area>,
}

#[derive(Debug, Default)]
struct State {
    spot: Option<Spot>,
    /// When it leaves by itself.
    until: Option<Instant>,
}

/// What the card is about, and whether it is shown.
#[derive(Debug, Default)]
pub struct Card {
    state: Mutex<State>,
    /// Number of the last card; 0 in `shown`: nothing is shown.
    display: AtomicU64,
    shown: AtomicU64,
}

impl Card {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the player still has the card in front of them.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.shown.load(Ordering::SeqCst) != 0
    }

    fn stay(&self, message: &Message) {
        let time = if message.is_waiting() {
            WAITING
        } else {
            READING
        };
        self.state().until = Some(Instant::now() + time);
    }

    /// Whether the card numbered `number` has to leave now.
    fn is_over(&self, number: u64) -> bool {
        self.shown.load(Ordering::SeqCst) == number
            && self
                .state()
                .until
                .is_none_or(|until| Instant::now() >= until)
    }
}

fn card(app: &AppHandle) -> Arc<Card> {
    Arc::clone(&app.state::<Arc<Card>>())
}

/// Shows `message` for the item under the cursor, until the player moves on.
pub fn show(app: &AppHandle, message: &Message) {
    let card = card(app);
    let Ok(cursor) = app.cursor_position() else {
        eprintln!("cannot find the cursor");
        return;
    };
    let game = win::game_drawing().map(|frame| Area {
        left: f64::from(frame.left),
        top: f64::from(frame.top),
        width: f64::from(frame.right - frame.left),
        height: f64::from(frame.bottom - frame.top),
    });
    let in_game = game.is_some();
    card.state().spot = Some(Spot {
        cursor: (cursor.x, cursor.y),
        game,
    });
    card.stay(message);
    let number = card.display.fetch_add(1, Ordering::SeqCst) + 1;
    card.shown.store(number, Ordering::SeqCst);
    send(app, message);
    let app = app.clone();
    let _ = win::is_moving_on(); // what the player did before does not count
    thread::spawn(move || {
        while card.shown.load(Ordering::SeqCst) == number {
            thread::sleep(LOOK);
            let left = in_game && (win::is_moving_on() || win::game_in_front().is_none());
            if left || card.is_over(number) {
                let ours = &card.shown;
                if ours
                    .compare_exchange(number, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    hide_window(&app);
                }
                return;
            }
        }
    });
}

/// Completes the card where it is: an answer that arrives later must not move the text the player
/// is reading, nor bring back a card they are done with.
pub fn update(app: &AppHandle, message: &Message) {
    let card = card(app);
    if card.is_shown() {
        card.stay(message);
        send(app, message);
    }
}

/// Takes the card away.
pub fn hide(app: &AppHandle) {
    if card(app).shown.swap(0, Ordering::SeqCst) != 0 {
        hide_window(app);
    }
}

fn hide_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        set_shown(&window, false);
    }
}

/// Shows or hides a window of the app over the game, which keeps the keyboard.
pub fn set_shown(window: &WebviewWindow, shown: bool) {
    match window.hwnd() {
        Ok(hwnd) if shown => win::show_over_game(hwnd.0),
        Ok(hwnd) => win::hide_from_game(hwnd.0),
        Err(error) => eprintln!("cannot reach a window: {error}"),
    }
}

fn send(app: &AppHandle, message: &Message) {
    if let Err(error) = app.emit_to(WINDOW_LABEL, REPORT, message) {
        eprintln!("cannot send to the page: {error}");
    }
}

/// The page drew a card `height` pixels high: the window takes that size and is shown.
#[tauri::command]
pub async fn fit_card(app: AppHandle, height: f64) -> Result<(), String> {
    let card = card(&app);
    let spot = card.state().spot;
    let (Some(spot), true) = (spot, card.is_shown()) else {
        return Ok(());
    };
    let (least, most) = HEIGHTS;
    let height = if height.is_finite() {
        height.clamp(least, most)
    } else {
        most
    };
    put(&app, spot, height).map_err(|error| error.to_string())?;
    // The player moved on meanwhile.
    if !card.is_shown() {
        hide_window(&app);
    }
    Ok(())
}

fn put(app: &AppHandle, spot: Spot, height: f64) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return Ok(());
    };
    let (x, y) = spot.cursor;
    let monitor = app.monitor_from_point(x, y)?;
    let (screen, scale) = match &monitor {
        Some(monitor) => (
            Area {
                left: f64::from(monitor.position().x),
                top: f64::from(monitor.position().y),
                width: f64::from(monitor.size().width),
                height: f64::from(monitor.size().height),
            },
            monitor.scale_factor(),
        ),
        None => {
            set_shown(&window, true);
            return Ok(());
        }
    };
    let game = spot.game.unwrap_or(screen);
    let larger = zoom(game.height, scale);
    let pixels = scale * larger;
    // A list longer than the game is high is cut, never drawn out of it.
    let height = height.min(game.height / pixels);
    let (width, room) = (WIDTH * pixels, height.max(ROOM) * pixels);
    let (left, top) = beside(spot.cursor, (width, room), game);
    // A game in a window can go out of the screen: its card does not.
    let left = kept_inside(left, width, screen.left, screen.width);
    let top = kept_inside(top, height * pixels, screen.top, screen.height);
    window.set_zoom(larger)?;
    // The place first: on another screen, Windows changes the size for the scale it has there.
    window.set_position(PhysicalPosition::new(left.round(), top.round()))?;
    window.set_size(PhysicalSize::new(width.round(), (height * pixels).ceil()))?;
    set_shown(&window, true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_waits_for_its_answers_then_leaves_by_itself() {
        let card = Card::default();
        assert!(!card.is_shown());
        card.shown.store(3, Ordering::SeqCst);
        let mut message = Message::info("Ring");

        card.stay(&message);
        let reading = card.state().until.expect("a time");
        assert!(reading <= Instant::now() + READING);
        assert!(!card.is_over(3));

        message.waiting = true;
        card.stay(&message);
        assert!(card.state().until.expect("a time") > reading);

        card.state().until = Some(Instant::now());
        assert!(card.is_over(3));
        assert!(!card.is_over(2), "another card took its place");
    }
}
