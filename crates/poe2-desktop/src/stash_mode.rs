//! The stash mode, over the game (ADR-0022): a key starts and stops it. While it is on and the
//! stash open, the app looks at it several times a second, writes on each item what it is worth, and
//! keeps the items the mouse goes over, tab by tab. The pictures stay in memory; nothing is sent to
//! the game.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use poe2_assistant::market::{PriceLine, PriceState};
use poe2_screen::{Area, Picture, StashGrid, is_on_grey, same_look};
use tauri::{AppHandle, Emitter as _, Manager as _};

use crate::{
    Shared,
    engine::Request,
    hover_search::{Found, HoverSearch},
    keys::{Action, Keys},
    look::{Beside, cursor_in, part_of, size_of},
    overlay,
    prices::PriceRequest,
    screen::{self, HoverCard, Label, Mode, Priced, Screen, ScreenView, Tools},
    settings::SettingsStore,
    slot::Slot,
    stash::{SavedPrice, Source, StashItem, StashStore, Under, unix_now},
    stash_look::{
        Look, NamedTab, PanelAnswer, Places, Sight, Target, cut, item_from, read_target, stash_side,
    },
    stash_tabs::{SeenPlace, SeenTab, Spot},
    stash_watch::{Heading, Read, TabWatch},
    tab_layouts::Form,
    win::{self, Frame, Moves},
};

/// From a picture to the next one, reading included.
const PACE: Duration = Duration::from_millis(120);
/// The same while no stash is open.
const SLOW_PACE: Duration = Duration::from_millis(300);
/// Time without a stash after which the mode stops by itself: the player forgot it.
const FORGOTTEN: Duration = Duration::from_secs(600);
/// After a click, the game moves the items: the prices are read once it is over.
const QUIET: Duration = Duration::from_millis(600);
/// Between two readings of the prices: they take half of the processor.
const REST: Duration = Duration::from_millis(1500);
/// Between two readings of a name that could not be read.
const UNNAMED: Duration = Duration::from_secs(3);
/// Looks without a stash after which it is closed.
const CLOSED: u8 = 3;
/// Looks at the same item before its panel is read: the mouse only went over it.
const RESTED: u8 = 2;
/// Readings of a panel before giving up.
const TRIES: u8 = 3;
/// How far the mouse moves and still is on the same thing, in the same way.
const SAME_PLACE: f32 = 0.018;

/// The mode: on or off, and the item under the mouse.
#[derive(Default)]
pub struct StashMode {
    /// Number of the watch in progress; 0: the mode is off.
    current: AtomicU64,
    last: AtomicU64,
    /// Held by the thread that watches: the next one waits for it to leave.
    working: Mutex<()>,
    under: Mutex<Option<Under>>,
    /// Looks at the game since the start.
    looks: AtomicU64,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn mode_of(app: &AppHandle) -> Arc<StashMode> {
    Arc::clone(&app.state::<Arc<StashMode>>())
}

/// Key press: starts the mode, or stops it.
pub fn on_press(app: &AppHandle) {
    if stop(app) || win::game_drawing().is_none() {
        return;
    }
    let mode = mode_of(app);
    let number = mode.last.fetch_add(1, Ordering::SeqCst) + 1;
    mode.current.store(number, Ordering::SeqCst);
    let app = app.clone();
    thread::spawn(move || {
        let _alone = locked(&mode.working);
        let _leaving = Leaving {
            app: &app,
            mode: &mode,
            number,
        };
        if let Err(error) = follow(&app, &mode, number) {
            eprintln!("the stash mode stopped: {error:#}");
        }
    });
}

/// Puts everything back when the mode ends, even on a failure nobody foresaw.
struct Leaving<'a> {
    app: &'a AppHandle,
    mode: &'a StashMode,
    number: u64,
}

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        // Unless the player already started another one.
        let ours = &self.mode.current;
        let _ = ours.compare_exchange(self.number, 0, Ordering::SeqCst, Ordering::SeqCst);
        *locked(&self.mode.under) = None;
        screen::leave_out(self.app, false);
        screen::hide(self.app);
    }
}

/// Stops the mode; `false`: it was not on.
pub fn stop(app: &AppHandle) -> bool {
    let was_on = mode_of(app).current.swap(0, Ordering::SeqCst) != 0;
    if was_on {
        screen::hide(app); // at once: the last picture may still be being read
    }
    was_on
}

/// The item of the stash under the mouse, while the mode is on.
pub fn under(app: &AppHandle) -> Option<Under> {
    locked(&mode_of(app).under).clone()
}

/// `known`, when a look that started after this call still finds the mouse on it: the item copied at this
/// moment is the one at this place.
pub fn still_under(app: &AppHandle, known: Option<Under>) -> Option<Under> {
    const PATIENCE: Duration = Duration::from_millis(600);
    let known = known?;
    let mode = mode_of(app);
    let (start, first) = (Instant::now(), mode.looks.load(Ordering::SeqCst));
    // The look in progress may have taken its picture before.
    while mode.looks.load(Ordering::SeqCst) < first + 2 {
        if start.elapsed() > PATIENCE || mode.current.load(Ordering::SeqCst) == 0 {
            return None;
        }
        thread::sleep(PACE / 8);
    }
    let now = under(app)?;
    let is_same = now.tab == known.tab && now.spot == known.spot;
    (is_same && same_look(&now.look, &known.look)).then_some(known)
}

/// Looks at the game until the mode is stopped, or forgotten.
fn follow(app: &AppHandle, mode: &StashMode, number: u64) -> anyhow::Result<()> {
    let is_on = || mode.current.load(Ordering::SeqCst) == number;
    let screen = Arc::clone(&app.state::<Arc<Screen>>());
    let mut eyes = Eyes::new(app, number);
    screen.change(eyes.nothing(app));
    let window = screen::window(app)?;
    screen::leave_out(app, true);
    let mut covered = None;
    while is_on() {
        let start = Instant::now();
        let frame = win::game_drawing();
        if frame != covered && is_on() {
            match frame {
                Some(frame) => {
                    screen::cover(&window, frame)?;
                    screen::refresh(app);
                    overlay::set_shown(&window, true);
                    screen::leave_out(app, true); // a window of the app may be new
                }
                None => {
                    overlay::set_shown(&window, false);
                    eyes.away();
                }
            }
            covered = frame;
        }
        if let Some(frame) = frame {
            let view = eyes.look(app, frame);
            *locked(&mode.under) = eyes.under();
            mode.looks.fetch_add(1, Ordering::SeqCst);
            if screen.change(view) && is_on() {
                screen::refresh(app);
            }
        }
        if eyes.seen.elapsed() > FORGOTTEN {
            break;
        }
        let pace = if eyes.tab.is_some() { PACE } else { SLOW_PACE };
        thread::sleep(pace.saturating_sub(start.elapsed()).max(PACE / 6));
    }
    Ok(())
}

/// The tab in front, and what the app has of it.
struct Tab {
    watch: TabWatch,
    /// How its heading was when its name was read.
    heading: Option<Heading>,
    /// A heading nothing could be read in: a panel stands over it.
    unclear: Option<Heading>,
    name: Option<NamedTab>,
    /// Its id, once it is recorded.
    id: Option<String>,
    /// Something changed since it was recorded.
    to_record: bool,
    /// The names of the tabs were in plain sight, as they were, since the last click or key.
    is_settled: bool,
    /// Items read while nothing said which tab was in front, with their drawing: they are recorded
    /// once the same drawing is seen at the same place. `None`: nothing says where the places of the tab are.
    waiting: Vec<(Option<Spot>, Vec<u8>, StashItem)>,
    /// What the app has of it, and where something unknown stands.
    saved: Vec<StashItem>,
    unknown: Vec<Spot>,
}

impl Tab {
    fn new(form: Form) -> Self {
        Self {
            watch: TabWatch::new(form),
            heading: None,
            unclear: None,
            name: None,
            id: None,
            to_record: true,
            is_settled: false,
            waiting: Vec::new(),
            saved: Vec::new(),
            unknown: Vec::new(),
        }
    }

    /// Whether the picture shows the names of the tabs as they were when this one was recognised.
    fn is_in_front(&self, now: &Look) -> bool {
        let known = self.heading.as_ref();
        known.is_some_and(|known| !known.differs(&now.heading))
    }

    /// Same, or the panel of an item hides the names and nothing says that the tab changed.
    fn is_surely(&self, now: &Look) -> bool {
        let is_hidden = |known: &Heading| !known.differs(&now.heading);
        self.is_in_front(now)
            // Nothing else tells one of these tabs from another.
            || self.watch.form().is_free() && self.is_settled
            || self.heading.is_some()
                && now.hovered.is_some()
                && self.unclear.as_ref().is_some_and(is_hidden)
                && !self.watch.contradicts(&now.cells)
    }

    /// Whether prices read on this picture are those of the tab.
    fn owns(&self, look: &Look, now: &Look) -> bool {
        if self.heading.is_none() {
            return !look.heading.differs(&now.heading); // its name is still being read
        }
        self.is_surely(look)
    }

    /// Another tab came in front.
    fn next(&mut self, form: Form) {
        let waiting = std::mem::take(&mut self.waiting);
        *self = Self {
            waiting,
            ..Self::new(form)
        };
    }

    /// Whether this is the player's own stash.
    fn is_own(&self) -> bool {
        self.name.as_ref().is_some_and(|(_, code)| code.is_some())
    }

    fn saved_at(&self, spot: Spot) -> Option<&StashItem> {
        let is_there = |item: &&StashItem| item.place.as_ref().is_some_and(|at| at.spot == spot);
        self.saved.iter().find(is_there)
    }
}

/// What is known of what the mouse is on.
#[derive(Debug, Clone, PartialEq)]
enum Known {
    /// Nothing yet.
    Nothing,
    /// The item, and where its panel is.
    Item(Box<StashItem>, Option<[f32; 4]>),
    /// Its panel could not be read.
    Unread,
}

/// What the mouse is on.
struct Hover {
    target: Target,
    since: Instant,
    looks: u8,
    tries: u8,
    known: Known,
}

/// The prices of a picture, and how the stash was on it.
struct Prices {
    items: Vec<Priced>,
    /// Width and height of the window.
    size: (usize, usize),
    look: Option<Look>,
    /// The mouse was over the stash: a panel may have covered a part of it.
    covered: bool,
    /// When the picture was taken.
    at: Instant,
    /// Only what is on the other side of the window was read.
    beside: bool,
}

/// Goes with the search of the item the mouse rests on: once dropped, a search that has not left is not
/// made any more.
struct Wanted(Instant, Arc<AtomicBool>);

impl Wanted {
    fn new(since: Instant) -> Self {
        Self(since, Arc::new(AtomicBool::new(true)))
    }
}

impl Drop for Wanted {
    fn drop(&mut self) {
        self.1.store(false, Ordering::SeqCst);
    }
}

/// What follows the game while the mode is on.
struct Eyes {
    /// Number of this watch: the mode is on while it is the current one.
    number: u64,
    sight: Arc<Sight>,
    /// The language of the game, once its stash was seen.
    code: &'static str,
    /// Why nothing under the mouse can be read.
    warning: Option<String>,
    moves: Moves,
    /// Last time there was something to look at.
    seen: Instant,
    /// Last click or key.
    touched: Instant,
    /// The last time a name was read.
    named_at: Instant,
    /// Looks in a row without a stash.
    without: u8,
    size: (usize, usize),
    picture: Option<Picture>,
    /// What the last picture shows, and the same without what the player holds.
    whole: Option<Look>,
    look: Option<Look>,
    tab: Option<Tab>,
    /// The items on the other side of the window.
    others: Vec<Priced>,
    /// Some of them may have moved.
    others_moved: bool,
    /// The whole screen has to be read: the key was just pressed.
    first: bool,
    read_at: Option<Instant>,
    prices: Beside<Option<Prices>>,
    names: Beside<(Heading, Option<NamedTab>)>,
    panel: Beside<(Instant, Target, PanelAnswer)>,
    hover: Option<Hover>,
    /// The price of the item under the mouse, searched by itself.
    search: HoverSearch,
    wanted: Option<Wanted>,
    found: Beside<(Instant, String, Found)>,
    /// State of the app's stash when it was last looked at.
    version: u64,
}

impl Eyes {
    fn new(app: &AppHandle, number: u64) -> Self {
        let sight = Sight::new();
        let settings = app.state::<Arc<SettingsStore>>();
        let language = settings.language().unwrap_or_default();
        let language = if language.is_empty() { "en" } else { &language };
        let warning = sight
            .reader(language)
            .is_none()
            .then(|| "Windows cannot read the language of your game here".to_owned());
        let now = Instant::now();
        Self {
            number,
            sight: Arc::new(sight),
            code: "en",
            warning,
            moves: Moves::watch(),
            seen: now,
            touched: now.checked_sub(QUIET).unwrap_or(now),
            named_at: now,
            without: 0,
            size: (0, 0),
            picture: None,
            whole: None,
            look: None,
            tab: None,
            others: Vec::new(),
            others_moved: false,
            first: true,
            read_at: None,
            prices: Beside::default(),
            names: Beside::default(),
            panel: Beside::default(),
            hover: None,
            search: HoverSearch::default(),
            wanted: None,
            found: Beside::default(),
            version: 0,
        }
    }

    /// The mark of the mode alone.
    fn nothing(&self, app: &AppHandle) -> ScreenView {
        ScreenView {
            mode: Some(Mode {
                key: app.state::<Arc<Keys>>().label(Action::Prices),
                unseen: 0,
                warning: self.warning.clone(),
            }),
            ..ScreenView::default()
        }
    }

    /// One picture of the stash; answers what to show.
    fn look(&mut self, app: &AppHandle, frame: Frame) -> ScreenView {
        let size = size_of(frame);
        if size != self.size {
            // Places are pixels of the window.
            self.size = size;
            self.picture = None;
            self.whole = None;
            self.look = None;
            self.tab = None;
            self.others.clear();
            self.hover = None;
            self.read_at = None;
        }
        let cursor = cursor_in(app, frame);
        let is_touched = self.moves.is_moving_on();
        if is_touched {
            self.touch(cursor);
        }
        let picture = match part_of(frame, stash_side(size)) {
            Ok(picture) => picture,
            Err(note) => {
                return ScreenView {
                    note: Some(note),
                    ..self.nothing(app)
                };
            }
        };
        if self.picture.as_ref() != Some(&picture) {
            self.whole = Look::of(&picture, self.whole.as_ref());
        }
        let now = self.whole.clone().map(|look| look.without_held(cursor));
        self.follow_tab(now.as_ref(), cursor);
        self.hear(app, now.as_ref());
        let tools = screen::tools(app, std::mem::take(&mut self.first));
        self.read_heading(now.as_ref(), &picture);
        if let Ok((tools, _)) = &tools {
            self.read_prices(tools, frame, now.as_ref(), cursor);
        }
        self.record(app, now.as_ref(), &picture, tools.is_err());
        self.follow_mouse(frame, now.as_ref(), cursor, &picture);
        self.search_price(app);
        self.picture = Some(picture);
        self.look = now;
        self.view(app, size, cursor, tools.as_ref().map_err(String::as_str))
    }

    /// The game is not in front any more: the mouse is on nothing of it.
    fn away(&mut self) {
        self.hover = None;
        self.wanted = None;
    }

    /// The player clicked, walked or closed a panel: what is not in the stash is not known any more.
    fn touch(&mut self, cursor: Option<(f32, f32)>) {
        self.touched = Instant::now();
        self.hover = None; // the item may have left, and the mouse not
        let Some(tab) = &mut self.tab else {
            self.others.clear();
            return;
        };
        tab.watch.touched();
        // The next tab can have the same drawing at the same place.
        tab.waiting.clear();
        tab.to_record = true;
        tab.is_settled = false;
        self.others_moved = true;
        if let Some(cursor) = cursor {
            // It is in the hand of the player, or on its way.
            self.others.retain(|item| !item.label.holds(cursor));
            if tab.watch.form().is_free() {
                let is_there = |item: &Priced| item.label.holds(cursor);
                tab.watch.items.retain(|(_, item)| !is_there(item));
            }
        }
    }

    /// Which tab is in front, and what left its place.
    fn follow_tab(&mut self, now: Option<&Look>, cursor: Option<(f32, f32)>) {
        let Some(now) = now else {
            self.without = self.without.saturating_add(1);
            if self.without >= CLOSED && self.tab.take().is_some() {
                self.others.clear();
                self.hover = None;
            }
            return;
        };
        if self.without >= CLOSED {
            self.touched = Instant::now(); // it was just opened: the game still draws it
        }
        self.without = 0;
        self.seen = Instant::now();
        let is_calm = self
            .look
            .as_ref()
            .is_some_and(|before| before.form == now.form && !before.heading.differs(&now.heading));
        let is_other = self
            .tab
            .as_ref()
            .is_none_or(|tab| tab.watch.form() != now.form);
        // A panel can hide the grid for a moment: a tab without a grid is one only when nothing is
        // under the mouse.
        let is_hidden = now.form.is_free() && self.is_over_stash(cursor) && self.tab.is_some();
        if is_other && is_calm && !is_hidden {
            self.tab = Some(Tab::new(now.form));
            self.hover = None;
        }
        if let Some(tab) = &mut self.tab
            && tab.watch.form() == now.form
        {
            tab.is_settled |= is_calm && tab.is_in_front(now);
            tab.to_record |= tab.watch.look(&now.cells);
        }
    }

    fn is_over_stash(&self, cursor: Option<(f32, f32)>) -> bool {
        let width = self.picture.as_ref().map_or(0, |picture| picture.width);
        cursor.is_some_and(|(x, _)| x < width as f32)
    }

    /// The heading changed and stays the same: its name has to be read.
    fn read_heading(&mut self, now: Option<&Look>, picture: &Picture) {
        let (Some(now), Some(tab)) = (now, &self.tab) else {
            return;
        };
        let is_still = self
            .look
            .as_ref()
            .is_some_and(|before| !before.heading.differs(&now.heading));
        let is_new = |known: &Option<Heading>| {
            known
                .as_ref()
                .is_none_or(|known| known.differs(&now.heading))
        };
        // Without a name the tab is not kept: something could have stood over it a moment.
        let is_nameless = tab.heading.is_none() && self.named_at.elapsed() > UNNAMED;
        let is_wanted = is_new(&tab.heading) && (is_new(&tab.unclear) || is_nameless);
        if !is_still || !is_wanted || self.names.is_busy() {
            return;
        }
        self.named_at = Instant::now();
        let (sight, picture) = (Arc::clone(&self.sight), picture.clone());
        let heading = now.heading.clone();
        self.names.start(move || {
            let tab = sight.tab(&picture);
            (heading, tab)
        });
    }

    /// Takes what the work beside the loop found.
    fn hear(&mut self, app: &AppHandle, now: Option<&Look>) {
        if let Some((heading, name)) = self.names.answer()
            && let (Some(tab), Some(now)) = (&mut self.tab, now)
            && !heading.differs(&now.heading)
        {
            match name {
                None => tab.unclear = Some(heading),
                Some(name) => {
                    if let Some(code) = name.1 {
                        self.code = code;
                    }
                    // The first name of a tab is its own, unless something changed before it could be
                    // read; another one is another tab.
                    let is_same = match &tab.name {
                        Some(known) => *known == name,
                        None => tab.unclear.is_none(),
                    };
                    if !is_same || tab.watch.changes > 0 {
                        tab.next(now.form);
                        self.hover = None;
                    }
                    tab.watch.named();
                    tab.name = Some(name);
                    tab.heading = Some(heading);
                    tab.unclear = None;
                    tab.watch.changes = 0;
                }
            }
        }
        if let Some(prices) = self.prices.answer() {
            self.read_at = Some(Instant::now());
            if let Some(prices) = prices {
                self.take_prices(prices, now);
            }
        }
        if let Some((at, target, answer)) = self.panel.answer()
            && self.touched <= at
        {
            self.take_panel(app, now, target, answer);
        }
    }

    fn take_prices(&mut self, prices: Prices, now: Option<&Look>) {
        let Prices {
            items,
            size,
            look,
            covered,
            at,
            beside,
        } = prices;
        let left = self.picture.as_ref().map_or(0, |picture| picture.width) as f32;
        let is_left = |item: &Priced| item.label.middle().0 < left;
        let is_moved = self.touched > at;
        let (tab_items, others): (Vec<Priced>, Vec<Priced>) = items.into_iter().partition(is_left);
        let Some(tab) = &mut self.tab else {
            // No stash: prices of what the key was pressed on, until the player moves on.
            if look.is_none() && !is_moved {
                self.others = tab_items.into_iter().chain(others).collect();
            }
            return;
        };
        if !is_moved {
            // Between the stash and the inventory is only the scenery: a light there can look like an orb.
            let inventory = screen::inventory_at(size) as f32;
            let is_carried = |item: &Priced| item.label.middle().0 >= inventory;
            self.others = others.into_iter().filter(is_carried).collect();
            self.others_moved = false;
        }
        if beside {
            return;
        }
        let (Some(look), Some(now)) = (look, now) else {
            return;
        };
        // The player went to another tab meanwhile.
        if look.form != tab.watch.form() || look.heading_is_other(now) || !tab.owns(&look, now) {
            tab.watch.refuse();
            return;
        }
        let panel = StashGrid::part(size.0, size.1);
        let panel = panel.top as f32..(panel.top + panel.height) as f32;
        // What a tab shown part after part holds has no price there: a picture found in it is a mistake.
        let is_in_parts = look
            .known
            .is_some_and(|(layout, _)| !layout.pages.is_empty());
        let items: Vec<Read> = tab_items
            .into_iter()
            .map(|item| (look.spot(&item.label), item))
            .filter(|(spot, item)| match spot {
                Some(spot) => look.takes(*spot, item.name.as_deref()),
                // Below the tab are the flasks of the player.
                None => {
                    let is_in_tab = panel.contains(&item.label.middle().1);
                    look.form.is_free() && !is_in_parts && is_in_tab
                }
            })
            .collect();
        tab.watch.priced(&look.cells, items, !covered);
        tab.to_record = true;
    }

    /// Reads the prices of the screen when there is something new on it.
    fn read_prices(
        &mut self,
        tools: &Arc<Tools>,
        frame: Frame,
        now: Option<&Look>,
        cursor: Option<(f32, f32)>,
    ) {
        if self.prices.is_busy() {
            return;
        }
        let covered = self.is_over_stash(cursor);
        let is_wanted = match (&self.tab, now) {
            // Whatever is on the screen when the key is pressed.
            (None, None) => self.read_at.is_none(),
            (Some(tab), Some(now)) => {
                let is_new = tab.watch.items.is_empty() && !tab.watch.is_refused();
                let is_time = self.touched.elapsed() > QUIET
                    && self.read_at.is_none_or(|at| at.elapsed() > REST);
                // Without a grid, nothing tells what a panel covers: once the mouse is away.
                let is_clear = !tab.watch.form().is_free() || is_new || !covered;
                now.form == tab.watch.form()
                    // Otherwise what is read is not taken.
                    && (tab.heading.is_none() || tab.is_surely(now))
                    && tab.watch.wants_prices()
                    && is_clear
                    && (is_new || is_time)
            }
            _ => false,
        };
        let is_quiet = self.touched.elapsed() > QUIET;
        let beside = !is_wanted && self.others_moved && is_quiet && self.tab.is_some();
        if !is_wanted && !beside {
            return;
        }
        let (tools, before) = (Arc::clone(tools), now.cloned());
        self.prices.start(move || {
            let at = Instant::now();
            let size = size_of(frame);
            if beside {
                let left = screen::inventory_at(size);
                let part = Area {
                    left,
                    top: 0,
                    width: size.0 - left,
                    height: size.1,
                };
                let picture = part_of(frame, part).ok()?;
                return Some(Prices {
                    items: screen::read_beside(&tools, &picture, left),
                    size,
                    look: None,
                    covered,
                    at,
                    beside,
                });
            }
            let picture = win::picture_of(frame).ok()?;
            let look = Look::of(&cut(&picture, stash_side(size))?, before.as_ref());
            let side = look.as_ref().and_then(|look| look.form.sized_as());
            let mut items = screen::read(&tools, &picture, side);
            if let Some(look) = &look {
                if look.form.is_free() {
                    // What the game draws in an empty slot looks like the item that goes there.
                    items.retain(|item| {
                        item.about
                            || !look.holds(item.label.middle())
                            || !is_on_grey(&picture, item.label.place())
                    });
                }
                told_by_place(&tools, &picture, look, &mut items);
            }
            Some(Prices {
                items,
                size,
                look,
                covered,
                at,
                beside,
            })
        });
    }

    /// Writes in the app's stash what the tab looks like.
    /// Without prices, what it holds is unknown until the mouse goes over it.
    fn record(
        &mut self,
        app: &AppHandle,
        now: Option<&Look>,
        picture: &Picture,
        without_prices: bool,
    ) {
        let store = Arc::clone(&app.state::<Arc<StashStore>>());
        let is_busy = self.prices.is_busy();
        let is_calm = self.touched.elapsed() > QUIET;
        let covered =
            self.look.as_ref().zip(now).is_none_or(|(before, now)| {
                before.form != now.form || before.heading_is_other(now)
            });
        if let (Some(tab), Some(now)) = (&mut self.tab, now)
            && tab.to_record
            && tab.is_own()
            && !is_busy
            && is_calm
            && !covered
            && tab.is_in_front(now)
            && tab.watch.form() == now.form
            && (tab.watch.is_ready() || without_prices)
        {
            let before = self.picture.as_ref();
            let before = before.and_then(|before| Places::of(before, now.known));
            let places = Places::of(picture, now.known);
            // Two pictures in a row must show the same drawing.
            let look = |spot: Spot| {
                let look = |places: &Option<Places>| places.as_ref()?.look(spot);
                let (now, before) = (look(&places)?, look(&before)?);
                same_look(&now, &before).then_some(now)
            };
            let seen = seen_tab(tab, now, places.as_ref(), picture.height);
            match store.see(seen, &look) {
                Ok(id) => {
                    let mut waiting = std::mem::take(&mut tab.waiting);
                    waiting.retain(|(spot, known, item)| {
                        let Some(spot) = spot else {
                            if let Err(error) = store.hover_anywhere(&id, item.clone()) {
                                eprintln!("an item was not recorded: {error:#}");
                            }
                            return false;
                        };
                        let Some(now) = look(*spot) else {
                            return true; // covered: at the next record
                        };
                        if !same_look(known, &now) {
                            return false; // it was in another tab, or it left
                        }
                        let under = Under {
                            tab: id.clone(),
                            spot: *spot,
                            look: now,
                        };
                        if let Err(error) = store.hover(&under, item.clone()) {
                            eprintln!("an item was not recorded: {error:#}");
                        }
                        false
                    });
                    tab.waiting = waiting;
                    tab.id = Some(id);
                    tab.to_record = false;
                    tell_page(app);
                }
                Err(error) => {
                    eprintln!("a tab was not recorded: {error:#}");
                    tab.to_record = false;
                }
            }
        }
        let version = store.version();
        if let Some(tab) = &mut self.tab
            && let Some(id) = &tab.id
            && (version != self.version || tab.saved.is_empty())
        {
            tab.saved = store.items_of(id);
            tab.unknown = store.unknown_of(id);
            self.version = version;
        }
    }

    /// What the mouse is on, and what is known of it.
    fn follow_mouse(
        &mut self,
        frame: Frame,
        now: Option<&Look>,
        cursor: Option<(f32, f32)>,
        picture: &Picture,
    ) {
        let height = picture.height as f32;
        // Between the stash and the inventory is only the scenery, and the list of the tabs.
        let inventory = screen::inventory_at(size_of(frame)) as f32;
        let is_beside = |x: f32| x >= inventory;
        let target = now
            .and_then(|now| now.hovered.as_ref())
            .map(|(spot, _)| Target::Item(*spot))
            .or_else(|| {
                let (x, y) = cursor?;
                // In the grid, only a lit item is one.
                let is_grid =
                    now.is_some_and(|now| !now.form.is_free()) && self.is_over_stash(cursor);
                let is_somewhere = self.is_over_stash(cursor) || is_beside(x);
                (!is_grid && is_somewhere && self.tab.is_some()).then_some(Target::Point(x, y))
            });
        let is_same = |old: Target, new: Target| match (old, new) {
            (Target::Item(old), Target::Item(new)) => old == new,
            (Target::Point(x, y), Target::Point(a, b)) => {
                (x - a).abs() < SAME_PLACE * height && (y - b).abs() < SAME_PLACE * height
            }
            _ => false,
        };
        let Some(target) = target else {
            self.hover = None;
            return;
        };
        match &mut self.hover {
            Some(hover) if is_same(hover.target, target) => {
                hover.looks = hover.looks.saturating_add(1);
            }
            _ => {
                self.hover = Some(Hover {
                    target,
                    since: Instant::now(),
                    looks: 1,
                    tries: 0,
                    known: Known::Nothing,
                });
            }
        }
        let known = self.known_already(target, now);
        let Some(hover) = &mut self.hover else { return };
        if let Some(item) = known {
            let place = match &hover.known {
                Known::Item(_, place) => *place,
                _ => None,
            };
            hover.known = Known::Item(Box::new(item), place);
            return;
        }
        if hover.looks < RESTED
            || hover.known != Known::Nothing
            || self.panel.is_busy()
            || self.warning.is_some()
        {
            return;
        }
        let (sight, code, target) = (Arc::clone(&self.sight), self.code, hover.target);
        let before = now.cloned();
        self.panel.start(move || {
            let at = Instant::now();
            let answer = read_target(&sight, code, frame, target, before.as_ref());
            (at, target, answer)
        });
    }

    /// What the app has of an item, when its panel does not have to be read.
    fn known_already(&self, target: Target, now: Option<&Look>) -> Option<StashItem> {
        let tab = self.tab.as_ref()?;
        match target {
            Target::Item(spot) => {
                let look = now?.hovered.as_ref()?.1.as_ref();
                let is_other = |look: &Vec<u8>| !same_look(&saved_look(tab, spot), look);
                if let Some(saved) = tab.saved_at(spot)
                    && (saved.source > Source::Seen || saved.rarity == "other")
                    && (saved.look.is_empty() || !look.is_some_and(is_other))
                {
                    return Some(saved.clone());
                }
                let read = tab.watch.items.iter();
                let mut here = read.filter(|(at, _)| at.is_some_and(|at| at == spot));
                here.find_map(|(_, item)| item_of(item).filter(|item| item.rarity == "other"))
            }
            Target::Point(x, y) => {
                let read = tab.watch.items.iter().map(|(_, item)| item);
                let mut here = read
                    .chain(&self.others)
                    .filter(|item| item.label.holds((x, y)));
                here.find_map(item_of)
            }
        }
    }

    fn take_panel(
        &mut self,
        app: &AppHandle,
        now: Option<&Look>,
        target: Target,
        answer: PanelAnswer,
    ) {
        let Some(hover) = &mut self.hover else { return };
        if hover.target != target {
            return; // the mouse is on something else
        }
        let (panel, look) = match answer {
            PanelAnswer::Gone => return,
            PanelAnswer::Nothing => {
                hover.tries += 1;
                if hover.tries >= TRIES {
                    hover.known = Known::Unread;
                }
                return;
            }
            PanelAnswer::Found(panel, look) => (panel, look),
        };
        let Some(mut item) = item_from(&panel) else {
            hover.known = Known::Unread;
            return;
        };
        let store = app.state::<Arc<StashStore>>();
        // The free prices; a rare item waits for its search (`search_price`).
        if matches!(item.rarity.as_str(), "unique" | "other")
            && let Ok((tools, _)) = screen::tools(app, false)
            && let Some(price) = tools.prices.named(&item.title)
        {
            let value = price.span.low * f64::from(item.count);
            let line = tools.prices.line(value, &source_of(&tools));
            item.price = Some(SavedPrice::now(&line));
        }
        if item.price.is_none() {
            // The price of a stack is the one of its size, that of a gem the one of its level.
            let is_as_good = |known: &StashItem| {
                known.count == item.count
                    && (item.rarity != "other" || known.text.trim() == item.text.trim())
            };
            let known = store.same_as(&item).filter(is_as_good);
            item.price = known.and_then(|known| known.price);
        }
        let spot = match target {
            Target::Item(spot) => Some(Some(spot)),
            // In the tab, and not in the bag of the player.
            Target::Point(x, y) => {
                let is_there = |now: &Look| now.form.is_free() && now.holds((x, y));
                now.is_some_and(is_there).then_some(None)
            }
        };
        if let (Some(spot), Some(tab)) = (spot, &mut self.tab) {
            let is_surely = now.is_some_and(|now| tab.is_surely(now));
            if let (Some(id), true) = (&tab.id, tab.is_own() && is_surely) {
                let known = match spot {
                    Some(spot) => {
                        let under = Under {
                            tab: id.clone(),
                            spot,
                            look,
                        };
                        store.hover(&under, item.clone())
                    }
                    None => store.hover_anywhere(id, item.clone()),
                };
                match known {
                    Ok(known) => {
                        item = known;
                        tell_page(app);
                    }
                    Err(error) => eprintln!("an item was not recorded: {error:#}"),
                }
            } else {
                tab.waiting.retain(|(at, ..)| {
                    let both = at.zip(spot);
                    both.is_none_or(|(at, spot)| !at.meets(spot))
                });
                tab.waiting.push((spot, look, item.clone()));
                tab.to_record = true;
            }
        }
        hover.known = Known::Item(Box::new(item), Some(panel.place));
    }

    /// Searches the price of the item the mouse rests on, when the player accepted that (ADR-0022).
    fn search_price(&mut self, app: &AppHandle) {
        let now = Instant::now();
        if let Some((since, text, found)) = self.found.answer() {
            self.search.hear(since, &found, now);
            if let Found::Line(line) = &found
                && line.state == PriceState::Known
            {
                let price = SavedPrice::now(line);
                let hover = self.hover.as_mut().map(|hover| &mut hover.known);
                if let Some(Known::Item(item, _)) = hover
                    && item.text == text
                {
                    item.price = Some(price.clone());
                }
                let waiting = self.tab.iter_mut().flat_map(|tab| &mut tab.waiting);
                for (.., item) in waiting.filter(|(.., item)| item.text == text) {
                    item.price = Some(price.clone());
                }
            }
        }
        let since = self.hover.as_ref().map(|hover| hover.since);
        if self.wanted.as_ref().map(|wanted| wanted.0) != since {
            self.wanted = None; // the mouse left: a search that has not left is dropped
        }
        let item = self.hover.as_ref().and_then(|hover| match &hover.known {
            Known::Item(item, _) => Some((item.as_ref(), hover.since)),
            _ => None,
        });
        let options = app.state::<Arc<SettingsStore>>().prices();
        let is_leaving = self.found.is_busy();
        if !self
            .search
            .look(&options, item, is_leaving, now, unix_now())
        {
            return;
        }
        let Some((item, since)) = item else { return };
        let (id, text) = (item.id.clone(), item.text.clone());
        let wanted = Wanted::new(since);
        let (app, number, still) = (app.clone(), self.number, Arc::clone(&wanted.1));
        self.wanted = Some(wanted);
        self.found.start(move || {
            let mode = mode_of(&app);
            let is_wanted = move || {
                still.load(Ordering::SeqCst)
                    && mode.current.load(Ordering::SeqCst) == number
                    && win::game_drawing().is_some()
            };
            let found = find_price(&app, &id, &text, is_wanted);
            (since, text, found)
        });
    }

    /// The item of the stash under the mouse, for a key pressed on it.
    fn under(&self) -> Option<Under> {
        let hover = self.hover.as_ref().filter(|hover| hover.looks >= RESTED)?;
        let Target::Item(spot) = hover.target else {
            return None;
        };
        let now = self.look.as_ref()?;
        let (on, look) = now.hovered.as_ref()?;
        let tab = self.tab.as_ref().filter(|tab| tab.is_surely(now))?;
        Some(Under {
            tab: tab.id.clone()?,
            spot,
            look: look.clone().filter(|_| *on == spot)?,
        })
    }

    /// What to show.
    fn view(
        &self,
        app: &AppHandle,
        size: (usize, usize),
        cursor: Option<(f32, f32)>,
        tools: Result<&(Arc<Tools>, Option<u64>), &str>,
    ) -> ScreenView {
        let mut view = self.nothing(app);
        let window = (size.0 as f32, size.1 as f32);
        let (tools, hours) = match tools {
            Ok((tools, hours)) => (tools, *hours),
            Err(note) => {
                view.note = Some(note.to_owned());
                view.card = self.card(app, window);
                return view;
            }
        };
        let panel = self.panel_over(cursor, window);
        let is_free = |label: &Label| panel.is_none_or(|panel| !label.meets(panel));
        let mut items: Vec<Priced> = self.others.clone();
        view.labels = items
            .iter()
            .map(|item| item.label.clone())
            .filter(|label| is_free(label))
            .collect();
        if let (Some(tab), Some(look)) = (&self.tab, &self.look)
            && !self.is_changing(tab, look, cursor)
        {
            let (labels, unseen) = tab_labels(tab, look, tools);
            items.extend(tab.watch.items.iter().map(|(_, item)| item.clone()));
            for (spot, item) in labels {
                let is_hidden =
                    spot.map_or_else(|| !is_free(&item.label), |spot| look.is_covered(spot));
                if !is_hidden {
                    view.labels.push(item.label.clone());
                }
                if spot.is_some() && item.about && item.value > 0.0 {
                    items.push(item);
                }
            }
            if let Some(mode) = &mut view.mode {
                mode.unseen = unseen;
            }
        }
        view.totals = screen::totals(tools, window, &items);
        view.league.clone_from(&tools.league);
        view.hours = hours;
        view.card = self.card(app, window);
        view
    }

    /// Whether another tab is being opened: the prices of the last one would be on the wrong items.
    fn is_changing(&self, tab: &Tab, look: &Look, cursor: Option<(f32, f32)>) -> bool {
        let Some(known) = &tab.heading else {
            return tab.watch.form() != look.form;
        };
        if tab.watch.form() != look.form {
            // A panel can hide the grid.
            return !self.is_over_stash(cursor);
        }
        if !known.differs(&look.heading) {
            return false;
        }
        if !look.form.is_free() {
            // The names changed, and no panel stands over them.
            return look.hovered.is_none() || tab.watch.contradicts(&look.cells);
        }
        let mut items = tab.watch.items.iter();
        let is_on_item = cursor.is_some_and(|at| items.any(|(_, item)| item.label.holds(at)));
        !is_on_item
    }

    /// Where the game's own panel stands: what is written there must stay readable. Before it is
    /// read, it is known to be over the mouse.
    fn panel_over(&self, cursor: Option<(f32, f32)>, window: (f32, f32)) -> Option<[f32; 4]> {
        /// Half of the width of most panels, and what is around their text, as shares of the
        /// window's height.
        const USUAL: f32 = 0.2;
        const EDGE: f32 = 0.02;
        let hover = self.hover.as_ref()?;
        let edge = EDGE * window.1;
        if let Known::Item(_, Some([left, top, right, bottom])) = &hover.known {
            return Some([left - edge, top - edge, right + edge, bottom + edge]);
        }
        let Target::Point(..) = hover.target else {
            return None; // the cells it covers are known
        };
        let (x, y) = cursor?;
        let is_on_item = |item: &Priced| item.label.holds((x, y));
        let read = self.tab.iter().flat_map(|tab| &tab.watch.items);
        if !read
            .map(|(_, item)| item)
            .chain(&self.others)
            .any(is_on_item)
        {
            return None;
        }
        let half = USUAL * window.1;
        let middle = x.clamp(half, (window.0 - half).max(half));
        Some([middle - half, 0.0, middle + half, y - 2.0 * edge])
    }

    /// The card of the item under the mouse.
    fn card(&self, app: &AppHandle, window: (f32, f32)) -> Option<HoverCard> {
        // The card of the key says more.
        if app.state::<Arc<overlay::Card>>().is_shown() {
            return None;
        }
        let hover = self.hover.as_ref()?;
        let place = match hover.target {
            Target::Item(spot) => self.look.as_ref()?.area(spot),
            Target::Point(x, y) => {
                let read = self.tab.iter().flat_map(|tab| &tab.watch.items);
                let mut all = read.map(|(_, item)| item).chain(&self.others);
                let on = all.find(|item| item.label.holds((x, y)));
                let half = 0.024 * window.1;
                on.map_or([x - half, y - half, 2.0 * half, 2.0 * half], |item| {
                    item.label.place()
                })
            }
        };
        let [left, top, width, height] = place;
        let empty = HoverCard {
            item: [left, top, left + width, top + height],
            panel: None,
            title: String::new(),
            base: None,
            rarity: "other".to_owned(),
            price: None,
            asked: false,
            said: None,
            notes: Vec::new(),
            key: app.state::<Arc<Keys>>().label(Action::Check),
        };
        let said = self.search.said();
        match (&hover.known, hover.target) {
            (Known::Item(item, panel), _) => Some(HoverCard {
                panel: *panel,
                title: item.title.clone(),
                base: item.base.clone(),
                rarity: item.rarity.clone(),
                price: item.price.clone(),
                asked: matches!(item.rarity.as_str(), "rare" | "magic" | "normal"),
                notes: item.warning().into_iter().collect(),
                key: empty
                    .key
                    .clone()
                    .filter(|_| item.price.is_none() && said.is_none()),
                said,
                ..empty
            }),
            (Known::Unread, Target::Item(_)) => Some(empty),
            _ => None,
        }
    }
}

/// Shows on the page that the price of an item is being searched, until it is dropped.
struct Searching<'a>(&'a AppHandle);

impl<'a> Searching<'a> {
    fn new(app: &'a AppHandle, id: &str) -> Self {
        let id = Some(id.to_owned()).filter(|id| !id.is_empty());
        app.state::<Arc<StashStore>>().set_searched(id);
        tell_page(app);
        Self(app)
    }
}

impl Drop for Searching<'_> {
    fn drop(&mut self) {
        self.0.state::<Arc<StashStore>>().set_searched(None);
        tell_page(self.0);
    }
}

/// Searches the price of an item, and keeps it: PoB2 says what to look for, the price thread asks.
fn find_price(
    app: &AppHandle,
    id: &str,
    text: &str,
    is_wanted: impl Fn() -> bool + Send + 'static,
) -> Found {
    let shared = app.state::<Slot<Arc<Shared>>>().get();
    let Some((shared, prices)) = shared.and_then(|shared| {
        let prices = shared.prices.clone()?;
        Some((shared, prices))
    }) else {
        return Found::Dropped;
    };
    let _searching = Searching::new(app, id);
    let (reply, answer) = channel();
    let request = Request::TradeItem {
        text: text.to_owned(),
        reply,
    };
    if shared.requests.send(request).is_err() {
        return Found::Dropped;
    }
    let item = loop {
        // It can be busy for seconds with a page of the app.
        match answer.recv_timeout(PACE) {
            Ok(Ok(item)) => break shared.as_the_player_prices(item),
            Ok(Err(error)) => return Found::Line(PriceLine::unknown("No price", &error)),
            Err(RecvTimeoutError::Timeout) if is_wanted() => {}
            Err(_) => return Found::Dropped,
        }
    };
    let (reply, answer) = channel();
    let request = PriceRequest::Hover {
        text: text.to_owned(),
        item,
        is_wanted: Box::new(is_wanted),
        reply,
    };
    let sent = prices.send(request).is_ok();
    let found = answer.recv().ok().filter(|_| sent);
    if let Some(Found::Line(line)) = &found {
        let store = app.state::<Arc<StashStore>>();
        if let Err(error) = store.set_price_of(id, text, line) {
            eprintln!("a price was not recorded: {error:#}");
        }
    }
    found.unwrap_or(Found::Dropped)
}

fn saved_look(tab: &Tab, spot: Spot) -> Vec<u8> {
    tab.saved_at(spot)
        .map(|item| item.look.clone())
        .unwrap_or_default()
}

/// Where the free prices come from.
fn source_of(tools: &Tools) -> String {
    format!("poe.ninja · {}", tools.league)
}

/// Adds to `items` those whose place says what they are: a picture can miss them, and is looked for only when
/// the item has a price.
fn told_by_place(tools: &Tools, picture: &Picture, look: &Look, items: &mut Vec<Priced>) {
    for (spot, name) in look.told_by_place() {
        let is_there = |item: &Priced| look.spot(&item.label) == Some(spot);
        let is_it = |item: &Priced| item.name.as_deref() == Some(name) && item.count.is_some();
        if items.iter().any(|item| is_there(item) && is_it(item)) {
            continue;
        }
        if let Some(item) = screen::read_slot(tools, picture, look.area(spot), name) {
            items.retain(|item| !is_there(item));
            items.push(item);
        }
    }
}

/// The item a price was read on, when its picture says which one it is.
fn item_of(read: &Priced) -> Option<StashItem> {
    let (name, count) = (read.name.as_ref()?, read.count?);
    let is_unique = read.about;
    let text = if is_unique {
        format!("Rarity: Unique\n{name}")
    } else {
        format!("Rarity: Currency\n{name}\n--------\nStack Size: {count}")
    };
    Some(StashItem {
        title: name.clone(),
        rarity: if is_unique { "unique" } else { "other" }.to_owned(),
        kind: "info".to_owned(),
        text,
        count,
        source: Source::Seen,
        price: read.price.clone(),
        ..StashItem::default()
    })
}

/// What a tab holds, for the app's stash.
fn seen_tab(tab: &Tab, now: &Look, places_now: Option<&Places>, height: usize) -> SeenTab {
    let name = tab.name.as_ref().map(|(name, _)| name);
    let mut places: Vec<SeenPlace> = Vec::new();
    for (spot, read) in &tab.watch.items {
        // The tab of the uniques scrolls: what is there now says nothing of a place.
        let is_fixed = spot.is_none() && !read.about;
        places.push(SeenPlace {
            spot: spot.unwrap_or_default(),
            item: item_of(read),
            area: now.share(&read.label).filter(|_| is_fixed),
        });
    }
    if now.form.is_free() {
        places.retain(|place| place.item.is_some());
    } else if let Some(places_now) = places_now {
        for place in places_now.taken() {
            if !places.iter().any(|known| known.spot.meets(place)) {
                places.push(SeenPlace {
                    spot: place,
                    item: None,
                    area: None,
                });
            }
        }
    }
    let side = match now.form {
        Form::Grid(side) => side,
        Form::Free | Form::Slots(_) => 0,
    };
    SeenTab {
        id: tab.id.clone(),
        name: name.map(|name| name.name.clone()).unwrap_or_default(),
        color: name.map(|name| name.color).unwrap_or_default(),
        columns: side,
        rows: side,
        height,
        empty: tab.watch.empty(),
        places,
        whole: tab.watch.is_whole(),
        layout: now.known.map(|(layout, _)| layout),
    }
}

/// What to write on the items of the tab, and how many of them the app knows nothing of. Those the
/// mouse went over have the price found on a key press, or a small mark; it is never made up.
fn tab_labels(tab: &Tab, look: &Look, tools: &Tools) -> (Vec<Read>, usize) {
    let mut labels: Vec<Read> = tab.watch.items.clone();
    if look.form.is_free() {
        return (labels, 0);
    }
    let empty = tab.watch.empty();
    let mark = |spot: Spot, worth| Priced {
        label: Label::at(look.area(spot), String::new(), worth),
        name: None,
        count: None,
        value: 0.0,
        at_least: false,
        about: false,
        price: None,
    };
    let is_there = |spot: Spot| !spot.cells().any(|cell| empty.contains(&cell));
    let taken: Vec<Spot> = labels.iter().filter_map(|(spot, _)| *spot).collect();
    let is_free = |spot: Spot| !taken.iter().any(|one| one.meets(spot));
    for item in &tab.saved {
        let Some(spot) = item.place.as_ref().map(|place| place.spot) else {
            continue;
        };
        if !is_there(spot) || !is_free(spot) {
            continue;
        }
        let price = item.price.as_ref().and_then(|price| price.exalted);
        let priced = match price {
            Some(value) => Priced {
                label: Label::at(
                    look.area(spot),
                    format!("~{}", tools.prices.short(value)),
                    screen::worth(value, tools.prices.large),
                ),
                value,
                about: true,
                ..mark(spot, "some")
            },
            None => mark(spot, screen::UNPRICED),
        };
        labels.push((Some(spot), priced));
    }
    let unseen: Vec<Spot> = tab
        .unknown
        .iter()
        .copied()
        .filter(|spot| is_there(*spot) && is_free(*spot))
        .collect();
    labels.extend(
        unseen
            .iter()
            .map(|spot| (Some(*spot), mark(*spot, "unseen"))),
    );
    (labels, unseen.len())
}

/// The page of the stash shows the change.
fn tell_page(app: &AppHandle) {
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, crate::STASH_UPDATED_EVENT, ()) {
        eprintln!("cannot notify the main window: {error}");
    }
}
