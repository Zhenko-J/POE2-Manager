//! Reading the header of an item copied from the game (Ctrl+C) and the
//! upgrade verdict.
//!
//! Only the header is read here (rarity, name, base type): the mod details
//! are left to PoB2, which can read the game format (ADR-0001).

use poe2_model::Stats;

use crate::{Alert, Severity, Weights, diagnose, score};

/// Block separator of the copied text.
const SECTION_SEPARATOR: &str = "--------";
/// Score gain below which (in absolute value) an item is judged equivalent.
const VERDICT_MIN_GAIN: f64 = 0.01;

/// Rarity of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rarity {
    /// White.
    Normal,
    /// Magic.
    Magic,
    /// Rare.
    Rare,
    /// Unique.
    Unique,
    /// Other game value (gem, currency…), kept as is.
    Other(String),
}

/// Header of a copied item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemHeader {
    /// `Item Class:` line of the game ("Rings", "Stackable Currency"…), if present.
    pub item_class: Option<String>,
    /// Rarity.
    pub rarity: Rarity,
    /// Name (rare/unique), or full name with affixes (magic), or base type (normal).
    pub name: String,
    /// Base type, when the text gives it separately (rare/unique).
    pub base_type: Option<String>,
}

/// Failure to read an item text.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ItemParseError {
    /// No `Rarity:` line.
    #[error(
        "item text not recognised: no \"Rarity:\" line. Copy the item in the game with Ctrl+C (the format may change with a patch)"
    )]
    NoRarity,
    /// Rarity without a name.
    #[error("item text incomplete: no name after the rarity")]
    NoName,
}

/// Reads the header of an item copied from the game.
///
/// # Errors
///
/// [`ItemParseError::NoRarity`] if the text does not have the expected format;
/// [`ItemParseError::NoName`] if it stops after the rarity.
///
/// # Example
///
/// ```
/// use poe2_advisor::{parse_item_header, Rarity};
///
/// let header = parse_item_header("Item Class: Rings\nRarity: Rare\nDoom Loop\nSapphire Ring\n--------\nItem Level: 45")?;
/// assert_eq!(header.rarity, Rarity::Rare);
/// assert_eq!(header.name, "Doom Loop");
/// assert_eq!(header.base_type.as_deref(), Some("Sapphire Ring"));
/// # Ok::<(), poe2_advisor::ItemParseError>(())
/// ```
pub fn parse_item_header(text: &str) -> Result<ItemHeader, ItemParseError> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    let mut item_class = None;
    let rarity_value = lines
        .by_ref()
        .find_map(|line| {
            if let Some(class) = line.strip_prefix("Item Class:") {
                item_class = Some(class.trim().to_owned());
            }
            line.strip_prefix("Rarity:")
        })
        .ok_or(ItemParseError::NoRarity)?
        .trim();
    // PoB2 writes them in capitals.
    let rarity = match rarity_value.to_ascii_lowercase().as_str() {
        "normal" => Rarity::Normal,
        "magic" => Rarity::Magic,
        "rare" => Rarity::Rare,
        "unique" => Rarity::Unique,
        _ => Rarity::Other(rarity_value.to_owned()),
    };
    let mut header = lines.take_while(|line| *line != SECTION_SEPARATOR && !line.is_empty());
    let name = header.next().ok_or(ItemParseError::NoName)?.to_owned();
    let base_type = header.next().map(str::to_owned);
    Ok(ItemHeader {
        item_class,
        rarity,
        name,
        base_type,
    })
}

/// Number of items in the copied stack: `Stack Size: 15/20` gives 15. `None` when the
/// text has no such line. Thousands separators ("1,234/5,000") are ignored.
#[must_use]
pub fn stack_size(text: &str) -> Option<u32> {
    let value = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Stack Size:"))?;
    let digits: String = value
        .split('/')
        .next()?
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Whether the mods of a copied item are still hidden.
#[must_use]
pub fn is_unidentified(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim().starts_with("Unidentified"))
}

/// Level needed to wear a copied item (`Requires: Level 65, 120 Str`, or `Level: 65` under
/// `Requirements:`). `None` when the text does not say.
#[must_use]
pub fn required_level(text: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let level = [
            "Requires: Level ",
            "Requires Level ",
            "Level: ",
            "LevelReq: ",
        ]
        .iter()
        .find_map(|label| line.strip_prefix(label))?;
        let digits = level.find(|c: char| !c.is_ascii_digit());
        level[..digits.unwrap_or(level.len())].parse().ok()
    })
}

/// What stops a character of `level` from wearing the item, if anything.
#[must_use]
pub fn level_alert(text: &str, level: u32) -> Option<Alert> {
    let needed = required_level(text).filter(|needed| *needed > level)?;
    Some(Alert {
        severity: Severity::Critical,
        message: format!("Requires level {needed}, you are level {level}: you cannot wear it yet"),
    })
}

/// Judgement of an item against the current gear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Better than the current gear.
    Upgrade,
    /// Equivalent (negligible difference).
    Equivalent,
    /// Worse.
    Downgrade,
}

impl Verdict {
    /// Verdict for a score gain (see [`crate::Ranked::gain`]).
    #[must_use]
    pub fn from_gain(gain: f64) -> Self {
        if gain > VERDICT_MIN_GAIN {
            Self::Upgrade
        } else if gain < -VERDICT_MIN_GAIN {
            Self::Downgrade
        } else {
            Self::Equivalent
        }
    }
}

/// Effect of an item on a build: what PoB2 computes, judged by the advisor.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemComparison {
    /// Overall verdict.
    pub verdict: Verdict,
    /// Score gain (see [`score`]); negative = regression.
    pub gain: f64,
    /// Change in combined DPS.
    pub damage_delta: f64,
    /// Change in EHP.
    pub defence_delta: f64,
    /// Alerts that appear with the item.
    pub new_alerts: Vec<Alert>,
    /// Alerts the item resolves.
    pub resolved_alerts: Vec<Alert>,
}

/// Compares the `with_item` build (item equipped) to the `base` build.
///
/// Alerts are compared by message: an alert whose text changes
/// (e.g. "12% missing" → "5% missing") counts as resolved then
/// new; this is accepted, the numeric detail stays visible in the list.
#[must_use]
pub fn compare_item(base: &Stats, with_item: &Stats, weights: &Weights) -> ItemComparison {
    let gain = score(with_item, base, weights) - score(base, base, weights);
    let before = diagnose(base);
    let after = diagnose(with_item);
    let missing_from = |from: &[Alert], list: &[Alert]| -> Vec<Alert> {
        list.iter()
            .filter(|a| !from.iter().any(|b| b.message == a.message))
            .cloned()
            .collect()
    };
    ItemComparison {
        verdict: Verdict::from_gain(gain),
        gain,
        damage_delta: with_item.combined_dps - base.combined_dps,
        defence_delta: with_item.total_ehp - base.total_ehp,
        new_alerts: missing_from(&before, &after),
        resolved_alerts: missing_from(&after, &before),
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{Attributes, Resistances};

    use super::*;

    fn stats(dps: f64, ehp: f64, fire: f64) -> Stats {
        Stats {
            combined_dps: dps,
            total_ehp: ehp,
            resistances: Resistances {
                fire,
                cold: 75.0,
                lightning: 75.0,
                chaos: 0.0,
            },
            attributes: Attributes::default(),
            required_attributes: Attributes::default(),
            ..Stats::default()
        }
    }

    #[test]
    fn an_unidentified_item_is_recognised() {
        assert!(is_unidentified(
            "Rarity: Rare\nRing\n--------\nUnidentified (Tier 4)"
        ));
        assert!(!is_unidentified(
            "Rarity: Rare\nRing\n--------\n+5 to Strength"
        ));
    }

    #[test]
    fn an_item_above_the_level_of_the_character_says_so() {
        let ring = "Rarity: Rare\nDoom Loop\nSapphire Ring\n--------\nRequires: Level 92, 20 Int";

        assert_eq!(required_level(ring), Some(92));
        assert_eq!(required_level("Requirements:\nLevel: 65 (unmet)"), Some(65));
        assert_eq!(required_level("Item Level: 80"), None);
        assert_eq!(level_alert(ring, 92), None);
        let alert = level_alert(ring, 80).expect("level 80 cannot wear it");
        assert!(alert.message.contains("level 92"), "{}", alert.message);
    }

    #[test]
    fn an_item_that_raises_dps_is_an_upgrade() {
        let c = compare_item(
            &stats(100.0, 1000.0, 75.0),
            &stats(150.0, 1000.0, 75.0),
            &Weights::for_focus(crate::Focus::Damage),
        );

        assert_eq!(c.verdict, Verdict::Upgrade);
        assert!((c.damage_delta - 50.0).abs() < 1e-9);
        assert!(c.new_alerts.is_empty() && c.resolved_alerts.is_empty());
    }

    #[test]
    fn an_item_that_loses_a_resistance_is_reported_and_penalised() {
        let c = compare_item(
            &stats(100.0, 1000.0, 75.0),
            &stats(100.0, 1000.0, 20.0),
            &Weights::for_focus(crate::Focus::Balanced),
        );

        assert_eq!(c.verdict, Verdict::Downgrade);
        assert!(
            c.new_alerts
                .iter()
                .any(|a| a.message.to_lowercase().contains("fire")),
            "{:?}",
            c.new_alerts
        );
    }

    #[test]
    fn an_item_that_fixes_a_resistance_marks_it_resolved() {
        let c = compare_item(
            &stats(100.0, 1000.0, 20.0),
            &stats(100.0, 1000.0, 75.0),
            &Weights::for_focus(crate::Focus::Balanced),
        );

        assert_eq!(c.verdict, Verdict::Upgrade);
        assert!(!c.resolved_alerts.is_empty() && c.new_alerts.is_empty());
    }

    #[test]
    fn reads_a_rare_with_name_and_base_and_ignores_the_rest() {
        let text = "Item Class: Rings\r\nRarity: Rare\r\nDoom Loop\r\nSapphire Ring\r\n--------\r\nRequires: Level 40\r\n";
        let header = parse_item_header(text).expect("rare");

        assert_eq!(header.rarity, Rarity::Rare);
        assert_eq!(header.name, "Doom Loop");
        assert_eq!(header.base_type.as_deref(), Some("Sapphire Ring"));
    }

    #[test]
    fn reads_a_unique_a_magic_and_a_normal_item() {
        let unique = parse_item_header("Rarity: Unique\nMageblood\nUtility Belt\n--------\nx")
            .expect("unique");
        assert_eq!(
            (unique.rarity, unique.name.as_str()),
            (Rarity::Unique, "Mageblood")
        );

        let magic =
            parse_item_header("Rarity: Magic\nSturdy Ring of the Whale\n--------").expect("magic");
        assert_eq!(magic.rarity, Rarity::Magic);
        assert_eq!(magic.base_type, None);

        let normal = parse_item_header("Rarity: Normal\nGold Ring\n--------").expect("normal");
        assert_eq!(normal.name, "Gold Ring");

        let from_pob2 = parse_item_header("Rarity: RARE\nDoom Loop\nSapphire Ring").expect("PoB2");
        assert_eq!(from_pob2.rarity, Rarity::Rare);
    }

    #[test]
    fn reads_the_item_class_and_the_stack_size() {
        let text = "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 1,234/5,000";
        let header = parse_item_header(text).expect("header");

        assert_eq!(header.item_class.as_deref(), Some("Stackable Currency"));
        assert_eq!(stack_size(text), Some(1234));
        assert_eq!(stack_size("Rarity: Rare\nX"), None);
    }

    #[test]
    fn tolerates_a_utf8_bom_before_the_first_line() {
        let header = parse_item_header("\u{feff}Rarity: Rare\nX\n--------").expect("bom");

        assert_eq!(header.name, "X");
    }

    #[test]
    fn keeps_an_unknown_rarity_instead_of_rejecting_it() {
        let header = parse_item_header("Rarity: Gem\nFireball\n--------").expect("other");

        assert_eq!(header.rarity, Rarity::Other("Gem".to_owned()));
    }

    #[test]
    fn refuses_a_text_without_rarity_or_name_with_a_useful_message() {
        assert_eq!(
            parse_item_header("anything at all"),
            Err(ItemParseError::NoRarity)
        );
        assert_eq!(parse_item_header(""), Err(ItemParseError::NoRarity));
        assert_eq!(
            parse_item_header("Rarity: Rare\n--------\nx"),
            Err(ItemParseError::NoName)
        );
        assert!(ItemParseError::NoRarity.to_string().contains("Ctrl+C"));
    }

    #[test]
    fn the_verdict_follows_the_sign_of_the_gain_with_a_neutral_zone() {
        assert_eq!(Verdict::from_gain(0.5), Verdict::Upgrade);
        assert_eq!(Verdict::from_gain(-0.5), Verdict::Downgrade);
        assert_eq!(Verdict::from_gain(0.0), Verdict::Equivalent);
        assert_eq!(
            Verdict::from_gain(VERDICT_MIN_GAIN / 2.0),
            Verdict::Equivalent
        );
        assert_eq!(
            Verdict::from_gain(-VERDICT_MIN_GAIN / 2.0),
            Verdict::Equivalent
        );
        assert_eq!(Verdict::from_gain(f64::NAN), Verdict::Equivalent);
    }
}
