//! PoB2 engine thread.
//!
//! `ItemEvaluator` is not `Send` (Lua): it lives in this thread, which receives
//! requests through a channel and returns [`Message`]s through a callback. The same thread watches
//! the PoB2 saves (builds folder) and reloads the build when it changes.

use std::{
    collections::BTreeMap,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use poe2_advisor::{
    Alert, Focus, ItemComparison, ItemHeader, Rarity, Verdict, is_unidentified, parse_item_header,
    stack_size,
};
use poe2_assistant::{
    ItemEvaluator, ItemReport,
    chances::CraftPool,
    compare::{Comparison, compare_sheets, empty_place},
    craft::CraftReport,
    market::{PriceLine, PriceState, has_reference_price},
    pasted::{Refusal, explain, is_game_text, read_build_file},
    possible_uniques,
    sheet::CharacterSheet,
    tree_diff::{TreeComparison, compare_trees, single_tree},
    upgrade::SlotReport,
};
use poe2_build_io::{BuildWatcher, GameFileWatcher, default_builds_dir};
use poe2_model::{
    Attribute, AttributeChoice, ImportOptions, PassiveTree, Resistances, Stats, TradeItem,
};
use serde::Serialize;

use crate::prices::PriceJob;

/// Maximum number of notes shown under the verdict (the window has a fixed height).
const MAX_NOTES: usize = 3;
/// Kind of a message that is one sentence and nothing else.
const SENTENCE: &str = "sentence";
/// Said over the game when the calculation cannot answer any more.
pub const STOPPED: &str = "The calculation stopped: restart POE2 Manager";
/// Most uniques an unidentified one is said to be: a longer list hides the game.
const MAX_CANDIDATES: usize = 5;

/// Pause between two polls of the builds folder when no request arrives.
const BUILD_POLL: Duration = Duration::from_secs(1);

/// Request sent to the engine.
pub enum Request {
    /// Evaluate the text of a copied item.
    Evaluate {
        /// Number of the key press, given back in [`Evaluation`].
        press: u64,
        /// Text copied from the game, in English.
        text: String,
        /// What reading it in the language of the game left to say ([`reading_notes`]).
        notes: Vec<Note>,
    },
    /// Build the character sheet of the loaded build and send it on the channel.
    /// The error is the full cause chain, ready to show in the main window.
    Sheet(Sender<Result<CharacterSheet, String>>),
    /// Send the sheet of the target build (`None`: no target is set).
    TargetSheet(Sender<Result<Option<CharacterSheet>, String>>),
    /// Send what differs between the live character and the target (`None`: one is missing).
    Compare(Sender<Result<Option<Comparison>, String>>),
    /// Send the live character's passive tree alone, drawn as a comparison with itself
    /// (every allocated node is `shared`): the Tree tab without a target.
    LiveTree(Sender<Result<TreeComparison, String>>),
    /// The same for the target.
    TargetTree(Sender<Result<TreeComparison, String>>),
    /// Send what the target's item of one slot would change on the live character. One slot per
    /// request, like [`Request::Upgrades`].
    TargetGain {
        /// Slot of the target's item (`Ring 1`).
        slot: String,
        /// Receives the change.
        reply: Sender<Result<TargetGain, String>>,
    },
    /// Send what would improve one slot of the live character. One slot per request, so
    /// that a copied item never waits behind the whole gear.
    Upgrades {
        /// Slot name (`Ring 1`).
        slot: String,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the advice.
        reply: Sender<Result<SlotReport, String>>,
    },
    /// Send crafting advice for an item.
    Craft {
        /// Text of the item.
        text: String,
        /// Slot it is worn in; `None`: where it does best.
        slot: Option<String>,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the advice.
        reply: Sender<Result<CraftReport, String>>,
    },
    /// Send an item measured tier by tier, for the averages of the Craft tab.
    CraftPool {
        /// Text of the item.
        text: String,
        /// Slot it is worn in; `None`: where it does best.
        slot: Option<String>,
        /// What matters most to the player.
        focus: Focus,
        /// Receives the measures.
        reply: Sender<Result<CraftPool, String>>,
    },
    /// Compare a saved item again with the live character.
    Recheck {
        /// Text of the item.
        text: String,
        /// Receives the card and the build it was compared with.
        reply: Sender<Result<(Message, String), String>>,
    },
    /// Describe an item in the trade site's terms. Nothing is sent.
    TradeItem {
        /// Text of the item.
        text: String,
        /// Receives the description.
        reply: Sender<Result<TradeItem, String>>,
    },
    /// Send what identifies the live character: a verdict given for another one is outdated.
    BuildId(Sender<Result<String, String>>),
    /// Replace the target build (`None` clears it) and reply once it is loaded, or why not.
    SetTarget {
        /// The new target.
        target: Option<TargetBuild>,
        /// Receives `Ok(())` once the target was read.
        reply: Sender<Result<(), String>>,
    },
    /// Show another step of the target build.
    SetTargetStep {
        /// Name of the step ([`CharacterSheet::steps`]).
        step: String,
        /// Receives `Ok(())` once the target was read.
        reply: Sender<Result<(), String>>,
    },
    /// Change which attribute attribute passives give when the `.build` file does not say;
    /// reloads the live character if it comes from a `.build` file.
    SetAttributeChoice {
        /// The new rule.
        choice: AttributeChoice,
        /// Receives `Ok(())` once the live character was recomputed with it.
        reply: Sender<Result<(), String>>,
    },
    /// Change where the live character comes from. Replies once it is loaded; a source that
    /// cannot be loaded is refused and the previous live character stays.
    SetLiveSource {
        /// The new source.
        source: LiveSource,
        /// Receives `Ok(())` once the live character comes from the new source.
        reply: Sender<Result<(), String>>,
    },
}

/// Where the live character comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveSource {
    /// The last save of PoB2, read again at each save.
    Folder,
    /// A build file, read again each time it changes.
    File(PathBuf),
    /// A build the player pasted.
    Text(String),
}

/// The build the player follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetBuild {
    /// Its text: a code, an XML or the content of a `.build` file.
    pub text: String,
    /// The step to show; `None`: the one its author left it on.
    pub step: Option<String>,
}

/// The card shown by the overlay. Texts are displayed with `textContent`, never as HTML.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Message {
    /// `upgrade`, `equivalent`, `downgrade`, `info` or `error` (CSS class).
    pub kind: &'static str,
    /// Item name, or the message itself.
    pub title: String,
    /// Base type, when it is not the title.
    pub base: Option<String>,
    /// `normal`, `magic`, `rare`, `unique` or `other`: colour of the title.
    pub rarity: &'static str,
    /// Comparison with the build, if there is one.
    pub verdict: Option<VerdictView>,
    /// Consequences and warnings, most important first.
    pub notes: Vec<Note>,
    /// The uniques an unidentified one could be.
    pub candidates: Vec<Candidate>,
    /// Price block, when the item can have one.
    pub price: Option<PriceLine>,
    /// What the player can do next.
    pub hint: Option<String>,
    /// Set when the item was added to the player's stash list (or could not be).
    pub saved: Option<String>,
    /// The verdict is still to come.
    pub waiting: bool,
}

/// What changes if the item is worn.
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct VerdictView {
    /// Slot whose item is replaced: the best one when several are possible.
    pub slot: String,
    /// Whether other slots were tried and are not better.
    pub best_of_several: bool,
    /// Change in damage per second.
    pub damage: f64,
    /// Same, in percent of the current value (`None`: there is none now).
    pub damage_percent: Option<f64>,
    /// Change in effective hit points.
    pub survival: f64,
    /// Same, in percent.
    pub survival_percent: Option<f64>,
    /// Gain in score, to rank items.
    pub gain: f64,
}

/// What the target's item of one slot would change on the live character.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TargetGain {
    /// The change.
    #[serde(flatten)]
    pub verdict: VerdictView,
    /// The resistances that would change.
    pub resistances: Vec<ResistanceChange>,
    /// What would go wrong, then what would be fixed, resistances apart.
    pub notes: Vec<Note>,
}

/// A resistance before and after, in whole percent.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResistanceChange {
    /// `Fire`, `Cold`, `Lightning` or `Chaos`.
    pub element: &'static str,
    /// Now.
    pub before: f64,
    /// With the item.
    pub after: f64,
}

fn resistance_changes(now: &Resistances, then: &Resistances) -> Vec<ResistanceChange> {
    [
        ("Fire", now.fire, then.fire),
        ("Cold", now.cold, then.cold),
        ("Lightning", now.lightning, then.lightning),
        ("Chaos", now.chaos, then.chaos),
    ]
    .into_iter()
    .map(|(element, before, after)| ResistanceChange {
        element,
        before: before.round(),
        after: after.round(),
    })
    .filter(|change| change.before != change.after)
    .collect()
}

/// A unique an unidentified item could be.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Candidate {
    /// Name.
    pub name: String,
    /// What it would change on the build; `None`: it cannot be worn or compared.
    pub verdict: Option<VerdictView>,
    /// Its price, in words, once known.
    pub price: Option<String>,
}

/// One line under the verdict.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Note {
    /// `bad`, `good`, `warn` or `muted` (CSS class).
    pub kind: &'static str,
    /// Text.
    pub text: String,
}

impl Note {
    fn new(kind: &'static str, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

/// What the player must know about an item read in another language than English.
#[must_use]
pub fn reading_notes(read: &poe2_lang::Reading) -> Vec<Note> {
    let mut notes = Vec::new();
    if let Some(first) = read.unread.first() {
        let count = read.unread.len();
        notes.push(Note::new(
            "warn",
            format!("Lines not read in your language, not counted: {count} ({first})"),
        ));
    }
    if let [taken, others @ ..] = read.same_name.as_slice()
        && !others.is_empty()
    {
        notes.push(Note::new(
            "warn",
            format!(
                "Read as {taken}, but {} has the same name",
                others.join(", ")
            ),
        ));
    }
    notes
}

/// Result of [`Request::Evaluate`].
#[derive(Debug)]
pub struct Evaluation {
    /// Number of the key press.
    pub press: u64,
    /// What to show at once.
    pub message: Message,
    /// The build it was compared with (see [`Request::BuildId`]).
    pub build: String,
    /// The price to look up next, if the item can have one.
    pub price: Option<PriceJob>,
}

impl Message {
    /// Information message.
    #[must_use]
    pub fn info(text: &str) -> Self {
        Self {
            kind: "info",
            title: text.to_owned(),
            ..Self::default()
        }
    }

    /// One sentence and nothing else: what happened, or what to do.
    #[must_use]
    pub fn sentence(text: &str) -> Self {
        Self {
            kind: SENTENCE,
            ..Self::info(text)
        }
    }

    /// The item of `text` before its verdict: its name at once.
    #[must_use]
    pub fn pending(text: &str) -> Self {
        let card = parse_item_header(text).map_or_else(|_| Self::info("…"), |h| Self::item(&h));
        Self {
            waiting: true,
            ..card
        }
    }

    /// Whether something is still to come: the verdict, or the price.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.waiting
            || self
                .price
                .as_ref()
                .is_some_and(|price| price.state == PriceState::Loading)
    }

    /// The card of an item, without a verdict yet.
    fn item(header: &ItemHeader) -> Self {
        Self {
            kind: "info",
            title: header.name.clone(),
            base: header.base_type.clone(),
            rarity: rarity_class(&header.rarity),
            ..Self::default()
        }
    }
}

pub fn rarity_class(rarity: &Rarity) -> &'static str {
    match rarity {
        Rarity::Normal => "normal",
        Rarity::Magic => "magic",
        Rarity::Rare => "rare",
        Rarity::Unique => "unique",
        Rarity::Other(_) => "other",
    }
}

/// `delta` in percent of `base`; `None` when there is nothing to compare with.
fn percent_of(delta: f64, base: f64) -> Option<f64> {
    (base > 0.0).then(|| delta / base * 100.0)
}

fn verdict_view(report: &ItemReport, base: &Stats) -> VerdictView {
    let c = &report.comparison;
    VerdictView {
        slot: report.slot.clone(),
        best_of_several: !report.alternatives.is_empty(),
        damage: c.damage_delta,
        damage_percent: percent_of(c.damage_delta, base.combined_dps),
        survival: c.defence_delta,
        survival_percent: percent_of(c.defence_delta, base.total_ehp),
        gain: c.gain,
    }
}

/// Why the numbers of an item without runes are better than its text says.
const WITH_WORN_RUNES: &str = "Compared with the same runes and anoint";
/// The most a resistance counts for, unless the character raised it.
const RESISTANCE_CAP: f64 = 75.0;

/// `Fire Resistance: 61% (-14%)`: the resistances the item changes, those that go down first. Only
/// the ones that matter: under the cap, or below zero for chaos, before or after.
fn resistance_notes([before, after]: &[Resistances; 2]) -> Vec<Note> {
    let mut changes: Vec<_> = [
        ("Fire", before.fire, after.fire, RESISTANCE_CAP),
        ("Cold", before.cold, after.cold, RESISTANCE_CAP),
        (
            "Lightning",
            before.lightning,
            after.lightning,
            RESISTANCE_CAP,
        ),
        ("Chaos", before.chaos, after.chaos, 0.0),
    ]
    .into_iter()
    .filter(|(_, before, after, enough)| before.min(*after) < *enough)
    // Plus zero: -0.4 is written 0, not -0.
    .map(|(name, before, after, _)| (name, after.round() + 0.0, after.round() - before.round()))
    .filter(|(_, _, change)| *change != 0.0)
    .collect();
    changes.sort_by_key(|(_, _, change)| *change > 0.0);
    let say = |(name, now, change): (&str, f64, f64)| {
        let kind = if change > 0.0 { "good" } else { "bad" };
        Note::new(kind, format!("{name} Resistance: {now}% ({change:+}%)"))
    };
    changes.into_iter().map(say).collect()
}

/// The notes of a comparison: `warning` first, then what goes wrong, then what gets better.
/// Only the first sentence of an alert: the advice is in the main window.
fn notes(
    comparison: &ItemComparison,
    resistances: &[Resistances; 2],
    warning: Option<String>,
) -> Vec<Note> {
    // Said with the resistances, in fewer words.
    let is_other = |alert: &&Alert| !alert.message.contains(" Resistance ");
    let (worse, better): (Vec<_>, Vec<_>) = resistance_notes(resistances)
        .into_iter()
        .partition(|note| note.kind == "bad");
    let short = |message: &str| {
        let sentence = message.split(". ").next().unwrap_or(message);
        sentence.trim_end_matches('.').to_owned()
    };
    let mut notes: Vec<Note> = warning
        .map(|text| Note::new("warn", text))
        .into_iter()
        .chain(
            comparison
                .new_alerts
                .iter()
                .filter(is_other)
                .map(|a| Note::new("bad", short(&a.message))),
        )
        .chain(worse)
        .chain(better)
        .chain(
            comparison
                .resolved_alerts
                .iter()
                .filter(is_other)
                .map(|a| Note::new("good", format!("Fixed: {}", short(&a.message)))),
        )
        .collect();
    if notes.len() > MAX_NOTES {
        let extra = notes.len() - MAX_NOTES;
        notes.truncate(MAX_NOTES);
        notes.push(Note::new("muted", format!("and {extra} more")));
    }
    notes
}

/// Engine configuration.
pub struct EngineConfig {
    pub pob_src: PathBuf,
    /// Fixed build instead of the PoB2 builds folder.
    pub build: Option<PathBuf>,
    pub builds_dir: Option<PathBuf>,
    /// Where the live character comes from.
    pub live: LiveSource,
    /// Attribute given by attribute passives the `.build` file does not decide.
    pub attribute_choice: AttributeChoice,
    pub focus: Focus,
    /// Target build remembered from a previous run.
    pub target: Option<TargetBuild>,
}

fn verdict_kind(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Upgrade => "upgrade",
        Verdict::Equivalent => "equivalent",
        Verdict::Downgrade => "downgrade",
    }
}

/// File name and last modification time (Unix seconds) of a build file. `None` when the
/// file has no name or its metadata cannot be read: the sheet then simply omits them.
fn build_file_info(path: &Path) -> Option<(String, u64)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let seconds = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((name, seconds))
}

/// The whole `error`, or only its sentence when it has one for the player.
fn told(error: &anyhow::Error) -> String {
    error
        .downcast_ref::<Refusal>()
        .map_or_else(|| format!("{error:#}"), ToString::to_string)
}

/// Adds what only the engine knows to a sheet: the build file, and a warning when the
/// newest save of the build failed to load (the sheet then shows the previous build).
fn annotate_sheet(
    sheet: CharacterSheet,
    build_file: Option<&(String, u64)>,
    problem: Option<&anyhow::Error>,
) -> CharacterSheet {
    let sheet = match build_file {
        Some((name, modified)) => sheet.with_build_file(name.clone(), *modified),
        None => sheet,
    };
    match problem {
        Some(error) => sheet.with_stale_warning(explain(error)),
        None => sheet,
    }
}

/// Writes the whole `error` to the log and returns the sentence to show.
fn said(what: &str, error: &anyhow::Error) -> String {
    eprintln!("{what}: {error:#}");
    explain(error)
}

/// The character the player plays.
struct Live {
    /// Its build in PoB2's XML, to put it back after reading the target.
    xml: String,
    /// The content of the game's `.build` file it was converted from: it is converted again
    /// when the attribute rule or the target changes. `None`: a build of PoB2.
    game_text: Option<String>,
    /// What that conversion lost or guessed.
    conversion: Vec<String>,
    /// File it was read from, if any.
    file: Option<(String, u64)>,
}

/// What is read of the target, all at once: reading it takes the engine off the live build.
struct TargetRead {
    sheet: CharacterSheet,
    tree: PassiveTree,
    /// Its choice on each attribute passive it allocates: with [`AttributeChoice::Auto`] a live
    /// character converted from a `.build` file takes them for the nodes the two share.
    attributes: BTreeMap<u32, Attribute>,
}

/// The build the player follows.
#[derive(Default)]
struct Target {
    build: Option<TargetBuild>,
    /// `None`: no target. A target that could not be read at startup keeps its reason.
    read: Option<Result<TargetRead, String>>,
}

impl Target {
    fn read(&self) -> Result<Option<&TargetRead>, String> {
        self.read
            .as_ref()
            .map(Result::as_ref)
            .transpose()
            .map_err(Clone::clone)
    }

    fn attributes(&self) -> BTreeMap<u32, Attribute> {
        match &self.read {
            Some(Ok(read)) => read.attributes.clone(),
            _ => BTreeMap::new(),
        }
    }
}

/// What is answered about the target when there is none.
const NO_TARGET: &str = "No target build";

struct Engine {
    config: EngineConfig,
    /// The PoB2 engine: on the live build when there is one, else on any build.
    evaluator: Option<ItemEvaluator>,
    live: Option<Live>,
    target: Target,
    /// Set while the live character is the last save of PoB2.
    watcher: Option<BuildWatcher>,
    /// Set while the live character comes from one file.
    file_watcher: Option<GameFileWatcher>,
    /// Why the live character could not be loaded, or loaded again.
    last_error: Option<anyhow::Error>,
    /// Why the watched folder or file cannot be looked at now.
    watch_error: Option<anyhow::Error>,
}

impl Engine {
    /// Puts PoB2 on a build, and starts it at the first one. A refused build changes nothing.
    fn load(&mut self, text: &str, options: &ImportOptions) -> Result<&mut ItemEvaluator> {
        let (evaluator, loaded) = match self.evaluator.take() {
            Some(mut evaluator) => {
                let loaded = evaluator.set_build_with(text, options);
                (evaluator, loaded)
            }
            None => {
                let started = ItemEvaluator::start_with(&self.config.pob_src, text, options)?;
                (started, Ok(()))
            }
        };
        let evaluator = self.evaluator.insert(evaluator);
        loaded.map(|()| evaluator)
    }

    /// Makes `text` the live character. On a failure the previous one stays.
    fn set_live(&mut self, text: &str, file: Option<(String, u64)>) -> Result<()> {
        let options = ImportOptions {
            attribute_choice: self.config.attribute_choice,
            target_attributes: self.target.attributes(),
        };
        let evaluator = self.load(text, &options)?;
        self.live = Some(Live {
            xml: evaluator.build_text().to_owned(),
            conversion: evaluator.notes().to_vec(),
            game_text: is_game_text(text).then(|| text.to_owned()),
            file,
        });
        Ok(())
    }

    /// Makes the build of a file the live character.
    fn read_live_file(&mut self, path: &Path) -> Result<()> {
        let text = read_build_file(path)?;
        self.set_live(&text, build_file_info(path))
            .with_context(|| format!("build {}", path.display()))
    }

    /// Converts a live character that comes from the game's `.build` file again, with the
    /// attribute rule and the target of now.
    fn convert_live_again(&mut self) -> Result<()> {
        let Some((text, file)) = self
            .live
            .as_ref()
            .and_then(|live| Some((live.game_text.clone()?, live.file.clone())))
        else {
            return Ok(());
        };
        self.set_live(&text, file)
    }

    /// Changes the attribute rule and recomputes the live character with it.
    fn set_attribute_choice(&mut self, choice: AttributeChoice) -> Result<(), String> {
        let previous = std::mem::replace(&mut self.config.attribute_choice, choice);
        self.convert_live_again().map_err(|error| {
            self.config.attribute_choice = previous;
            said("attribute rule", &error)
        })
    }

    /// Switches where the live character comes from. The new source is loaded first; only
    /// when that worked do the watchers change, so a refused source changes nothing.
    fn set_live_source(&mut self, source: LiveSource) -> Result<(), String> {
        let (watcher, file_watcher) = self
            .load_source(source)
            .map_err(|error| said("live character refused", &error))?;
        self.watcher = watcher;
        self.file_watcher = file_watcher;
        self.last_error = None;
        self.watch_error = None;
        Ok(())
    }

    /// Loads the character of `source`; returns what follows its changes from now on.
    fn load_source(
        &mut self,
        source: LiveSource,
    ) -> Result<(Option<BuildWatcher>, Option<GameFileWatcher>)> {
        Ok(match source {
            LiveSource::Folder => {
                let dir = self.config.builds_dir.clone().or_else(default_builds_dir);
                let mut watcher = BuildWatcher::new(dir.context(Refusal::NoSave)?);
                let newest = watcher.poll().context(Refusal::NoSave)?;
                self.read_live_file(&newest.context(Refusal::NoSave)?)?;
                (Some(watcher), None)
            }
            LiveSource::File(path) => {
                // Its state of now is not a change.
                let mut watcher = GameFileWatcher::new(path.clone());
                watcher.poll().context(Refusal::NoFile)?;
                self.read_live_file(&path)?;
                (None, Some(watcher))
            }
            LiveSource::Text(text) => {
                self.set_live(&text, None)?;
                (None, None)
            }
        })
    }

    /// Loads the live character of the configuration. A failure is kept in `last_error`.
    fn start_live(&mut self) {
        match self.config.live.clone() {
            LiveSource::File(path) => {
                self.file_watcher = Some(GameFileWatcher::new(path));
                // The first look loads the file and records its state.
                self.poll_builds();
            }
            LiveSource::Text(text) => {
                let loaded = self.set_live(&text, None);
                self.record("build pasted", loaded);
            }
            LiveSource::Folder => {
                if let Some(path) = self.config.build.clone() {
                    let loaded = self.read_live_file(&path);
                    self.record("build of the command line", loaded);
                } else {
                    let dir = self.config.builds_dir.clone().or_else(default_builds_dir);
                    self.watcher = dir.map(BuildWatcher::new);
                    self.poll_builds();
                }
            }
        }
    }

    /// Reads the target remembered from a previous run. If it cannot be, it says why.
    fn start_target(&mut self) {
        if let Some(build) = self.config.target.take() {
            let read = self.read_target(&build);
            self.adopt_target(Target {
                build: Some(build),
                read: Some(read),
            });
        }
    }

    /// Reads the target with the single engine: load it, read it, put the live build back.
    fn read_target(&mut self, build: &TargetBuild) -> Result<TargetRead, String> {
        let read = |engine: &mut ItemEvaluator| -> Result<TargetRead> {
            if let Some(step) = &build.step {
                engine.show_step(step)?;
            }
            Ok(TargetRead {
                sheet: engine.sheet()?,
                tree: engine.passive_tree()?,
                attributes: engine.attribute_choices()?,
            })
        };
        let result = match (&self.live, &mut self.evaluator) {
            (Some(live), Some(evaluator)) => {
                evaluator.with_other_build(&build.text, &live.xml, read)
            }
            // Without a character the engine can stay on the target.
            _ => self
                .load(&build.text, &ImportOptions::default())
                .and_then(read),
        };
        result.map_err(|error| said("target refused", &error))
    }

    /// Follows `target`. The live character is converted again when it depends on the attributes
    /// the target chose; a failure of that is shown like any other failed reload.
    fn adopt_target(&mut self, target: Target) {
        let before = self.target.attributes();
        self.target = target;
        let automatic = self.config.attribute_choice == AttributeChoice::Auto;
        if automatic && before != self.target.attributes() {
            let converted = self.convert_live_again();
            if converted.is_err() {
                self.record("live character not converted again", converted);
            }
        }
    }

    /// Sets (or clears) the target. A target that cannot be read is refused and the
    /// previous one stays.
    fn set_target(&mut self, build: Option<TargetBuild>) -> Result<(), String> {
        let target = match build {
            None => Target::default(),
            Some(build) => Target {
                read: Some(Ok(self.read_target(&build)?)),
                build: Some(build),
            },
        };
        self.adopt_target(target);
        Ok(())
    }

    fn set_target_step(&mut self, step: String) -> Result<(), String> {
        let build = self.target.build.as_ref().ok_or(NO_TARGET)?;
        self.set_target(Some(TargetBuild {
            text: build.text.clone(),
            step: Some(step),
        }))
    }

    /// Keeps the outcome of a load of the live character. Returns `true`: the page must show it.
    fn record(&mut self, what: &str, loaded: Result<()>) -> bool {
        match &loaded {
            Ok(()) => eprintln!("{what}: loaded"),
            Err(error) => eprintln!("{what}: {error:#}"),
        }
        self.last_error = loaded.err();
        true
    }

    /// The engine, when it holds the live character: without one it may be on the target, which
    /// nothing may be compared with.
    fn on_live(&self) -> Result<&ItemEvaluator, String> {
        match (&self.live, &self.evaluator) {
            (Some(_), Some(evaluator)) => Ok(evaluator),
            _ => Err(self.no_character()),
        }
    }

    /// What keeps the live character from being up to date.
    fn problem(&self) -> Option<&anyhow::Error> {
        self.watch_error.as_ref().or(self.last_error.as_ref())
    }

    /// Why there is no live character.
    fn no_character(&self) -> String {
        self.problem()
            .map_or_else(|| Refusal::NoCharacter.to_string(), explain)
    }

    fn target_sheet(&self) -> Result<Option<CharacterSheet>, String> {
        Ok(self.target.read()?.map(|read| read.sheet.clone()))
    }

    /// Changes whenever the live character does. Kept in the stash file: a value from
    /// another version of the app only makes the items be compared again.
    fn build_id(&self) -> String {
        let mut hasher = std::hash::DefaultHasher::new();
        self.live
            .as_ref()
            .map(|live| live.xml.as_str())
            .hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    fn recheck(&self, text: &str) -> Result<(Message, String), String> {
        let header = parse_item_header(text).map_err(|error| error.to_string())?;
        let message = if matches!(header.rarity, Rarity::Other(_)) {
            Message::item(&header)
        } else {
            self.compare(text, &header).0
        };
        Ok((message, self.build_id()))
    }

    fn trade_item(&self, text: &str) -> Result<TradeItem, String> {
        self.on_live()?
            .trade_item(text)
            .map_err(|error| told(&error))
    }

    fn upgrades(&self, slot: &str, focus: Focus) -> Result<SlotReport, String> {
        self.on_live()?
            .slot_upgrades(slot, focus)
            .map_err(|error| told(&error))
    }

    fn craft(&self, text: &str, slot: Option<&str>, focus: Focus) -> Result<CraftReport, String> {
        self.on_live()?
            .craft(text, slot, focus)
            .map_err(|error| told(&error))
    }

    fn craft_pool(
        &self,
        text: &str,
        slot: Option<&str>,
        focus: Focus,
    ) -> Result<CraftPool, String> {
        self.on_live()?
            .craft_pool(text, slot, focus)
            .map_err(|error| told(&error))
    }

    /// What differs between the two builds; `None`: one of them is missing.
    fn comparison(&self) -> Result<Option<Comparison>, String> {
        let Some(target) = self.target.read()? else {
            return Ok(None);
        };
        if self.live.is_none() {
            return Ok(None);
        }
        let comparison = compare_sheets(&self.sheet()?, &target.sheet);
        let live_tree = self
            .on_live()?
            .passive_tree()
            .map_err(|error| said("tree of the live character", &error))?;
        Ok(Some(
            comparison.with_tree(compare_trees(&live_tree, &target.tree)),
        ))
    }

    /// The live character's tree alone (see [`single_tree`]).
    fn live_tree(&self) -> Result<TreeComparison, String> {
        let tree = self
            .on_live()?
            .passive_tree()
            .map_err(|error| said("tree of the live character", &error))?;
        Ok(single_tree(&tree))
    }

    /// The target's tree alone.
    fn target_tree(&self) -> Result<TreeComparison, String> {
        let target = self.target.read()?.ok_or(NO_TARGET)?;
        Ok(single_tree(&target.tree))
    }

    /// What the target's item of `slot` would change if it were worn today.
    fn target_gain(&self, slot: &str) -> Result<TargetGain, String> {
        let evaluator = self.on_live()?;
        let target = &self.target.read()?.ok_or(NO_TARGET)?.sheet;
        let live = self.sheet()?;
        let nothing = || "The target wears nothing there".to_owned();
        let compared = compare_sheets(&live, target)
            .gear
            .into_iter()
            .find(|one| one.slot == slot)
            .ok_or_else(nothing)?;
        let wanted = compared.target.ok_or_else(nothing)?;
        // In place of the item it is compared with: a ring can be on the other finger.
        let place = compared.live.map_or_else(
            || empty_place(slot, &live.items, &target.items),
            |item| item.slot,
        );
        let report = evaluator
            .evaluate_in(&wanted.raw, &place, self.config.focus)
            .map_err(|error| {
                eprintln!("{slot} of the target not tried: {error:#}");
                "This item cannot be tried on your character".to_owned()
            })?;
        // The resistances are told apart, before and after.
        let mut others = report.comparison.clone();
        for alerts in [&mut others.new_alerts, &mut others.resolved_alerts] {
            alerts.retain(|alert| !alert.message.contains("Resistance"));
        }
        // Told apart too: the same before and after gives no note.
        let told_apart = [report.resistances[0]; 2];
        let mut notes = notes(&others, &told_apart, None);
        if report.borrowed {
            notes.push(Note::new("muted", WITH_WORN_RUNES));
        }
        Ok(TargetGain {
            verdict: VerdictView {
                slot: slot.to_owned(),
                ..verdict_view(&report, evaluator.base_stats())
            },
            resistances: resistance_changes(
                &evaluator.base_stats().resistances,
                &report.resistances[1],
            ),
            notes,
        })
    }

    /// The sheet of the live character, or a message saying why there is none.
    fn sheet(&self) -> Result<CharacterSheet, String> {
        let sheet = self
            .on_live()?
            .sheet()
            .map_err(|error| said("sheet of the live character", &error))?;
        let live = self.live.as_ref();
        let file = live.and_then(|live| live.file.as_ref());
        let conversion = live.map(|live| live.conversion.clone());
        Ok(annotate_sheet(sheet, file, self.problem())
            .with_conversion_warnings(conversion.unwrap_or_default()))
    }

    /// Looks at the file or the folder of the live character. Returns whether the sheet changed:
    /// a new build was loaded, or loading one failed (the page must then show the stale warning).
    fn poll_builds(&mut self) -> bool {
        let found = if let Some(watcher) = &mut self.file_watcher {
            match watcher.poll() {
                Ok(changed) => changed.then(|| watcher.path().to_path_buf()),
                Err(error) => return self.report_once(error.into()),
            }
        } else if let Some(watcher) = &mut self.watcher {
            match watcher.poll() {
                Ok(found) => found,
                // Without a character, having no folder only means that there is no save yet.
                Err(error) if self.live.is_none() => return self.report_once(error.into()),
                Err(error) => {
                    let error = anyhow::Error::new(error).context(Refusal::LostFolder);
                    return self.report_once(error);
                }
            }
        } else {
            None
        };
        let is_back = self.watch_error.take().is_some();
        let Some(path) = found else {
            return is_back;
        };
        let loaded = self.read_live_file(&path);
        self.record("last save", loaded)
    }

    /// Keeps a problem of the watched folder or file. Returns whether it is new: one that
    /// lasts is told once, not at every look.
    fn report_once(&mut self, error: anyhow::Error) -> bool {
        let known = self.watch_error.as_ref().map(ToString::to_string);
        if known.as_deref() == Some(error.to_string().as_str()) {
            return false;
        }
        eprintln!("live character no longer followed: {error:#}");
        self.watch_error = Some(error);
        true
    }

    fn evaluate(&self, item_text: &str) -> (Message, Option<PriceJob>) {
        let header = match parse_item_header(item_text) {
            Ok(header) => header,
            Err(error) => {
                eprintln!("not an item: {error}");
                return (Message::sentence(crate::win::NOT_READ), None);
            }
        };
        // Currency, gems, runes…: nothing to compare with the build, only a price.
        if matches!(header.rarity, Rarity::Other(_)) {
            let message = Message::item(&header);
            let stack = stack_size(item_text);
            return (message, Some(PriceJob::Reference(header, stack)));
        }
        if header.rarity == Rarity::Unique && header.base_type.is_none() {
            match self.unidentified(&header) {
                Ok(Some((message, job))) => return (message, Some(job)),
                Ok(None) => {}
                Err(error) => eprintln!("cannot list the uniques of this base: {error:#}"),
            }
        }
        let (message, compared) = self.compare(item_text, &header);
        let price = self.price_job(item_text, header, compared);
        (message, price)
    }

    /// An unidentified unique: every one it could be, the best for the build first. `None`
    /// when PoB2 knows no unique on this base.
    fn unidentified(&self, header: &ItemHeader) -> Result<Option<(Message, PriceJob)>> {
        let base = header
            .name
            .strip_prefix("Superior ")
            .unwrap_or(&header.name);
        let uniques = possible_uniques(&self.config.pob_src, base)?;
        if uniques.is_empty() {
            return Ok(None);
        }
        let verdict = |text: &str| {
            let evaluator = self.on_live().ok()?;
            match evaluator.evaluate(text, self.config.focus) {
                Ok(report) => Some(verdict_view(&report, evaluator.base_stats())),
                Err(error) => {
                    eprintln!("a unique was not compared: {error:#}");
                    None
                }
            }
        };
        let mut candidates: Vec<Candidate> = uniques
            .into_iter()
            .map(|(name, text)| Candidate {
                verdict: verdict(&text),
                name,
                price: None,
            })
            .collect();
        let gain = |one: &Candidate| one.verdict.as_ref().map_or(f64::NEG_INFINITY, |v| v.gain);
        candidates.sort_by(|a, b| gain(b).total_cmp(&gain(a)));
        let names = candidates.iter().map(|one| ItemHeader {
            name: one.name.clone(),
            base_type: Some(base.to_owned()),
            ..header.clone()
        });
        let price = PriceJob::OneOf(names.collect());
        let text = match candidates.len() {
            1 => "Not identified: it can only be this one".to_owned(),
            count if count <= MAX_CANDIDATES => format!("Not identified: one of these {count}"),
            count => {
                format!("Not identified: the {MAX_CANDIDATES} best for you, of {count} possible")
            }
        };
        candidates.truncate(MAX_CANDIDATES);
        let message = Message {
            notes: vec![Note::new("muted", text)],
            candidates,
            ..Message::item(header)
        };
        Ok(Some((message, price)))
    }

    /// The verdict on the build, and whether there is one.
    fn compare(&self, item_text: &str, header: &ItemHeader) -> (Message, bool) {
        // The item may still have a price: say why there is no verdict, and go on.
        let card = Message::item(header);
        let without_verdict = |reason: &str| {
            let notes = vec![Note::new("muted", reason)];
            (
                Message {
                    notes,
                    ..card.clone()
                },
                false,
            )
        };
        let evaluator = match self.on_live() {
            Ok(evaluator) => evaluator,
            Err(reason) => {
                eprintln!("no character to compare with: {reason}");
                return without_verdict(match self.problem() {
                    Some(_) => "No verdict: your character could not be read",
                    None => "No verdict: add your character in POE2 Manager",
                });
            }
        };
        match evaluator.evaluate(item_text, self.config.focus) {
            Ok(report) => {
                let warning = self.problem().map(|error| {
                    eprintln!("the build was not read again: {error:#}");
                    "Compared with your former save: the last one could not be read".to_owned()
                });
                let mut notes = notes(&report.comparison, &report.resistances, warning);
                if report.borrowed {
                    notes.push(Note::new("muted", WITH_WORN_RUNES));
                }
                let message = Message {
                    kind: verdict_kind(report.comparison.verdict),
                    verdict: Some(verdict_view(&report, evaluator.base_stats())),
                    notes,
                    ..card
                };
                (message, true)
            }
            Err(error) => {
                eprintln!("item not compared: {error:#}");
                without_verdict("No verdict: your character cannot wear it, or it was not read")
            }
        }
    }

    /// Where the price of a gear item can come from, if anywhere.
    fn price_job(&self, item_text: &str, header: ItemHeader, compared: bool) -> Option<PriceJob> {
        // White items that are not gear (keys, fragments) are listed by name.
        if has_reference_price(&header) || (header.rarity == Rarity::Normal && !compared) {
            return Some(PriceJob::Reference(header, stack_size(item_text)));
        }
        // The mods of an unidentified item are hidden: similar items would mean nothing.
        if !matches!(header.rarity, Rarity::Magic | Rarity::Rare) || is_unidentified(item_text) {
            return None;
        }
        match self.evaluator.as_ref()?.trade_item(item_text) {
            Ok(item) => Some(PriceJob::Similar(item)),
            Err(error) => {
                eprintln!("no trade search for this item: {error:#}");
                None
            }
        }
    }
}

/// Does the work of a request and sends its result, under the contract of [`answer_or_stop`].
fn answer<T>(reply: &Sender<Result<T, String>>, work: impl FnOnce() -> Result<T, String>) -> bool {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    answer_or_stop(outcome, reply)
}

/// Sends `outcome` on `reply`, or an engine-crash error when the work panicked. Returns
/// `false` when the engine must stop (it panicked: PoB2's state cannot be trusted).
fn answer_or_stop<T>(
    outcome: std::thread::Result<Result<T, String>>,
    reply: &Sender<Result<T, String>>,
) -> bool {
    // A dropped receiver means the window stopped waiting: nothing to do.
    match outcome {
        Ok(answer) => {
            let _ = reply.send(answer);
            true
        }
        Err(_) => {
            let _ = reply.send(Err("The PoB2 engine crashed: restart the app".to_owned()));
            false
        }
    }
}

/// Spawns the engine thread. `on_message` receives each result (from this thread);
/// `on_reload` is called when the builds folder has provided a new build.
///
/// # Errors
///
/// The thread cannot be created.
pub fn spawn(
    config: EngineConfig,
    on_message: impl Fn(Evaluation) + Send + 'static,
    on_reload: impl Fn() + Send + 'static,
) -> Result<Sender<Request>> {
    let (tx, rx) = mpsc::channel::<Request>();
    thread::Builder::new()
        .name("poe2-engine".to_owned())
        .spawn(move || {
            let mut engine = Engine {
                evaluator: None,
                live: None,
                target: Target::default(),
                watcher: None,
                file_watcher: None,
                last_error: None,
                watch_error: None,
                config,
            };
            engine.start_live();
            engine.start_target();
            loop {
                match rx.recv_timeout(BUILD_POLL) {
                    Ok(Request::Sheet(reply)) => {
                        // No `on_reload`: this reply already carries the newest state.
                        engine.poll_builds();
                        if !answer(&reply, || engine.sheet()) {
                            break;
                        }
                    }
                    Ok(Request::TargetSheet(reply)) => {
                        if !answer(&reply, || engine.target_sheet()) {
                            break;
                        }
                    }
                    Ok(Request::Compare(reply)) => {
                        if !answer(&reply, || engine.comparison()) {
                            break;
                        }
                    }
                    Ok(Request::LiveTree(reply)) => {
                        if !answer(&reply, || engine.live_tree()) {
                            break;
                        }
                    }
                    Ok(Request::TargetTree(reply)) => {
                        if !answer(&reply, || engine.target_tree()) {
                            break;
                        }
                    }
                    Ok(Request::TargetGain { slot, reply }) => {
                        if !answer(&reply, || engine.target_gain(&slot)) {
                            break;
                        }
                    }
                    Ok(Request::Upgrades { slot, focus, reply }) => {
                        if !answer(&reply, || engine.upgrades(&slot, focus)) {
                            break;
                        }
                    }
                    Ok(Request::Craft {
                        text,
                        slot,
                        focus,
                        reply,
                    }) => {
                        if !answer(&reply, || engine.craft(&text, slot.as_deref(), focus)) {
                            break;
                        }
                    }
                    Ok(Request::CraftPool {
                        text,
                        slot,
                        focus,
                        reply,
                    }) => {
                        if !answer(&reply, || engine.craft_pool(&text, slot.as_deref(), focus)) {
                            break;
                        }
                    }
                    Ok(Request::Recheck { text, reply }) => {
                        if !answer(&reply, || engine.recheck(&text)) {
                            break;
                        }
                    }
                    Ok(Request::TradeItem { text, reply }) => {
                        if !answer(&reply, || engine.trade_item(&text)) {
                            break;
                        }
                    }
                    Ok(Request::BuildId(reply)) => {
                        let _ = reply.send(Ok(engine.build_id()));
                    }
                    Ok(Request::SetTarget { target, reply }) => {
                        if !answer(&reply, || engine.set_target(target)) {
                            break;
                        }
                    }
                    Ok(Request::SetTargetStep { step, reply }) => {
                        if !answer(&reply, || engine.set_target_step(step)) {
                            break;
                        }
                    }
                    Ok(Request::SetAttributeChoice { choice, reply }) => {
                        if !answer(&reply, || engine.set_attribute_choice(choice)) {
                            break;
                        }
                    }
                    Ok(Request::SetLiveSource { source, reply }) => {
                        if !answer(&reply, || engine.set_live_source(source)) {
                            break;
                        }
                    }
                    Ok(Request::Evaluate {
                        press,
                        text,
                        mut notes,
                    }) => {
                        if engine.poll_builds() {
                            on_reload();
                        }
                        // A panic (Lua, evaluation) must not leave the key press without a reply.
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                engine.evaluate(&text)
                            }));
                        match outcome {
                            Ok((mut message, price)) => {
                                // A sentence says it all: what was not read does not matter.
                                if message.kind != SENTENCE {
                                    notes.append(&mut message.notes);
                                    message.notes = notes;
                                }
                                on_message(Evaluation {
                                    press,
                                    message,
                                    build: engine.build_id(),
                                    price,
                                });
                            }
                            Err(_) => {
                                on_message(Evaluation {
                                    press,
                                    message: Message::sentence(STOPPED),
                                    build: String::new(),
                                    price: None,
                                });
                                break;
                            }
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if engine.poll_builds() {
                            on_reload();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .context("creating the PoB2 engine thread")?;
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::{Mutex, MutexGuard, PoisonError};

    use poe2_assistant::pasted::{PastedKind, read_pasted};
    use poe2_market::{HttpResponse, MarketError, Transport};

    const CODE: &str =
        include_str!("../../poe2-build-io/tests/fixtures/witch-infernalist-lvl80.code.txt");
    const XML: &str =
        include_str!("../../poe2-build-io/tests/fixtures/witch-infernalist-lvl80.xml");
    const GAME: &str =
        include_str!("../../poe2-build-io/tests/fixtures/live-witch-infernalist.build");

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../poe2-build-io/tests/fixtures")
            .join(name)
    }

    fn config(live: LiveSource) -> EngineConfig {
        EngineConfig {
            pob_src: PathBuf::from("unused"),
            build: None,
            builds_dir: Some(PathBuf::from("no/such/folder")),
            live,
            attribute_choice: AttributeChoice::Auto,
            focus: Focus::Balanced,
            target: None,
        }
    }

    /// An engine on the real PoB2. There can be one at a time in the process: the tests wait for
    /// their turn, and each one waits for its engine to be gone.
    struct RealPob {
        requests: Option<Sender<Request>>,
        ended: mpsc::Receiver<()>,
        _turn: MutexGuard<'static, ()>,
    }

    impl RealPob {
        fn start(config: EngineConfig) -> Self {
            static TURN: Mutex<()> = Mutex::new(());
            let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
            let (alive, ended) = mpsc::channel::<()>();
            let config = EngineConfig {
                pob_src: PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set")),
                ..config
            };
            // The thread drops what it was given after the engine itself.
            let keep = move || drop(alive.clone());
            Self {
                requests: Some(spawn(config, |_| {}, keep).expect("spawn")),
                ended,
                _turn: turn,
            }
        }

        fn ask<T>(
            &self,
            make: impl FnOnce(Sender<Result<T, String>>) -> Request,
        ) -> Result<T, String> {
            let (reply, answer) = mpsc::channel();
            let requests = self.requests.as_ref().expect("running");
            requests.send(make(reply)).expect("engine alive");
            answer.recv().expect("answer")
        }

        fn sheet(&self) -> Result<CharacterSheet, String> {
            self.ask(Request::Sheet)
        }

        fn target(&self) -> Option<CharacterSheet> {
            self.ask(Request::TargetSheet).expect("target")
        }

        fn comparison(&self) -> Option<Comparison> {
            self.ask(Request::Compare).expect("comparison")
        }

        fn set_live(&self, source: LiveSource) -> Result<(), String> {
            self.ask(|reply| Request::SetLiveSource { source, reply })
        }

        fn set_target(&self, text: Option<&str>) -> Result<(), String> {
            let target = text.map(|text| TargetBuild {
                text: text.to_owned(),
                step: None,
            });
            self.ask(|reply| Request::SetTarget { target, reply })
        }
    }

    impl Drop for RealPob {
        fn drop(&mut self) {
            self.requests = None;
            let _ = self.ended.recv();
        }
    }

    /// Two sites that share the build of the fixtures.
    struct Sites;

    impl Transport for Sites {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            let known = [
                "https://pobb.in/abc/raw",
                "https://poe.ninja/poe2/pob/raw/1a2b3",
            ];
            assert!(known.contains(&url), "unexpected request: {url}");
            Ok(HttpResponse {
                status: 200,
                etag: None,
                body: CODE.to_owned(),
            })
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            self.get(url, None)
        }
    }

    /// Everything a player can paste, and the level of the character inside.
    fn every_form() -> Vec<(&'static str, String)> {
        let code_file = std::env::temp_dir().join(format!("poe2-code-{}.txt", std::process::id()));
        fs::write(&code_file, CODE).expect("write");
        let path = |name: &str| fixture(name).display().to_string();
        vec![
            ("a code", CODE.to_owned()),
            ("a code in a message", format!("My build: {CODE} enjoy")),
            ("an XML", XML.to_owned()),
            ("a pobb.in link", "https://pobb.in/abc".to_owned()),
            (
                "a poe.ninja link",
                "https://poe.ninja/poe2/pob/1a2b3".to_owned(),
            ),
            ("the content of a .build file", GAME.to_owned()),
            (
                "the path of a .build file",
                path("live-witch-infernalist.build"),
            ),
            (
                "the path of an .xml file",
                format!("\"{}\"", path("witch-infernalist-lvl80.xml")),
            ),
            (
                "the path of a file with a code",
                code_file.display().to_string(),
            ),
        ]
    }

    fn live_source(pasted: &str) -> LiveSource {
        let build = read_pasted(pasted, &Sites).expect("readable");
        match build.kind {
            PastedKind::File => LiveSource::File(PathBuf::from(build.source)),
            _ => LiveSource::Text(build.text),
        }
    }

    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn every_pasted_form_fills_either_slot_whichever_comes_first() {
        let engine = RealPob::start(config(LiveSource::Folder));
        // Written once: a file that changes is a character read again.
        let forms = every_form();
        let witch = |sheet: &CharacterSheet, form: &str| {
            assert_eq!(sheet.character.class_name, "Witch", "{form}");
            assert!(sheet.defences.life > 0.0, "{form}");
            assert!(sheet.items.len() > 10, "{form}");
            assert!(
                sheet.items.iter().any(|item| !item.mods.is_empty()),
                "{form}"
            );
        };

        // The target first: it can be looked at without any character.
        assert_eq!(engine.sheet(), Err("No character yet".to_owned()));
        for (form, pasted) in &forms {
            let build = read_pasted(pasted, &Sites).expect(form);
            engine.set_target(Some(&build.text)).expect(form);

            witch(&engine.target().expect(form), form);
            assert!(engine.comparison().is_none(), "{form}");
            assert_eq!(engine.sheet(), Err("No character yet".to_owned()), "{form}");
            let tree = engine.ask(Request::TargetTree).expect(form);
            assert!(!tree.shared.is_empty(), "{form}");
        }
        for (form, pasted) in &forms {
            engine.set_live(live_source(pasted)).expect(form);

            witch(&engine.sheet().expect(form), form);
            witch(&engine.target().expect(form), form);
            let comparison = engine.comparison().expect(form);
            assert!(comparison.tree.is_some(), "{form}");
        }

        // The character first, then the target.
        engine.set_target(None).expect("removed");
        assert!(engine.target().is_none() && engine.comparison().is_none());
        let live = engine.sheet().expect("the character stays");
        for (form, pasted) in &forms {
            let build = read_pasted(pasted, &Sites).expect(form);
            engine.set_target(Some(&build.text)).expect(form);

            witch(&engine.target().expect(form), form);
            assert_eq!(engine.sheet().as_ref(), Ok(&live), "{form}");
            assert!(engine.comparison().is_some(), "{form}");
        }

        // The same code on both sides: nothing to change.
        engine
            .set_live(LiveSource::Text(CODE.to_owned()))
            .expect("code");
        engine.set_target(Some(CODE)).expect("code");
        let same = engine.comparison().expect("both");
        for one in &same.gear {
            assert_eq!(
                one.status,
                poe2_assistant::compare::GearStatus::Same,
                "{}",
                one.slot
            );
        }
        assert!(same.stats.iter().all(|stat| stat.delta.abs() < 1e-6));
    }

    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn both_builds_come_back_at_startup_and_a_refused_one_changes_nothing() {
        let engine = RealPob::start(EngineConfig {
            target: Some(TargetBuild {
                text: CODE.to_owned(),
                step: None,
            }),
            ..config(LiveSource::Text(GAME.to_owned()))
        });
        let (live, target) = (
            engine.sheet().expect("live"),
            engine.target().expect("target"),
        );
        assert!(!live.conversion_warnings.is_empty());
        assert_eq!(target.character.level, 80);

        // PoB2 refuses it once it has begun to load it.
        let refused = r#"<PathOfBuilding2><Build/><Tree><Spec nodes="abc" classId="99"/></Tree></PathOfBuilding2>"#;
        for outcome in [
            engine.set_live(LiveSource::Text(refused.to_owned())),
            engine.set_target(Some(refused)),
            engine.set_live(LiveSource::File(PathBuf::from("no/such/live.build"))),
            engine.set_live(LiveSource::Folder),
        ] {
            let sentence = outcome.expect_err("refused");
            assert!(
                sentence.len() < 90 && !sentence.contains(": Error"),
                "{sentence}"
            );
        }
        assert_eq!(engine.sheet(), Ok(live));
        assert_eq!(engine.target(), Some(target));

        // What the target's item would change, slot by slot.
        let comparison = engine.comparison().expect("both");
        let slot = comparison
            .gear
            .iter()
            .find(|one| one.slot == "Body Armour" && one.target.is_some())
            .expect("a body armour in the target");
        let gain = engine
            .ask(|reply| Request::TargetGain {
                slot: slot.slot.clone(),
                reply,
            })
            .expect("gain");
        assert_eq!(gain.verdict.slot, "Body Armour");
        assert!(gain.verdict.gain.is_finite());
        let nothing = engine.ask(|reply| Request::TargetGain {
            slot: "Tail".to_owned(),
            reply,
        });
        assert!(nothing.is_err());
    }

    /// The fixture with a second step: the same character without its gear.
    fn two_steps() -> String {
        let spec_start = XML.find("\t\t<Spec ").expect("spec");
        let spec_end = XML.find("</Spec>").expect("spec") + "</Spec>".len();
        let spec = &XML[spec_start..spec_end];
        let naked = spec.replacen("<Spec ", "<Spec title=\"Levelling\" ", 1);
        XML.replacen(
            spec,
            &format!(
                "{}\n{naked}",
                spec.replacen("<Spec ", "<Spec title=\"Endgame\" ", 1)
            ),
            1,
        )
        .replacen(
            "<ItemSet id=\"1\" title=\"Default\"",
            "<ItemSet id=\"2\" title=\"Levelling\" weaponSet=\"1\"/>\n<ItemSet id=\"1\" title=\"Endgame\"",
            1,
        )
        .replacen(
            "<SkillSet id=\"1\">",
            "<SkillSet id=\"2\" title=\"Levelling\"/>\n<SkillSet id=\"1\" title=\"Endgame\">",
            1,
        )
        .replacen(
            "<ConfigSet id=\"1\">",
            "<ConfigSet id=\"2\" title=\"Levelling\"/>\n<ConfigSet id=\"1\" title=\"Endgame\">",
            1,
        )
    }

    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn the_player_can_look_at_another_step_of_the_target() {
        let engine = RealPob::start(config(LiveSource::Text(CODE.to_owned())));
        engine.set_target(Some(&two_steps())).expect("two steps");

        let end = engine.target().expect("target");
        assert_eq!(end.steps, ["Endgame", "Levelling"]);
        assert_eq!(end.step.as_deref(), Some("Endgame"));

        let show = |step: &str| {
            engine.ask(|reply| Request::SetTargetStep {
                step: step.to_owned(),
                reply,
            })
        };
        show("Levelling").expect("shown");
        let start = engine.target().expect("target");
        assert_eq!(start.step.as_deref(), Some("Levelling"));
        assert!(start.items.is_empty() && !end.items.is_empty());
        // The live character is untouched, and a step that does not exist is refused.
        assert!(!engine.sheet().expect("live").items.is_empty());
        assert!(show("Nowhere").is_err());
        assert_eq!(engine.target(), Some(start));
        show("Endgame").expect("shown");
        assert_eq!(engine.target().expect("target").items, end.items);
    }

    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn a_file_is_followed_and_its_attributes_follow_the_rule_and_the_target() {
        let builds_dir = std::env::temp_dir().join(format!("poe2-live-{}", std::process::id()));
        fs::create_dir_all(&builds_dir).expect("builds dir");
        fs::write(builds_dir.join("pob2-save.xml"), XML).expect("PoB2 save");
        let followed = builds_dir.join("followed.build");
        fs::write(&followed, GAME).expect("game file");
        let engine = RealPob::start(EngineConfig {
            builds_dir: Some(builds_dir.clone()),
            ..config(LiveSource::File(followed.clone()))
        });
        let name = |sheet: &CharacterSheet| sheet.build_file.as_ref().map(|f| f.name.clone());

        // 1. Started on the game file: its character, with the conversion notes.
        let first = engine.sheet().expect("sheet");
        assert_eq!(first.character.ascendancy.as_deref(), Some("Infernalist"));
        assert_eq!(first.items.len(), 14);
        assert!(!first.conversion_warnings.is_empty());
        assert_eq!(name(&first).as_deref(), Some("followed.build"));

        // The live tree alone: every allocated node shared, nothing to change.
        let tree = engine.ask(Request::LiveTree).expect("live tree");
        // The allocated set includes the free start nodes, so it is at least the points
        // PoB2 counted, and every one of its nodes is drawn.
        assert!(
            tree.shared.len() as u32 >= tree.points_live + tree.ascendancy_points_live,
            "{} shared for {} + {} points",
            tree.shared.len(),
            tree.points_live,
            tree.ascendancy_points_live
        );
        let drawn: std::collections::HashSet<u32> = tree.nodes.iter().map(|n| n.id).collect();
        assert!(tree.shared.iter().all(|id| drawn.contains(id)));
        assert!(tree.to_allocate.is_empty() && tree.to_refund.is_empty());
        assert!(!tree.nodes.is_empty());

        // 2. A file that exists but is not a build is refused: nothing is committed.
        let broken = builds_dir.join("broken.build");
        fs::write(&broken, "not a build").expect("write");
        let refused = engine.set_live(LiveSource::File(broken));
        assert_eq!(refused, Err(Refusal::NotABuildFile.to_string()));
        assert_eq!(engine.sheet().expect("sheet").items.len(), 14);

        // The attribute rule: the game's file does not say which attribute its attribute
        // passives give. Automatic = class primary (Intelligence for a Witch).
        assert_eq!(
            (first.attributes.strength, first.attributes.intelligence),
            (41.0, 145.0)
        );
        let set_choice = |choice| engine.ask(|reply| Request::SetAttributeChoice { choice, reply });
        set_choice(AttributeChoice::Fixed(Attribute::Strength)).expect("strength");
        assert_eq!(engine.sheet().expect("sheet").attributes.strength, 146.0);
        set_choice(AttributeChoice::Auto).expect("auto");
        assert_eq!(engine.sheet().expect("sheet").attributes.strength, 41.0);

        // Setting a target recomputes the live character with its attribute choices where
        // the two builds share a node: the live character still loads and still says so.
        engine.set_target(Some(XML)).expect("target set");
        let with_target = engine.sheet().expect("sheet");
        assert_eq!(with_target.items.len(), 14);
        assert!(
            with_target
                .conversion_warnings
                .iter()
                .any(|line| line.contains("10 str / 2 dex / 9 int")),
            "{:?}",
            with_target.conversion_warnings
        );

        // 3. The file changes, then breaks: the last good character stays, and it is said.
        fs::write(&followed, XML).expect("another build");
        assert_eq!(engine.sheet().expect("sheet").character.level, 80);
        fs::write(&followed, "{ \"name\": 3").expect("damaged");
        let stale = engine.sheet().expect("sheet");
        assert_eq!(stale.character.level, 80);
        assert_eq!(stale.stale_warning, Some(Refusal::BadGameFile.to_string()));

        // 4. The last save of PoB2: no conversion notes, no warning left.
        engine.set_live(LiveSource::Folder).expect("the folder");
        let saved = engine.sheet().expect("sheet");
        assert_eq!(saved.character.level, 80);
        assert!(saved.conversion_warnings.is_empty() && saved.stale_warning.is_none());
        assert_eq!(name(&saved).as_deref(), Some("pob2-save.xml"));

        // 5. The folder goes away, then comes back: said, then no longer.
        let moved = builds_dir.with_extension("moved");
        fs::rename(&builds_dir, &moved).expect("folder away");
        let stale = engine.sheet().expect("the character stays");
        assert_eq!(stale.stale_warning, Some(Refusal::LostFolder.to_string()));
        fs::rename(&moved, &builds_dir).expect("folder back");
        assert_eq!(engine.sheet().expect("sheet").stale_warning, None);
        drop(engine);
        fs::remove_dir_all(&builds_dir).expect("cleanup");
    }

    #[test]
    fn a_followed_file_that_is_gone_is_said_not_silently_dropped() {
        let file = LiveSource::File(PathBuf::from("no/such/live.build"));
        let requests = spawn(config(file), |_| {}, || {}).expect("spawn");
        let (reply, answer) = mpsc::channel();

        requests.send(Request::Sheet(reply)).expect("engine alive");
        let error = answer.recv().expect("answer").expect_err("no sheet");

        assert_eq!(error, Refusal::LostFile.to_string());
    }

    #[test]
    fn without_path_of_building_each_slot_says_so() {
        let config = EngineConfig {
            target: Some(TargetBuild {
                text: CODE.to_owned(),
                step: None,
            }),
            ..config(LiveSource::Text(CODE.to_owned()))
        };
        let requests = spawn(config, |_| {}, || {}).expect("spawn");
        let (reply, live) = mpsc::channel();
        requests.send(Request::Sheet(reply)).expect("engine alive");
        let (reply, target) = mpsc::channel();
        requests
            .send(Request::TargetSheet(reply))
            .expect("engine alive");

        let missing = Refusal::NoPathOfBuilding.to_string();
        assert_eq!(live.recv().expect("answer"), Err(missing.clone()));
        assert_eq!(target.recv().expect("answer"), Err(missing));
    }

    #[test]
    fn only_the_resistances_that_change_are_told() {
        let now = Resistances {
            fire: 75.0,
            cold: 12.6,
            lightning: 40.0,
            chaos: -20.0,
        };
        let then = Resistances {
            cold: 40.0,
            lightning: 40.4,
            chaos: -31.0,
            ..now
        };

        let changes = resistance_changes(&now, &then);

        let told: Vec<_> = changes
            .iter()
            .map(|change| (change.element, change.before, change.after))
            .collect();
        assert_eq!(told, [("Cold", 13.0, 40.0), ("Chaos", -20.0, -31.0)]);
    }

    #[test]
    fn a_currency_is_priced_even_without_a_build() {
        let (results, received) = mpsc::channel();
        let requests = spawn(
            config(LiveSource::Folder),
            move |evaluation| results.send(evaluation).expect("test alive"),
            || {},
        )
        .expect("spawn");
        let evaluate = |press: u64, text: &str| {
            requests
                .send(Request::Evaluate {
                    press,
                    text: text.to_owned(),
                    notes: Vec::new(),
                })
                .expect("engine alive");
            received.recv().expect("evaluation")
        };

        let orb = evaluate(7, "Rarity: Currency\nChaos Orb\n--------\nStack Size: 3/20");
        assert_eq!(orb.press, 7);
        assert_eq!(orb.message.title, "Chaos Orb");
        assert!(
            matches!(&orb.price, Some(PriceJob::Reference(h, Some(3))) if h.name == "Chaos Orb"),
            "{orb:?}"
        );

        let rare = evaluate(8, "Rarity: Rare\nDoom Loop\nSapphire Ring");
        assert!(
            rare.message.notes[0].text.starts_with("No verdict"),
            "{rare:?}"
        );
        assert!(rare.price.is_none());

        let nonsense = evaluate(9, "hello");
        assert_eq!(nonsense.message.kind, SENTENCE);
    }

    #[test]
    fn what_could_not_be_read_in_the_players_language_is_said() {
        let read = poe2_lang::Reading {
            unread: vec!["unknown line 5".to_owned()],
            same_name: vec!["Warden Bow".to_owned(), "Protector Bow".to_owned()],
            ..Default::default()
        };
        let notes = reading_notes(&read);
        assert_eq!(notes.len(), 2);
        assert!(notes[0].text.contains("1 (unknown line 5)"));
        assert!(notes[1].text.contains("Warden Bow, but Protector Bow"));
        assert!(reading_notes(&poe2_lang::Reading::default()).is_empty());
    }

    #[test]
    fn without_a_character_nothing_is_shown_nor_compared() {
        let requests = spawn(config(LiveSource::Folder), |_| {}, || {}).expect("spawn");
        let (reply, tree) = mpsc::channel();
        requests
            .send(Request::LiveTree(reply))
            .expect("engine alive");
        let (reply, target) = mpsc::channel();
        requests
            .send(Request::TargetSheet(reply))
            .expect("engine alive");
        let (reply, comparison) = mpsc::channel();
        requests
            .send(Request::Compare(reply))
            .expect("engine alive");

        assert_eq!(
            tree.recv().expect("answer"),
            Err(Refusal::NoCharacter.to_string())
        );
        assert_eq!(target.recv().expect("answer"), Ok(None));
        assert_eq!(comparison.recv().expect("answer"), Ok(None));
    }

    #[test]
    fn build_file_info_gives_the_file_name_and_a_modification_time() {
        let path = std::env::temp_dir().join(format!("poe2-desktop-{}.xml", std::process::id()));
        fs::write(&path, "<PathOfBuilding2/>").expect("write temp file");

        let info = build_file_info(&path);
        fs::remove_file(&path).expect("remove temp file");

        let (name, modified) = info.expect("file info");
        assert!(
            name.starts_with("poe2-desktop-") && name.ends_with(".xml"),
            "{name}"
        );
        assert!(modified > 1_600_000_000, "{modified}");
    }

    #[test]
    fn a_failed_reload_marks_the_sheet_as_stale_with_the_reason() {
        let error = anyhow::Error::new(Refusal::CutCode).context("Witch.xml");

        let stale = annotate_sheet(CharacterSheet::default(), None, Some(&error));
        let fresh = annotate_sheet(CharacterSheet::default(), None, None);

        assert_eq!(stale.stale_warning, Some(Refusal::CutCode.to_string()));
        assert_eq!(fresh.stale_warning, None);
    }

    #[test]
    fn the_sheet_carries_the_build_file_name_and_time() {
        let file = ("Witch.xml".to_owned(), 1_700_000_000);

        let sheet = annotate_sheet(CharacterSheet::default(), Some(&file), None);

        let found = sheet.build_file.expect("build file");
        assert_eq!(
            (found.name.as_str(), found.modified_unix),
            ("Witch.xml", 1_700_000_000)
        );
    }

    #[test]
    fn a_panicking_request_answers_with_a_crash_error_and_stops_the_engine() {
        let (reply, answers) = mpsc::channel::<Result<u8, String>>();

        let keep_going = answer_or_stop(Ok(Ok(7)), &reply);
        let stopped = answer_or_stop(Err(Box::new("boom")), &reply);

        assert!(keep_going && !stopped);
        assert_eq!(answers.recv(), Ok(Ok(7)));
        assert!(
            answers
                .recv()
                .expect("answer")
                .expect_err("crash")
                .contains("crashed")
        );
    }

    #[test]
    fn build_file_info_is_none_for_a_missing_file() {
        assert_eq!(build_file_info(Path::new("does/not/exist.xml")), None);
    }

    fn alerts(messages: &[&str]) -> Vec<poe2_advisor::Alert> {
        messages
            .iter()
            .map(|message| poe2_advisor::Alert {
                severity: poe2_advisor::Severity::Critical,
                message: (*message).to_owned(),
            })
            .collect()
    }

    fn comparison(new: &[&str], resolved: &[&str]) -> ItemComparison {
        ItemComparison {
            verdict: Verdict::Downgrade,
            gain: -0.3,
            damage_delta: 50.0,
            defence_delta: -10.0,
            new_alerts: alerts(new),
            resolved_alerts: alerts(resolved),
        }
    }

    #[test]
    fn notes_keep_the_first_sentence_and_put_the_warning_first() {
        let notes = notes(
            &comparison(
                &["Spirit over-reserved by 5: remove an aura. Or two."],
                &["Missing 3 Strength (7 of 10 required): a gem cannot be used."],
            ),
            &UNCHANGED,
            Some("Build not reloaded".to_owned()),
        );

        assert_eq!(notes[0], Note::new("warn", "Build not reloaded"));
        assert_eq!(
            notes[1],
            Note::new("bad", "Spirit over-reserved by 5: remove an aura")
        );
        assert_eq!(notes[2].kind, "good");
    }

    const CAPPED: Resistances = Resistances {
        fire: 75.0,
        cold: 75.0,
        lightning: 75.0,
        chaos: 10.0,
    };
    const UNCHANGED: [Resistances; 2] = [CAPPED, CAPPED];

    #[test]
    fn a_resistance_is_said_once_with_its_change() {
        let before = Resistances {
            cold: 50.0,
            lightning: 60.0,
            ..CAPPED
        };
        let after = Resistances {
            fire: 61.0,
            cold: 70.0,
            lightning: 60.2,
            chaos: 30.0,
        };
        // The advisor names the same resistance twice: as it was, and as it is.
        let alerts = comparison(
            &[
                "Fire Resistance at 61%: 14% short of the 75% cap. Add some.",
                "Cold Resistance at 70%: 5% short of the 75% cap. Add some.",
            ],
            &["Cold Resistance at 50%: 25% short of the 75% cap. Add some."],
        );

        assert_eq!(
            notes(&alerts, &[before, after], None),
            [
                Note::new("bad", "Fire Resistance: 61% (-14%)"),
                Note::new("good", "Cold Resistance: 70% (+20%)"),
            ],
            "neither the same number again nor a chaos resistance above zero"
        );

        let [before, after] = [-20.0, -0.4].map(|chaos| Resistances { chaos, ..CAPPED });
        assert_eq!(
            resistance_notes(&[before, after]),
            [Note::new("good", "Chaos Resistance: 0% (+20%)")]
        );
    }

    #[test]
    fn too_many_notes_are_counted_not_hidden() {
        let notes = notes(
            &comparison(&["a", "b", "c", "d", "e"], &[]),
            &UNCHANGED,
            None,
        );

        assert_eq!(notes.len(), MAX_NOTES + 1);
        assert_eq!(notes[MAX_NOTES], Note::new("muted", "and 2 more"));
    }

    #[test]
    fn a_change_is_a_percentage_of_the_current_value_when_there_is_one() {
        assert_eq!(percent_of(50.0, 200.0), Some(25.0));
        assert_eq!(percent_of(50.0, 0.0), None);
    }
}
