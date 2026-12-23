//! What the trade site needs to know about an item, as PoB2 describes it.

/// An item in the trade site's terms: ids and categories come from PoB2's own data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TradeItem {
    /// Category id (`accessory.ring`, `weapon.bow`…); `None` when PoB2 has none.
    pub category: Option<String>,
    /// Mods the trade site can filter.
    pub mods: Vec<TradeMod>,
    /// Total properties of the item, by filter id (`ar`, `ev`, `es`, `dps`…).
    pub properties: Vec<(String, f64)>,
    /// Number of mods PoB2 could not match to a trade filter.
    pub unmatched: u32,
}

/// One mod of an item, with the filters that can mean it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TradeMod {
    /// Trade stat ids; several when the text is ambiguous.
    pub ids: Vec<String>,
    /// Value written on the item, if the mod has one.
    pub value: Option<f64>,
    /// The trade site counts this mod with the opposite sign.
    pub inverted: bool,
    /// The value is a choice (an option number), not an amount.
    pub is_option: bool,
    /// Text on the item; several lines when PoB2 adds up several mods.
    pub text: String,
}
