//! The character sheet shown by the desktop app's main window.
//!
//! [`CharacterSheet`] is a plain, serialisable snapshot of the build loaded in PoB2:
//! who the character is, its defences, resistances, attributes, damage, warnings,
//! equipped items and skill groups. It is built from values the engine already
//! computed (no game formula here, ADR-0001) and carries no behaviour beyond
//! conversion, so the UI layer only has to render it.

use poe2_advisor::{Alert, Severity};
use poe2_model::{BuildSteps, CharacterInfo, EquippedItem, SkillGroup, Stats};
use serde::Serialize;

/// The build file the sheet was read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct BuildFile {
    /// File name without directory (`Witch.xml`).
    pub name: String,
    /// Last modification time, seconds since the Unix epoch.
    pub modified_unix: u64,
}

/// Identity of the character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct CharacterView {
    /// Base class (`Witch`).
    pub class_name: String,
    /// Ascendancy, once chosen.
    pub ascendancy: Option<String>,
    /// Character level.
    pub level: u32,
    /// First gem of the main socket group.
    pub main_skill: Option<String>,
}

/// Defensive pools and the effective health PoB2 reports.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct DefencesView {
    /// Maximum life.
    pub life: f64,
    /// Maximum energy shield.
    pub energy_shield: f64,
    /// Maximum mana.
    pub mana: f64,
    /// Total spirit.
    pub spirit: f64,
    /// Spirit left after reservations (negative when over-reserved).
    pub spirit_unreserved: f64,
    /// Total effective HP according to PoB2.
    pub total_ehp: f64,
}

/// Elemental and chaos resistances, in percent.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ResistancesView {
    /// Fire.
    pub fire: f64,
    /// Cold.
    pub cold: f64,
    /// Lightning.
    pub lightning: f64,
    /// Chaos.
    pub chaos: f64,
}

/// Character attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct AttributesView {
    /// Strength.
    pub strength: f64,
    /// Dexterity.
    pub dexterity: f64,
    /// Intelligence.
    pub intelligence: f64,
}

/// A diagnostic from the advisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct WarningView {
    /// `critical` or `warning` (CSS class in the UI).
    pub severity: &'static str,
    /// Message as written by the advisor.
    pub message: String,
}

/// An item worn in a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct ItemView {
    /// Base slot name (`Ring 1`, `Body Armour`, `Flask 2`…).
    pub slot: String,
    /// Display name.
    pub name: String,
    /// Base type.
    pub base_name: String,
    /// Lower-case rarity: `normal`, `magic`, `rare`, `unique`, or `other`.
    pub rarity: &'static str,
    /// Raw item text, shown as is (never interpreted as HTML).
    pub raw: String,
    /// Character level needed to wear it (0: none).
    pub level: u32,
    /// Its lines as a player reads them, rolls applied.
    pub mods: Vec<ModView>,
}

/// A line of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct ModView {
    /// The line (`+60 to maximum Life`).
    pub text: String,
    /// `enchant`, `rune`, `implicit` or `explicit`.
    pub kind: String,
}

/// A gem of a skill group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct GemView {
    /// Gem name.
    pub name: String,
    /// Gem level.
    pub level: u32,
    /// Gem quality, in percent.
    pub quality: u32,
    /// Whether the gem is a support.
    pub is_support: bool,
    /// Whether the gem is enabled.
    pub enabled: bool,
}

/// A skill group of the active skill set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct SkillGroupView {
    /// User label, if any.
    pub label: Option<String>,
    /// Slot the group is socketed in.
    pub slot: Option<String>,
    /// Whether it is the build's main group.
    pub is_main: bool,
    /// Whether the group is enabled.
    pub enabled: bool,
    /// Whether the group is usable in the active weapon set.
    pub active_in_current_set: bool,
    /// The group's gems, active skill first.
    pub gems: Vec<GemView>,
}

/// Snapshot of the loaded build, ready to render.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct CharacterSheet {
    /// Set when the newest save of the build could not be loaded: the sheet then shows
    /// the previous build and the UI must say so.
    pub stale_warning: Option<String>,
    /// Slot names of the gear grid, in display order (see [`GRID_SLOTS`]).
    pub grid_slots: Vec<&'static str>,
    /// File the build was read from, when it came from a file.
    pub build_file: Option<BuildFile>,
    /// What was lost or guessed converting the game's `.build` file (empty for a PoB2
    /// build): one line per finding, shown as a banner.
    pub conversion_warnings: Vec<String>,
    /// The steps the author of the build prepared ("Levelling", "Endgame"…), in their order. One
    /// or none: nothing to choose.
    pub steps: Vec<String>,
    /// The step this sheet shows.
    pub step: Option<String>,
    /// Who the character is.
    pub character: CharacterView,
    /// Life, energy shield, mana, spirit and EHP.
    pub defences: DefencesView,
    /// Resistances.
    pub resistances: ResistancesView,
    /// Attributes.
    pub attributes: AttributesView,
    /// Combined DPS according to PoB2, minions included.
    pub combined_dps: f64,
    /// Advisor diagnostics, most severe first.
    pub warnings: Vec<WarningView>,
    /// Equipped items, in PoB2 slot order.
    pub items: Vec<ItemView>,
    /// Skill groups of the active skill set.
    pub skill_groups: Vec<SkillGroupView>,
}

/// Lower-case rarity as the UI styles it; anything PoB2 spells differently is `other`.
/// Slots of the main gear grid, in display order. The page lays out exactly these
/// (flasks, charms and any other slot go in rows below); each must be a base slot name
/// PoB2 produces, which `tests/sheet_real.rs` checks against a real build.
pub const GRID_SLOTS: [&str; 10] = [
    "Weapon 1",
    "Helmet",
    "Weapon 2",
    "Gloves",
    "Body Armour",
    "Boots",
    "Ring 1",
    "Amulet",
    "Ring 2",
    "Belt",
];

fn rarity_label(rarity: &str) -> &'static str {
    match rarity.to_ascii_uppercase().as_str() {
        "NORMAL" => "normal",
        "MAGIC" => "magic",
        "RARE" => "rare",
        "UNIQUE" => "unique",
        _ => "other",
    }
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Critical => "critical",
        Severity::Warning => "warning",
    }
}

impl CharacterSheet {
    /// Assembles a sheet from what PoB2 and the advisor produced.
    #[must_use]
    pub fn from_parts(
        info: &CharacterInfo,
        stats: &Stats,
        alerts: &[Alert],
        items: &[EquippedItem],
        groups: &[SkillGroup],
    ) -> Self {
        Self {
            stale_warning: None,
            grid_slots: GRID_SLOTS.to_vec(),
            build_file: None,
            conversion_warnings: Vec::new(),
            steps: Vec::new(),
            step: None,
            character: CharacterView {
                class_name: info.class_name.clone(),
                ascendancy: info.ascendancy.clone(),
                level: info.level,
                main_skill: info.main_skill.clone(),
            },
            defences: DefencesView {
                life: stats.life,
                energy_shield: stats.energy_shield,
                mana: stats.mana,
                spirit: stats.spirit,
                spirit_unreserved: stats.spirit_unreserved,
                total_ehp: stats.total_ehp,
            },
            resistances: ResistancesView {
                fire: stats.resistances.fire,
                cold: stats.resistances.cold,
                lightning: stats.resistances.lightning,
                chaos: stats.resistances.chaos,
            },
            attributes: AttributesView {
                strength: stats.attributes.strength,
                dexterity: stats.attributes.dexterity,
                intelligence: stats.attributes.intelligence,
            },
            combined_dps: stats.combined_dps,
            warnings: alerts
                .iter()
                .map(|alert| WarningView {
                    severity: severity_label(alert.severity),
                    message: alert.message.clone(),
                })
                .collect(),
            items: items
                .iter()
                .map(|item| ItemView {
                    slot: item.slot.clone(),
                    name: item.name.clone(),
                    base_name: item.base_name.clone(),
                    rarity: rarity_label(&item.rarity),
                    raw: item.raw.clone(),
                    level: item.level,
                    mods: item
                        .mods
                        .iter()
                        .map(|line| ModView {
                            text: line.text.clone(),
                            kind: line.kind.clone(),
                        })
                        .collect(),
                })
                .collect(),
            skill_groups: groups
                .iter()
                .map(|group| SkillGroupView {
                    label: group.label.clone(),
                    slot: group.slot.clone(),
                    is_main: group.is_main,
                    enabled: group.enabled,
                    active_in_current_set: group.active_in_current_set,
                    gems: group
                        .gems
                        .iter()
                        .map(|gem| GemView {
                            name: gem.name.clone(),
                            level: gem.level,
                            quality: gem.quality,
                            is_support: gem.is_support,
                            enabled: gem.enabled,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Flags the sheet as showing an older build than the newest save, with the reason.
    #[must_use]
    pub fn with_stale_warning(mut self, reason: impl Into<String>) -> Self {
        self.stale_warning = Some(reason.into());
        self
    }

    /// Attaches the lines of a [`poe2_model::ConversionReport`] (see
    /// [`ConversionReport::warning_lines`](poe2_model::ConversionReport::warning_lines)).
    #[must_use]
    pub fn with_conversion_warnings(mut self, lines: Vec<String>) -> Self {
        self.conversion_warnings = lines;
        self
    }

    /// Adds the steps prepared by the author of the build.
    #[must_use]
    pub fn with_steps(mut self, steps: BuildSteps) -> Self {
        self.steps = steps.names;
        self.step = steps.current;
        self
    }

    /// Records which file the build came from and when it was last saved.
    #[must_use]
    pub fn with_build_file(mut self, name: impl Into<String>, modified_unix: u64) -> Self {
        self.build_file = Some(BuildFile {
            name: name.into(),
            modified_unix,
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{Gem, ItemMod, Resistances};

    use super::*;

    #[test]
    fn a_game_build_conversion_report_travels_with_the_sheet() {
        let lines = vec!["2 passive(s) unknown to PoB2".to_owned()];

        let sheet = sample().with_conversion_warnings(lines.clone());

        assert_eq!(sheet.conversion_warnings, lines);
        assert!(sample().conversion_warnings.is_empty());
    }

    fn sample() -> CharacterSheet {
        let info = CharacterInfo {
            class_name: "Witch".to_owned(),
            ascendancy: Some("Infernalist".to_owned()),
            level: 80,
            main_skill: Some("Skeletal Storm Mage".to_owned()),
            ..CharacterInfo::default()
        };
        let stats = Stats {
            life: 1408.0,
            resistances: Resistances {
                fire: 75.0,
                chaos: -30.0,
                ..Resistances::default()
            },
            combined_dps: 1234.5,
            ..Stats::default()
        };
        let alerts = [Alert {
            severity: Severity::Critical,
            message: "chaos resistance is negative".to_owned(),
        }];
        let items = [EquippedItem {
            slot: "Ring 1".to_owned(),
            name: "Doom Loop".to_owned(),
            base_name: "Sapphire Ring".to_owned(),
            rarity: "RARE".to_owned(),
            raw: "Rarity: Rare\nDoom Loop".to_owned(),
            level: 26,
            mods: vec![ItemMod {
                text: "+30 to maximum Life".to_owned(),
                kind: "explicit".to_owned(),
            }],
        }];
        let groups = [SkillGroup {
            is_main: true,
            enabled: true,
            active_in_current_set: true,
            gems: vec![Gem {
                name: "Skeletal Storm Mage".to_owned(),
                level: 14,
                enabled: true,
                ..Gem::default()
            }],
            ..SkillGroup::default()
        }];
        CharacterSheet::from_parts(&info, &stats, &alerts, &items, &groups)
    }

    #[test]
    fn copies_character_stats_items_and_groups_into_the_sheet() {
        let sheet = sample();

        assert_eq!(sheet.character.class_name, "Witch");
        assert_eq!(sheet.character.level, 80);
        assert!((sheet.defences.life - 1408.0).abs() < f64::EPSILON);
        assert!((sheet.resistances.chaos + 30.0).abs() < f64::EPSILON);
        assert_eq!(sheet.items[0].slot, "Ring 1");
        assert_eq!(sheet.items[0].level, 26);
        assert_eq!(sheet.items[0].mods[0].text, "+30 to maximum Life");
        assert_eq!(sheet.skill_groups[0].gems[0].level, 14);
        assert!(sheet.skill_groups[0].is_main);
        assert!(sheet.build_file.is_none());
    }

    #[test]
    fn maps_severity_and_rarity_to_the_labels_the_ui_styles() {
        let sheet = sample();

        assert_eq!(sheet.warnings[0].severity, "critical");
        assert_eq!(sheet.items[0].rarity, "rare");
        assert_eq!(rarity_label("Unique"), "unique");
        assert_eq!(rarity_label("RELIC"), "other");
    }

    #[test]
    fn a_stale_warning_is_carried_in_the_sheet_and_its_json() {
        let sheet = sample().with_stale_warning("build Witch.xml: cannot parse");

        assert_eq!(
            sheet.stale_warning.as_deref(),
            Some("build Witch.xml: cannot parse")
        );
        let json = serde_json::to_value(&sheet).expect("serialise");
        assert_eq!(json["stale_warning"], "build Witch.xml: cannot parse");
        assert!(serde_json::to_value(sample()).expect("serialise")["stale_warning"].is_null());
    }

    #[test]
    fn the_grid_slots_are_unique_and_travel_in_the_sheet() {
        let mut unique = GRID_SLOTS.to_vec();
        unique.sort_unstable();
        unique.dedup();

        assert_eq!(unique.len(), GRID_SLOTS.len());
        assert_eq!(sample().grid_slots, GRID_SLOTS.to_vec());
        assert!(GRID_SLOTS.iter().all(|slot| !slot.is_empty()));
    }

    #[test]
    fn records_the_build_file_name_and_modification_time() {
        let sheet = sample().with_build_file("Witch.xml", 1_700_000_000);

        let file = sheet.build_file.expect("build file");
        assert_eq!(file.name, "Witch.xml");
        assert_eq!(file.modified_unix, 1_700_000_000);
    }

    #[test]
    fn serialises_to_the_json_shape_the_page_reads() {
        let json = serde_json::to_value(sample()).expect("serialise");

        assert_eq!(json["character"]["ascendancy"], "Infernalist");
        assert_eq!(json["items"][0]["rarity"], "rare");
        assert_eq!(json["warnings"][0]["severity"], "critical");
        assert!(json["build_file"].is_null());
    }
}
