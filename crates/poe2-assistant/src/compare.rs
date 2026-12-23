//! Live character against the followed build: what differs, section by section.
//!
//! Pure functions over two [`CharacterSheet`]s (the live character and the target
//! build), so they are tested with hand-built sheets and need no PoB2. Every number
//! compared was computed by PoB2 (ADR-0001); nothing here is a game formula.

use serde::Serialize;

use crate::sheet::{CharacterSheet, GRID_SLOTS, GemView, ItemView, SkillGroupView};
use crate::tree_diff::TreeComparison;

/// How a gear slot differs between the live character and the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GearStatus {
    /// Same item name, same base type and same mods.
    Same,
    /// Same item name and base type, but the item text differs (other rolls or mods,
    /// quality, sockets…).
    SameNameDifferentMods,
    /// Both wear something, but not the same item.
    Different,
    /// The target wears an item the live character lacks.
    MissingInLive,
    /// The live character wears an item the target leaves empty.
    EmptyInTarget,
}

/// One gear slot, live item against target item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GearDiff {
    /// Base slot name (`Ring 1`…).
    pub slot: String,
    /// How the two sides relate.
    pub status: GearStatus,
    /// What the live character wears there.
    pub live: Option<ItemView>,
    /// What the target wears there.
    pub target: Option<ItemView>,
}

/// How a skill group relates between the two builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillStatus {
    /// Both builds run the skill.
    Matched,
    /// Only the target runs it.
    TargetOnly,
    /// Only the live character runs it.
    LiveOnly,
}

/// A gem present on both sides with a different level or quality.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GemGap {
    /// Gem name.
    pub name: String,
    /// Level on the live character.
    pub live_level: u32,
    /// Level in the target.
    pub target_level: u32,
    /// Quality (percent) on the live character.
    pub live_quality: u32,
    /// Quality (percent) in the target.
    pub target_quality: u32,
}

/// A skill group matched, or not, by the name of its main skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillDiff {
    /// Name of the group's main skill.
    pub skill: String,
    /// How the two sides relate.
    pub status: SkillStatus,
    /// Enabled gems of the live group (empty for `target_only`).
    pub live_gems: Vec<GemView>,
    /// Enabled gems of the target group (empty for `live_only`).
    pub target_gems: Vec<GemView>,
    /// Gems (supports) the target has and the live group lacks.
    pub to_add: Vec<String>,
    /// Gems the live group has and the target lacks.
    pub to_remove: Vec<String>,
    /// Gems on both sides whose level or quality differ.
    pub gem_gaps: Vec<GemGap>,
}

/// One compared number.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatDelta {
    /// Stable identifier (`life`, `fire_res`…).
    pub id: &'static str,
    /// Label shown to the user.
    pub label: &'static str,
    /// Value on the live character.
    pub live: f64,
    /// Value in the target build.
    pub target: f64,
    /// `target - live`: what moving to the target changes.
    pub delta: f64,
}

/// Everything that differs between the live character and the target build.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Comparison {
    /// Gear, slot by slot.
    pub gear: Vec<GearDiff>,
    /// Skill groups.
    pub skills: Vec<SkillDiff>,
    /// Stat deltas.
    pub stats: Vec<StatDelta>,
    /// Passive tree, when the caller read both trees (see [`crate::tree_diff::compare_trees`]).
    pub tree: Option<TreeComparison>,
}

impl Comparison {
    /// Adds the passive tree comparison.
    #[must_use]
    pub fn with_tree(mut self, tree: TreeComparison) -> Self {
        self.tree = Some(tree);
        self
    }
}

/// Compares the live character with the target build.
#[must_use]
pub fn compare_sheets(live: &CharacterSheet, target: &CharacterSheet) -> Comparison {
    Comparison {
        gear: compare_gear(live, target),
        skills: compare_skills(live, target),
        stats: compare_stats(live, target),
        tree: None,
    }
}

/// The item text without the `Unique ID:` line, which PoB2 generates per item copy and
/// says nothing about the item itself; surrounding blanks are ignored.
fn mods_text(raw: &str) -> Vec<&str> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Unique ID:"))
        .collect()
}

fn gear_status(live: Option<&ItemView>, target: Option<&ItemView>) -> Option<GearStatus> {
    match (live, target) {
        (None, None) => None,
        (None, Some(_)) => Some(GearStatus::MissingInLive),
        (Some(_), None) => Some(GearStatus::EmptyInTarget),
        (Some(live), Some(target)) => Some(
            if live.name != target.name || live.base_name != target.base_name {
                GearStatus::Different
            } else if mods_text(&live.raw) == mods_text(&target.raw) {
                GearStatus::Same
            } else {
                GearStatus::SameNameDifferentMods
            },
        ),
    }
}

/// Grid slots first, in display order, then every other slot either side uses.
fn compare_gear(live: &CharacterSheet, target: &CharacterSheet) -> Vec<GearDiff> {
    let find = |sheet: &CharacterSheet, slot: &str| -> Option<ItemView> {
        sheet.items.iter().find(|item| item.slot == slot).cloned()
    };
    let mut slots: Vec<&str> = GRID_SLOTS.to_vec();
    let mut others: Vec<&str> = live
        .items
        .iter()
        .chain(&target.items)
        .map(|item| item.slot.as_str())
        .filter(|slot| !GRID_SLOTS.contains(slot))
        .collect();
    others.sort_unstable();
    others.dedup();
    slots.extend(others);
    slots
        .into_iter()
        .filter_map(|slot| {
            let (live_item, target_item) = (find(live, slot), find(target, slot));
            let status = gear_status(live_item.as_ref(), target_item.as_ref())?;
            Some(GearDiff {
                slot: slot.to_owned(),
                status,
                live: live_item,
                target: target_item,
            })
        })
        .collect()
}

/// The enabled gems of a group that counts: enabled, with at least one enabled gem.
fn used_gems(group: &SkillGroupView) -> Vec<GemView> {
    if !group.enabled {
        return Vec::new();
    }
    group
        .gems
        .iter()
        .filter(|gem| gem.enabled)
        .cloned()
        .collect()
}

/// Name of the group's main skill: its first active gem, else its first gem.
fn main_skill(gems: &[GemView]) -> Option<&str> {
    gems.iter()
        .find(|gem| !gem.is_support)
        .or_else(|| gems.first())
        .map(|gem| gem.name.as_str())
}

/// Gems of `from` whose name is not in `other`, each `other` gem consumed once.
fn missing_from(from: &[GemView], other: &[GemView]) -> Vec<String> {
    let mut pool: Vec<&str> = other.iter().map(|gem| gem.name.as_str()).collect();
    let mut missing = Vec::new();
    for gem in from {
        match pool.iter().position(|name| *name == gem.name) {
            Some(index) => {
                pool.swap_remove(index);
            }
            None => missing.push(gem.name.clone()),
        }
    }
    missing
}

fn gem_gaps(live: &[GemView], target: &[GemView]) -> Vec<GemGap> {
    target
        .iter()
        .filter_map(|wanted| {
            let have = live.iter().find(|gem| gem.name == wanted.name)?;
            (have.level != wanted.level || have.quality != wanted.quality).then(|| GemGap {
                name: wanted.name.clone(),
                live_level: have.level,
                target_level: wanted.level,
                live_quality: have.quality,
                target_quality: wanted.quality,
            })
        })
        .collect()
}

/// Groups matched by main skill name, in target order, then the live-only groups. Two
/// groups with the same main skill are paired in order of appearance.
fn compare_skills(live: &CharacterSheet, target: &CharacterSheet) -> Vec<SkillDiff> {
    let mut live_groups: Vec<Option<(String, Vec<GemView>)>> = live
        .skill_groups
        .iter()
        .filter_map(|group| {
            let gems = used_gems(group);
            Some((main_skill(&gems)?.to_owned(), gems))
        })
        .map(Some)
        .collect();
    let mut diffs = Vec::new();
    for group in &target.skill_groups {
        let target_gems = used_gems(group);
        let Some(skill) = main_skill(&target_gems).map(str::to_owned) else {
            continue;
        };
        let paired = live_groups
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|(name, _)| *name == skill))
            .and_then(Option::take);
        diffs.push(match paired {
            Some((_, live_gems)) => SkillDiff {
                to_add: missing_from(&target_gems, &live_gems),
                to_remove: missing_from(&live_gems, &target_gems),
                gem_gaps: gem_gaps(&live_gems, &target_gems),
                skill,
                status: SkillStatus::Matched,
                live_gems,
                target_gems,
            },
            None => SkillDiff {
                skill,
                status: SkillStatus::TargetOnly,
                live_gems: Vec::new(),
                target_gems,
                to_add: Vec::new(),
                to_remove: Vec::new(),
                gem_gaps: Vec::new(),
            },
        });
    }
    diffs.extend(
        live_groups
            .into_iter()
            .flatten()
            .map(|(skill, live_gems)| SkillDiff {
                skill,
                status: SkillStatus::LiveOnly,
                live_gems,
                target_gems: Vec::new(),
                to_add: Vec::new(),
                to_remove: Vec::new(),
                gem_gaps: Vec::new(),
            }),
    );
    diffs
}

/// The compared numbers, in display order.
fn compare_stats(live: &CharacterSheet, target: &CharacterSheet) -> Vec<StatDelta> {
    type Read = fn(&CharacterSheet) -> f64;
    const STATS: [(&str, &str, Read); 13] = [
        ("life", "Life", |s| s.defences.life),
        ("energy_shield", "Energy Shield", |s| {
            s.defences.energy_shield
        }),
        ("mana", "Mana", |s| s.defences.mana),
        ("spirit", "Spirit", |s| s.defences.spirit),
        ("total_ehp", "Total EHP", |s| s.defences.total_ehp),
        ("fire_res", "Fire resistance", |s| s.resistances.fire),
        ("cold_res", "Cold resistance", |s| s.resistances.cold),
        ("lightning_res", "Lightning resistance", |s| {
            s.resistances.lightning
        }),
        ("chaos_res", "Chaos resistance", |s| s.resistances.chaos),
        ("strength", "Strength", |s| s.attributes.strength),
        ("dexterity", "Dexterity", |s| s.attributes.dexterity),
        ("intelligence", "Intelligence", |s| {
            s.attributes.intelligence
        }),
        ("combined_dps", "Combined DPS", |s| s.combined_dps),
    ];
    STATS
        .iter()
        .map(|&(id, label, read)| {
            let (live, target) = (read(live), read(target));
            StatDelta {
                id,
                label,
                live,
                target,
                delta: target - live,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(slot: &str, name: &str, base: &str) -> ItemView {
        ItemView {
            slot: slot.to_owned(),
            name: name.to_owned(),
            base_name: base.to_owned(),
            rarity: "unique",
            raw: format!("Rarity: Unique\n{name}\n{base}"),
        }
    }

    fn gem(name: &str, level: u32, quality: u32, is_support: bool) -> GemView {
        GemView {
            name: name.to_owned(),
            level,
            quality,
            is_support,
            enabled: true,
        }
    }

    fn group(gems: Vec<GemView>) -> SkillGroupView {
        SkillGroupView {
            enabled: true,
            active_in_current_set: true,
            gems,
            ..SkillGroupView::default()
        }
    }

    fn sheet(items: Vec<ItemView>, groups: Vec<SkillGroupView>) -> CharacterSheet {
        CharacterSheet {
            grid_slots: GRID_SLOTS.to_vec(),
            items,
            skill_groups: groups,
            ..CharacterSheet::default()
        }
    }

    fn gear_status(comparison: &Comparison, slot: &str) -> GearStatus {
        comparison
            .gear
            .iter()
            .find(|diff| diff.slot == slot)
            .unwrap_or_else(|| panic!("no diff for {slot}"))
            .status
    }

    #[test]
    fn tags_each_gear_slot_same_different_missing_or_empty() {
        let live = sheet(
            vec![
                item("Helmet", "Crown", "Iron Hat"),
                item("Ring 1", "Doom Loop", "Sapphire Ring"),
                item("Belt", "Old Belt", "Heavy Belt"),
                item("Gloves", "Grip", "Mitts"),
            ],
            vec![],
        );
        let target = sheet(
            vec![
                item("Helmet", "Crown", "Iron Hat"),
                item("Ring 1", "Other Ring", "Sapphire Ring"),
                item("Amulet", "Star", "Jade Amulet"),
                item("Gloves", "Grip", "Better Mitts"),
            ],
            vec![],
        );

        let comparison = compare_sheets(&live, &target);

        assert_eq!(gear_status(&comparison, "Helmet"), GearStatus::Same);
        assert_eq!(gear_status(&comparison, "Ring 1"), GearStatus::Different);
        assert_eq!(gear_status(&comparison, "Gloves"), GearStatus::Different);
        assert_eq!(
            gear_status(&comparison, "Amulet"),
            GearStatus::MissingInLive
        );
        assert_eq!(gear_status(&comparison, "Belt"), GearStatus::EmptyInTarget);
        let amulet = comparison
            .gear
            .iter()
            .find(|d| d.slot == "Amulet")
            .expect("amulet");
        assert!(amulet.live.is_none() && amulet.target.is_some());
    }

    #[test]
    fn same_name_and_base_with_other_mods_is_its_own_status() {
        let mut other_rolls = item("Ring 1", "Doom Loop", "Sapphire Ring");
        other_rolls.raw =
            "Rarity: Unique\nDoom Loop\nSapphire Ring\n+30 to maximum Life".to_owned();
        let live = sheet(vec![item("Ring 1", "Doom Loop", "Sapphire Ring")], vec![]);
        let target = sheet(vec![other_rolls], vec![]);

        let comparison = compare_sheets(&live, &target);

        assert_eq!(
            gear_status(&comparison, "Ring 1"),
            GearStatus::SameNameDifferentMods
        );
        let json = serde_json::to_value(&comparison).expect("json");
        assert_eq!(json["gear"][0]["status"], "same_name_different_mods");
    }

    #[test]
    fn a_different_unique_id_line_alone_does_not_make_two_copies_differ() {
        let mut live_item = item("Ring 1", "Doom Loop", "Sapphire Ring");
        let mut target_item = live_item.clone();
        live_item.raw = "Rarity: Unique\nDoom Loop\nUnique ID: aaa\n+30 Life".to_owned();
        target_item.raw = "Rarity: Unique\nDoom Loop\nUnique ID: bbb\n+30 Life".to_owned();

        let comparison = compare_sheets(
            &sheet(vec![live_item], vec![]),
            &sheet(vec![target_item], vec![]),
        );

        assert_eq!(gear_status(&comparison, "Ring 1"), GearStatus::Same);
    }

    #[test]
    fn lists_grid_slots_first_then_other_slots_and_skips_slots_empty_on_both_sides() {
        let live = sheet(vec![item("Flask 1", "A", "F")], vec![]);
        let target = sheet(
            vec![item("Charm 1", "B", "C"), item("Helmet", "H", "Hat")],
            vec![],
        );

        let slots: Vec<String> = compare_sheets(&live, &target)
            .gear
            .into_iter()
            .map(|diff| diff.slot)
            .collect();

        assert_eq!(slots, ["Helmet", "Charm 1", "Flask 1"]);
    }

    #[test]
    fn keeps_the_full_item_text_on_both_sides() {
        let live = sheet(vec![item("Helmet", "A", "Hat")], vec![]);
        let target = sheet(vec![item("Helmet", "B", "Hat")], vec![]);

        let diff = &compare_sheets(&live, &target).gear[0];

        assert_eq!(
            diff.live.as_ref().expect("live").raw,
            "Rarity: Unique\nA\nHat"
        );
        assert_eq!(
            diff.target.as_ref().expect("target").raw,
            "Rarity: Unique\nB\nHat"
        );
    }

    #[test]
    fn matches_skill_groups_by_main_skill_and_lists_supports_to_add_and_remove() {
        let live = sheet(
            vec![],
            vec![group(vec![
                gem("Skeletal Storm Mage", 17, 0, false),
                gem("Elemental Penetration", 1, 0, true),
                gem("Rapid Casting II", 1, 0, true),
            ])],
        );
        let target = sheet(
            vec![],
            vec![group(vec![
                gem("Skeletal Storm Mage", 17, 0, false),
                gem("Elemental Penetration", 1, 0, true),
                gem("Feeding Frenzy II", 1, 0, true),
            ])],
        );

        let skills = compare_sheets(&live, &target).skills;

        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].skill, "Skeletal Storm Mage");
        assert_eq!(skills[0].status, SkillStatus::Matched);
        assert_eq!(skills[0].to_add, ["Feeding Frenzy II"]);
        assert_eq!(skills[0].to_remove, ["Rapid Casting II"]);
        assert!(skills[0].gem_gaps.is_empty());
    }

    #[test]
    fn reports_level_and_quality_gaps_of_gems_present_on_both_sides() {
        let live = sheet(
            vec![],
            vec![group(vec![
                gem("Frost Bomb", 15, 0, false),
                gem("Potent Exposure", 1, 5, true),
            ])],
        );
        let target = sheet(
            vec![],
            vec![group(vec![
                gem("Frost Bomb", 18, 20, false),
                gem("Potent Exposure", 1, 5, true),
            ])],
        );

        let skill = &compare_sheets(&live, &target).skills[0];

        assert_eq!(
            skill.gem_gaps,
            [GemGap {
                name: "Frost Bomb".to_owned(),
                live_level: 15,
                target_level: 18,
                live_quality: 0,
                target_quality: 20,
            }]
        );
    }

    #[test]
    fn flags_skills_only_one_side_runs() {
        let live = sheet(
            vec![],
            vec![group(vec![gem("Pain Offering", 16, 0, false)])],
        );
        let target = sheet(
            vec![],
            vec![group(vec![gem("Convalescence", 12, 0, false)])],
        );

        let skills = compare_sheets(&live, &target).skills;

        let by_name = |name: &str| skills.iter().find(|s| s.skill == name).expect(name);
        assert_eq!(by_name("Convalescence").status, SkillStatus::TargetOnly);
        assert_eq!(by_name("Convalescence").target_gems.len(), 1);
        assert!(by_name("Convalescence").live_gems.is_empty());
        assert_eq!(by_name("Pain Offering").status, SkillStatus::LiveOnly);
        assert_eq!(by_name("Pain Offering").live_gems.len(), 1);
    }

    #[test]
    fn ignores_disabled_gems_and_disabled_groups() {
        let mut off = gem("Rapid Casting II", 1, 0, true);
        off.enabled = false;
        let mut disabled_group = group(vec![gem("Pain Offering", 16, 0, false)]);
        disabled_group.enabled = false;
        let live = sheet(
            vec![],
            vec![
                group(vec![gem("Frost Bomb", 15, 0, false), off]),
                disabled_group,
            ],
        );
        let target = sheet(vec![], vec![group(vec![gem("Frost Bomb", 15, 0, false)])]);

        let skills = compare_sheets(&live, &target).skills;

        assert_eq!(skills.len(), 1);
        assert!(skills[0].to_remove.is_empty(), "{:?}", skills[0].to_remove);
    }

    #[test]
    fn pairs_two_groups_of_the_same_skill_in_order() {
        let live = sheet(
            vec![],
            vec![
                group(vec![gem("Frost Bomb", 15, 0, false)]),
                group(vec![gem("Frost Bomb", 10, 0, false)]),
            ],
        );
        let target = sheet(vec![], vec![group(vec![gem("Frost Bomb", 15, 0, false)])]);

        let skills = compare_sheets(&live, &target).skills;

        assert_eq!(skills.len(), 2);
        assert_eq!(skills[0].status, SkillStatus::Matched);
        assert_eq!(skills[1].status, SkillStatus::LiveOnly);
    }

    #[test]
    fn computes_stat_deltas_as_target_minus_live() {
        let mut live = sheet(vec![], vec![]);
        let mut target = sheet(vec![], vec![]);
        live.defences.life = 1400.0;
        target.defences.life = 2000.0;
        live.resistances.fire = 75.0;
        target.resistances.fire = 60.0;
        live.combined_dps = 100.0;
        target.combined_dps = 400.0;

        let stats = compare_sheets(&live, &target).stats;

        let by_id = |id: &str| stats.iter().find(|s| s.id == id).expect(id);
        assert!((by_id("life").delta - 600.0).abs() < f64::EPSILON);
        assert!((by_id("fire_res").delta + 15.0).abs() < f64::EPSILON);
        for id in [
            "life",
            "energy_shield",
            "mana",
            "spirit",
            "total_ehp",
            "fire_res",
            "cold_res",
            "lightning_res",
            "chaos_res",
            "strength",
            "dexterity",
            "intelligence",
            "combined_dps",
        ] {
            by_id(id);
        }
    }

    #[test]
    fn serialises_statuses_in_snake_case() {
        let live = sheet(vec![], vec![]);
        let target = sheet(vec![item("Helmet", "H", "Hat")], vec![]);

        let json = serde_json::to_value(compare_sheets(&live, &target)).expect("json");

        assert_eq!(json["gear"][0]["status"], "missing_in_live");
    }
}
