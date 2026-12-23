//! Conversion of the game's `.build` file into a PoB2 build.
//!
//! The typed [`GameBuild`] (parsed by `poe2-build-io`, which knows nothing of PoB2) is
//! handed to `poe2_import_game_build` in `helpers.lua`. That function resolves ids with
//! PoB2's own import code and data (tree `stringId`s, gem metadata ids, the slot table),
//! then PoB2 serialises the result: the XML returned here is exactly what PoB2 would
//! save, so [`PobEngine::load_build_xml`] accepts it.

use std::collections::BTreeMap;

use mlua::{Lua, Table};
use poe2_build_io::{GameBuild, GemSettings};
use poe2_model::{Attribute, AttributeChoice, ConversionReport, ImportOptions, UnparsedItem};

use crate::{PobEngine, PobError, classify};

impl PobEngine {
    /// Resolves a `.build` file against PoB2's data and returns the PoB2 build XML with
    /// a report of everything PoB2 could not resolve.
    ///
    /// The converted build is left **loaded** in the engine (the previous build is
    /// replaced). The `.build` file carries no character level: PoB2's automatic level
    /// (from the points spent) is used and named in the report's notes; it also does not
    /// say which skill is the main one, so PoB2's default (the first group) is kept.
    ///
    /// # Errors
    ///
    /// - [`PobError::BuildRejected`] if PoB2 refuses the converted build;
    /// - [`PobError::Lua`] for a defect inside PoB2 or an unexpected shape.
    pub fn import_game_build(
        &self,
        game: &GameBuild,
    ) -> Result<(String, ConversionReport), PobError> {
        self.import_game_build_with(game, &ImportOptions::default())
    }

    /// The attribute each allocated attribute passive of the loaded build gives, by node id.
    /// Passives PoB2 holds without a recorded choice are left out.
    ///
    /// # Errors
    ///
    /// [`PobError::NoBuild`] before a build is loaded; [`PobError::Lua`] on an unexpected shape.
    pub fn attribute_choices(&self) -> Result<BTreeMap<u32, Attribute>, PobError> {
        let read: mlua::Function = self.lua.globals().get("poe2_attribute_choices")?;
        let table: Table = read.call(()).map_err(classify)?;
        let mut choices = BTreeMap::new();
        for pair in table.pairs::<u32, String>() {
            let (node, name) = pair?;
            if let Some(attribute) = Attribute::from_name(&name) {
                choices.insert(node, attribute);
            }
        }
        Ok(choices)
    }

    /// [`PobEngine::import_game_build`] with what the caller knows that the file does not.
    ///
    /// The game's file never says which attribute an attribute passive gives (PoB2's own
    /// importer would silently pick Strength). `options` settles it: a fixed attribute, or
    /// automatically the target build's choice for that node, else the class's primary
    /// attribute (the highest base attribute in PoB2's tree data; the report says when
    /// that was a tie). The report states the rule and the totals.
    ///
    /// # Errors
    ///
    /// Same as [`PobEngine::import_game_build`].
    pub fn import_game_build_with(
        &self,
        game: &GameBuild,
        options: &ImportOptions,
    ) -> Result<(String, ConversionReport), PobError> {
        let input = game_table(&self.lua, game, options)?;
        let import: mlua::Function = self.lua.globals().get("poe2_import_game_build")?;
        let result: Table = import.call(input).map_err(classify)?;
        let mut report = report_from_table(&result)?;
        let level: u32 = result.get("level")?;
        report.notes.push(format!(
            "The .build file has no character level: PoB2's automatic level from the allocated \
             passives is used (level {level}). The main skill is not in the file either: \
             PoB2's first skill group is the main one."
        ));
        report.notes.extend(settled_notes(&result)?);
        report.notes.extend(rarity_notes(&result)?);
        if game.dropped_duplicate_skills() > 0 {
            report.notes.push(format!(
                "{} skill group(s) listed twice in the file (identical copies) were counted once.",
                game.dropped_duplicate_skills()
            ));
        }
        Ok((self.export_build_xml()?, report))
    }
}

/// The note on attribute passives the file does not decide (none when there are none).
fn settled_notes(result: &Table) -> Result<Option<String>, PobError> {
    let settled: u32 = result.get("attribute_settled")?;
    if settled == 0 {
        return Ok(None);
    }
    let counts: Table = result.get("attribute_counts")?;
    let rule: String = result.get("attribute_rule")?;
    let tie: bool = result.get("attribute_tie")?;
    let mut note = format!(
        "{settled} attribute passive(s): the file does not say which attribute was chosen; \
         {rule} used: {} str / {} dex / {} int.",
        counts.get::<u32>(Attribute::Strength.name())?,
        counts.get::<u32>(Attribute::Dexterity.name())?,
        counts.get::<u32>(Attribute::Intelligence.name())?,
    );
    if tie {
        note.push_str(
            " The class has equal base attributes, so the first of strength, dexterity, \
             intelligence was taken: set the attribute in the settings if that is wrong.",
        );
    }
    Ok(Some(note))
}

/// The note on item rarity, which the file does not carry: lists what was taken for rare
/// or magic so a unique PoB2 does not know is visible.
fn rarity_notes(result: &Table) -> Result<Option<String>, PobError> {
    let inferred: Table = result.get("inferred_rarity")?;
    let mut parts = Vec::new();
    for rarity in ["RARE", "MAGIC", "NORMAL"] {
        if let Some(names) = inferred.get::<Option<Vec<String>>>(rarity)? {
            parts.push(format!(
                "{} ({}): {}",
                rarity.to_lowercase(),
                names.len(),
                names.join(", ")
            ));
        }
    }
    if parts.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "Item rarity is not in the file: it was inferred from PoB2's unique list and base types. \
         A unique PoB2 does not know would appear as rare. {}.",
        parts.join("; ")
    )))
}

/// `{ ascendancy, passives, skills, items, options }` as plain Lua tables.
fn game_table(lua: &Lua, game: &GameBuild, options: &ImportOptions) -> Result<Table, PobError> {
    let table = lua.create_table()?;
    table.set(
        "attribute_choice",
        match options.attribute_choice {
            AttributeChoice::Auto => "auto",
            AttributeChoice::Fixed(attribute) => attribute.name(),
        },
    )?;
    let targets = lua.create_table()?;
    for (node, attribute) in &options.target_attributes {
        targets.set(*node, attribute.name())?;
    }
    table.set("target_attributes", targets)?;
    table.set("ascendancy", game.ascendancy.as_deref())?;
    let passives = lua.create_table()?;
    for passive in &game.passives {
        let entry = lua.create_table()?;
        entry.set("id", passive.id.as_str())?;
        entry.set("weapon_set", passive.weapon_set)?;
        entry.set("additional_text", passive.additional_text.as_deref())?;
        passives.push(entry)?;
    }
    table.set("passives", passives)?;
    let skills = lua.create_table()?;
    for skill in &game.skills {
        let entry = gem_table(lua, &skill.id, skill.gem_settings())?;
        let supports = lua.create_table()?;
        for support in &skill.support_skills {
            supports.push(gem_table(lua, support.id(), support.gem_settings())?)?;
        }
        entry.set("supports", supports)?;
        skills.push(entry)?;
    }
    table.set("skills", skills)?;
    let items = lua.create_table()?;
    for slot in &game.inventory_slots {
        let entry = lua.create_table()?;
        entry.set("inventory_id", slot.inventory_id.as_str())?;
        entry.set("slot_x", slot.slot_x)?;
        entry.set("text", slot.additional_text.as_str())?;
        items.push(entry)?;
    }
    table.set("items", items)?;
    Ok(table)
}

fn gem_table(lua: &Lua, id: &str, settings: GemSettings) -> Result<Table, PobError> {
    let entry = lua.create_table()?;
    entry.set("id", id)?;
    entry.set("level", settings.level)?;
    entry.set("quality", settings.quality)?;
    Ok(entry)
}

fn report_from_table(table: &Table) -> Result<ConversionReport, PobError> {
    let unparsed = table
        .get::<Table>("unparsed_items")?
        .sequence_values::<Table>()
        .map(|entry| {
            let entry = entry?;
            Ok(UnparsedItem {
                slot: entry.get("slot")?,
                name: entry.get("name")?,
                reason: entry.get("reason")?,
            })
        })
        .collect::<Result<Vec<_>, PobError>>()?;
    Ok(ConversionReport {
        unknown_passives: table.get("unknown_passives")?,
        unknown_gems: table.get("unknown_gems")?,
        unparsed_items: unparsed,
        notes: table.get("notes")?,
    })
}
