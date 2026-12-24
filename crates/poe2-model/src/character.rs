//! Character page data: who the character is, what they wear and which
//! skills they run. Plain values read from PoB2; no logic.

/// Identity of the character of the loaded build.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterInfo {
    /// Base class (`Witch`).
    pub class_name: String,
    /// Ascendancy (`Infernalist`); `None` before one is chosen.
    pub ascendancy: Option<String>,
    /// Character level.
    pub level: u32,
    /// Name of the first gem of the main socket group; `None` if it is empty.
    pub main_skill: Option<String>,
    /// Version of the passive tree the build was made on (`0_3`), as PoB2 names it.
    pub tree_version: String,
    /// Newest passive tree version PoB2 knows (`1_0`).
    pub current_tree_version: String,
}

/// An item worn in a slot of the active item set.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EquippedItem {
    /// Base slot name as PoB2 spells it (`Ring 1`, `Body Armour`, `Flask 2`…).
    /// Always the base name: with weapon set 2 or 3 the weapon is still
    /// `Weapon 1`, never `Weapon 1 Swap` or `Weapon 1 Set 3`.
    pub slot: String,
    /// Display name (the rare's generated name, or the unique's name).
    pub name: String,
    /// Base type (`Sapphire Ring`).
    pub base_name: String,
    /// Rarity as PoB2 spells it (`NORMAL`, `MAGIC`, `RARE`, `UNIQUE`…).
    pub rarity: String,
    /// Raw item text, in the game's clipboard format.
    pub raw: String,
    /// Character level needed to wear it (0: none).
    pub level: u32,
    /// Its lines as a player reads them, rolls applied.
    pub mods: Vec<ItemMod>,
}

/// A line of an item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemMod {
    /// The line (`+60 to maximum Life`).
    pub text: String,
    /// `enchant`, `rune`, `implicit` or `explicit`.
    pub kind: String,
}

/// The steps prepared by the author of a build (levelling, early maps, endgame…).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildSteps {
    /// Their names, in the order of the author. One or none: nothing to choose.
    pub names: Vec<String>,
    /// The one the build is on.
    pub current: Option<String>,
}

/// A gem of a socket group.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Gem {
    /// Gem name (`nameSpec` in PoB2); for a granted effect without a gem
    /// (e.g. Thorns) the name of the effect.
    pub name: String,
    /// Gem level.
    pub level: u32,
    /// Gem quality, in percent.
    pub quality: u32,
    /// Whether the gem is enabled.
    pub enabled: bool,
    /// Whether the gem is a support gem.
    pub is_support: bool,
}

/// A socket group of the active skill set.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SkillGroup {
    /// User label, if any.
    pub label: Option<String>,
    /// Base slot name (see [`EquippedItem::slot`]) the group is socketed in or
    /// granted by, if any.
    pub slot: Option<String>,
    /// Whether the group is enabled.
    pub enabled: bool,
    /// Whether it is the main socket group of the build.
    pub is_main: bool,
    /// Whether the group is usable in the active weapon set: PoB2 treats it as
    /// usable unless the group's flag for that set is explicitly `false`.
    pub active_in_current_set: bool,
    /// Gems in PoB2 order (the active skill first by convention).
    pub gems: Vec<Gem>,
}
