//! The army mode, over the game (ADR-0019): a key starts and stops it. While it is on and the game
//! in front, the app looks at what is around the mouse several times a second, keeps the troops it
//! recognises, and shows them with its advice. The pictures stay in memory; nothing is sent to the
//! game.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use poe2_army::{Book, Rank, SeenAt, Side, Sighting, Spot};
use poe2_screen::{Card, Cards, Part, Written, battle_bar, is_battlefield, place_on_field};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::{
    army::{self, ArmyAnswer, ArmyStore},
    keys::{Action, Keys},
    win::{self, Frame},
};

/// Label of the window over the game, declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "army";
/// Event the window redraws on.
const UPDATED: &str = "army-overlay-updated";
/// From a picture to the next one, reading included.
const PACE: Duration = Duration::from_millis(110);
/// The same once no troop was seen for a while.
const SLOW_PACE: Duration = Duration::from_millis(300);
/// Time without a troop after which the window takes less room.
const QUIET: Duration = Duration::from_secs(20);
/// Time without a troop after which the mode stops by itself: the player forgot it.
const FORGOTTEN: Duration = Duration::from_secs(600);
/// A sentence about what is missing waits this long: most of the time it comes at once.
const MISSING: Duration = Duration::from_millis(800);
/// A page of the game can be black for a moment while it changes.
const BLACK: Duration = Duration::from_secs(3);
/// Share of the window's height the panel takes, and what has to stay free around the mouse.
const PANEL: (f32, f32) = (0.55, 0.60);
/// From the middle of a card, how far the others of the same army go, in cards: three columns and
/// one row further.
const PAGE: (f32, f32) = (3.8, 1.75);
/// Looks at a page after which it is known: what was read must be read again to be changed.
const PAGE_LOOKS: u8 = 3;

/// The mode: on or off, and what its window shows.
#[derive(Default)]
pub struct Watch {
    /// Number of the watch in progress; 0: the mode is off.
    current: AtomicU64,
    last: AtomicU64,
    /// Held by the thread that watches: the next one waits for it to leave.
    working: Mutex<()>,
    view: Mutex<View>,
}

/// The card under the mouse, in pixels of the game's window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct Mark {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    side: Side,
    /// Its number was read.
    known: bool,
}

/// What the window shows besides the army.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
struct View {
    mark: Option<Mark>,
    /// Why nothing can be read.
    note: Option<String>,
    /// The panel stands on the right: the mouse is near its usual place.
    right: bool,
    /// No troop was seen for a while.
    quiet: bool,
}

/// Everything the window shows.
#[derive(Debug, Serialize)]
pub struct Overlay {
    army: ArmyAnswer,
    /// The key that stops the mode.
    key: Option<String>,
    #[serde(flatten)]
    view: View,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn watch_of(app: &AppHandle) -> Arc<Watch> {
    Arc::clone(&app.state::<Arc<Watch>>())
}

/// Key press: starts the mode, or stops it.
pub fn on_press(app: &AppHandle) {
    if stop(app) || win::game_drawing().is_none() {
        return;
    }
    let watch = watch_of(app);
    let number = watch.last.fetch_add(1, Ordering::SeqCst) + 1;
    watch.current.store(number, Ordering::SeqCst);
    let app = app.clone();
    thread::spawn(move || {
        let _alone = locked(&watch.working);
        if let Err(error) = follow(&app, &watch, number) {
            eprintln!("the army mode stopped: {error:#}");
            // Unless the player already started another one.
            let ours = &watch.current;
            let _ = ours.compare_exchange(number, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
        hide(&app);
    });
}

/// Stops the mode; `false`: it was not on.
pub fn stop(app: &AppHandle) -> bool {
    let was_on = watch_of(app).current.swap(0, Ordering::SeqCst) != 0;
    if was_on {
        hide(app); // at once: the last picture may still be being read
    }
    was_on
}

/// A mode without a key could not be stopped.
pub fn keys_changed(app: &AppHandle) {
    if app.state::<Arc<Keys>>().label(Action::Army).is_some() {
        tell(app);
        return;
    }
    stop(app);
    // A window that is never seen would still cost memory while playing.
    if let Some(window) = app.get_webview_window(WINDOW_LABEL)
        && let Err(error) = window.destroy()
    {
        eprintln!("cannot close the window of the army: {error}");
    }
}

/// Has the window draw again what it shows.
pub fn tell(app: &AppHandle) {
    if let Err(error) = app.emit_to(WINDOW_LABEL, UPDATED, ()) {
        eprintln!("cannot notify the window of the army: {error}");
    }
}

fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL)
        && let Err(error) = window.hide()
    {
        eprintln!("cannot hide the window of the army: {error}");
    }
}

/// The window over the game, made the first time.
fn window(app: &AppHandle) -> anyhow::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        return Ok(window);
    }
    let mut windows = app.config().app.windows.iter();
    let config = windows
        .find(|window| window.label == WINDOW_LABEL)
        .context("the window of the army is not declared")?;
    let window = tauri::WebviewWindowBuilder::from_config(app, config)?.build()?;
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}

fn cover(window: &WebviewWindow, frame: Frame) -> tauri::Result<()> {
    let side = |pixels: i32| u32::try_from(pixels).unwrap_or(1);
    window.set_position(PhysicalPosition::new(frame.left, frame.top))?;
    window.set_size(PhysicalSize::new(
        side(frame.right - frame.left),
        side(frame.bottom - frame.top),
    ))?;
    window.show()
}

/// Looks at the game until the mode is stopped, or forgotten.
fn follow(app: &AppHandle, watch: &Watch, number: u64) -> anyhow::Result<()> {
    let is_on = || watch.current.load(Ordering::SeqCst) == number;
    let store = Arc::clone(&app.state::<Arc<ArmyStore>>());
    let mut eyes = Eyes::new();
    store.change(|army| {
        army.start();
        (true, ())
    });
    *locked(&watch.view) = View::default();
    army::tell(app);
    let window = window(app)?;
    let mut covered = None;
    while is_on() {
        let start = Instant::now();
        let frame = win::game_drawing();
        if frame != covered && is_on() {
            match frame {
                Some(frame) => {
                    cover(&window, frame)?;
                    tell(app);
                }
                None => window.hide()?,
            }
            covered = frame;
        }
        if let Some(frame) = frame {
            let (changed, view) = eyes.look(app, &store, frame);
            let redrawn = {
                let mut shown = locked(&watch.view);
                let redrawn = *shown != view;
                *shown = view;
                redrawn
            };
            if changed {
                army::tell(app);
            }
            if changed || redrawn {
                tell(app);
            }
        }
        if eyes.idle() > FORGOTTEN {
            let _ = watch
                .current
                .compare_exchange(number, 0, Ordering::SeqCst, Ordering::SeqCst);
            break;
        }
        let pace = if eyes.idle() > QUIET { SLOW_PACE } else { PACE };
        thread::sleep(pace.saturating_sub(start.elapsed()).max(PACE / 5));
    }
    Ok(())
}

/// What was read on the last picture of its kind: the same one is not read again.
struct Last<T>(Option<(Part, T)>);

impl<T: Clone> Last<T> {
    fn read(&mut self, part: Part, read: impl FnOnce(&Part) -> T) -> T {
        if let Some((before, answer)) = &self.0
            && (before.left, before.top) == (part.left, part.top)
            && before.picture == part.picture
        {
            return answer.clone();
        }
        let answer = read(&part);
        self.0 = Some((part, answer.clone()));
        answer
    }
}

/// The troop under the mouse, and what its sheet says since the mouse is on it.
struct Hovered {
    id: usize,
    at: (f32, f32),
    number: Option<u32>,
    /// Pictures in a row with this number.
    times: u8,
}

impl Hovered {
    /// Pictures in a row that must agree: the sheet of the troop the mouse just left can still be
    /// there, and be about the same kind of troop.
    const AGREED: u8 = 3;

    /// What is known of the troop `id` at this place, from nothing when the mouse comes to it.
    fn follow(kept: &mut Option<Self>, id: usize, at: (f32, f32), near: f32) -> &mut Self {
        let is_same = |one: &Self| {
            let near = |a: f32, b: f32| (a - b).abs() < near;
            one.id == id && near(one.at.0, at.0) && near(one.at.1, at.1)
        };
        if !kept.as_ref().is_some_and(is_same) {
            *kept = None;
        }
        kept.get_or_insert(Self {
            id,
            at,
            number: None,
            times: 0,
        })
    }

    fn hear(&mut self, sheet: Option<Card>) {
        let Some(sheet) = sheet else {
            self.times = 0;
            return;
        };
        let read = number(sheet.count);
        self.times = if self.times > 0 && read == self.number {
            self.times.saturating_add(1)
        } else {
            1
        };
        self.number = read;
    }

    fn is_steady(&self) -> bool {
        self.times >= Self::AGREED
    }
}

/// Whether it is the same card of the same page, as far as its number could be read.
fn is_same_card(one: &Card, other: &Card) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 0.1 * one.height;
    let differs = number(one.count).zip(number(other.count));
    one.id == other.id
        && near(one.left, other.left)
        && near(one.top, other.top)
        && differs.is_none_or(|(one, other)| one == other)
}

/// Gives the unclear numbers of `cards` that are clear on `others`.
fn fill(cards: &mut [Card], others: &[Card]) {
    for card in cards {
        if card.count == Written::Unclear
            && let Some(other) = others.iter().find(|other| is_same_card(card, other))
        {
            card.count = other.count;
        }
    }
}

/// The enemy's page the mouse is on. One look at the whole of it costs several at the cards around
/// the mouse, so there are only as many as needed.
#[derive(Default)]
struct Page {
    /// Its cards, with every number that was clear once.
    cards: Vec<Card>,
    looks: u8,
    /// The card under the mouse at the last look.
    from: Option<Card>,
}

impl Page {
    fn shows(&self, card: &Card) -> bool {
        self.cards.iter().any(|one| is_same_card(one, card))
    }

    /// Whether another look, with the mouse on `card`, would tell nothing new. A number that is not
    /// clear can be from another card: the picture is not cut at the same place.
    fn is_known(&self, card: &Card) -> bool {
        let is_clear = |card: &Card| card.count != Written::Unclear;
        let is_from = |from: &Card| is_same_card(from, card);
        self.looks >= PAGE_LOOKS
            && self.shows(card)
            && (self.cards.iter().all(is_clear) || self.from.as_ref().is_some_and(is_from))
    }

    /// Keeps what was seen of the page with the mouse on `from`.
    fn keep(&mut self, from: Card, seen: &[Card]) {
        let mut cards = seen.to_vec();
        if !cards.iter().any(|card| is_same_card(card, &from)) {
            cards.push(from); // or the page would never be known
        }
        if self.shows(&from) {
            fill(&mut cards, &self.cards);
            self.looks = self.looks.saturating_add(1);
        } else {
            self.looks = 1;
        }
        self.cards = cards;
        self.from = Some(from);
    }
}

/// What follows the mouse while the mode is on.
struct Eyes {
    start: Instant,
    /// Last time a troop was seen.
    seen: Instant,
    cards: Last<Vec<Card>>,
    whole_page: Last<Vec<Card>>,
    page: Page,
    sheet: Last<Option<Card>>,
    hovered: Option<Hovered>,
    /// The troop under the mouse, and where its mark is drawn.
    marked: Option<(&'static str, Spot)>,
    /// The card of a siege weapon was on the last picture.
    siege: bool,
    right: bool,
    /// Since when the portraits are missing.
    unready: Option<Instant>,
    /// Since when Windows gives no picture.
    black: Option<Instant>,
}

/// One look: what is under the mouse, and the troops seen.
#[derive(Default)]
struct Look {
    troops: Vec<Sighting<'static>>,
    /// The one under the mouse, and where to draw its mark.
    under: Option<(Sighting<'static>, Spot)>,
    siege: bool,
}

impl Eyes {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            seen: now,
            cards: Last(None),
            whole_page: Last(None),
            page: Page::default(),
            sheet: Last(None),
            hovered: None,
            marked: None,
            siege: false,
            right: false,
            unready: None,
            black: None,
        }
    }

    fn idle(&self) -> Duration {
        self.seen.elapsed()
    }

    /// One picture of what is around the mouse; answers whether the army changed, and what to
    /// show.
    fn look(&mut self, app: &AppHandle, store: &ArmyStore, frame: Frame) -> (bool, View) {
        let Some(cards) = store.ready_cards() else {
            let since = *self.unready.get_or_insert_with(Instant::now);
            let failure = store.failure();
            army::prepare(app);
            if failure.is_none() {
                self.seen = Instant::now(); // the player is waiting
            }
            let note = (failure.is_some() || since.elapsed() > MISSING).then(|| match failure {
                Some(reason) => format!("No portrait of the troops: {reason}"),
                None => "The portraits of the troops are being downloaded: the reading starts by itself.".to_owned(),
            });
            return (false, self.view(None, note));
        };
        self.unready = None;
        let size = size_of(frame);
        let Some(cursor) = cursor_in(app, frame) else {
            return (false, self.view(None, None));
        };
        self.right = stands_right(self.right, size, cursor);
        let look = match self.read(&cards, frame, size, cursor) {
            Ok(look) => look,
            Err(note) => return (false, self.view(None, note)),
        };
        if !look.troops.is_empty() || look.siege {
            self.seen = Instant::now();
        }
        let siege = look.siege && self.siege;
        self.siege = look.siege;
        let now = self.start.elapsed();
        let (changed, known) = store.change(|army| {
            let mut changed = army.look(&look.troops, now, &mut |troop, spot| {
                shows(&cards, frame, size, troop, spot)
            });
            if siege && !army.siege {
                army.see_siege();
                changed = true;
            }
            let known = look.under.is_some_and(|(troop, _)| army.knows(&troop));
            (changed, known)
        });
        self.marked = look
            .under
            .map(|(troop, spot)| (troop.troop, steady(self.marked, troop.troop, spot)));
        let mark = look
            .under
            .zip(self.marked)
            .map(|((troop, _), (_, spot))| Mark {
                left: spot.left,
                top: spot.top,
                width: spot.width,
                height: spot.height,
                side: troop.side,
                known,
            });
        (changed, self.view(mark, None))
    }

    fn view(&self, mark: Option<Mark>, note: Option<String>) -> View {
        View {
            mark,
            note,
            right: self.right,
            quiet: self.idle() > QUIET,
        }
    }

    /// Takes the picture and reads it. An error has the sentence to show, if any.
    fn read(
        &mut self,
        cards: &Cards,
        frame: Frame,
        size: (usize, usize),
        cursor: (f32, f32),
    ) -> Result<Look, Option<String>> {
        let around = around(size, cursor, Cards::sheet_reach(size.1));
        let Ok(part) = part_of(frame, size.1, around) else {
            return Err(self.why_black(frame));
        };
        self.black = None;
        let found = self.cards_at(cards, &part, size.1, cursor);
        if let Some(card) = found.iter().find(|card| card.holds(cursor)) {
            let sheet = self.sheet_of(cards, card, part);
            return Ok(read_cards(&found, cursor, sheet));
        }
        // On the battlefield the troops have no card: only the sheet says what they are.
        let bar = part_of(frame, size.1, battle_bar(size));
        if bar.is_ok_and(|bar| is_battlefield(&bar.picture))
            && let Some(at) = place_on_field(size, cursor)
            && let Some(sheet) = self.sheet.read(part, |part| cards.sheet(part))
        {
            // The troops of a place cover about this much of the map.
            let near = 0.1 * size.1 as f32;
            let hovered = Hovered::follow(&mut self.hovered, sheet.id, cursor, near);
            hovered.hear(Some(sheet));
            if !hovered.is_steady() {
                return Ok(Look::default());
            }
            let place = SeenAt::Field {
                column: at.column,
                depth: at.depth,
            };
            return Ok(read_sheet(&sheet, at.side, place));
        }
        self.hovered = None;
        Ok(read_cards(&found, cursor, None))
    }

    /// The cards around the mouse; all those of the enemy once the mouse is on one of them, for
    /// the advice not to be about half of an army.
    fn cards_at(
        &mut self,
        cards: &Cards,
        part: &Part,
        window: usize,
        cursor: (f32, f32),
    ) -> Vec<Card> {
        let found = part
            .around(cursor, cards.reach(window))
            .map_or_else(Vec::new, |near| {
                self.cards.read(near, |near| cards.find(near))
            });
        let enemy = Some(poe2_screen::Side::Enemy);
        let under = found
            .iter()
            .find(|card| card.side == enemy && card.holds(cursor));
        let Some(from) = under.copied().filter(|card| !self.page.is_known(card)) else {
            return found;
        };
        let middle = (from.left + from.width / 2.0, from.top + from.height / 2.0);
        let reach = (PAGE.0 * from.width, PAGE.1 * from.height);
        let Some(whole) = part.around(middle, reach) else {
            return found;
        };
        let mut all = self.whole_page.read(whole, |whole| cards.find(whole));
        fill(&mut all, &found);
        self.page.keep(from, &all);
        if all.iter().any(|card| card.holds(cursor)) {
            all
        } else {
            found
        }
    }

    /// The number on the sheet of `card`, once the game opened it.
    fn sheet_of(&mut self, cards: &Cards, card: &Card, part: Part) -> Option<u32> {
        let at = (card.left, card.top);
        let hovered = Hovered::follow(&mut self.hovered, card.id, at, 0.1 * card.height);
        if !hovered.is_steady() {
            let sheet = self.sheet.read(part, |part| cards.sheet(part));
            hovered.hear(sheet.filter(|sheet| sheet.id == card.id));
        }
        hovered.number.filter(|_| hovered.is_steady())
    }

    /// Windows gave nothing: says why once it lasts.
    fn why_black(&mut self, frame: Frame) -> Option<String> {
        let since = *self.black.get_or_insert_with(Instant::now);
        if since.elapsed() < BLACK {
            return None;
        }
        // The lower half: the panel of the app is on the other one, and is not black.
        let half = Frame {
            top: frame.top.midpoint(frame.bottom),
            ..frame
        };
        win::picture_of(half).err()
    }
}

fn size_of(frame: Frame) -> (usize, usize) {
    let side = |from: i32, to: i32| usize::try_from(to - from).unwrap_or(0);
    (side(frame.left, frame.right), side(frame.top, frame.bottom))
}

/// Where the mouse is in the game's window. `None`: elsewhere.
fn cursor_in(app: &AppHandle, frame: Frame) -> Option<(f32, f32)> {
    let cursor = app.cursor_position().ok()?;
    let inside = |at: f64, from: i32, to: i32| {
        ((f64::from(from)..f64::from(to)).contains(&at)).then(|| (at - f64::from(from)) as f32)
    };
    Some((
        inside(cursor.x, frame.left, frame.right)?,
        inside(cursor.y, frame.top, frame.bottom)?,
    ))
}

/// The part of the window at most `reach` pixels from `middle`: left, top, width and height.
fn around(
    (width, height): (usize, usize),
    middle: (f32, f32),
    reach: (f32, f32),
) -> (usize, usize, usize, usize) {
    let span = |middle: f32, reach: f32, length: usize| {
        let from = (middle - reach).max(0.0) as usize;
        let to = ((middle + reach) as usize).min(length);
        (from, to.saturating_sub(from))
    };
    let (left, wide) = span(middle.0, reach.0, width);
    let (top, high) = span(middle.1, reach.1, height);
    (left, top, wide, high)
}

/// One picture of a part of the game's window, which is `window` pixels high.
fn part_of(
    frame: Frame,
    window: usize,
    (left, top, width, height): (usize, usize, usize, usize),
) -> Result<Part, String> {
    let pixels = |at: usize| i32::try_from(at).unwrap_or(0);
    let picture = win::picture_of(Frame {
        left: frame.left + pixels(left),
        top: frame.top + pixels(top),
        right: frame.left + pixels(left + width),
        bottom: frame.top + pixels(top + height),
    })?;
    Ok(Part {
        picture,
        left: left as f32,
        top: top as f32,
        window,
    })
}

/// Whether a card of this troop is at this place of the game's window.
fn shows(cards: &Cards, frame: Frame, size: (usize, usize), troop: &str, spot: Spot) -> bool {
    let middle = (spot.left + spot.width / 2.0, spot.top + spot.height / 2.0);
    part_of(frame, size.1, around(size, middle, cards.reach(size.1))).is_ok_and(|part| {
        let found = cards.find(&part);
        let mut here = found.iter().filter(|card| card.holds(middle));
        here.any(|card| {
            let there = Book::get().troops.get(card.id);
            there.is_some_and(|there| there.name == troop)
        })
    })
}

/// Where to draw the mark of a card found at `spot`. It stays where it was for a pixel or less:
/// a mark that moves makes another picture, to read again, and so on.
fn steady(before: Option<(&'static str, Spot)>, troop: &str, spot: Spot) -> Spot {
    let near = |a: f32, b: f32| (a - b).abs() < 0.04 * spot.height;
    match before {
        Some((other, old))
            if other == troop && near(old.left, spot.left) && near(old.top, spot.top) =>
        {
            old
        }
        _ => spot,
    }
}

/// Whether the panel stands on the right: it steps aside when the mouse comes near it, what it
/// covers cannot be read.
fn stands_right(is_right: bool, (width, height): (usize, usize), (x, y): (f32, f32)) -> bool {
    let (wide, high) = (PANEL.0 * height as f32, PANEL.1 * height as f32);
    let from_its_edge = if is_right { width as f32 - x } else { x };
    let is_near = from_its_edge < wide && y < high;
    is_right != is_near
}

fn number(written: Written) -> Option<u32> {
    match written {
        Written::Count(count) => Some(count),
        Written::Unclear | Written::Nothing => None,
    }
}

fn side_of(side: poe2_screen::Side) -> Side {
    match side {
        poe2_screen::Side::Own => Side::Own,
        poe2_screen::Side::Enemy => Side::Enemy,
    }
}

fn spot_of(card: &Card) -> Spot {
    Spot {
        left: card.left,
        top: card.top,
        width: card.width,
        height: card.height,
    }
}

/// The troops these cards show; `sheet` is the number of the sheet of the one under the mouse.
fn read_cards(cards: &[Card], cursor: (f32, f32), sheet: Option<u32>) -> Look {
    let troops = &Book::get().troops;
    let mut look = Look::default();
    for card in cards {
        let Some(side) = card.side.map(side_of) else {
            continue;
        };
        let Some(troop) = troops.get(card.id) else {
            look.siege |= card.id == army::SIEGE && side == Side::Own;
            continue;
        };
        let is_under = card.holds(cursor);
        let sheet = sheet.filter(|_| is_under);
        // Without a number, it is a card being dragged: it is counted where it was.
        if card.count == Written::Nothing && sheet.is_none() {
            continue;
        }
        let troop = Sighting {
            troop: &troop.name,
            side,
            count: number(card.count),
            sheet,
            rank: card.chevrons.map(|chevrons| match chevrons {
                0 => Rank::Regular,
                1 => Rank::Veteran,
                _ => Rank::Elite,
            }),
            place: SeenAt::Card(spot_of(card)),
            under: is_under,
        };
        if is_under {
            look.under = Some((troop, spot_of(card)));
        }
        look.troops.push(troop);
    }
    look
}

/// The troop of the battlefield this sheet is about.
fn read_sheet(sheet: &Card, side: poe2_screen::Side, place: SeenAt) -> Look {
    let Some(troop) = Book::get().troops.get(sheet.id) else {
        return Look::default();
    };
    let troop = Sighting {
        troop: &troop.name,
        side: side_of(side),
        count: None,
        sheet: number(sheet.count),
        rank: None,
        place,
        under: true,
    };
    Look {
        troops: vec![troop],
        under: Some((troop, spot_of(sheet))),
        siege: false,
    }
}

/// What the window over the game shows.
#[tauri::command]
pub async fn get_army_overlay(
    store: tauri::State<'_, Arc<ArmyStore>>,
    watch: tauri::State<'_, Arc<Watch>>,
    keys: tauri::State<'_, Arc<Keys>>,
) -> Result<Overlay, String> {
    let (store, view) = (Arc::clone(&store), locked(&watch.view).clone());
    let key = keys.label(Action::Army);
    let army = tauri::async_runtime::spawn_blocking(move || store.answer())
        .await
        .map_err(|error| format!("the estimate stopped: {error}"))?;
    Ok(Overlay { army, key, view })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: (usize, usize) = (1920, 1080);

    fn card(id: usize, left: f32, count: Written) -> Card {
        Card {
            id,
            left,
            top: 900.0,
            width: 94.0,
            height: 80.0,
            alike: 0.95,
            count,
            side: Some(poe2_screen::Side::Own),
            chevrons: Some(1),
        }
    }

    #[test]
    fn the_sheet_is_about_the_card_under_the_mouse_only() {
        let cards = [
            card(0, 100.0, Written::Count(12)),
            card(1, 202.0, Written::Unclear),
        ];

        let look = read_cards(&cards, (250.0, 940.0), Some(56));

        let read: Vec<_> = look
            .troops
            .iter()
            .map(|one| (one.count, one.sheet))
            .collect();
        assert_eq!(read, [(Some(12), None), (None, Some(56))]);
        assert!(
            look.troops
                .iter()
                .all(|one| one.rank == Some(Rank::Veteran))
        );
        let (under, spot) = look.under.expect("a card under the mouse");
        assert_eq!(under.troop, Book::get().troops[1].name);
        assert!((spot.left - 202.0).abs() < 1e-3);
    }

    #[test]
    fn what_is_not_surely_a_troop_of_a_side_is_left_out() {
        let nobody = Card {
            side: None,
            ..card(0, 100.0, Written::Count(12))
        };
        let dragged = card(1, 202.0, Written::Nothing);
        let siege = card(army::SIEGE, 304.0, Written::Nothing);

        let look = read_cards(&[nobody, dragged, siege], (120.0, 940.0), None);

        assert!(look.troops.is_empty() && look.under.is_none());
        assert!(look.siege);
        // The enemy's machines take no place of the player's.
        let theirs = Card {
            side: Some(poe2_screen::Side::Enemy),
            ..siege
        };
        assert!(!read_cards(&[theirs], (0.0, 0.0), None).siege);
    }

    #[test]
    fn a_page_is_looked_at_only_as_long_as_it_can_tell_something() {
        let (first, second) = (
            card(0, 100.0, Written::Count(12)),
            card(1, 202.0, Written::Count(30)),
        );
        let mut page = Page::default();
        for look in 1..=PAGE_LOOKS {
            assert!(!page.is_known(&first), "before look {look}");
            page.keep(first, &[first, second]);
        }
        assert!(page.is_known(&first) && page.is_known(&second));
        // Another number at the same place is another page.
        let other = card(0, 100.0, Written::Count(15));
        assert!(!page.is_known(&other));
        page.keep(other, &[other, second]);
        assert!(!page.is_known(&other));
    }

    #[test]
    fn an_unclear_number_is_looked_at_again_from_each_card() {
        let (clear, unclear) = (
            card(0, 100.0, Written::Count(12)),
            card(1, 202.0, Written::Unclear),
        );
        let mut page = Page::default();
        for _ in 0..PAGE_LOOKS {
            page.keep(clear, &[clear, unclear]);
        }
        assert!(page.is_known(&clear) && !page.is_known(&unclear));
        page.keep(unclear, &[clear, unclear]);
        assert!(page.is_known(&unclear) && !page.is_known(&clear));
        // Clear once is enough.
        let read = card(1, 202.4, Written::Count(30));
        page.keep(clear, &[clear, read]);
        page.keep(clear, &[clear, unclear]);
        assert!(page.is_known(&clear) && page.is_known(&read));
        assert_eq!(page.cards[1].count, Written::Count(30));
    }

    #[test]
    fn the_number_seen_on_the_card_alone_counts_for_the_page() {
        let mut page = [
            card(0, 100.0, Written::Unclear),
            card(0, 202.0, Written::Unclear),
            card(1, 304.0, Written::Count(8)),
        ];
        let alone = [
            card(0, 101.0, Written::Count(258)),
            card(1, 304.0, Written::Count(9)),
        ];
        fill(&mut page, &alone);
        assert_eq!(
            page.map(|card| card.count),
            [Written::Count(258), Written::Unclear, Written::Count(8)]
        );
    }

    #[test]
    fn the_panel_steps_aside_and_stays_there() {
        assert!(!stands_right(false, HD, (960.0, 540.0)));
        assert!(stands_right(false, HD, (300.0, 200.0)));
        // It does not come back before the mouse is near its new place.
        assert!(stands_right(true, HD, (300.0, 200.0)));
        assert!(stands_right(true, HD, (960.0, 540.0)));
        assert!(!stands_right(true, HD, (1800.0, 200.0)));
        // The bar of the player's troops, under it.
        assert!(!stands_right(false, HD, (300.0, 950.0)));
    }

    #[test]
    fn a_sheet_counts_once_it_stays_the_same() {
        let sheet = |count| Some(card(4, 0.0, Written::Count(count)));
        let mut kept = None;
        let mut hear = |left: f32, told: Option<Card>| {
            let hovered = Hovered::follow(&mut kept, 4, (left, 900.0), 8.0);
            hovered.hear(told);
            hovered.is_steady().then_some(hovered.number).flatten()
        };
        for told in [None, sheet(30), sheet(30)] {
            assert_eq!(hear(100.0, told), None);
        }
        assert_eq!(hear(101.0, sheet(30)), Some(30));
        // The same kind of troop beside: the sheet of the first is still there for a moment.
        for told in [sheet(30), None, sheet(44), sheet(44)] {
            assert_eq!(hear(202.0, told), None);
        }
        assert_eq!(hear(202.0, sheet(44)), Some(44));
    }

    #[test]
    fn the_mark_does_not_tremble() {
        let spot = |left: f32| Spot {
            left,
            top: 900.0,
            width: 94.0,
            height: 80.0,
        };
        let troop = Book::get().troops[0].name.as_str();
        assert_eq!(steady(None, troop, spot(100.0)), spot(100.0));
        let before = Some((troop, spot(100.0)));
        assert_eq!(steady(before, troop, spot(101.4)), spot(100.0));
        // The list slides, or it is another troop at the same place.
        assert_eq!(steady(before, troop, spot(112.0)), spot(112.0));
        assert_eq!(steady(before, "another", spot(101.4)), spot(101.4));
    }

    #[test]
    fn what_is_looked_at_stays_in_the_window() {
        let whole = around(HD, (960.0, 540.0), (400.0, 313.0));
        assert_eq!(whole, (560, 227, 800, 626));
        assert_eq!(
            around(HD, (5.0, 1079.0), (400.0, 313.0)),
            (0, 766, 405, 314)
        );
        assert_eq!(
            around(HD, (1919.0, 0.0), (400.0, 313.0)),
            (1519, 0, 401, 313)
        );
    }

    #[test]
    fn the_same_picture_is_read_once() {
        let part = |shade: u8, left: f32| Part {
            picture: poe2_screen::Picture::new(2, 1, vec![shade; 8]).expect("a picture"),
            left,
            top: 0.0,
            window: 100,
        };
        let mut last = Last(None);
        let mut times = 0;
        for (shade, left) in [(1, 0.0), (1, 0.0), (2, 0.0), (2, 5.0), (2, 5.0)] {
            last.read(part(shade, left), |_| times += 1);
        }
        assert_eq!(times, 3);
    }
}
