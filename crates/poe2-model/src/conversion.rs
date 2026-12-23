//! What was lost converting the game's `.build` file into a PoB2 build.
//!
//! Nothing is dropped silently: every id or item PoB2 could not resolve is listed
//! here, so the UI can show it next to the character.

/// One of the three character attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attribute {
    /// Strength.
    Strength,
    /// Dexterity.
    Dexterity,
    /// Intelligence.
    Intelligence,
}

impl Attribute {
    /// PoB2's name for the attribute (`Strength`, `Dexterity`, `Intelligence`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Strength => "Strength",
            Self::Dexterity => "Dexterity",
            Self::Intelligence => "Intelligence",
        }
    }

    /// Reads PoB2's name back; `None` for anything else.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Strength" => Some(Self::Strength),
            "Dexterity" => Some(Self::Dexterity),
            "Intelligence" => Some(Self::Intelligence),
            _ => None,
        }
    }
}

/// Which attribute an attribute passive gives when the `.build` file does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttributeChoice {
    /// The target build's choice for that node when it allocates it, else the class's
    /// primary attribute.
    #[default]
    Auto,
    /// Always this attribute.
    Fixed(Attribute),
}

/// What the caller knows that the `.build` file does not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportOptions {
    /// How to settle attribute passives the file does not decide.
    pub attribute_choice: AttributeChoice,
    /// The target build's attribute choices by PoB2 node id (used by [`AttributeChoice::Auto`]).
    pub target_attributes: std::collections::BTreeMap<u32, Attribute>,
}

/// An item of the `.build` file that could not be placed in the PoB2 build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnparsedItem {
    /// PoB2 slot name (`Ring 2`), or the game's `inventory_id#slot_x` when PoB2 has no slot.
    pub slot: String,
    /// First line of the item text (its name), empty when the text was empty.
    pub name: String,
    /// Why PoB2 could not use it.
    pub reason: String,
}

/// Result of resolving a `.build` file against PoB2's data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversionReport {
    /// Passive ids PoB2's tree does not know (or could not connect: see `notes`).
    pub unknown_passives: Vec<String>,
    /// Gem metadata ids PoB2 does not know (skills and supports).
    pub unknown_gems: Vec<String>,
    /// Items that could not be placed.
    pub unparsed_items: Vec<UnparsedItem>,
    /// Everything else worth telling the user (guesses, defaults, ignored copies).
    pub notes: Vec<String>,
}

impl ConversionReport {
    /// True when nothing was lost and there is nothing to tell.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.unknown_passives.is_empty()
            && self.unknown_gems.is_empty()
            && self.unparsed_items.is_empty()
            && self.notes.is_empty()
    }

    /// One human-readable line per finding, ready to display.
    #[must_use]
    pub fn warning_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.unknown_passives.is_empty() {
            lines.push(format!(
                "{} passive(s) unknown to PoB2, not allocated: {}",
                self.unknown_passives.len(),
                self.unknown_passives.join(", ")
            ));
        }
        if !self.unknown_gems.is_empty() {
            lines.push(format!(
                "{} gem(s) unknown to PoB2, skipped: {}",
                self.unknown_gems.len(),
                self.unknown_gems.join(", ")
            ));
        }
        for item in &self.unparsed_items {
            let name = if item.name.is_empty() {
                "item"
            } else {
                &item.name
            };
            lines.push(format!(
                "{name} ({}) not equipped: {}",
                item.slot, item.reason
            ));
        }
        lines.extend(self.notes.iter().cloned());
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_round_trip_through_pob2_names() {
        for attribute in [
            Attribute::Strength,
            Attribute::Dexterity,
            Attribute::Intelligence,
        ] {
            assert_eq!(Attribute::from_name(attribute.name()), Some(attribute));
        }
        assert_eq!(Attribute::from_name("Luck"), None);
    }

    #[test]
    fn an_empty_report_is_clean_and_has_no_lines() {
        let report = ConversionReport::default();

        assert!(report.is_clean());
        assert!(report.warning_lines().is_empty());
    }

    #[test]
    fn every_kind_of_finding_gets_a_line_naming_what_was_lost() {
        let report = ConversionReport {
            unknown_passives: vec!["a".into(), "b".into()],
            unknown_gems: vec!["Metadata/X".into()],
            unparsed_items: vec![UnparsedItem {
                slot: "Ring 2".into(),
                name: "Odd Ring".into(),
                reason: "unknown base".into(),
            }],
            notes: vec!["level guessed".into()],
        };

        let lines = report.warning_lines();

        assert!(!report.is_clean());
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("2 passive(s)") && lines[0].ends_with("a, b"));
        assert!(lines[1].contains("Metadata/X"));
        assert_eq!(lines[2], "Odd Ring (Ring 2) not equipped: unknown base");
        assert_eq!(lines[3], "level guessed");
    }
}
