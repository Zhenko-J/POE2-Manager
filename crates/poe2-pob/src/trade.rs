//! Conversion of the `poe2_trade_item` table into [`TradeItem`].

use mlua::Table;
use poe2_model::{TradeItem, TradeMod};

use crate::PobError;

pub(crate) fn trade_item_from_table(table: &Table) -> Result<TradeItem, PobError> {
    let mut mods = Vec::new();
    for entry in table.get::<Table>("mods")?.sequence_values::<Table>() {
        let entry = entry?;
        mods.push(TradeMod {
            ids: entry.get("ids")?,
            value: entry.get("value")?,
            inverted: entry.get("inverted")?,
            is_option: entry.get("is_option")?,
            text: entry.get("text")?,
        });
    }
    let mut properties = Vec::new();
    for entry in table.get::<Table>("properties")?.sequence_values::<Table>() {
        let entry = entry?;
        properties.push((entry.get("id")?, entry.get("value")?));
    }
    Ok(TradeItem {
        category: table.get("category")?,
        mods,
        properties,
        unmatched: table.get("unmatched")?,
    })
}
