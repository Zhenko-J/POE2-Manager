//! Conversion of the `poe2_craft` table into [`CraftItem`].

use mlua::Table;
use poe2_model::{
    AffixRange, CraftAffix, CraftEssence, CraftExtra, CraftItem, CraftOption, CraftRoll,
    ExtraSource, ModGain, Side, SureSource,
};

use crate::{PobError, upgrade::gain};

pub(crate) fn craft_item_from_table(table: &Table) -> Result<CraftItem, PobError> {
    let perfect = table.get::<Option<Table>>("perfect")?;
    Ok(CraftItem {
        base: table.get("base")?,
        rarity: table.get("rarity")?,
        item_level: table.get("item_level")?,
        locked: table.get("locked")?,
        can_be_rare: table.get("can_be_rare")?,
        max_prefix: table.get("max_prefix")?,
        max_suffix: table.get("max_suffix")?,
        certain: table.get("certain")?,
        affixes: list(table, "affixes", |entry| {
            Ok(CraftAffix {
                gain: gain(entry)?,
                side: side(entry)?,
                tier: entry.get("tier")?,
                tiers: entry.get("tiers")?,
                level: entry.get("level")?,
                fractured: entry.get("fractured")?,
                group: entry.get("group")?,
                name: entry.get("name")?,
                family: entry.get("family")?,
                crafted: entry.get("crafted")?,
                origin: entry
                    .get::<Option<String>>("source")?
                    .map(|source| extra_source(&source)),
                from: entry.get("from")?,
                makers: entry.get("makers")?,
                range: range(entry)?,
            })
        })?,
        unread: table.get("unread")?,
        perfect: perfect
            .map(|entry| {
                Ok::<_, PobError>(ModGain {
                    text: String::new(),
                    damage: entry.get("damage")?,
                    survival: entry.get("survival")?,
                    needed: false,
                })
            })
            .transpose()?,
        options: list(table, "options", |entry| {
            Ok(CraftOption {
                gain: gain(entry)?,
                side: side(entry)?,
                tier: entry.get("tier")?,
                tiers: entry.get("tiers")?,
                level: entry.get("level")?,
                family: entry.get("family")?,
            })
        })?,
        essences: list(table, "essences", |entry| {
            Ok(CraftEssence {
                name: entry.get("name")?,
                gain: gain(entry)?,
                side: side(entry)?,
                replaces: entry.get("replaces")?,
                source: match entry.get::<String>("source")?.as_str() {
                    "alloy" => SureSource::Alloy,
                    "emotion" => SureSource::Emotion,
                    _ => SureSource::Essence,
                },
                affix: entry.get("affix")?,
                family: entry.get("family")?,
                group: entry.get("group")?,
                level: entry.get("level")?,
            })
        })?,
        kind: table.get("kind")?,
        attributes: table.get("attributes")?,
        rolls: list(table, "rolls", |entry| {
            Ok(CraftRoll {
                name: entry.get("name")?,
                side: side(entry)?,
                level: entry.get("level")?,
                group: entry.get("group")?,
                family: entry.get("family")?,
                gain: gain(entry)?,
            })
        })?,
        extras: list(table, "extras", |entry| {
            Ok(CraftExtra {
                source: extra_source(&entry.get::<String>("source")?),
                group: entry.get("group")?,
                affix: entry.get::<Option<String>>("affix")?.unwrap_or_default(),
                from: entry.get("from")?,
                side: side(entry)?,
                gain: gain(entry)?,
            })
        })?,
        has_catalyst: table.get("quality_kind")?,
        desecrated: table.get("desecrated")?,
        sockets: table.get("sockets")?,
        empty_sockets: table.get("empty_sockets")?,
        socket_limit: table.get("socket_limit")?,
    })
}

fn extra_source(name: &str) -> ExtraSource {
    match name {
        "abyss" => ExtraSource::Abyss,
        "corruption" => ExtraSource::Corruption,
        "rune" => ExtraSource::Rune,
        "catalyst" => ExtraSource::Catalyst,
        "anvil" => ExtraSource::Anvil,
        _ => ExtraSource::Bloodmark,
    }
}

fn range(entry: &Table) -> Result<Option<AffixRange>, PobError> {
    let (low, high, value) = (entry.get("low")?, entry.get("high")?, entry.get("value")?);
    Ok(match (low, high, value) {
        (Some(low), Some(high), Some(value)) => Some(AffixRange { low, high, value }),
        _ => None,
    })
}

fn list<T>(
    table: &Table,
    key: &str,
    read: impl Fn(&Table) -> Result<T, PobError>,
) -> Result<Vec<T>, PobError> {
    table
        .get::<Table>(key)?
        .sequence_values::<Table>()
        .map(|entry| read(&entry?))
        .collect()
}

fn side(entry: &Table) -> Result<Side, PobError> {
    Ok(if entry.get::<String>("side")? == "Suffix" {
        Side::Suffix
    } else {
        Side::Prefix
    })
}
