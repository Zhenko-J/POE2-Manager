//! What would improve one gear slot, as measured by PoB2.

/// Result of PoB2's trade query generator for one slot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotUpgrades {
    /// Mods that help the build, the most useful first.
    pub mods: Vec<ModGain>,
    /// Weighted search in the trade site's format (JSON); `None` when no mod helps.
    pub query: Option<String>,
    /// A rare of the worn base with the six affixes that help most together, at middle
    /// tiers. `None` for an empty slot.
    pub example: Option<ExampleItem>,
    /// The same at the highest tiers the character can wear: what to aim for.
    pub best: Option<ExampleItem>,
}

/// One mod and what it changes on an otherwise bare item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModGain {
    /// Text with the value tried (`+55 to maximum Life`).
    pub text: String,
    /// Damage per second gained.
    pub damage: f64,
    /// Effective hit points gained.
    pub survival: f64,
    /// Without it some gear or gem could no longer be used (attributes, Spirit).
    pub needed: bool,
}

/// A made-up rare that suits the build.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExampleItem {
    /// Its text, in the format PoB2 reads.
    pub text: String,
    /// Its affixes, with what each one brings on the finished item.
    pub mods: Vec<ModGain>,
}
