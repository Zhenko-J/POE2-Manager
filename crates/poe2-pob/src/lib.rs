//! Bridge to Path of Building 2 (PoB2) running headless.
//!
//! PoB2 (Lua, MIT licence) is the **only source of truth for stats**
//! (ADR-0001): this crate embeds it through LuaJIT (`mlua`), loads its
//! `HeadlessWrapper.lua` and exposes a few typed operations. No game
//! formula is reimplemented here.
//!
//! # Constraints to know
//!
//! - PoB2 resolves its files **relative to the current directory**: starting
//!   a [`PobEngine`] changes the process working directory, and only one
//!   engine can exist at a time ([`PobError::AlreadyStarted`]).
//! - The engine is not `Send`: keep it on the thread that created it.
//! - Status: equal to the PoB2 interface on three saved builds, damage included (see
//!   `docs/research/2026-12-22-damage-validation.md`).
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//! use poe2_pob::PobEngine;
//!
//! # fn main() -> Result<(), poe2_pob::PobError> {
//! let engine = PobEngine::start(Path::new("C:/dev/pob2/src"))?;
//! engine.new_build()?;
//! let stats = engine.stats()?;
//! println!("life: {}", stats.life);
//! # Ok(())
//! # }
//! ```

use std::{
    collections::BTreeMap,
    env, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use mlua::{Lua, Table};
use poe2_model::{
    Attributes, BuildSteps, CharacterInfo, CraftItem, EquippedItem, PassiveTree, Resistances,
    SkillGroup, SlotUpgrades, Stats, TradeItem,
};

mod character;
mod craft;
mod game_build;
mod trade;
mod tree;
mod uniques;
mod upgrade;

pub use uniques::{UNIQUE_SLOTS, UniqueItem, read_uniques, split_uniques, uniques_on};

/// Script run before `HeadlessWrapper.lua` (LuaJIT adaptations).
const PRELUDE: &str = include_str!("prelude.lua");
/// Stands for [`WRAPPER_FILE`] in the folder of an installed PoB2, which does not have it.
const HEADLESS: &str = include_str!("headless.lua");
/// Script run after `HeadlessWrapper.lua` (functions called from Rust).
const HELPERS: &str = include_str!("helpers.lua");
/// Crafting functions; uses `helpers.lua`.
const CRAFT: &str = include_str!("craft.lua");
/// File whose presence identifies the PoB2 `src` folder.
const WRAPPER_FILE: &str = "HeadlessWrapper.lua";

/// True as long as a [`PobEngine`] exists in the process.
static ENGINE_ALIVE: AtomicBool = AtomicBool::new(false);

/// Errors of the PoB2 bridge.
#[derive(Debug, thiserror::Error)]
pub enum PobError {
    /// The given folder is not the PoB2 `src` folder.
    #[error("Path of Building 2 was not found in {0}")]
    NotPobSource(PathBuf),
    /// An engine already exists in this process.
    #[error(
        "a PoB2 engine is already started in this process: PoB2 works in the \
         current folder, only one engine at a time"
    )]
    AlreadyStarted,
    /// PoB2 stopped during its initialisation.
    #[error("PoB2 did not start. Last lines of its output:\n{0}")]
    StartupFailed(String),
    /// The given path cannot be made absolute.
    #[error("invalid path {path}: {source}")]
    InvalidPath {
        /// Path given.
        path: PathBuf,
        /// System cause.
        source: io::Error,
    },
    /// The process working directory could not be read or changed.
    #[error("cannot read or change the working directory ({path}): {source}")]
    ChangeDir {
        /// Target folder.
        path: PathBuf,
        /// System cause.
        source: io::Error,
    },
    /// Error raised by Lua or by PoB2 (internal defect or incompatible version).
    #[error("error in PoB2: {0}")]
    Lua(#[from] mlua::Error),
    /// PoB2 refused the build (invalid XML, `PathOfBuilding2` root missing…).
    #[error("PoB2 refused the build: {0}")]
    BuildRejected(String),
    /// This item cannot be worked on; the message says why.
    #[error("{0}")]
    ItemRejected(String),
    /// After a refusal, PoB2 could not return to a sound state.
    #[error(
        "PoB2 is in an undetermined state after a refused load ({0}): \
         abandon this engine and restart the program"
    )]
    EngineCorrupted(String),
    /// Unknown uniques slot.
    #[error("unknown slot \"{0}\": possible values {slots}", slots = UNIQUE_SLOTS.join(", "))]
    UnknownSlot(String),
    /// Unreadable PoB2 uniques file.
    #[error("cannot read {path}: {source}")]
    ReadUniques {
        /// Target file.
        path: PathBuf,
        /// System cause.
        source: io::Error,
    },
    /// No build is loaded: call `new_build` or `load_build_xml` first.
    #[error("no build loaded in PoB2: call new_build or load_build_xml first")]
    NoBuild,
    /// No slot of the build can receive the item.
    #[error("no compatible slot in the build (tree jewel sockets are not supported)")]
    NoCompatibleSlot,
    /// An expected statistic is missing from the PoB2 output.
    #[error("statistic \"{0}\" missing from the PoB2 output (incompatible PoB2 version?)")]
    MissingStat(&'static str),
}

/// Markers that `helpers.lua` puts at the head of the errors it raises, so that
/// Rust can tell a build refusal from an internal PoB2 defect.
const MARK_REJECTED: &str = "POE2_REJECTED:";
const MARK_CORRUPTED: &str = "POE2_CORRUPTED:";
const MARK_ITEM: &str = "POE2_ITEM:";
const MARK_NO_BUILD: &str = "POE2_NOBUILD:";

/// Exclusive right to have an engine in the process, and memory of the
/// original working directory.
///
/// Released (flag + working directory) when dropped. Intended order:
/// in [`PobEngine`] it is declared **after** the Lua state, so dropped
/// after it — the flag is only released once Lua is closed (PoB2's
/// `__gc` finalisers still run in the PoB2 folder).
struct ProcessSlot {
    previous_dir: PathBuf,
}

impl ProcessSlot {
    /// Takes the right; fails if an engine already exists.
    fn acquire() -> Result<Self, PobError> {
        let previous_dir = env::current_dir().map_err(|source| PobError::ChangeDir {
            path: PathBuf::from("."),
            source,
        })?;
        if ENGINE_ALIVE.swap(true, Ordering::SeqCst) {
            return Err(PobError::AlreadyStarted);
        }
        Ok(Self { previous_dir })
    }
}

impl Drop for ProcessSlot {
    fn drop(&mut self) {
        // A `Drop` cannot propagate an error: the failure is reported on
        // stderr rather than swallowed (the original folder may have been deleted).
        if let Err(error) = env::set_current_dir(&self.previous_dir) {
            eprintln!(
                "poe2-pob: working directory {} not restored: {error}",
                self.previous_dir.display()
            );
        }
        ENGINE_ALIVE.store(false, Ordering::SeqCst);
    }
}

/// The folder of PoB2's Lua files in `folder`: the folder of an installed PoB2, the `src` folder of
/// its sources, or the folder of its sources. `None`: PoB2 is not there.
#[must_use]
pub fn find_pob(folder: &Path) -> Option<PathBuf> {
    [folder.to_path_buf(), folder.join("src")]
        .into_iter()
        .find(|place| {
            let installed = place.join("Launch.lua").is_file() && place.join("Modules").is_dir();
            installed || place.join(WRAPPER_FILE).is_file()
        })
}

/// Running PoB2 instance.
///
/// See the module documentation for the constraints (a single engine,
/// working directory, not `Send`). On drop, the process working
/// directory is restored.
pub struct PobEngine {
    // The field order fixes the drop order: Lua first, then the
    // exclusivity right (see `ProcessSlot`).
    lua: Lua,
    _slot: ProcessSlot,
}

impl PobEngine {
    /// Starts PoB2 from its `src` folder and leaves it ready to load a build.
    ///
    /// Changes the process working directory; it is restored when the engine
    /// is dropped, including if startup fails.
    ///
    /// # Errors
    ///
    /// - [`PobError::InvalidPath`] if `pob_src` cannot be made absolute;
    /// - [`PobError::NotPobSource`] if [`find_pob`] does not recognise `pob_src`;
    /// - [`PobError::AlreadyStarted`] if an engine already exists;
    /// - [`PobError::ChangeDir`] if the working directory is unreadable or inaccessible;
    /// - [`PobError::StartupFailed`] if PoB2 stops during its initialisation;
    /// - [`PobError::Lua`] for any other Lua error.
    pub fn start(pob_src: &Path) -> Result<Self, PobError> {
        let src = std::path::absolute(pob_src).map_err(|source| PobError::InvalidPath {
            path: pob_src.to_path_buf(),
            source,
        })?;
        let Some(src) = find_pob(&src) else {
            return Err(PobError::NotPobSource(src));
        };
        // The right is taken before any state is created: if a panic or
        // error follows, its drop releases the flag and the folder.
        let slot = ProcessSlot::acquire()?;
        // SAFETY: PoB2 requires the `jit` library and the loading of C
        // modules, which `Lua::new()` refuses. The Lua code run is PoB2's
        // (folder chosen by the user), never a remote input.
        #[allow(unsafe_code)]
        let lua = unsafe { Lua::unsafe_new() };
        let engine = Self { lua, _slot: slot };
        engine.boot(&src)?;
        Ok(engine)
    }

    fn boot(&self, src: &Path) -> Result<(), PobError> {
        env::set_current_dir(src).map_err(|source| PobError::ChangeDir {
            path: src.to_path_buf(),
            source,
        })?;
        self.lua.load(PRELUDE).set_name("prelude.lua").exec()?;
        if src.join(WRAPPER_FILE).is_file() {
            self.lua
                .load(format!("dofile(\"{WRAPPER_FILE}\")"))
                .exec()?;
        } else {
            self.lua.load(HEADLESS).set_name("headless.lua").exec()?;
        }
        // If initialisation fails, the wrapper stops without defining `build`.
        let build_defined: bool = self.lua.load("return type(build) == 'table'").eval()?;
        if !build_defined {
            let log: String = self
                .lua
                .load("return table.concat(__poe2_log, '\\n')")
                .eval()?;
            return Err(PobError::StartupFailed(log));
        }
        self.lua.load(HELPERS).set_name("helpers.lua").exec()?;
        self.lua.load(CRAFT).set_name("craft.lua").exec()?;
        Ok(())
    }

    /// Replaces the current build with an empty character.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 fails.
    pub fn new_build(&self) -> Result<(), PobError> {
        self.lua.load("newBuild()").exec()?;
        Ok(())
    }

    /// Loads a build in PoB2's XML format.
    ///
    /// # Errors
    ///
    /// - [`PobError::BuildRejected`] if PoB2 refuses the XML (PoB2's message included);
    /// - [`PobError::EngineCorrupted`] if, after the refusal, PoB2 could not return
    ///   to a sound state: this engine must no longer be used;
    /// - [`PobError::Lua`] for an internal PoB2 defect (stack trace kept).
    pub fn load_build_xml(&self, xml: &str, name: &str) -> Result<(), PobError> {
        let load: mlua::Function = self.lua.globals().get("poe2_load_xml")?;
        load.call::<()>((xml, name)).map_err(classify)
    }

    /// Equips an item described by its raw text (the game's clipboard format).
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 does not recognise the item or if no slot of the
    /// build can receive it.
    ///
    /// Returns the name of the slot used ("Ring 1"…): the caller must show it,
    /// because for double slots the verdict depends on this choice.
    pub fn equip_item(&self, raw_item: &str) -> Result<String, PobError> {
        let equip: mlua::Function = self.lua.globals().get("poe2_equip_item")?;
        let (slot, _borrowed): (String, bool) = equip.call((raw_item, None::<&str>))?;
        Ok(slot)
    }

    /// Equips an item in the `slot` slot (replacing its item). Returns whether it was given
    /// the runes or the anoint of the item it replaces, having none itself.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 does not recognise the item, or if the slot is unknown
    /// or incompatible (see [`PobEngine::item_slots`]).
    pub fn equip_item_in(&self, raw_item: &str, slot: &str) -> Result<bool, PobError> {
        let equip: mlua::Function = self.lua.globals().get("poe2_equip_item")?;
        let (_slot, borrowed): (String, bool) = equip.call((raw_item, Some(slot)))?;
        Ok(borrowed)
    }

    /// Switches a flask or charm slot on when the build has it off: PoB2 counts neither
    /// what is worn there nor what is tried there otherwise. Returns whether it was off.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 fails to compute the build again.
    pub fn switch_on(&self, slot: &str) -> Result<bool, PobError> {
        let switch: mlua::Function = self.lua.globals().get("poe2_switch_on")?;
        Ok(switch.call(slot)?)
    }

    /// Slots of the build that can receive the item (excluding tree sockets,
    /// inactive slots and slots of a non-active weapon set). Empty: no slot.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 does not recognise the item.
    pub fn item_slots(&self, raw_item: &str) -> Result<Vec<String>, PobError> {
        let slots: mlua::Function = self.lua.globals().get("poe2_item_slots")?;
        Ok(slots.call::<Vec<String>>(raw_item)?)
    }

    /// The item in the trade site's terms (category, stat ids, totals), read from PoB2's
    /// own trade data. Nothing is sent and the build is not touched.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 does not recognise the item.
    pub fn trade_item(&self, raw_item: &str) -> Result<TradeItem, PobError> {
        let describe: mlua::Function = self.lua.globals().get("poe2_trade_item")?;
        let table: Table = describe.call(raw_item).map_err(classify)?;
        trade::trade_item_from_table(&table)
    }

    /// What would improve `slot` most: the mods with their effect, a weighted trade search
    /// and an example item, all from PoB2's own trade query generator. Nothing is sent and
    /// the build is not touched. `damage` and `survival` weigh the two goals.
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if the slot does not exist or PoB2 cannot search items for it.
    pub fn slot_upgrades(
        &self,
        slot: &str,
        damage: f64,
        survival: f64,
    ) -> Result<SlotUpgrades, PobError> {
        let search: mlua::Function = self.lua.globals().get("poe2_slot_upgrades")?;
        let table: Table = search.call((slot, damage, survival)).map_err(classify)?;
        upgrade::slot_upgrades_from_table(&table)
    }

    /// What crafting can do for `raw_item`, tried in `slot`: its affixes, those that can
    /// still come and what each would bring. The build is not changed.
    ///
    /// # Errors
    ///
    /// - [`PobError::ItemRejected`] for an item that is never crafted (unique, currency) or
    ///   not identified;
    /// - [`PobError::Lua`] on an unknown slot or an internal PoB2 error.
    pub fn craft_item(&self, raw_item: &str, slot: &str) -> Result<CraftItem, PobError> {
        self.craft(raw_item, slot, false)
    }

    /// The same, with every tier of every affix the base can roll ([`CraftItem::rolls`]).
    ///
    /// # Errors
    ///
    /// Those of [`PobEngine::craft_item`].
    pub fn craft_item_with_rolls(&self, raw_item: &str, slot: &str) -> Result<CraftItem, PobError> {
        self.craft(raw_item, slot, true)
    }

    fn craft(&self, raw_item: &str, slot: &str, every_tier: bool) -> Result<CraftItem, PobError> {
        let read: mlua::Function = self.lua.globals().get("poe2_craft")?;
        let table: Table = read.call((raw_item, slot, every_tier)).map_err(classify)?;
        craft::craft_item_from_table(&table)
    }

    /// Stats of the `xml` build **with** `raw_item` equipped: loads the build, equips
    /// the item, reads the stats. Each call starts from the original build, so the
    /// evaluations are independent of each other.
    ///
    /// # Errors
    ///
    /// Those of [`PobEngine::load_build_xml`], [`PobEngine::equip_item`] and
    /// [`PobEngine::stats`].
    pub fn stats_with_item(
        &self,
        xml: &str,
        name: &str,
        raw_item: &str,
    ) -> Result<Stats, PobError> {
        self.load_build_xml(xml, name)?;
        self.equip_item(raw_item)?;
        self.stats()
    }

    /// Serialises the current build in PoB2's XML format (no file written).
    ///
    /// # Errors
    ///
    /// [`PobError::Lua`] if PoB2 cannot serialise the build.
    pub fn export_build_xml(&self) -> Result<String, PobError> {
        let export: mlua::Function = self.lua.globals().get("poe2_export_xml")?;
        Ok(export.call(())?)
    }

    /// All the **numeric** PoB2 outputs for the current build, by name
    /// (`Life`, `FireResistOverCap`, `TotalEHP`…). The names are PoB2's and
    /// may change from one version to another.
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::Lua`] if PoB2 fails.
    pub fn output_numbers(&self) -> Result<BTreeMap<String, f64>, PobError> {
        let get_output: mlua::Function = self.lua.globals().get("poe2_main_output")?;
        let out: Table = get_output.call(()).map_err(classify)?;
        let mut numbers = BTreeMap::new();
        for pair in out.pairs::<mlua::Value, mlua::Value>() {
            if let (mlua::Value::String(key), value) = pair? {
                let number = match value {
                    mlua::Value::Number(n) => n,
                    mlua::Value::Integer(i) => i as f64,
                    _ => continue,
                };
                numbers.insert(key.to_str()?.to_string(), number);
            }
        }
        Ok(numbers)
    }

    /// Statistics computed by PoB2 for the current build.
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::MissingStat`] if PoB2 does not provide an expected statistic;
    /// - [`PobError::Lua`] if PoB2 fails.
    pub fn stats(&self) -> Result<Stats, PobError> {
        let get_output: mlua::Function = self.lua.globals().get("poe2_main_output")?;
        let out: Table = get_output.call(()).map_err(classify)?;
        let stat = |key: &'static str| -> Result<f64, PobError> {
            out.get::<Option<f64>>(key)?
                .ok_or(PobError::MissingStat(key))
        };
        // A missing requirement key means "no requirement" for PoB2.
        let optional = |key: &str| -> Result<f64, PobError> {
            Ok(out.get::<Option<f64>>(key)?.unwrap_or(0.0))
        };
        // PoB2 keeps the minions' damage apart (`output.Minion`, absent without minions).
        // A minion build deals nothing itself: reading the player alone would show 0.
        let minion_dps = match out.get::<Option<Table>>("Minion")? {
            Some(minion) => minion.get::<Option<f64>>("CombinedDPS")?.unwrap_or(0.0),
            None => 0.0,
        };
        Ok(Stats {
            life: stat("Life")?,
            energy_shield: stat("EnergyShield")?,
            mana: stat("Mana")?,
            spirit: stat("Spirit")?,
            spirit_unreserved: stat("SpiritUnreserved")?,
            attributes: Attributes {
                strength: stat("Str")?,
                dexterity: stat("Dex")?,
                intelligence: stat("Int")?,
            },
            required_attributes: Attributes {
                strength: optional("ReqStr")?,
                dexterity: optional("ReqDex")?,
                intelligence: optional("ReqInt")?,
            },
            resistances: Resistances {
                fire: stat("FireResist")?,
                cold: stat("ColdResist")?,
                lightning: stat("LightningResist")?,
                chaos: stat("ChaosResist")?,
            },
            total_ehp: stat("TotalEHP")?,
            combined_dps: stat("CombinedDPS")? + minion_dps,
        })
    }

    /// Class, ascendancy, level and main skill of the loaded build.
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::Lua`] if PoB2 fails or returns an unexpected shape.
    pub fn character(&self) -> Result<CharacterInfo, PobError> {
        let table = self.call_reader("poe2_character")?;
        character::character_from_table(&table)
    }

    /// Items worn in the active item set (tree jewel sockets, empty slots and
    /// slots of the inactive weapon set are skipped).
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::Lua`] if PoB2 fails or returns an unexpected shape.
    pub fn equipped_items(&self) -> Result<Vec<EquippedItem>, PobError> {
        let table = self.call_reader("poe2_equipped_items")?;
        character::items_from_table(&table)
    }

    /// The steps the author of the build prepared (`PoB2`'s loadouts) and the one it is on.
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::Lua`] if PoB2 fails or returns an unexpected shape.
    pub fn steps(&self) -> Result<BuildSteps, PobError> {
        let table = self.call_reader("poe2_steps")?;
        character::steps_from_table(&table)
    }

    /// Puts the loaded build on the step called `name` (one of [`PobEngine::steps`]).
    ///
    /// # Errors
    ///
    /// - [`PobError::BuildRejected`] if the build has no such step;
    /// - [`PobError::Lua`] if PoB2 fails.
    pub fn show_step(&self, name: &str) -> Result<(), PobError> {
        let show: mlua::Function = self.lua.globals().get("poe2_show_step")?;
        show.call::<()>(name).map_err(classify)
    }

    /// Socket groups of the active skill set, with their gems.
    ///
    /// # Errors
    ///
    /// - [`PobError::NoBuild`] if no build is loaded;
    /// - [`PobError::Lua`] if PoB2 fails or returns an unexpected shape.
    pub fn skill_groups(&self) -> Result<Vec<SkillGroup>, PobError> {
        let table = self.call_reader("poe2_skill_groups")?;
        character::groups_from_table(&table)
    }

    /// Calls a no-argument helper of `helpers.lua` that returns a table.
    /// The passive tree of the loaded build's active spec: version, allocated node ids,
    /// points spent, and every node PoB2 draws for it (name, kind, position, links).
    ///
    /// # Errors
    ///
    /// [`PobError::NoBuild`] before a build is loaded; [`PobError::Lua`] if PoB2's tree
    /// data has an unexpected shape.
    pub fn passive_tree(&self) -> Result<PassiveTree, PobError> {
        let table = self.call_reader("poe2_passive_tree")?;
        tree::tree_from_table(&table)
    }

    fn call_reader(&self, name: &str) -> Result<Table, PobError> {
        let function: mlua::Function = self.lua.globals().get(name)?;
        function.call(()).map_err(classify)
    }
}

/// Translates a Lua error into a typed error thanks to the `helpers.lua` markers.
///
/// An error without a marker is an internal PoB2 defect: it stays
/// [`PobError::Lua`], stack trace included, to ease diagnosis.
fn classify(error: mlua::Error) -> PobError {
    let mlua::Error::RuntimeError(message) = &error else {
        return PobError::Lua(error);
    };
    // mlua adds a Lua stack trace after the message raised by `error(msg, 0)`.
    let head = message
        .split("\nstack traceback")
        .next()
        .unwrap_or_default()
        .trim();
    if let Some(text) = head.strip_prefix(MARK_REJECTED) {
        PobError::BuildRejected(text.trim().to_owned())
    } else if let Some(text) = head.strip_prefix(MARK_CORRUPTED) {
        PobError::EngineCorrupted(text.trim().to_owned())
    } else if let Some(text) = head.strip_prefix(MARK_ITEM) {
        PobError::ItemRejected(text.trim().to_owned())
    } else if head.starts_with(MARK_NO_BUILD) {
        PobError::NoBuild
    } else {
        PobError::Lua(error)
    }
}
