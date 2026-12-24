//! Conversion of the plain Lua tables returned by `poe2_character`,
//! `poe2_equipped_items` and `poe2_skill_groups` (see `helpers.lua`) into the
//! typed values of `poe2-model`.

use mlua::Table;
use poe2_model::{BuildSteps, CharacterInfo, EquippedItem, Gem, ItemMod, SkillGroup};

use crate::PobError;

/// Converts the table of `poe2_character`.
///
/// # Errors
///
/// [`PobError::Lua`] if a field has an unexpected type.
pub(crate) fn character_from_table(table: &Table) -> Result<CharacterInfo, PobError> {
    Ok(CharacterInfo {
        class_name: table.get("class_name")?,
        ascendancy: table.get("ascendancy")?,
        level: table.get("level")?,
        main_skill: table.get("main_skill")?,
        tree_version: table.get("tree_version")?,
        current_tree_version: table.get("current_tree_version")?,
    })
}

/// Converts the array returned by `poe2_equipped_items`.
///
/// # Errors
///
/// [`PobError::Lua`] if an entry or field has an unexpected type.
pub(crate) fn items_from_table(table: &Table) -> Result<Vec<EquippedItem>, PobError> {
    table
        .sequence_values::<Table>()
        .map(|entry| {
            let entry = entry?;
            let mods = entry
                .get::<Table>("mods")?
                .sequence_values::<Table>()
                .map(|line| {
                    let line = line?;
                    Ok(ItemMod {
                        text: line.get("text")?,
                        kind: line.get("kind")?,
                    })
                })
                .collect::<Result<Vec<_>, PobError>>()?;
            Ok(EquippedItem {
                level: entry.get("level")?,
                mods,
                slot: entry.get("slot")?,
                name: entry.get("name")?,
                base_name: entry.get("base_name")?,
                rarity: entry.get("rarity")?,
                raw: entry.get("raw")?,
            })
        })
        .collect()
}

/// Converts the table returned by `poe2_steps`.
///
/// # Errors
///
/// [`PobError::Lua`] if a field has an unexpected type.
pub(crate) fn steps_from_table(table: &Table) -> Result<BuildSteps, PobError> {
    Ok(BuildSteps {
        names: table.get("names")?,
        current: table.get("current")?,
    })
}

/// Converts the array returned by `poe2_skill_groups`.
///
/// # Errors
///
/// [`PobError::Lua`] if an entry or field has an unexpected type.
pub(crate) fn groups_from_table(table: &Table) -> Result<Vec<SkillGroup>, PobError> {
    table
        .sequence_values::<Table>()
        .map(|entry| {
            let entry = entry?;
            let gems_table: Table = entry.get("gems")?;
            let gems = gems_table
                .sequence_values::<Table>()
                .map(|gem| {
                    let gem = gem?;
                    Ok(Gem {
                        name: gem.get("name")?,
                        level: gem.get("level")?,
                        quality: gem.get("quality")?,
                        enabled: gem.get("enabled")?,
                        is_support: gem.get("is_support")?,
                    })
                })
                .collect::<Result<Vec<_>, PobError>>()?;
            Ok(SkillGroup {
                label: entry.get("label")?,
                slot: entry.get("slot")?,
                enabled: entry.get("enabled")?,
                is_main: entry.get("is_main")?,
                active_in_current_set: entry.get("active_in_current_set")?,
                gems,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mlua::Lua;

    use super::*;

    fn eval(lua: &Lua, code: &str) -> Table {
        lua.load(code).eval().expect("test table")
    }

    #[test]
    fn converts_a_character_without_ascendancy_nor_main_skill() {
        let lua = Lua::new();
        let table = eval(
            &lua,
            r#"return { class_name = "Witch", level = 12, tree_version = "0_5",
                current_tree_version = "1_0" }"#,
        );
        let info = character_from_table(&table).expect("character");
        assert_eq!(info.class_name, "Witch");
        assert_eq!(info.ascendancy, None);
        assert_eq!(info.level, 12);
        assert_eq!(info.main_skill, None);
        assert_eq!(info.tree_version, "0_5");
        assert_eq!(info.current_tree_version, "1_0");
    }

    #[test]
    fn converts_skill_groups_with_support_gems() {
        let lua = Lua::new();
        let table = eval(
            &lua,
            r#"return { {
                slot = "Weapon 1", enabled = true, is_main = true, active_in_current_set = false,
                gems = {
                    { name = "Ball Lightning", level = 17, quality = 0, enabled = true, is_support = false },
                    { name = "Rapid Casting II", level = 1, quality = 5, enabled = false, is_support = true },
                } } }"#,
        );
        let groups = groups_from_table(&table).expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label, None);
        assert_eq!(groups[0].slot.as_deref(), Some("Weapon 1"));
        assert!(groups[0].is_main);
        assert_eq!(groups[0].gems[1].quality, 5);
        assert!(groups[0].gems[1].is_support && !groups[0].gems[1].enabled);
        assert!(!groups[0].gems[0].is_support);
    }

    #[test]
    fn rejects_an_item_missing_any_required_field() {
        let lua = Lua::new();
        let full = [
            ("slot", "'Belt'"),
            ("name", "'Name'"),
            ("base_name", "'Base'"),
            ("rarity", "'RARE'"),
            ("raw", "'Rarity: RARE'"),
            ("level", "12"),
            ("mods", "{ { text = '+5 to Strength', kind = 'explicit' } }"),
        ];
        let entry =
            |fields: &[String]| eval(&lua, &format!("return {{ {{ {} }} }}", fields.join(", ")));
        let all: Vec<String> = full.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        let items = items_from_table(&entry(&all)).expect("complete");
        assert_eq!(items[0].level, 12);
        assert_eq!(items[0].mods[0].text, "+5 to Strength");
        for missing in 0..full.len() {
            let fields: Vec<String> = full
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != missing)
                .map(|(_, (k, v))| format!("{k} = {v}"))
                .collect();
            assert!(
                items_from_table(&entry(&fields)).is_err(),
                "accepted an item without `{}`",
                full[missing].0
            );
        }
    }
}
