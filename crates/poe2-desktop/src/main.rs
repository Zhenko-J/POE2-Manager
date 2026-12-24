#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! `poe2-desktop` — Tauri shell (ADR-0003). Thin binary: two windows, a global hotkey,
//! and delegation to `poe2-assistant`; no game logic here.
//!
//! - `main`: the character sheet (Overview, Gear, Skills). The page calls the command
//!   `get_character_sheet` and refreshes on the `sheet-updated` event, which the engine
//!   thread emits whenever PoB2 saves a new build.
//! - `overlay`: the verdict card, described below.
//! - `prices`: the prices written on the items of the screen (ADR-0015).
//! - `guide`: the campaign guide over the game, made only when the player wants it (ADR-0013).
//!
//! One press of Ctrl+<key>: a Ctrl+C sent to the game, one clipboard read
//! (module `capture`), evaluation by the PoB2 engine (module `engine`), result shown
//! near the cursor. Data processed locally; not affiliated with Grinding Gear Games.

#[cfg(not(windows))]
compile_error!("poe2-desktop only works on Windows (ADR-0003): exclude the crate elsewhere");

mod ai_commands;
mod army;
mod army_overlay;
mod capture;
mod chances;
mod craft_commands;
mod engine;
mod guide_commands;
mod guide_files;
mod hotkey;
mod kept;
mod keys;
mod language_commands;
mod loot_commands;
mod loot_files;
mod options;
mod pictures;
mod price_check_commands;
mod price_commands;
mod prices;
mod screen;
mod search_commands;
mod secrets;
mod settings;
mod setup;
mod slot;
mod stash;
mod stash_commands;
mod upgrade_commands;
mod win;
mod workbench_commands;

use std::{
    collections::HashMap,
    env, fs,
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use poe2_assistant::{
    compare::Comparison,
    market::PriceLine,
    pasted::{PastedBuild, PastedKind, kind_of, name_of, read_chosen, read_pasted_online},
    price_check::without_skipped,
    sheet::CharacterSheet,
    tree_diff::TreeComparison,
};
use poe2_market::{DEFAULT_USER_AGENT, UreqTransport};
use poe2_model::AttributeChoice;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WindowEvent};
use tauri_plugin_global_shortcut::{Shortcut, ShortcutState};

use crate::{
    army::{ARMY_FILE, ArmyStore},
    capture::capture,
    chances::{CHANCES_FOLDER, Estimates, SharedEstimates},
    engine::{EngineConfig, Evaluation, LiveSource, Message, Request, TargetGain},
    guide_files::{GUIDE_FILE, GuideStore, usual_logs},
    hotkey::{Held, parse_hotkey},
    keys::{Action, Keys},
    loot_files::{LOOT_FILE, LootStore},
    options::Options,
    pictures::{ItemPictures, PICTURES_FOLDER, PobFolder, SharedPictures},
    prices::{PriceAnswer, PriceJob, PriceOptions, PriceRequest},
    secrets::SECRETS_FILE,
    settings::{AttributeSetting, BuildSetting, SETTINGS_FILE, Settings, SettingsStore},
    slot::Slot,
    stash::{STASH_FILE, StashStore},
};

/// Label of the overlay window declared in `tauri.conf.json`.
const WINDOW_LABEL: &str = "overlay";
/// Label of the main window declared in `tauri.conf.json`.
const MAIN_WINDOW_LABEL: &str = "main";
/// File of the app's data folder that remembers a pause asked by the trade site.
const TRADE_PAUSE_FILE: &str = "trade-pause.txt";
/// What the overlay says when a second press would open the search.
const SEARCH_HINT: &str =
    "Release the keys, then press them again on this item to open the search in your browser";
/// Event telling the main window that PoB2 saved a new build.
const SHEET_UPDATED_EVENT: &str = "sheet-updated";
/// Event telling the main window that the stash list changed.
const STASH_UPDATED_EVENT: &str = "stash-updated";
/// Display time before automatic hiding (the window does not take focus).
const AUTO_HIDE: Duration = Duration::from_secs(10);
/// Offset of the window from the cursor, in physical pixels.
const CURSOR_OFFSET: f64 = 16.0;

/// State shared between the hotkey, the engine and the window.
struct Shared {
    requests: Sender<Request>,
    /// Price thread (`None`: started with `--no-prices`).
    prices: Option<Sender<PriceRequest>>,
    /// What the overlay is about now.
    shown: Mutex<Shown>,
    /// Text of each item still being evaluated, by key press.
    pressed: Mutex<HashMap<u64, String>>,
    settings: Arc<SettingsStore>,
    stash: Arc<StashStore>,
    /// One capture at a time: a press during the previous capture is ignored.
    capturing: AtomicBool,
    /// The same for the way to the hideout: two at once would mix their letters in the chat.
    leaving: AtomicBool,
    /// Number of the last display, so that only the most recent one is hidden.
    generation: AtomicU64,
}

/// The key press the overlay is showing. Answers about an older press are dropped.
#[derive(Default)]
struct Shown {
    press: u64,
    /// Text of the copied item.
    item_text: String,
    /// Last message shown, completed when the price arrives.
    message: Option<Message>,
    /// Search to open if the same item is pressed again.
    search_url: Option<String>,
    /// Last time the overlay was shown.
    at: Option<Instant>,
}

impl Shown {
    /// The search to open when `text` is pressed again while the overlay still shows it.
    fn search_to_open(&self, text: &str) -> Option<String> {
        let visible = self.at.is_some_and(|at| at.elapsed() < AUTO_HIDE);
        (visible && self.item_text == text)
            .then(|| self.search_url.clone())
            .flatten()
    }
}

/// What the overlay receives from the two worker threads.
enum Display {
    Evaluated(Box<Evaluation>),
    Priced(u64, PriceAnswer),
}

impl Shared {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts a new key press; everything about the previous one is dropped.
    fn begin_press(&self, item_text: &str) -> u64 {
        let mut shown = self.shown();
        *shown = Shown {
            press: shown.press + 1,
            item_text: item_text.to_owned(),
            ..Shown::default()
        };
        shown.press
    }

    /// Adds the item of `press` to the stash list when the player turned that on; returns
    /// what the overlay says about it.
    fn save(&self, press: u64, message: &Message, build: &str) -> Option<String> {
        let text = self.pressed().remove(&press)?;
        if !self.settings.save_items() {
            return None;
        }
        match self.stash.add(press, &text, message, build) {
            Ok(count) => count.map(|count| {
                let items = if count == 1 { "item" } else { "items" };
                format!("Saved to your list ({count} {items})")
            }),
            Err(error) => Some(format!("Not saved to your list: {error:#}")),
        }
    }

    /// The overlay looks at the mods the player ticked last on this kind of item (Market tab).
    fn as_the_player_prices(&self, job: PriceJob) -> PriceJob {
        match job {
            PriceJob::Similar(item) => {
                let skipped = item
                    .category
                    .as_deref()
                    .map(|category| self.settings.price_skips(category))
                    .unwrap_or_default();
                PriceJob::Similar(without_skipped(item, &skipped))
            }
            other => other,
        }
    }

    fn pressed(&self) -> std::sync::MutexGuard<'_, HashMap<u64, String>> {
        self.pressed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes a worker's answer; returns the message to show, `None` if it is outdated.
    fn receive(&self, display: Display) -> Option<Message> {
        let mut shown = self.shown();
        let message = match display {
            Display::Evaluated(evaluation) => {
                let mut message = evaluation.message;
                message.saved = self.save(evaluation.press, &message, &evaluation.build);
                // A saved item gets its price even if the player has moved on to the next.
                let outdated = evaluation.press != shown.press;
                if outdated && message.saved.is_none() {
                    return None;
                }
                let price = evaluation.price.map(|job| self.as_the_player_prices(job));
                if let (Some(job), Some(prices)) = (price, &self.prices)
                    && prices
                        .send(PriceRequest::Price(evaluation.press, job))
                        .is_ok()
                {
                    message.price = Some(PriceLine::loading());
                }
                if outdated {
                    return None;
                }
                message
            }
            Display::Priced(press, answer) => {
                if let Err(error) = self.stash.price_of_press(press, &answer.line) {
                    eprintln!("cannot save the price: {error:#}");
                }
                if press != shown.press {
                    return None;
                }
                let mut message = shown.message.clone()?;
                message.price = Some(answer.line);
                for (one, price) in message.candidates.iter_mut().zip(answer.each) {
                    one.price = Some(price);
                }
                message.hint = answer.search_url.as_ref().map(|_| SEARCH_HINT.to_owned());
                shown.search_url = answer.search_url;
                message
            }
        };
        shown.message = Some(message.clone());
        shown.at = Some(Instant::now());
        Some(message)
    }
}

/// How long a command waits for `setup` to finish before saying the app is still starting.
const SETUP_WAIT: Duration = Duration::from_secs(15);
/// How long a command waits for PoB2. Far above any real answer: past it, a build froze it.
const ENGINE_WAIT: Duration = Duration::from_secs(180);

/// Sends the request built by `make` to the engine thread and waits for its answer. Runs
/// on a blocking thread: PoB2 can take a few seconds (first request, reading a target).
async fn ask_engine<T: Send + 'static>(
    slot: Slot<Arc<Shared>>,
    make: impl FnOnce(Sender<Result<T, String>>) -> Request + Send + 'static,
) -> Result<T, String> {
    const STILL_STARTING: &str = "The app is still starting: try again in a few seconds";
    const ENGINE_STOPPED: &str = "The PoB2 engine stopped: restart the app";
    const ENGINE_BUSY: &str = "The PoB2 engine no longer answers: restart the app";
    tauri::async_runtime::spawn_blocking(move || {
        let shared = slot
            .wait(SETUP_WAIT)
            .ok_or_else(|| STILL_STARTING.to_owned())?;
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        shared
            .requests
            .send(make(reply_tx))
            .map_err(|_| ENGINE_STOPPED.to_owned())?;
        reply_rx
            .recv_timeout(ENGINE_WAIT)
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => ENGINE_BUSY.to_owned(),
                RecvTimeoutError::Disconnected => ENGINE_STOPPED.to_owned(),
            })?
    })
    .await
    .map_err(|error| format!("engine request failed: {error}"))?
}

/// The sheet of the live character (the build PoB2 saved).
#[tauri::command]
async fn get_character_sheet(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<CharacterSheet, String> {
    ask_engine(slot.inner().clone(), Request::Sheet).await
}

/// The sheet of the target build; `None` when no target is set.
#[tauri::command]
async fn get_target_sheet(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<Option<CharacterSheet>, String> {
    ask_engine(slot.inner().clone(), Request::TargetSheet).await
}

/// What differs between the live character and the target; `None` when one of them is missing.
#[tauri::command]
async fn get_comparison(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<Option<Comparison>, String> {
    ask_engine(slot.inner().clone(), Request::Compare).await
}

/// The live character's passive tree alone (every allocated node `shared`), for the Tree
/// tab when no target is set.
#[tauri::command]
async fn get_live_tree(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<TreeComparison, String> {
    ask_engine(slot.inner().clone(), Request::LiveTree).await
}

/// The target's passive tree alone, for the Tree tab without a live character.
#[tauri::command]
async fn get_target_tree(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<TreeComparison, String> {
    ask_engine(slot.inner().clone(), Request::TargetTree).await
}

/// What the target's item of `slot` would change if the live character wore it.
#[tauri::command]
async fn get_target_gain(
    slot: String,
    state: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<TargetGain, String> {
    ask_engine(state.inner().clone(), |reply| Request::TargetGain {
        slot,
        reply,
    })
    .await
}

/// What a build is, as the page shows it.
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
struct BuildSource {
    /// `folder`, `file`, `link` or `code`.
    kind: &'static str,
    /// `pobb.in/abc` or `live.build`; `None`: a code has no name.
    name: Option<String>,
    /// When it was pasted, in seconds since 1970.
    time: Option<u64>,
    /// Whether the player chose the step of the build to show.
    step_chosen: bool,
}

impl BuildSource {
    /// The last save of PoB2.
    const FOLDER: Self = Self {
        kind: "folder",
        name: None,
        time: None,
        step_chosen: false,
    };

    fn new(source: &str, time: Option<u64>) -> Self {
        let kind = match kind_of(source) {
            PastedKind::Code => "code",
            PastedKind::Link => "link",
            PastedKind::File => "file",
        };
        Self {
            kind,
            name: name_of(source),
            time,
            step_chosen: false,
        }
    }
}

impl From<&BuildSetting> for BuildSource {
    fn from(build: &BuildSetting) -> Self {
        let source = Self::new(&build.source, build.at);
        Self {
            name: build.name.clone().or(source.name),
            step_chosen: build.step.is_some(),
            ..source
        }
    }
}

/// Where the target comes from, if there is one.
#[tauri::command]
fn get_target_source(store: tauri::State<'_, Arc<SettingsStore>>) -> Option<BuildSource> {
    store.target().as_ref().map(BuildSource::from)
}

/// What a change of build tells the page.
#[derive(serde::Serialize)]
struct Outcome<T> {
    /// The source in use after the change.
    source: T,
    /// Set when the change works for this run only.
    warning: Option<String>,
    /// Number of the change: the page has the new build once it has read this one.
    change: u64,
}

/// Reads what the player pasted, or the content of the file called `name`. A pasted link is
/// downloaded: they pasted it for that (ADR-0018).
async fn read_build(text: String, name: Option<String>) -> Result<PastedBuild, String> {
    tauri::async_runtime::spawn_blocking(move || {
        name.map_or_else(
            || read_pasted_online(&text),
            |name| read_chosen(&name, &text),
        )
        .map_err(|error| {
            eprintln!("pasted build refused: {error:#}");
            error.to_string()
        })
    })
    .await
    .map_err(|error| format!("reading failed: {error}"))?
}

/// Seconds since 1970.
fn now() -> Option<u64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    Some(elapsed.as_secs())
}

/// The build in one of the two slots changed: every page reads it again. Returns the number of
/// this change, which the event carries.
fn builds_changed(app: &AppHandle) -> u64 {
    static CHANGES: AtomicU64 = AtomicU64::new(0);
    let change = CHANGES.fetch_add(1, Ordering::SeqCst) + 1;
    if let Err(error) = app.emit_to(MAIN_WINDOW_LABEL, SHEET_UPDATED_EVENT, change) {
        eprintln!("cannot notify the main window: {error}");
    }
    change
}

/// Why the settings file was set aside at startup, if it was.
struct SettingsWarning(Option<String>);

/// Shown by the page as a banner.
#[tauri::command]
fn get_settings_warning(warning: tauri::State<'_, SettingsWarning>) -> Option<String> {
    warning.0.clone()
}

/// Sets the target from pasted text, whatever it is (empty text removes it), and remembers it.
/// `name`: the file the player chose, when the text is its content.
/// A target the engine refuses leaves the previous one in place.
#[tauri::command]
async fn set_target(
    source: String,
    name: Option<String>,
    app: AppHandle,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Outcome<Option<BuildSource>>, String> {
    let setting = if source.trim().is_empty() {
        None
    } else {
        let build = read_build(source, name.clone()).await?;
        Some(BuildSetting::new(build, name, now()))
    };
    let target = setting.as_ref().map(BuildSetting::target);
    ask_engine(slot.inner().clone(), |reply| Request::SetTarget {
        target,
        reply,
    })
    .await?;
    let source = setting.as_ref().map(BuildSource::from);
    let warning = store.adopt(|settings| settings.target.clone_from(&setting));
    Ok(Outcome {
        source,
        warning,
        change: builds_changed(&app),
    })
}

/// Shows another step of the target and remembers it.
#[tauri::command]
async fn set_target_step(
    step: String,
    app: AppHandle,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Outcome<Option<BuildSource>>, String> {
    let shown = step.clone();
    ask_engine(slot.inner().clone(), |reply| Request::SetTargetStep {
        step: shown,
        reply,
    })
    .await?;
    let warning = store.adopt(|settings| {
        if let Some(target) = &mut settings.target {
            target.step = Some(step.clone());
        }
    });
    let source = store.target().as_ref().map(BuildSource::from);
    Ok(Outcome {
        source,
        warning,
        change: builds_changed(&app),
    })
}

/// Where the live character comes from, as the page shows it.
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
struct LiveView {
    #[serde(flatten)]
    build: BuildSource,
    /// Attribute rule for attribute passives: `auto`, `str`, `dex` or `int`.
    attribute_choice: AttributeSetting,
}

/// The live source the engine is on (the command line wins over the saved choice at
/// startup; a change made in the page replaces it).
struct CurrentLive(Mutex<LiveView>);

impl CurrentLive {
    fn lock(&self) -> std::sync::MutexGuard<'_, LiveView> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Where the live character comes from now.
#[tauri::command]
fn get_live_source(current: tauri::State<'_, CurrentLive>) -> LiveView {
    current.lock().clone()
}

/// The live source the settings remember, and how the page shows it.
fn remembered_live(settings: &Settings) -> (LiveSource, BuildSource) {
    if let Some(path) = &settings.game_build {
        return (
            LiveSource::File(PathBuf::from(path)),
            BuildSource::new(path, None),
        );
    }
    settings
        .live
        .as_ref()
        .map_or((LiveSource::Folder, BuildSource::FOLDER), |live| {
            (
                LiveSource::Text(live.build_text().to_owned()),
                BuildSource::from(live),
            )
        })
}

/// Takes the live character from pasted text, whatever it is; empty text goes back to the last
/// save of PoB2. A file is followed: it is read again each time it changes. A source that cannot
/// be loaded leaves the previous live character in place. The choice is remembered. `name`: the
/// file the player chose, when the text is its content.
#[tauri::command]
async fn set_live_source(
    source: String,
    name: Option<String>,
    app: AppHandle,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
    current: tauri::State<'_, CurrentLive>,
) -> Result<Outcome<LiveView>, String> {
    let (mut live, mut file) = (None, None);
    if !source.trim().is_empty() {
        let build = read_build(source, name.clone()).await?;
        if build.kind == PastedKind::File {
            file = Some(build.source);
        } else {
            live = Some(BuildSetting::new(build, name, now()));
        }
    }
    let mut wanted = Settings {
        live,
        game_build: file,
        ..Settings::default()
    };
    let (source, shown) = remembered_live(&wanted);
    ask_engine(slot.inner().clone(), |reply| Request::SetLiveSource {
        source,
        reply,
    })
    .await?;
    let (live, file) = (wanted.live.take(), wanted.game_build.take());
    let warning = store.adopt(|settings| {
        settings.live.clone_from(&live);
        settings.game_build.clone_from(&file);
    });
    let source = {
        let mut view = current.lock();
        view.build = shown;
        view.clone()
    };
    Ok(Outcome {
        source,
        warning,
        change: builds_changed(&app),
    })
}

/// Sets which attribute attribute passives give when the `.build` file does not say
/// (`auto`, `str`, `dex` or `int`), recomputes the live character and remembers it.
#[tauri::command]
async fn set_attribute_choice(
    choice: String,
    app: AppHandle,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
    current: tauri::State<'_, CurrentLive>,
) -> Result<Outcome<LiveView>, String> {
    let setting = AttributeSetting::from_text(&choice)
        .ok_or_else(|| format!("unknown attribute choice `{choice}`: use auto, str, dex or int"))?;
    ask_engine(slot.inner().clone(), move |reply| {
        Request::SetAttributeChoice {
            choice: setting.choice(),
            reply,
        }
    })
    .await?;
    let warning = store.adopt(|settings| settings.attribute_choice = setting);
    let source = {
        let mut view = current.lock();
        view.attribute_choice = setting;
        view.clone()
    };
    Ok(Outcome {
        source,
        warning,
        change: builds_changed(&app),
    })
}

/// Where something `length` long starts, moved back so that it ends before the end of a
/// screen that starts at `from` and is `available` long.
fn kept_inside(start: f64, length: u32, from: i32, available: u32) -> f64 {
    let from = f64::from(from);
    start
        .min(from + f64::from(available) - f64::from(length))
        .max(from)
}

/// Shows `message` near the cursor and schedules the automatic hiding.
fn show_message(app: &AppHandle, shared: &Arc<Shared>, message: &Message) {
    if let (Some(window), Ok(cursor)) =
        (app.get_webview_window(WINDOW_LABEL), app.cursor_position())
    {
        let mut position =
            PhysicalPosition::new(cursor.x + CURSOR_OFFSET, cursor.y + CURSOR_OFFSET);
        // The card stays whole near the right and bottom edges of the screen.
        if let (Ok(Some(screen)), Ok(size), Ok(scale)) = (
            app.monitor_from_point(cursor.x, cursor.y),
            window.outer_size(),
            window.scale_factor(),
        ) {
            let (corner, area) = (screen.position(), screen.size());
            // The size it will have there: another screen can have another scale.
            let size: PhysicalSize<u32> = size
                .to_logical::<f64>(scale)
                .to_physical(screen.scale_factor());
            position.x = kept_inside(position.x, size.width, corner.x, area.width);
            position.y = kept_inside(position.y, size.height, corner.y, area.height);
        }
        if let Err(error) = window.set_position(position) {
            eprintln!("cannot position the window : {error}");
        }
    }
    update_message(app, shared, message);
}

/// Shows `message` where the overlay already is: an answer that arrives later must not
/// move the text the player is reading.
fn update_message(app: &AppHandle, shared: &Arc<Shared>, message: &Message) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        eprintln!("window `{WINDOW_LABEL}` not found");
        return;
    };
    // Generation before the emission: two concurrent messages keep a consistent order.
    let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
    if let Err(error) = app.emit("report", message) {
        eprintln!("cannot send to the page: {error}");
    }
    if let Err(error) = window.show() {
        eprintln!("cannot show the window : {error}");
    }
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        thread::sleep(AUTO_HIDE);
        if shared.generation.load(Ordering::SeqCst) == generation
            && let Err(error) = window.hide()
        {
            eprintln!("cannot hide the window : {error}");
        }
    });
}

/// A key chosen by the player was pressed.
fn on_key(app: &AppHandle, shared: &Arc<Shared>, shortcut: &Shortcut) {
    // The player left the game an instant ago: nothing may be sent to another program.
    if win::game_in_front().is_none() {
        return;
    }
    match app.state::<Arc<Keys>>().action(shortcut) {
        Some(Action::Check) => on_press(app, shared, Held::of(shortcut)),
        Some(Action::Prices) => screen::on_press(app),
        Some(Action::Army) => army_overlay::on_press(app),
        Some(Action::Hideout) => {
            if shared.leaving.swap(true, Ordering::SeqCst) {
                return;
            }
            let (app, shared) = (app.clone(), Arc::clone(shared));
            thread::spawn(move || {
                let result = win::go_to_hideout();
                shared.leaving.store(false, Ordering::SeqCst);
                if let Err(error) = result {
                    show_message(&app, &shared, &Message::error(&anyhow::Error::msg(error)));
                }
            });
        }
        None => {}
    }
}

/// Item check: one capture, then one request to the engine.
fn on_press(app: &AppHandle, shared: &Arc<Shared>, held: Held) {
    if shared.capturing.swap(true, Ordering::SeqCst) {
        return;
    }
    let (app, shared) = (app.clone(), Arc::clone(shared));
    thread::spawn(move || {
        let result = capture(&win::WinPlatform { held });
        shared.capturing.store(false, Ordering::SeqCst);
        match result {
            Ok(text) => {
                // From here on everything is in English, whatever the language of the game.
                let read = poe2_lang::to_english(&text);
                let again = shared.shown().search_to_open(&read.text);
                match again {
                    Some(url) => open_search(&app, &shared, &url),
                    None => evaluate(&app, &shared, read),
                }
            }
            Err(error) => {
                shared.begin_press("");
                show_message(&app, &shared, &Message::error(&anyhow::Error::new(error)));
            }
        }
    });
}

/// Second press on the same item: opens its search in the browser and hides the overlay.
fn open_search(app: &AppHandle, shared: &Arc<Shared>, url: &str) {
    shared.begin_press("");
    if let Err(error) = win::open_trade_search(url) {
        show_message(app, shared, &Message::error(&anyhow::Error::msg(error)));
    } else if let Some(window) = app.get_webview_window(WINDOW_LABEL)
        && let Err(error) = window.hide()
    {
        eprintln!("cannot hide the window : {error}");
    }
}

/// Sends a copied item to the engine.
fn evaluate(app: &AppHandle, shared: &Arc<Shared>, read: poe2_lang::Reading) {
    let notes = engine::reading_notes(&read);
    let text = read.text;
    let press = shared.begin_press(&text);
    shared.pressed().insert(press, text.clone());
    show_message(app, shared, &Message::info("Evaluating…"));
    if shared
        .requests
        .send(Request::Evaluate { press, text, notes })
        .is_err()
    {
        let error = anyhow::anyhow!("the PoB2 engine stopped: restart the app");
        show_message(app, shared, &Message::error(&error));
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let options = Options::parse(&args, env::var_os("POB2_SRC"))?;
    if let Some(hotkey) = &options.hotkey {
        parse_hotkey(hotkey).map_err(anyhow::Error::msg)?;
    }
    let hotkey = options.hotkey;
    let demo_text = options
        .demo_item
        .as_ref()
        .map(|path| {
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
        })
        .transpose()?;
    let asked_pob = options.pob_src;
    let mut config = EngineConfig {
        // Known once the settings are read.
        pob_src: PathBuf::new(),
        build: options.build,
        builds_dir: options.builds_dir,
        live: LiveSource::Folder,
        attribute_choice: AttributeChoice::Auto,
        focus: options.focus,
        target: None,
    };
    // The command line wins over the remembered character, for this run only.
    let asked_live = options.game_build.map(LiveSource::File);
    let demo = demo_text.is_some();
    let (league, with_prices) = (options.league, options.prices);

    tauri::Builder::default()
        // First: a second start only brings the window of the first one back.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL)
                && let Err(error) = window.unminimize().and_then(|()| window.set_focus())
            {
                eprintln!("cannot show the window: {error}");
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Slot::<Arc<Shared>>::default())
        .manage(workbench_commands::Measured::default())
        .manage(price_check_commands::Counter::default())
        .manage(Arc::new(loot_commands::LootPrices::default()))
        .manage(Arc::new(Keys::default()))
        .manage(Arc::new(screen::Screen::default()))
        .manage(Arc::new(army_overlay::Watch::default()))
        .invoke_handler(tauri::generate_handler![
            get_character_sheet,
            get_target_sheet,
            get_comparison,
            get_live_tree,
            get_target_tree,
            get_target_gain,
            get_target_source,
            set_target,
            set_target_step,
            get_settings_warning,
            get_live_source,
            set_live_source,
            set_attribute_choice,
            price_commands::get_price_settings,
            price_commands::get_leagues,
            price_commands::set_price_settings,
            upgrade_commands::get_slot_upgrades,
            upgrade_commands::open_upgrade_search,
            craft_commands::get_craft_advice,
            craft_commands::get_material_prices,
            army::get_army_book,
            army::get_army,
            army::set_troop,
            army::remove_troop,
            army::remove_troops,
            army::get_troop_picture,
            army_overlay::get_army_overlay,
            setup::get_setup,
            setup::set_pob_folder,
            setup::open_pob_page,
            setup::set_look_for_updates,
            setup::look_for_update,
            setup::install_update,
            keys::get_keys,
            keys::set_key,
            screen::get_screen_view,
            screen::get_screen_state,
            guide_commands::get_guide,
            guide_commands::set_guide,
            guide_commands::set_guide_log,
            guide_commands::set_guide_panel,
            guide_commands::tick_guide_bonus,
            guide_commands::choose_guide_run,
            guide_commands::forget_guide_run,
            guide_commands::fit_guide_panel,
            loot_commands::get_loot_filter,
            loot_commands::set_loot_folder,
            loot_commands::save_loot_plan,
            loot_commands::get_loot_rules,
            loot_commands::sort_loot,
            loot_commands::write_loot_filter,
            loot_commands::find_loot_names,
            price_check_commands::open_price_check,
            price_check_commands::run_price_check,
            price_check_commands::measure_listing,
            price_check_commands::open_price_search,
            chances::get_craft_chances,
            workbench_commands::open_workbench,
            workbench_commands::plan_craft_change,
            chances::get_craft_chances_setting,
            chances::set_craft_chances_setting,
            pictures::get_item_picture,
            pictures::get_item_pictures_setting,
            pictures::set_item_pictures_setting,
            pictures::get_tree_pictures,
            stash_commands::get_stash,
            stash_commands::get_build_id,
            stash_commands::set_stash_saving,
            stash_commands::remove_from_stash,
            stash_commands::recheck_stash_item,
            stash_commands::reprice_stash_item,
            stash_commands::open_stash_search,
            language_commands::get_language,
            language_commands::set_language,
            language_commands::translate_game_texts,
            search_commands::write_stash_search,
            search_commands::find_game_mods,
            ai_commands::get_ai_settings,
            ai_commands::set_ai_provider,
            ai_commands::set_ai_key,
            ai_commands::sign_in_chatgpt,
            ai_commands::cancel_chatgpt_sign_in,
            ai_commands::sign_out_chatgpt,
            ai_commands::open_chatgpt_usage,
            ai_commands::ask_ai,
            ai_commands::get_ai_message
        ])
        .on_window_event(|window, event| {
            // The hidden overlay would keep the process alive after the main window closes.
            if window.label() == MAIN_WINDOW_LABEL && matches!(event, WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state == ShortcutState::Pressed
                        && let Some(shared) = app.state::<Slot<Arc<Shared>>>().get()
                    {
                        on_key(app, &shared, shortcut);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            // The remembered target loads with the engine; an unreadable settings file
            // must not stop the app, so it is reported and ignored.
            let settings_path = handle
                .path()
                .app_data_dir()
                .context("cannot find the app data folder")?
                .join(SETTINGS_FILE);
            let (store, warning) = SettingsStore::open(settings_path.clone());
            let store = Arc::new(store);
            let settings = store.all();
            config.pob_src = setup::pob_folder(asked_pob, settings.pob_folder.as_deref());
            app.manage(PobFolder(config.pob_src.clone()));
            let (stash, stash_warning) = StashStore::open(settings_path.with_file_name(STASH_FILE));
            let stash = Arc::new(stash);
            app.manage(Arc::clone(&stash));
            let (loot, loot_warning) = LootStore::open(
                settings_path.with_file_name(LOOT_FILE),
                // Without a documents folder the player gives the folder of the filters.
                handle.path().document_dir().ok(),
            );
            app.manage(Arc::new(loot));
            let programs: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles"]
                .iter()
                .filter_map(|name| env::var_os(name).map(PathBuf::from))
                .collect();
            let (guide, guide_warning) = GuideStore::open(
                settings_path.with_file_name(GUIDE_FILE),
                usual_logs(&programs),
            );
            let guide = Arc::new(guide);
            app.manage(Arc::clone(&guide));
            let (army, army_warning) = ArmyStore::open(settings_path.with_file_name(ARMY_FILE));
            app.manage(Arc::new(army));
            let warnings: Vec<String> = [
                warning,
                stash_warning,
                loot_warning,
                guide_warning,
                army_warning,
            ]
            .into_iter()
            .flatten()
            .collect();
            app.manage(SettingsWarning(
                (!warnings.is_empty()).then(|| warnings.join(" ")),
            ));
            config.target = settings.target.as_ref().map(BuildSetting::target);
            let (live, shown) = match asked_live {
                Some(LiveSource::File(path)) => {
                    let shown = BuildSource::new(&path.to_string_lossy(), None);
                    (LiveSource::File(path), shown)
                }
                _ if config.build.is_some() => (LiveSource::Folder, BuildSource::FOLDER),
                _ => remembered_live(&settings),
            };
            app.manage(CurrentLive(Mutex::new(LiveView {
                build: shown,
                attribute_choice: settings.attribute_choice,
            })));
            config.live = live;
            config.attribute_choice = settings.attribute_choice.choice();
            let price_options = PriceOptions {
                // The command line wins, for this run only.
                league: league.or_else(|| settings.league.clone()),
                trade_search: settings.trade_search,
            };
            app.manage::<SharedPictures>(Arc::new(Mutex::new(ItemPictures::new(
                settings_path.with_file_name(PICTURES_FOLDER),
                UreqTransport::without_redirects(DEFAULT_USER_AGENT),
            ))));
            app.manage::<SharedEstimates>(Arc::new(Mutex::new(Estimates::new(
                settings_path.with_file_name(CHANCES_FOLDER),
                UreqTransport::default(),
            ))));
            app.manage(Arc::new(ai_commands::Ai::new(
                settings_path.with_file_name(SECRETS_FILE),
            )));
            let pause_file = settings_path.with_file_name(TRADE_PAUSE_FILE);
            app.manage(Arc::clone(&store));
            // Created here and not by Tauri before `setup`: a page that loads faster than the
            // lines above would call commands whose state does not exist yet.
            // The panel of the guide, the prices and the army are only made when the player wants
            // them.
            let windows = app.config().app.windows.iter();
            let later = [
                guide_commands::PANEL_LABEL,
                screen::WINDOW_LABEL,
                army_overlay::WINDOW_LABEL,
            ];
            for window in windows.filter(|window| !later.contains(&window.label.as_str())) {
                tauri::WebviewWindowBuilder::from_config(app.handle(), window)?.build()?;
            }
            guide_commands::follow(handle.clone(), guide);
            // Window transparent to clicks: it never gets in the game's way; it hides itself.
            if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
                window.set_ignore_cursor_events(true)?;
            }
            let (message_tx, message_rx) = std::sync::mpsc::channel::<Display>();
            let price_tx = message_tx.clone();
            let reload_app = handle.clone();
            let requests = engine::spawn(
                config,
                move |evaluation| {
                    let _ = message_tx.send(Display::Evaluated(Box::new(evaluation)));
                },
                move || {
                    builds_changed(&reload_app);
                },
            )?;
            let prices = with_prices
                .then(|| {
                    prices::spawn(price_options, pause_file, move |press, answer| {
                        let _ = price_tx.send(Display::Priced(press, answer));
                    })
                })
                .transpose()?;
            let shared = Arc::new(Shared {
                requests,
                prices,
                shown: Mutex::default(),
                pressed: Mutex::default(),
                settings: store,
                stash,
                capturing: AtomicBool::new(false),
                leaving: AtomicBool::new(false),
                generation: AtomicU64::new(0),
            });
            // A second `set` could only come from `setup` running twice; the first value wins.
            app.state::<Slot<Arc<Shared>>>().set(Arc::clone(&shared));
            // The engine messages come back here: display happens off the PoB2 thread.
            let (display_app, display_shared) = (handle.clone(), Arc::clone(&shared));
            thread::spawn(move || {
                for display in message_rx {
                    if let Some(message) = display_shared.receive(display) {
                        update_message(&display_app, &display_shared, &message);
                    }
                    if display_shared.settings.save_items()
                        && let Err(error) =
                            display_app.emit_to(MAIN_WINDOW_LABEL, STASH_UPDATED_EVENT, ())
                    {
                        eprintln!("cannot notify the main window: {error}");
                    }
                }
            });
            if let Some(text) = demo_text {
                evaluate(&handle, &shared, poe2_lang::to_english(&text));
            }
            if !demo {
                let keys = Arc::clone(&app.state::<Arc<Keys>>());
                keys.start(&handle, &shared.settings.keys(), hotkey.as_deref());
                screen::keys_changed(&handle);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .context("running the Tauri application")
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // No console in release: the error must be visible other than on stderr.
            eprintln!("error: {error:#}");
            win::show_error("POE2 Manager", &format!("{error:#}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use poe2_assistant::market::PriceState;

    use super::*;

    fn shared() -> (Shared, std::sync::mpsc::Receiver<PriceRequest>) {
        shared_in(std::env::temp_dir().join("poe2-main-tests-unused"))
    }

    fn shared_in(folder: PathBuf) -> (Shared, std::sync::mpsc::Receiver<PriceRequest>) {
        let (requests, _) = std::sync::mpsc::channel();
        let (prices, jobs) = std::sync::mpsc::channel();
        let shared = Shared {
            requests,
            prices: Some(prices),
            shown: Mutex::default(),
            pressed: Mutex::default(),
            settings: Arc::new(SettingsStore::open(folder.join(SETTINGS_FILE)).0),
            stash: Arc::new(StashStore::open(folder.join(STASH_FILE)).0),
            capturing: AtomicBool::new(false),
            leaving: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        };
        (shared, jobs)
    }

    fn evaluated(press: u64) -> Display {
        Display::Evaluated(Box::new(Evaluation {
            press,
            message: Message {
                rarity: "rare",
                ..Message::info("Ring")
            },
            build: "build".to_owned(),
            price: Some(prices::PriceJob::Similar(poe2_model::TradeItem::default())),
        }))
    }

    fn priced(press: u64) -> Display {
        Display::Priced(
            press,
            PriceAnswer {
                line: PriceLine::known("5 exalted", ""),
                search_url: Some("url".to_owned()),
                each: Vec::new(),
            },
        )
    }

    #[test]
    fn the_card_is_moved_back_into_the_screen_of_the_cursor() {
        assert!((kept_inside(100.0, 500, 0, 1080) - 100.0).abs() < 1e-9);
        assert!((kept_inside(900.0, 500, 0, 1080) - 580.0).abs() < 1e-9);
        // A second screen on the left, and a card larger than it.
        assert!((kept_inside(-200.0, 460, -1920, 1920) + 460.0).abs() < 1e-9);
        assert!((kept_inside(-200.0, 3000, -1920, 1920) + 1920.0).abs() < 1e-9);
    }

    #[test]
    fn the_price_completes_the_verdict_then_the_same_press_opens_the_search() {
        let (shared, jobs) = shared();
        let press = shared.begin_press("ring");

        let verdict = shared.receive(evaluated(press)).expect("verdict");
        assert_eq!(verdict.price.map(|p| p.state), Some(PriceState::Loading));
        assert_eq!(jobs.try_iter().count(), 1, "one price check per press");
        assert_eq!(shared.shown().search_to_open("ring"), None, "no link yet");

        let complete = shared.receive(priced(press)).expect("price");
        assert_eq!(complete.title, "Ring", "the verdict stays");
        assert!(complete.hint.is_some());
        assert_eq!(
            shared.shown().search_to_open("ring").as_deref(),
            Some("url")
        );
        assert_eq!(shared.shown().search_to_open("other item"), None);
    }

    #[test]
    fn answers_about_the_previous_item_are_dropped() {
        let (shared, jobs) = shared();
        let old = shared.begin_press("ring");
        shared.receive(evaluated(old)).expect("verdict");
        assert_eq!(jobs.try_iter().count(), 1);

        shared.begin_press("bow");

        assert!(shared.receive(priced(old)).is_none());
        assert!(shared.receive(evaluated(old)).is_none());
        assert_eq!(jobs.try_iter().count(), 0, "no search for an old item");
    }

    #[test]
    fn a_saved_item_gets_its_price_even_after_the_next_press() {
        let folder = env::temp_dir().join(format!("poe2-main-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (shared, jobs) = shared_in(folder.clone());
        let press = |text: &str| {
            let press = shared.begin_press(text);
            shared.pressed().insert(press, text.to_owned());
            press
        };

        // Off by default: nothing is kept.
        let ignored = press("bow");
        let card = shared.receive(evaluated(ignored)).expect("card");
        assert_eq!(card.saved, None);
        assert!(shared.stash.items().is_empty());

        shared.settings.set_save_items(true).expect("on");
        let first = press("ring");
        press("belt");
        assert!(shared.receive(evaluated(first)).is_none(), "not displayed");
        assert!(shared.receive(priced(first)).is_none(), "not displayed");

        let items = shared.stash.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "ring");
        assert_eq!(
            items[0].price.as_ref().map(|p| p.headline.as_str()),
            Some("5 exalted")
        );
        assert_eq!(jobs.try_iter().count(), 2, "one price check per press");
        fs::remove_dir_all(&folder).expect("clean up");
    }

    fn pasted(source: &str, text: &str) -> BuildSetting {
        let build = PastedBuild {
            kind: kind_of(source),
            source: source.to_owned(),
            text: text.to_owned(),
        };
        BuildSetting::new(build, None, Some(7))
    }

    #[test]
    fn the_remembered_character_is_a_file_a_pasted_build_or_the_last_save() {
        let nothing = Settings::default();
        let file = Settings {
            game_build: Some("C:/builds/live.build".to_owned()),
            ..Settings::default()
        };
        let link = Settings {
            live: Some(pasted("https://pobb.in/abc", "eNrt")),
            ..Settings::default()
        };

        assert_eq!(
            remembered_live(&nothing),
            (LiveSource::Folder, BuildSource::FOLDER)
        );
        let (source, shown) = remembered_live(&file);
        assert_eq!(
            source,
            LiveSource::File(PathBuf::from("C:/builds/live.build"))
        );
        assert_eq!(
            (shown.kind, shown.name.as_deref()),
            ("file", Some("live.build"))
        );
        let (source, shown) = remembered_live(&link);
        assert_eq!(source, LiveSource::Text("eNrt".to_owned()));
        assert_eq!(
            (shown.kind, shown.name.as_deref()),
            ("link", Some("pobb.in/abc"))
        );
        assert_eq!(shown.time, Some(7));

        // A file chosen with the button: only its content and its name are known.
        let chosen = BuildSetting {
            name: Some("mine.build".to_owned()),
            ..pasted("eNrt", "eNrt")
        };
        assert_eq!(
            BuildSource::from(&chosen).name.as_deref(),
            Some("mine.build")
        );
        assert!(!BuildSource::from(&chosen).step_chosen);
        let later = BuildSetting {
            step: Some("Endgame".to_owned()),
            ..chosen
        };
        assert!(BuildSource::from(&later).step_chosen);
    }

    #[test]
    fn the_page_gets_the_source_of_the_character_in_one_flat_object() {
        let view = LiveView {
            build: BuildSource::new("eNrt", None),
            attribute_choice: AttributeSetting::Dex,
        };

        assert_eq!(
            serde_json::to_value(&view).expect("json"),
            serde_json::json!({
                "kind": "code", "name": null, "time": null, "step_chosen": false,
                "attribute_choice": "dex"
            })
        );
    }
}
