//! Waystones and tablets: PoB2 does not know them, so their affixes are read in the detailed
//! copy of the game. No gain is measured on them.

use poe2_model::{AffixRange, CraftAffix, CraftItem, ModGain, Side};

use crate::workbench::{bare, range_of};

/// Whether the game text is a waystone or a tablet.
pub(crate) fn is_endgame_item(class: Option<&str>) -> bool {
    class.is_some_and(|class| class.contains("Waystone") || class.contains("Tablet"))
}

/// Reads such an item. Without the detailed copy its affixes cannot be told apart, and
/// [`CraftItem::certain`] is false.
pub(crate) fn read(text: &str, class: &str, rarity: &str, base: &str) -> CraftItem {
    let mut item = CraftItem {
        base: base.to_owned(),
        kind: class.to_owned(),
        rarity: rarity.to_owned(),
        can_be_rare: true,
        certain: text.lines().any(|line| line.trim().starts_with("{ ")) || rarity == "NORMAL",
        ..CraftItem::default()
    };
    let mut in_affix = false;
    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix("{ ") {
            let side = if header.contains("Prefix") {
                Some(Side::Prefix)
            } else if header.contains("Suffix") {
                Some(Side::Suffix)
            } else {
                None
            };
            in_affix = side.is_some();
            if let Some(side) = side {
                let name = header.split('"').nth(1).unwrap_or_default().to_owned();
                item.affixes.push(CraftAffix {
                    side,
                    group: Some(name.clone()),
                    name: Some(name),
                    ..CraftAffix::default()
                });
            }
        } else if line.starts_with("---") {
            in_affix = false;
        } else if let Some(level) = line.strip_prefix("Item Level:") {
            item.item_level = level.trim().parse().ok();
        } else if line == "Corrupted" || line == "Mirrored" {
            item.locked = Some(line.to_lowercase());
        } else if in_affix
            && !line.is_empty()
            && !line.starts_with('(')
            && let Some(affix) = item.affixes.last_mut()
        {
            if !affix.gain.text.is_empty() {
                affix.gain.text.push('\n');
            }
            affix.gain.text.push_str(&bare(line));
            affix.range = affix.range.or_else(|| first_range(line));
            affix.fractured |= line.ends_with("(fractured)");
        }
    }
    item.affixes
        .retain(|affix| affix.gain != ModGain::default());
    item
}

/// First value of the line that varies: `12(10-15)%`.
fn first_range(line: &str) -> Option<AffixRange> {
    line.match_indices('(').find_map(|(at, _)| {
        let inside = line[at + 1..].split(')').next()?;
        let (low, high) = range_of(inside)?;
        let start = line[..at]
            .rfind(|c: char| !c.is_ascii_digit() && c != '.')
            .map_or(0, |place| place + 1);
        let value = line[start..at].parse().ok()?;
        (low < high).then_some(AffixRange { low, high, value })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAYSTONE: &str = "Item Class: Waystones\nRarity: Rare\nFallen Vision\nWaystone (Tier 15)\n--------\nItem Level: 79\n--------\n{ Prefix Modifier \"Abundant\" (Tier: 1) }\n12(10-15)% increased number of Rare Monsters\n(Some reminder)\n{ Suffix Modifier \"of Exposure\" (Tier: 1) }\nPlayers have -8(-10--7)% to all maximum Elemental Resistances\n--------\nCan be used in a Map Device";

    #[test]
    fn a_waystone_is_read_from_its_detailed_copy() {
        let item = read(WAYSTONE, "Waystones", "RARE", "Waystone (Tier 15)");
        assert!(item.certain && item.locked.is_none());
        assert_eq!((item.affixes.len(), item.item_level), (2, Some(79)));
        assert_eq!(
            item.affixes[0].gain.text,
            "12% increased number of Rare Monsters"
        );
        let range = item.affixes[0].range.expect("range");
        assert_eq!((range.low, range.high, range.value), (10.0, 15.0, 12.0));
        assert_eq!(item.affixes[1].side, Side::Suffix);
    }

    #[test]
    fn a_plain_copy_is_not_guessed_and_a_corrupted_one_is_locked() {
        let text =
            "Rarity: Rare\nX\nWaystone (Tier 15)\n--------\n12% increased Y\n--------\nCorrupted";
        let item = read(text, "Waystones", "RARE", "Waystone (Tier 15)");
        assert!(!item.certain && item.affixes.is_empty());
        assert_eq!(item.locked.as_deref(), Some("corrupted"));
    }
}
