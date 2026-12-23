//! The game's own build file (`.build`): a JSON document the in-game build planner
//! writes and reads.
//!
//! This module only **parses** it into typed values at the boundary: it knows the file's
//! shape, nothing about PoB2 or the passive tree. Turning ids into PoB2 nodes, gems and
//! items is `poe2-pob`'s job (it owns PoB2's data).
//!
//! Shape (real files also carry fields we ignore, such as `author`):
//!
//! ```json
//! { "name": "...", "ascendancy": "Witch1",
//!   "passives": [{ "id": "minion_offence41", "weapon_set": 0 }],
//!   "skills": [{ "id": "Metadata/Items/Gems/SkillGem...", "additional_text": "Level 12",
//!                "support_skills": ["Metadata/Items/Gems/SupportGem..."] }],
//!   "inventory_slots": [{ "inventory_id": "Helm1", "slot_x": 0, "additional_text": "name\nbase\nmods" }] }
//! ```
//!
//! # Example
//!
//! ```
//! use poe2_build_io::parse_game_build;
//!
//! # fn main() -> Result<(), poe2_build_io::GameBuildError> {
//! let build = parse_game_build(r#"{ "name": "Witch", "ascendancy": "Witch1" }"#)?;
//! assert_eq!(build.ascendancy.as_deref(), Some("Witch1"));
//! # Ok(())
//! # }
//! ```

use serde::Deserialize;

/// Largest `.build` file accepted. A real file is a few tens of KB; the cap protects
/// against a wrong file being picked (the path comes from the user, the content from disk).
pub const MAX_GAME_BUILD_BYTES: usize = 1024 * 1024;
/// Highest weapon set number the game uses for a passive (0 = all sets).
const MAX_WEAPON_SET: u8 = 3;

/// Why a `.build` file was refused.
#[derive(Debug, thiserror::Error)]
pub enum GameBuildError {
    /// The file is larger than [`MAX_GAME_BUILD_BYTES`].
    #[error(
        "the .build file is {size} bytes, over the {MAX_GAME_BUILD_BYTES}-byte limit: is it the right file?"
    )]
    TooLarge {
        /// Size of the refused content.
        size: usize,
    },
    /// Not valid JSON, or not the shape of a `.build` file.
    #[error("not a readable .build file: {0}")]
    Invalid(#[from] serde_json::Error),
    /// A field has a value the game never writes.
    #[error("invalid .build file: {0}")]
    BadValue(String),
}

/// A passive node the character has allocated, by the game's string id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GamePassive {
    /// String id (`"minion_offence41"`, `"AscendancyWitch1Notable7"`, quest flags…).
    pub id: String,
    /// Weapon set the node belongs to: 0 for all sets, 1 to 3 for one.
    #[serde(default)]
    pub weapon_set: u8,
    /// Author's note. PoB2's exporter writes `Allocate <attribute>` here for an attribute
    /// passive, the only place the choice is recorded; the game's own export has none.
    #[serde(default)]
    pub additional_text: Option<String>,
}

/// A support gem socketed in a skill: the file writes a bare id or an object.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum GameSupport {
    /// `"Metadata/Items/Gems/SupportGem..."`.
    Id(String),
    /// `{ "id": "...", "additional_text": "Level 3" }`.
    Detailed {
        /// Gem metadata id.
        id: String,
        /// Free text; `Level N, Q% Quality` when the exporter knew them.
        #[serde(default)]
        additional_text: Option<String>,
    },
}

impl GameSupport {
    /// Gem metadata id.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Id(id) | Self::Detailed { id, .. } => id,
        }
    }

    /// Level and quality written for this support, if any.
    #[must_use]
    pub fn gem_settings(&self) -> GemSettings {
        match self {
            Self::Id(_) => GemSettings::default(),
            Self::Detailed {
                additional_text, ..
            } => GemSettings::parse(additional_text.as_deref()),
        }
    }
}

/// An active skill and its supports (one socket group).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GameSkill {
    /// Gem metadata id (`"Metadata/Items/Gems/SkillGemSkeletalStormMage"`).
    pub id: String,
    /// Free text; `Level N[, Q% Quality]` when the exporter knew them.
    #[serde(default)]
    pub additional_text: Option<String>,
    /// Support gems of the group.
    #[serde(default)]
    pub support_skills: Vec<GameSupport>,
}

impl GameSkill {
    /// Level and quality written for the active gem, if any.
    #[must_use]
    pub fn gem_settings(&self) -> GemSettings {
        GemSettings::parse(self.additional_text.as_deref())
    }
}

/// An item in an inventory slot.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GameItemSlot {
    /// Slot family: `Helm1`, `BodyArmour1`, `Weapon1`, `Offhand1`, `Flask1`…
    pub inventory_id: String,
    /// Position inside the family (`Flask1`: 0-1 flasks, 2+ charms).
    #[serde(default)]
    pub slot_x: u8,
    /// Item text: name, base type (rares and uniques), then mods. No `Rarity:` line.
    #[serde(default)]
    pub additional_text: String,
}

/// Level and quality of a gem, as written in its `additional_text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GemSettings {
    /// Gem level, when the text says `Level N`.
    pub level: Option<u32>,
    /// Gem quality in percent, when the text says `Q% Quality`.
    pub quality: Option<u32>,
}

impl GemSettings {
    /// Reads `Level 12` / `Level 11, 5% Quality`. Any other text (an author's note) gives
    /// no level and no quality: it is never guessed at.
    #[must_use]
    pub fn parse(text: Option<&str>) -> Self {
        let mut settings = Self::default();
        for part in text.unwrap_or_default().split(',').map(str::trim) {
            if let Some(level) = part.strip_prefix("Level ") {
                settings.level = level.trim().parse().ok();
            } else if let Some(quality) = part.strip_suffix("% Quality") {
                settings.quality = quality.trim().parse().ok();
            }
        }
        settings
    }
}

/// A parsed `.build` file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GameBuild {
    /// Name of the build.
    #[serde(default)]
    pub name: String,
    /// Ascendancy by internal id (`"Witch1"`); the class follows from it.
    #[serde(default)]
    pub ascendancy: Option<String>,
    /// Allocated passives.
    #[serde(default)]
    pub passives: Vec<GamePassive>,
    /// Skill groups, **without** exact duplicates (see [`dropped_duplicate_skills`]).
    ///
    /// [`dropped_duplicate_skills`]: GameBuild::dropped_duplicate_skills
    #[serde(default)]
    pub skills: Vec<GameSkill>,
    /// Equipped items and flasks.
    #[serde(default)]
    pub inventory_slots: Vec<GameItemSlot>,
    /// How many skill groups were dropped for being an exact copy of an earlier one.
    #[serde(skip)]
    dropped_duplicate_skills: usize,
}

impl GameBuild {
    /// Number of skill groups the file listed twice (same gem, level and supports) that
    /// were dropped. The game's own export writes the groups twice in a row; the copy has
    /// no field telling it apart (no weapon set), so it carries no information.
    #[must_use]
    pub fn dropped_duplicate_skills(&self) -> usize {
        self.dropped_duplicate_skills
    }

    fn validate(&self) -> Result<(), GameBuildError> {
        let bad = |what: String| Err(GameBuildError::BadValue(what));
        for passive in &self.passives {
            if passive.id.trim().is_empty() {
                return bad("a passive has an empty id".to_owned());
            }
            if passive.weapon_set > MAX_WEAPON_SET {
                return bad(format!(
                    "passive {} has weapon set {}, expected 0 to {MAX_WEAPON_SET}",
                    passive.id, passive.weapon_set
                ));
            }
        }
        for skill in &self.skills {
            if skill.id.trim().is_empty() || skill.support_skills.iter().any(|s| s.id().is_empty())
            {
                return bad("a skill or support gem has an empty id".to_owned());
            }
        }
        if let Some(slot) = self
            .inventory_slots
            .iter()
            .find(|slot| slot.inventory_id.trim().is_empty())
        {
            return bad(format!(
                "an item slot has an empty inventory_id (slot_x {})",
                slot.slot_x
            ));
        }
        Ok(())
    }

    /// Removes exact copies of earlier skill groups, remembering how many.
    fn drop_duplicate_skills(&mut self) {
        let mut kept: Vec<GameSkill> = Vec::with_capacity(self.skills.len());
        for skill in std::mem::take(&mut self.skills) {
            if kept.contains(&skill) {
                self.dropped_duplicate_skills += 1;
            } else {
                kept.push(skill);
            }
        }
        self.skills = kept;
    }
}

/// Parses the text of a `.build` file.
///
/// # Errors
///
/// - [`GameBuildError::TooLarge`] over [`MAX_GAME_BUILD_BYTES`];
/// - [`GameBuildError::Invalid`] when the text is not JSON of the expected shape;
/// - [`GameBuildError::BadValue`] for an empty id or a weapon set outside 0 to 3.
pub fn parse_game_build(text: &str) -> Result<GameBuild, GameBuildError> {
    if text.len() > MAX_GAME_BUILD_BYTES {
        return Err(GameBuildError::TooLarge { size: text.len() });
    }
    // The game writes a UTF-8 byte-order mark on some platforms.
    let mut build: GameBuild = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    build.validate()?;
    build.drop_duplicate_skills();
    Ok(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE: &str = include_str!("../tests/fixtures/live-witch-infernalist.build");

    #[test]
    fn reads_the_real_live_character_file() {
        let build = parse_game_build(LIVE).expect("fixture parses");

        assert_eq!(build.ascendancy.as_deref(), Some("Witch1"));
        assert_eq!(build.passives.len(), 90);
        assert_eq!(build.inventory_slots.len(), 14);
        let helm = build
            .inventory_slots
            .iter()
            .find(|slot| slot.inventory_id == "Helm1")
            .expect("helm");
        assert!(
            helm.additional_text
                .starts_with("Ghoul Cowl\nMartyr Crown\n")
        );
    }

    #[test]
    fn the_second_copy_of_the_skill_groups_in_the_real_file_is_dropped_and_counted() {
        let build = parse_game_build(LIVE).expect("fixture parses");

        assert_eq!(build.skills.len(), 12);
        assert_eq!(build.dropped_duplicate_skills(), 9);
    }

    #[test]
    fn two_groups_with_the_same_gem_but_different_supports_are_both_kept() {
        let text = r#"{ "skills": [
            { "id": "A", "support_skills": ["S1"] },
            { "id": "A", "support_skills": ["S2"] } ] }"#;

        let build = parse_game_build(text).expect("parses");

        assert_eq!(build.skills.len(), 2);
        assert_eq!(build.dropped_duplicate_skills(), 0);
    }

    #[test]
    fn a_support_is_a_bare_id_or_an_object_with_a_level() {
        let text = r#"{ "skills": [ { "id": "A", "support_skills": [
            "S1", { "id": "S2", "additional_text": "Level 3" } ] } ] }"#;

        let build = parse_game_build(text).expect("parses");

        let supports = &build.skills[0].support_skills;
        assert_eq!(supports[0].id(), "S1");
        assert_eq!(supports[1].id(), "S2");
        assert_eq!(supports[1].gem_settings().level, Some(3));
    }

    #[test]
    fn a_passive_keeps_the_note_that_says_which_attribute_was_chosen() {
        let text = r#"{ "passives": [
            { "id": "attributes3", "additional_text": "Allocate Intelligence" },
            { "id": "cold34" } ] }"#;

        let build = parse_game_build(text).expect("parses");

        assert_eq!(
            build.passives[0].additional_text.as_deref(),
            Some("Allocate Intelligence")
        );
        assert_eq!(build.passives[1].additional_text, None);
    }

    #[test]
    fn gem_text_gives_level_and_quality() {
        assert_eq!(
            GemSettings::parse(Some("Level 11, 5% Quality")),
            GemSettings {
                level: Some(11),
                quality: Some(5)
            }
        );
        assert_eq!(
            GemSettings::parse(Some("Level 12")),
            GemSettings {
                level: Some(12),
                quality: None
            }
        );
    }

    #[test]
    fn an_authors_note_gives_no_level_and_no_quality() {
        assert_eq!(
            GemSettings::parse(Some("Use this one for bossing")),
            GemSettings::default()
        );
        assert_eq!(GemSettings::parse(None), GemSettings::default());
    }

    #[test]
    fn refuses_text_that_is_not_json() {
        let error = parse_game_build("<PathOfBuilding2/>").expect_err("not json");

        assert!(matches!(error, GameBuildError::Invalid(_)), "{error}");
        assert!(error.to_string().contains("not a readable .build file"));
    }

    #[test]
    fn refuses_json_of_the_wrong_shape() {
        let error = parse_game_build(r#"{ "passives": "none" }"#).expect_err("wrong shape");

        assert!(matches!(error, GameBuildError::Invalid(_)), "{error}");
    }

    #[test]
    fn refuses_a_file_over_the_size_cap() {
        let big = format!(r#"{{ "name": "{}" }}"#, "x".repeat(MAX_GAME_BUILD_BYTES));

        let error = parse_game_build(&big).expect_err("too large");

        assert!(matches!(error, GameBuildError::TooLarge { .. }), "{error}");
    }

    #[test]
    fn refuses_an_empty_passive_id_and_a_weapon_set_out_of_range() {
        let empty = parse_game_build(r#"{ "passives": [{ "id": " " }] }"#).expect_err("empty id");
        let range = parse_game_build(r#"{ "passives": [{ "id": "a", "weapon_set": 9 }] }"#)
            .expect_err("weapon set");

        assert!(matches!(empty, GameBuildError::BadValue(_)), "{empty}");
        assert!(range.to_string().contains("weapon set 9"), "{range}");
    }

    #[test]
    fn accepts_a_byte_order_mark_and_missing_optional_fields() {
        let build = parse_game_build("\u{feff}{}").expect("empty object is a valid empty build");

        assert!(build.passives.is_empty() && build.skills.is_empty());
        assert_eq!(build.ascendancy, None);
    }
}
