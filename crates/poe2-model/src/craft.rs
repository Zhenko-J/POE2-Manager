//! An item seen as something to craft: what it has, and what it can still get.

use crate::ModGain;

/// Side of an affix: an item has a limited number of places on each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// Prefix.
    #[default]
    Prefix,
    /// Suffix.
    Suffix,
}

/// An item, its affixes and what crafting can add to it, as measured by PoB2.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftItem {
    /// Base type (`Sapphire Ring`).
    pub base: String,
    /// `NORMAL`, `MAGIC` or `RARE`.
    pub rarity: String,
    /// Item level: it limits the tiers. `None` when the text does not give it.
    pub item_level: Option<u32>,
    /// Why nothing can be changed any more (`corrupted`, `mirrored`…).
    pub locked: Option<String>,
    /// Flasks and charms never become rare.
    pub can_be_rare: bool,
    /// Places for prefixes at this rarity.
    pub max_prefix: usize,
    /// Places for suffixes at this rarity.
    pub max_suffix: usize,
    /// Whether the affixes could be told apart without a doubt.
    pub certain: bool,
    /// Affixes on the item.
    pub affixes: Vec<CraftAffix>,
    /// Lines no affix explains.
    pub unread: Vec<String>,
    /// What perfect rolls of the same affixes would add.
    pub perfect: Option<ModGain>,
    /// Kinds of affixes that can still come, at the best tier this item level allows.
    pub options: Vec<CraftOption>,
    /// Essences that add an affix the item does not have.
    pub essences: Vec<CraftEssence>,
    /// Class of the item for PoB2 (`Gloves`, `Two Hand Mace`, `Warstaff`…).
    pub kind: String,
    /// Attributes an armour is made for (`str`, `dex_int`…); empty for the rest.
    pub attributes: String,
    /// Every affix the base can roll at this item level, tier by tier, those of a kind the
    /// item already has included. Empty unless asked for: each one is a calculation.
    pub rolls: Vec<CraftRoll>,
    /// What comes from elsewhere than an orb or an essence.
    pub extras: Vec<CraftExtra>,
    /// A catalyst has already been used.
    pub has_catalyst: bool,
    /// An item is desecrated once.
    pub desecrated: bool,
    /// Sockets on the item.
    pub sockets: usize,
    /// Sockets without a rune.
    pub empty_sockets: usize,
    /// Sockets this base can have.
    pub socket_limit: usize,
}

/// Where a [`CraftExtra`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtraSource {
    /// Conquerors of Wraeclast: takes the place of a suffix.
    #[default]
    Bloodmark,
    /// A bone, revealed at the Well of Souls.
    Abyss,
    /// Added by a Vaal Orb.
    Corruption,
    /// In a socket.
    Rune,
    /// Quality of a ring, an amulet or a jewel.
    Catalyst,
    /// Another base, at the Verisium Anvil.
    Anvil,
}

/// Something an item can get beyond the affixes of orbs and essences.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftExtra {
    /// Where it comes from.
    pub source: ExtraSource,
    /// Who it comes from (`karui`, `ulaman`…), or the name of the rune.
    pub from: String,
    /// Side of an affix; prefix for what is not one.
    pub side: Side,
    /// Middle values, and what it would bring. For a rune in a full item: instead of the one
    /// that brings the least.
    pub gain: ModGain,
    /// Affixes of the same group exclude each other; `None` for what is not an affix.
    pub group: Option<String>,
    /// Name of the affix.
    pub affix: String,
}

/// One tier of an affix the base can roll.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftRoll {
    /// Name of the affix (`of the Lynx`).
    pub name: String,
    /// Side.
    pub side: Side,
    /// Item level it asks for.
    pub level: u32,
    /// Affixes of the same group exclude each other.
    pub group: String,
    /// Tiers of the same affix share this key.
    pub family: String,
    /// Middle values, and what they would bring.
    pub gain: ModGain,
}

/// An affix on the item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftAffix {
    /// Text, and what the build loses without it.
    pub gain: ModGain,
    /// Side.
    pub side: Side,
    /// Tier among those this base can roll, 1 the best; `None` when it cannot roll it.
    pub tier: Option<u32>,
    /// Number of tiers.
    pub tiers: Option<u32>,
    /// Item level the affix asks for.
    pub level: Option<u32>,
    /// Locked in place by a Fracturing Orb.
    pub fractured: bool,
    /// Affixes of the same group exclude each other. `None` for an affix PoB2 does not know.
    pub group: Option<String>,
    /// Name of the affix (`of the Lynx`).
    pub name: Option<String>,
    /// Tiers of the same affix share this key.
    pub family: Option<String>,
    /// The game marks it as crafted: an item holds only one.
    pub crafted: bool,
    /// Where it comes from when no orb gives it.
    pub origin: Option<ExtraSource>,
    /// Who gives it then (`karui`, `ulaman`…).
    pub from: String,
    /// Essences, alloys and liquid emotions that always add exactly this one.
    pub makers: Vec<String>,
    /// Range of its first value that varies.
    pub range: Option<AffixRange>,
}

/// Range of a value in its tier.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AffixRange {
    /// Lowest.
    pub low: f64,
    /// Highest.
    pub high: f64,
    /// Value on the item.
    pub value: f64,
}

/// A kind of affix that can still come.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftOption {
    /// Text with middle values, and what it would bring.
    pub gain: ModGain,
    /// Side.
    pub side: Side,
    /// Best tier this item level allows.
    pub tier: u32,
    /// Number of tiers.
    pub tiers: u32,
    /// Item level that tier asks for.
    pub level: u32,
    /// Tiers of the same affix share this key.
    pub family: String,
}

/// Family of a currency that always adds the same affix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SureSource {
    /// Essence.
    #[default]
    Essence,
    /// Alloy: rare items.
    Alloy,
    /// Liquid emotion: rare jewels.
    Emotion,
}

/// An essence, an alloy or a liquid emotion, and the affix it always adds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftEssence {
    /// Name (`Greater Essence of the Body`).
    pub name: String,
    /// The affix, and what it would bring.
    pub gain: ModGain,
    /// Side.
    pub side: Side,
    /// Works on a rare item and removes a random affix; otherwise makes a magic item rare.
    pub replaces: bool,
    /// What it is.
    pub source: SureSource,
    /// Name of the affix.
    pub affix: String,
    /// Tiers of the same affix share this key.
    pub family: String,
    /// Affixes of the same group exclude each other.
    pub group: String,
    /// Level of the affix.
    pub level: u32,
}
