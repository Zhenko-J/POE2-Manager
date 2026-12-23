//! Reading of the unique items provided by PoB2 (`src/Data/Uniques/<slot>.lua`).
//!
//! Each file is a Lua table of `[[ … ]]` blocks in the item text format
//! (name, base, mod lines with ranges `(a-b)`). They are split without
//! running Lua: the format is a simple sequence of literals.
//! Ranged values are evaluated by PoB2 at their median value.

use std::{fs, path::Path};

use crate::PobError;

/// `Data/Uniques` files that can be queried (allow-list: the name comes from the
/// user, it must never compose an arbitrary path).
/// Deliberately left out: `coin`, `fishing`, `incursionlimb`, `traptool` (no relevant
/// gear advice with this score); to reopen on request.
pub const UNIQUE_SLOTS: [&str; 27] = [
    "amulet", "axe", "belt", "body", "boots", "bow", "claw", "crossbow", "dagger", "flail",
    "flask", "focus", "gloves", "helmet", "jewel", "mace", "quiver", "ring", "sceptre", "shield",
    "spear", "staff", "sword", "talisman", "tincture", "soulcore", "wand",
];

/// A unique as PoB2 describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniqueItem {
    /// Name (first line of the block).
    pub name: String,
    /// Full raw text, ready for [`crate::PobEngine::stats_with_item`].
    pub raw: String,
}

/// Splits the content of a `Data/Uniques/*.lua` file into items.
///
/// Empty blocks are ignored; so is the text outside the `[[ … ]]` (comments
/// `-- Amulet`, braces).
#[must_use]
pub fn split_uniques(lua: &str) -> Vec<UniqueItem> {
    let mut items = Vec::new();
    let mut rest = lua;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        let raw = after[..end].trim();
        if let Some(name) = raw.lines().next().map(str::trim).filter(|n| !n.is_empty()) {
            items.push(UniqueItem {
                name: name.to_owned(),
                raw: raw.to_owned(),
            });
        }
        rest = &after[end + 2..];
    }
    items
}

impl UniqueItem {
    /// Whether it drops on `base`, in one of its versions.
    #[must_use]
    pub fn is_on(&self, base: &str) -> bool {
        self.raw
            .lines()
            .skip(1)
            .take_while(|line| {
                line.starts_with('{') || !line.contains(':') && !line.starts_with(['+', '('])
            })
            .any(|line| {
                line.rsplit('}')
                    .next()
                    .is_some_and(|name| name.trim() == base)
            })
    }

    /// Whether players can still find it.
    #[must_use]
    pub fn drops(&self) -> bool {
        !self.raw.contains("Source: No longer obtainable")
    }
}

/// The uniques an unidentified item on `base` could be.
///
/// # Errors
///
/// [`PobError::ReadUniques`] if a file of PoB2 is unreadable.
pub fn uniques_on(pob_src: &Path, base: &str) -> Result<Vec<UniqueItem>, PobError> {
    let mut found = Vec::new();
    for slot in UNIQUE_SLOTS {
        let items = read_uniques(pob_src, slot)?;
        found.extend(items.into_iter().filter(|i| i.is_on(base) && i.drops()));
    }
    Ok(found)
}

/// Reads the uniques of a slot (`ring`, `amulet`, `body`…) in the PoB2 `src`
/// folder.
///
/// # Errors
///
/// - [`PobError::UnknownSlot`] if `slot` is not in [`UNIQUE_SLOTS`];
/// - [`PobError::ReadUniques`] if the file is unreadable.
pub fn read_uniques(pob_src: &Path, slot: &str) -> Result<Vec<UniqueItem>, PobError> {
    if !UNIQUE_SLOTS.contains(&slot) {
        return Err(PobError::UnknownSlot(slot.to_owned()));
    }
    let path = pob_src
        .join("Data")
        .join("Uniques")
        .join(format!("{slot}.lua"));
    let lua = fs::read_to_string(&path).map_err(|source| PobError::ReadUniques { path, source })?;
    Ok(split_uniques(&lua))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "-- Item data\n\nreturn {\n-- Amulet\n[[\nBonemeld\nGold Amulet\n{tags:x}+(1-2) to Level\n]],[[\nDreadroar\nBloodstone Amulet\n+(30-40) to maximum Life\n]],\n[[\n\n]]\n}\n";

    #[test]
    fn splits_the_blocks_and_keeps_the_raw_text() {
        let items = split_uniques(SAMPLE);

        assert_eq!(items.len(), 2, "the empty block is ignored");
        assert_eq!(items[0].name, "Bonemeld");
        assert!(items[0].raw.starts_with("Bonemeld\nGold Amulet"));
        assert!(items[1].raw.contains("(30-40)"));
        assert!(!items[0].raw.contains("Dreadroar"));
    }

    #[test]
    fn a_unique_is_found_by_its_base_in_any_version() {
        let read = |raw: &str| split_uniques(&format!("[[{raw}]]")).remove(0);
        let belt = read("Old Belt\n{variant:1}Linen Belt\n{variant:2}Wide Belt\nVariant: 1\nx");
        assert!(belt.is_on("Linen Belt") && belt.is_on("Wide Belt"));
        assert!(!belt.is_on("Belt") && !belt.is_on("x") && belt.drops());
        let gone = read("Gone\nGold Ring\nSource: No longer obtainable\nLapis Amulet");
        assert!(gone.is_on("Gold Ring") && !gone.is_on("Lapis Amulet") && !gone.drops());
    }

    #[test]
    fn an_unclosed_block_is_ignored_without_panic() {
        assert!(split_uniques("return { [[ Orphan\nBase").is_empty());
    }

    #[test]
    fn refuses_a_slot_outside_the_allow_list() {
        let error = read_uniques(Path::new("."), "../../secret").expect_err("refused");

        assert!(matches!(error, PobError::UnknownSlot(_)));
    }
}
