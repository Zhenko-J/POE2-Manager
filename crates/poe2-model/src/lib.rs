//! Path of Exile 2 domain types, without input/output.
//!
//! This crate knows neither PoB2, nor the network, nor the disk: it only
//! carries the values exchanged between the other crates.
//!
//! # Example
//!
//! ```
//! use poe2_model::{Resistances, Stats};
//!
//! let stats = Stats::default();
//! assert_eq!(stats.resistances, Resistances::default());
//! ```

mod character;
mod conversion;
mod craft;
mod trade;
mod tree;
mod upgrade;

pub use character::{BuildSteps, CharacterInfo, EquippedItem, Gem, ItemMod, SkillGroup};
pub use conversion::{Attribute, AttributeChoice, ConversionReport, ImportOptions, UnparsedItem};
pub use craft::{
    AffixRange, CraftAffix, CraftEssence, CraftExtra, CraftItem, CraftOption, CraftRoll,
    ExtraSource, Side, SureSource,
};
pub use trade::{TradeItem, TradeMod};
pub use tree::{Backdrop, LinkCurve, NodeArt, NodeKind, PassiveTree, TreeNode, TreePicture};
pub use upgrade::{ExampleItem, ModGain, SlotUpgrades};

/// Character resistances, in percent (can be negative).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Resistances {
    /// Fire.
    pub fire: f64,
    /// Cold.
    pub cold: f64,
    /// Lightning.
    pub lightning: f64,
    /// Chaos.
    pub chaos: f64,
}

/// The three attributes of the character (or gear requirements).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Attributes {
    /// Strength.
    pub strength: f64,
    /// Dexterity.
    pub dexterity: f64,
    /// Intelligence.
    pub intelligence: f64,
}

/// Computed statistics of a character, as PoB2 produces them.
///
/// No game formula is computed here (ADR-0001): this type only carries
/// the `mainOutput` values of PoB2.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stats {
    /// Maximum Life.
    pub life: f64,
    /// Maximum Energy Shield.
    pub energy_shield: f64,
    /// Maximum Mana.
    pub mana: f64,
    /// Total Spirit.
    pub spirit: f64,
    /// Unreserved Spirit: negative if reservations exceed the Spirit.
    pub spirit_unreserved: f64,
    /// Attributes of the character.
    pub attributes: Attributes,
    /// Attribute requirements of gear and gems (the highest per attribute).
    pub required_attributes: Attributes,
    /// Effective resistances (capped).
    pub resistances: Resistances,
    /// Effective hit points according to PoB2 (`TotalEHP`).
    pub total_ehp: f64,
    /// Combined damage per second according to PoB2: `CombinedDPS` of the player plus that
    /// of the minions of the main skill (the sum PoB2 itself uses to compare builds).
    pub combined_dps: f64,
}
