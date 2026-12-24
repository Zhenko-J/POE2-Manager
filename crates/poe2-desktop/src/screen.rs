//! Prices drawn over the game: one key press, one picture of the game's window, read on this
//! computer and dropped (ADR-0015). Nothing is read nor downloaded before the first press of its key
//! (ADR-0020).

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
    overlay::set_shown,
    pictures::SharedPictures,
    settings::SettingsStore,
    win::{self, Moves},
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
/// The same for a sentence.
const SAID: Duration = Duration::from_secs(6);
/// The same while the prices are on their way: the first time takes a minute or two.
const WAITED: Duration = Duration::from_secs(180);
/// The longest the page takes to draw before its window is shown.
const DRAWN: Duration = Duration::from_millis(1500);
/// Pictures that may fail without giving up: their items only have no price for now.
const LOST: usize = 20;
/// The same one after the other: the site is out of reach.
const LOST_IN_A_ROW: usize = 3;
/// Size of the items in the largest stash tabs.
const HALF: f32 = 0.5;
/// Size of the numbers there, for they would be too small to read: measured on real screenshots.
const HALF_NUMBERS: f32 = 0.75;
/// The same on the cards of the unique tab, as the game draws them unless the player changes it.
const ON_A_CARD: f32 = 0.57;
const LOOK: Duration = Duration::from_millis(50);
const DRAWING: Duration = Duration::from_millis(10);
/// Sides of a picture of one case, in the game's files.
const CASE_PIXELS: usize = 104;
/// Left edge of the inventory from the right of the window, for a window 1080 pixels high.
const INVENTORY: f32 = 660.0;
/// Top of the bag in it, for the same window. Above is what the character wears.
const BAG: f32 = 565.0;

/// How ready the app is to read the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Readiness {
    /// Its key was never pressed: nothing is read nor downloaded.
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
    /// `top`, `high`, `some` or `low`: how much the eye should stop there.
    worth: &'static str,
    /// The price is for one: the number of the stack could not be read.
    each: bool,
}

/// What a part of the screen is worth.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Total {
    /// `inventory` or `tab`.
    place: &'static str,
    /// `≥ 3.2 div` when something in it could not be counted whole, `~3.2 div` when the rolls of
    /// a unique change it.
    text: String,
}

/// The items of a part of the screen, counted one after the other.
#[derive(Debug, Default)]
struct Sum {
    value: f64,
    at_least: bool,
    about: bool,
}

impl Sum {
    fn sign(&self) -> &'static str {
        match self {
            Self { about: true, .. } => "~",
            Self { at_least: true, .. } => "≥ ",
            _ => "",
        }
    }
}

/// The part of the screen where an item is counted. What the character wears is not for sale: its
/// price is written on it, and counted nowhere.
fn place_of(picture: (f32, f32), left: f32, top: f32) -> Option<&'static str> {
    let (width, height) = picture;
    if left < width - INVENTORY * height / 1080.0 {
        Some("tab")
    } else {
        (top >= BAG * height / 1080.0).then_some("inventory")
    }
}

/// How much the eye should stop on a price, `large` being the value of a Divine Orb.
fn worth(value: f64, large: f64) -> &'static str {
    if large > 1.0 && value >= large {
        "top"
    } else if value >= 50.0 {
        "high"
    } else if value >= 1.0 {
        "some"
    } else {
        "low"
    }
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
    /// The prices are on their way: they take the place of the note when they are there.
    waiting: bool,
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
    /// Number of the last display; 0 in `shown`: nothing is shown, nor on its way.
    display: AtomicU64,
    shown: AtomicU64,
    /// Whether the window is on the screen.
    visible: AtomicBool,
    /// Whether the page drew the last view.
    drawn: AtomicBool,
}

impl Screen {
    /// Whether the display `number` was neither hidden nor replaced.
    fn is_wanted(&self, number: u64) -> bool {
        self.shown.load(Ordering::SeqCst) == number
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forgets everything, once the key was removed.
pub fn keys_changed(app: &AppHandle) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    let keys = Arc::clone(&app.state::<Arc<Keys>>());
    if keys.label(Action::Prices).is_some() {
        return;
    }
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

/// The game came in front: gets everything ready for a player who uses these prices, so that the
/// first press answers at once.
pub fn game_came(app: &AppHandle) {
    let wanted = app.state::<Arc<Keys>>().label(Action::Prices).is_some()
        && app.state::<Arc<SettingsStore>>().screen_prices();
    if wanted && locked(&app.state::<Arc<Screen>>().tools).is_none() {
        prepare(app);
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
    if locked(&screen.tools).is_none() {
        // Now, not in the thread: the failure of the last time must not be shown again.
        tell(app, &screen, Readiness::Preparing { done: 0, total: 0 });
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
                if let Err(error) = app.state::<Arc<SettingsStore>>().use_screen_prices() {
                    eprintln!("cannot remember that the prices are used: {error:#}");
                }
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

/// Whether the picture tells the item: a rare ring has the picture of the plain one, and is not
/// worth the same.
fn is_its_own(picture: &str) -> bool {
    !picture.contains("Basetypes")
}

fn make_tools(app: &AppHandle, screen: &Screen) -> Result<Tools> {
    let first = locked(&screen.tools).is_none();
    let say = |done, total| {
        if first {
            tell(app, screen, Readiness::Preparing { done, total });
        }
    };
    let chosen = app.state::<Arc<SettingsStore>>().prices().league;
    let mut client = NinjaClient::new(UreqTransport::default());
    let league = pick_league(&mut client, chosen.clone())?;
    let prices = screen_prices(&mut client, &league)?;
    let pictures = Arc::clone(&app.state::<SharedPictures>());
    locked(&pictures).try_again(); // the player asks for them now
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (place, item) in prices.items.iter().enumerate() {
        if let Some(path) = locked(&pictures).path_of(&item.name)?
            && is_its_own(&path)
        {
            groups.entry(path).or_default().push(place);
        }
    }
    let total = groups.len();
    let (mut known, mut names) = (Vec::with_capacity(total), Vec::with_capacity(total));
    let (mut lost, mut in_a_row) = (0, 0);
    for (done, group) in groups.into_values().enumerate() {
        if done.is_multiple_of(10) {
            say(done, total);
        }
        let name = [prices.items[group[0]].name.clone()];
        // Locked for one picture only: the pages ask for theirs meanwhile.
        let result = locked(&pictures).picture(&name);
        let bytes = match result {
            Ok(Some(bytes)) => {
                in_a_row = 0;
                bytes
            }
            Ok(None) => continue,
            Err(error) if lost == LOST || in_a_row == LOST_IN_A_ROW => return Err(error),
            Err(error) => {
                eprintln!("no picture of {}: {error:#}", name[0]);
                lost += 1;
                in_a_row += 1;
                locked(&pictures).try_again(); // one failure says nothing of the next picture
                continue;
            }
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

/// Hides what is shown over the game, if anything.
pub fn leave(app: &AppHandle) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    screen.shown.store(0, Ordering::SeqCst); // what is on its way will not come
    if screen.visible.swap(false, Ordering::SeqCst) {
        hide(app);
    }
}

/// Shows over the game what `work` answers, or hides what is shown. While an answer is on its way,
/// another press does nothing.
pub fn present(
    app: &AppHandle,
    frame: win::Frame,
    work: impl FnOnce(&AppHandle) -> ScreenView + Send + 'static,
) {
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    if screen.visible.load(Ordering::SeqCst) {
        leave(app);
        return;
    }
    let number = screen.display.fetch_add(1, Ordering::SeqCst) + 1;
    let free = (0, number);
    if screen
        .shown
        .compare_exchange(free.0, free.1, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let app = app.clone();
    let mut moves = Moves::watch();
    thread::spawn(move || {
        let view = work(&app);
        // Items moved since the picture: the prices would be written on the wrong ones.
        let moved = !view.labels.is_empty() && moves.is_moving_on();
        if !moved && screen.is_wanted(number) {
            *locked(&screen.view) = view;
            if let Err(error) = show(&app, &screen, frame, number, moves) {
                eprintln!("cannot show the prices: {error}");
            }
        }
        if screen.is_wanted(number) {
            leave(&app);
        }
    });
}

/// What to say while the prices are not there.
fn not_ready(readiness: &Readiness) -> ScreenView {
    let text = match readiness {
        Readiness::Failed { .. } => {
            return ScreenView::note("The prices did not arrive: press again later".to_owned());
        }
        Readiness::Preparing { done, total } if *total > 0 => {
            format!("Getting the prices ready: {}%", done * 100 / total)
        }
        _ => "Getting the prices ready…".to_owned(),
    };
    ScreenView {
        waiting: true,
        ..ScreenView::note(text)
    }
}

/// One picture of the game, read at once.
fn look(app: &AppHandle, screen: &Screen, frame: win::Frame) -> ScreenView {
    let note = ScreenView::note;
    let Some(tools) = locked(&screen.tools).clone() else {
        prepare(app);
        return not_ready(&locked(&screen.readiness));
    };
    let chosen = app.state::<Arc<SettingsStore>>().prices().league;
    if tools.chosen != chosen {
        *locked(&screen.tools) = None; // the prices of another league are wrong ones
        prepare(app);
        return not_ready(&Readiness::Off);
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
    let ours: Vec<_> = [
        crate::overlay::WINDOW_LABEL,
        crate::guide_commands::PANEL_LABEL,
        WINDOW_LABEL,
    ]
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

/// An item on the screen, and what is written on it.
struct Item {
    found: Found,
    written: Written,
    /// 1, or 2 and 3 for the better versions of an orb. `None`: too small to tell.
    version: Option<u8>,
}

/// The items on `picture`, drawn at `size` times their usual size, and their numbers at `numbers`
/// times theirs.
fn items(tools: &Tools, picture: &Picture, size: f32, numbers: f32) -> Vec<Item> {
    let case = Finder::case(picture.height) * numbers;
    let is_usual = size == 1.0;
    let read = |found: Found| {
        let corner = (found.left, found.top);
        let written = read_count(picture, corner, case);
        is_item(&found, written).then(|| Item {
            found,
            written,
            version: is_usual.then(|| read_version(picture, corner, case)),
        })
    };
    let found = tools.finder.find(picture, size);
    found.into_iter().filter_map(read).collect()
}

/// The uniques on the cards of their tab. They are small, with room around them: the price takes the
/// width of two, and stands under the item instead of over it.
fn unique_cards(tools: &Tools, tab: &Picture) -> Vec<Item> {
    let is_unique = |found: &Found| {
        let mut places = tools.names.get(found.id).into_iter().flatten();
        places.any(|place| tools.prices.items[*place].unique)
    };
    let mut cards = items(tools, tab, ON_A_CARD, ON_A_CARD);
    cards.retain(|item| item.written == Written::Nothing && is_unique(&item.found));
    for Item { found, .. } in &mut cards {
        found.left -= found.width / 2.0;
        found.width *= 2.0;
        found.top += Finder::case(tab.height) * ON_A_CARD * 0.6;
    }
    cards
}

/// The part of `picture` left of `edge`.
fn left_of(picture: &Picture, edge: f32) -> Option<Picture> {
    let width = (edge.max(0.0) as usize).min(picture.width);
    let rows = picture.rgba.chunks_exact(picture.width.max(1) * 4);
    let part = rows.flat_map(|row| &row[..width * 4]).copied().collect();
    Picture::new(width, picture.height, part).ok()
}

fn read(tools: &Tools, picture: &Picture) -> ScreenView {
    let inventory = picture.width as f32 - INVENTORY * picture.height as f32 / 1080.0;
    let mut seen = items(tools, picture, 1.0, 1.0);
    // The largest tabs draw their items smaller: looked for only where nothing else is.
    if seen.iter().all(|item| item.found.left >= inventory)
        && let Some(tab) = left_of(picture, inventory)
    {
        // One after the other: each takes half of the processor, the game needs the rest.
        let large = items(tools, &tab, HALF, HALF_NUMBERS);
        let cards = unique_cards(tools, &tab);
        seen.extend(if cards.len() > large.len() {
            cards
        } else {
            large
        });
    }
    let mut labels = Vec::new();
    let mut sums: HashMap<&'static str, Sum> = HashMap::new();
    let size = (picture.width as f32, picture.height as f32);
    for Item {
        found,
        written,
        version,
    } in seen
    {
        let Some((span, rolls)) = price(tools, &found, version) else {
            continue;
        };
        let (count, each) = match written {
            // Uniques do not stack: what was read is a part of the drawing.
            _ if rolls => (1.0, false),
            Written::Count(count) => (f64::from(count), false),
            Written::Unclear => (1.0, true),
            // A stack has a number, a key has none: the total only says it can be more.
            Written::Nothing => (1.0, false),
        };
        if let Some(place) = place_of(size, found.left, found.top) {
            let sum = sums.entry(place).or_default();
            sum.value += span.low * count;
            let is_missed = !rolls && written == Written::Nothing;
            sum.at_least |= each || is_missed || !span.is_exact();
            sum.about |= rolls;
        }
        labels.push(Label {
            left: found.left,
            top: found.top,
            width: found.width,
            height: found.height,
            text: tools.prices.short_span(span, count, rolls),
            worth: worth(span.low * count, tools.prices.large),
            each,
        });
    }
    let totals = ["tab", "inventory"]
        .into_iter()
        .filter_map(|place| {
            let sum = sums.get(place)?;
            Some(Total {
                place,
                text: format!("{}{}", sum.sign(), tools.prices.short(sum.value)),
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
fn price(tools: &Tools, found: &Found, version: Option<u8>) -> Option<(Span, bool)> {
    let group = |id: usize| -> Vec<&NamedPrice> {
        let places = tools.names.get(id).into_iter().flatten();
        let all: Vec<_> = places.map(|place| &tools.prices.items[*place]).collect();
        version.map_or_else(|| all.clone(), |version| of_version(&all, version))
    };
    let named = group(found.id);
    let span = span_of(&named)?;
    // Two pictures as likely as each other: say both prices.
    let span = found
        .rival
        .and_then(|id| span_of(&group(id)))
        .map_or(span, |other| span.or(other));
    Some((span, named.iter().any(|one| one.unique)))
}

fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        set_shown(&window, false);
    }
}

/// Shows the window over the game until the player moves on.
fn show(
    app: &AppHandle,
    screen: &Screen,
    frame: win::Frame,
    number: u64,
    mut moves: Moves,
) -> Result<()> {
    screen.drawn.store(false, Ordering::SeqCst);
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
    let mut start = Instant::now();
    // The page draws first: the prices of the last time must not flash.
    while !screen.drawn.load(Ordering::SeqCst) && start.elapsed() < DRAWN {
        thread::sleep(DRAWING);
    }
    if !screen.is_wanted(number) {
        return Ok(()); // another key was pressed meanwhile
    }
    screen.visible.store(true, Ordering::SeqCst);
    set_shown(&window, true);
    if !screen.is_wanted(number) {
        // The same, just now. Nothing is shown: the next press must not be taken as "hide it".
        screen.visible.store(false, Ordering::SeqCst);
        hide(app);
        return Ok(());
    }
    start = Instant::now();
    // A click moves items: the prices would then be written on the wrong ones.
    while screen.is_wanted(number) {
        thread::sleep(LOOK);
        let (waiting, only_said) = {
            let view = locked(&screen.view);
            (view.waiting, view.note.is_some())
        };
        let time = match (waiting, only_said) {
            (true, _) => WAITED,
            (false, true) => SAID,
            (false, false) => SHOWN,
        };
        if moves.is_moving_on() || win::game_in_front().is_none() || start.elapsed() > time {
            break;
        }
        if waiting && let Some(view) = progress(app, screen, frame) {
            if !view.waiting {
                start = Instant::now();
            }
            *locked(&screen.view) = view;
            app.emit_to(WINDOW_LABEL, UPDATED, ())?;
        }
    }
    Ok(())
}

/// What to show now to a player who waits for the prices; `None`: nothing new.
fn progress(app: &AppHandle, screen: &Screen, frame: win::Frame) -> Option<ScreenView> {
    if locked(&screen.tools).is_some() {
        return Some(look(app, screen, frame));
    }
    let view = not_ready(&locked(&screen.readiness));
    (view.note != locked(&screen.view).note).then_some(view)
}

/// What the window over the game shows.
#[tauri::command]
pub fn get_screen_view(screen: tauri::State<'_, Arc<Screen>>) -> ScreenView {
    locked(&screen.view).clone()
}

/// The page drew the view: its window can be shown.
#[tauri::command]
pub fn screen_drawn(screen: tauri::State<'_, Arc<Screen>>) {
    screen.drawn.store(true, Ordering::SeqCst);
}

/// How ready the app is to read the screen.
#[tauri::command]
pub fn get_screen_state(screen: tauri::State<'_, Arc<Screen>>) -> Readiness {
    locked(&screen.readiness).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_who_waits_is_told_how_far_it_is() {
        let said = |readiness| {
            let view = not_ready(&readiness);
            assert!(view.waiting, "the prices take its place");
            view.note.expect("a sentence")
        };
        let failed = not_ready(&Readiness::Failed {
            reason: "https://poe.ninja/x: timeout".to_owned(),
        });
        assert!(!failed.waiting, "nothing comes any more");
        let note = failed.note.expect("a sentence");
        assert!(!note.contains("http"), "{note}");
        assert_eq!(said(Readiness::Off), "Getting the prices ready…");
        let (done, total) = (250, 1000);
        assert_eq!(
            said(Readiness::Preparing { done, total }),
            "Getting the prices ready: 25%"
        );
    }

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
    fn a_rare_ring_is_not_given_the_price_of_a_plain_one() {
        assert!(!is_its_own("Art/2DItems/Rings/Basetypes/PrismaticRing"));
        assert!(is_its_own("Art/2DItems/Rings/Uniques/GiftsFromAbove"));
    }

    #[test]
    fn what_the_character_wears_is_not_counted() {
        for size in [(1920.0, 1080.0), (3840.0, 2160.0), (3440.0, 1440.0)] {
            let (width, height) = size;
            let at = |right: f32, top: f32| {
                let scale = height / 1080.0;
                place_of(size, width - right * scale, top * scale)
            };
            // Measured on real screenshots: a charm, the first row of the bag, a stash.
            assert_eq!(at(307.0, 490.0), None, "{size:?}");
            assert_eq!(at(597.0, 590.0), Some("inventory"), "{size:?}");
            assert_eq!(at(1500.0, 200.0), Some("tab"), "{size:?}");
        }
    }

    #[test]
    fn a_total_says_when_it_is_not_exact() {
        let sum = |at_least, about| Sum {
            value: 1.0,
            at_least,
            about,
        };
        assert_eq!(sum(false, false).sign(), "");
        assert_eq!(sum(true, false).sign(), "≥ ");
        assert_eq!(sum(true, true).sign(), "~", "it can be less");
    }

    #[test]
    fn an_item_worth_a_divine_orb_stands_out() {
        let said = |value| worth(value, 300.0);
        assert_eq!(
            [said(0.5), said(20.0), said(60.0), said(300.0)],
            ["low", "some", "high", "top"]
        );
        assert_eq!(worth(300.0, 0.0), "high", "its price is not known");
    }

    #[test]
    fn a_large_tab_is_looked_at_without_the_inventory() {
        let (width, height) = (6, 2);
        let rgba = (0..width * height * 4).map(|n| u8::try_from(n).expect("small"));
        let picture = Picture::new(width, height, rgba.collect()).expect("picture");

        let part = left_of(&picture, 4.6).expect("part");
        assert_eq!((part.width, part.height), (4, 2));
        assert_eq!(part.rgba[..16], picture.rgba[..16], "the first row");
        assert_eq!(part.rgba[16..], picture.rgba[24..40], "the second one");
        assert!(
            left_of(&picture, -3.0).is_none(),
            "a narrow window has no tab"
        );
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
