//! Conversion of the `poe2_slot_upgrades` table into [`SlotUpgrades`].

use mlua::Table;
use poe2_model::{ExampleItem, ModGain, SlotUpgrades};

use crate::PobError;

pub(crate) fn slot_upgrades_from_table(table: &Table) -> Result<SlotUpgrades, PobError> {
    Ok(SlotUpgrades {
        mods: gains(&table.get("mods")?)?,
        query: table.get("query")?,
        example: example(table.get("example")?)?,
        best: example(table.get("best")?)?,
    })
}

fn example(table: Option<Table>) -> Result<Option<ExampleItem>, PobError> {
    table
        .map(|table| {
            Ok(ExampleItem {
                text: table.get("text")?,
                mods: gains(&table.get("mods")?)?,
            })
        })
        .transpose()
}

fn gains(list: &Table) -> Result<Vec<ModGain>, PobError> {
    list.sequence_values::<Table>()
        .map(|entry| gain(&entry?))
        .collect()
}

/// `text`, `damage` and `survival` of one entry.
pub(crate) fn gain(entry: &Table) -> Result<ModGain, PobError> {
    Ok(ModGain {
        text: entry.get("text")?,
        damage: entry.get("damage")?,
        survival: entry.get("survival")?,
        needed: entry.get::<Option<bool>>("needed")?.unwrap_or(false),
    })
}
