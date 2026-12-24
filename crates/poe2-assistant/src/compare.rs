//! Live character against the followed build: what differs, section by section.
//!
//! Pure functions over two [`CharacterSheet`]s (the live character and the target
//! build), so they are tested with hand-built sheets and need no PoB2. Every number
//! compared was computed by PoB2 (ADR-0001); nothing here is a game formula.

use serde::Serialize;

use crate::sheet::{CharacterSheet, GRID_SLOTS, GemView, ItemView, ModView, SkillGroupView};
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
    /// Base slot name (`Ring 1`…) in the target.
    pub slot: String,
    /// How the two sides relate.
    pub status: GearStatus,
    /// What the live character wears instead. A ring or a charm can be in another slot of the
    /// same kind: which finger it is on changes nothing.
    pub live: Option<ItemView>,
    /// What the target wears there.
    pub target: Option<ItemView>,
    /// Each line of the target's item, against the live one.
    pub mods: Vec<ModDiff>,
    /// Lines only the live item has.
    pub extra: Vec<String>,
}

/// How a line of the target's item compares with the live one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModState {
    /// The same line, with the same numbers.
    Same,
    /// The live item has more of it.
    Better,
    /// The live item has less of it.
    Lower,
    /// The live item does not have it.
    Missing,
}

/// A line of the target's item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModDiff {
    /// The line.
    pub text: String,
    /// The same line on the live item, with its own numbers.
    pub yours: Option<String>,
    /// How they compare.
    pub state: ModState,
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

/// Whether two items carry the same lines. The text of an item tells more (quality, sockets,
/// item level) and depends on where the build comes from: it only serves when no line was read.
fn same_mods(live: &ItemView, target: &ItemView) -> bool {
    if live.mods.is_empty() && target.mods.is_empty() {
        return mods_text(&live.raw) == mods_text(&target.raw);
    }
    let lines = |item: &ItemView| {
        let mut lines: Vec<String> = item.mods.iter().map(|line| line.text.clone()).collect();
        lines.sort_unstable();
        lines
    };
    lines(live) == lines(target)
}

fn gear_status(live: Option<&ItemView>, target: Option<&ItemView>) -> Option<GearStatus> {
    match (live, target) {
        (None, None) => None,
        (None, Some(_)) => Some(GearStatus::MissingInLive),
        (Some(_), None) => Some(GearStatus::EmptyInTarget),
        (Some(live), Some(target)) => Some(
            if live.name != target.name || live.base_name != target.base_name {
                GearStatus::Different
            } else if same_mods(live, target) {
                GearStatus::Same
            } else {
                GearStatus::SameNameDifferentMods
            },
        ),
    }
}

/// A line without its numbers, and their sum: what tells whether two lines are the same mod, and
/// which one has more of it.
fn without_numbers(line: &str) -> (String, f64) {
    let (mut shape, mut number, mut sum) = (String::new(), String::new(), 0.0);
    // The space at the end closes a number that ends the line.
    for c in line.chars().chain([' ']) {
        let opens = number.is_empty() && matches!(c, '+' | '-');
        let goes_on = c.is_ascii_digit() || (c == '.' && !number.is_empty());
        if opens || goes_on {
            number.push(c);
            continue;
        }
        if number.ends_with(|c: char| c.is_ascii_digit()) {
            sum += number.parse::<f64>().unwrap_or(0.0);
            shape.push('#');
        } else {
            shape.push_str(&number);
        }
        number.clear();
        shape.push(c);
    }
    (shape.trim_end().to_owned(), sum)
}

/// Each line of the target's item against the live one, then the lines only the live one has.
fn compare_mods(live: &[ModView], target: &[ModView]) -> (Vec<ModDiff>, Vec<String>) {
    let mut left: Vec<(&ModView, String, f64)> = live
        .iter()
        .map(|line| {
            let (shape, sum) = without_numbers(&line.text);
            (line, shape, sum)
        })
        .collect();
    let mods = target
        .iter()
        .map(|wanted| {
            let (shape, sum) = without_numbers(&wanted.text);
            // The same mod of the same kind first: a rune and an affix can say the same thing.
            let found = left
                .iter()
                .position(|(line, other, _)| *other == shape && line.kind == wanted.kind)
                .or_else(|| left.iter().position(|(_, other, _)| *other == shape));
            let (yours, state) = match found.map(|index| left.remove(index)) {
                None => (None, ModState::Missing),
                Some((line, _, have)) => {
                    let state = match have.total_cmp(&sum) {
                        std::cmp::Ordering::Equal => ModState::Same,
                        std::cmp::Ordering::Greater => ModState::Better,
                        std::cmp::Ordering::Less => ModState::Lower,
                    };
                    (Some(line.text.clone()), state)
                }
            };
            ModDiff {
                text: wanted.text.clone(),
                yours,
                state,
            }
        })
        .collect();
    let extra = left
        .into_iter()
        .map(|(line, _, _)| line.text.clone())
        .collect();
    (mods, extra)
}

/// Slots whose items can be swapped without changing anything.
const SWAPPED_SLOTS: [&str; 2] = ["Ring ", "Charm "];

/// The items of `live`, each with the slot of `target` it is compared in. Rings and charms go
/// with the item they are closest to, whatever slot they are in.
fn matched_slots(live: &[ItemView], target: &[ItemView]) -> Vec<(String, ItemView)> {
    let mut matched = Vec::new();
    let swapped = |slot: &str| SWAPPED_SLOTS.iter().find(|kind| slot.starts_with(**kind));
    for item in live.iter().filter(|item| swapped(&item.slot).is_none()) {
        matched.push((item.slot.clone(), item.clone()));
    }
    for kind in SWAPPED_SLOTS {
        let of_kind = |items: &[ItemView]| -> Vec<ItemView> {
            let kept = items.iter().filter(|item| item.slot.starts_with(kind));
            kept.cloned().collect()
        };
        let (mut yours, mut wanted) = (of_kind(live), of_kind(target));
        type Close = fn(&ItemView, &ItemView) -> bool;
        const CLOSEST_FIRST: [Close; 5] = [
            |a, b| a.name == b.name && a.base_name == b.base_name && same_mods(a, b),
            |a, b| a.name == b.name && a.base_name == b.base_name,
            |a, b| a.base_name == b.base_name,
            |a, b| a.slot == b.slot,
            |_, _| true,
        ];
        let mut free: Vec<String> = yours
            .iter()
            .map(|item| item.slot.clone())
            .filter(|slot| !wanted.iter().any(|item| item.slot == *slot))
            .collect();
        for close in CLOSEST_FIRST {
            yours.retain(|item| {
                let Some(index) = wanted.iter().position(|other| close(item, other)) else {
                    return true;
                };
                matched.push((wanted.remove(index).slot, item.clone()));
                false
            });
        }
        // More rings than the target: they keep a slot the target leaves empty.
        for item in yours {
            let own = free.iter().position(|slot| *slot == item.slot).unwrap_or(0);
            if own < free.len() {
                matched.push((free.remove(own), item));
            }
        }
    }
    matched
}

/// Where to try the item the target wears in `slot` when it is compared with nothing. A ring or a
/// charm of the character can be there and be compared elsewhere: another place is then empty.
#[must_use]
pub fn empty_place(slot: &str, live: &[ItemView], target: &[ItemView]) -> String {
    let is_worn = |place: &str| live.iter().any(|item| item.slot == place);
    let kind = SWAPPED_SLOTS.iter().find(|kind| slot.starts_with(**kind));
    kind.filter(|_| is_worn(slot))
        .and_then(|kind| {
            let places = target.iter().map(|item| item.slot.as_str());
            places
                .filter(|place| place.starts_with(kind))
                .find(|place| !is_worn(place))
        })
        .unwrap_or(slot)
        .to_owned()
}

/// Grid slots first, in display order, then every other slot either side uses.
fn compare_gear(live: &CharacterSheet, target: &CharacterSheet) -> Vec<GearDiff> {
    let live_items = matched_slots(&live.items, &target.items);
    let mut slots: Vec<&str> = GRID_SLOTS.to_vec();
    let target_slots = target.items.iter().map(|item| item.slot.as_str());
    let mut others: Vec<&str> = live_items
        .iter()
        .map(|(slot, _)| slot.as_str())
        .chain(target_slots)
        .filter(|slot| !GRID_SLOTS.contains(slot))
        .collect();
    others.sort_unstable();
    others.dedup();
    slots.extend(others);
    slots
        .into_iter()
        .filter_map(|slot| {
            let yours = live_items.iter().find(|(place, _)| place == slot);
            let yours = yours.map(|(_, item)| item.clone());
            let wanted = target.items.iter().find(|item| item.slot == slot).cloned();
            let status = gear_status(yours.as_ref(), wanted.as_ref())?;
            let mods = |item: &Option<ItemView>| {
                item.as_ref()
                    .map(|item| item.mods.clone())
                    .unwrap_or_default()
            };
            let (lines, extra) = compare_mods(&mods(&yours), &mods(&wanted));
            Some(GearDiff {
                slot: slot.to_owned(),
                status,
                live: yours,
                target: wanted,
                mods: lines,
                extra,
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
            ..ItemView::default()
        }
    }

    fn with_mods(mut item: ItemView, lines: &[&str]) -> ItemView {
        item.mods = lines
            .iter()
            .map(|line| ModView {
                text: (*line).to_owned(),
                kind: "explicit".to_owned(),
            })
            .collect();
        item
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
    fn a_ring_is_compared_with_the_closest_one_whatever_finger_it_is_on() {
        let live = sheet(
            vec![
                item("Ring 1", "Doom Loop", "Sapphire Ring"),
                item("Ring 2", "Gale Eye", "Ruby Ring"),
            ],
            vec![],
        );
        let target = sheet(
            vec![
                item("Ring 1", "Other Eye", "Ruby Ring"),
                item("Ring 2", "Doom Loop", "Sapphire Ring"),
            ],
            vec![],
        );

        let gear = compare_sheets(&live, &target).gear;

        assert_eq!(gear.len(), 2);
        assert_eq!(gear[1].status, GearStatus::Same);
        assert_eq!(gear[1].live.as_ref().expect("live").slot, "Ring 1");
        assert_eq!(gear[0].status, GearStatus::Different);
        assert_eq!(gear[0].live.as_ref().expect("live").name, "Gale Eye");
    }

    #[test]
    fn a_ring_or_a_charm_too_many_keeps_a_slot_of_its_own() {
        let live = sheet(
            vec![
                item("Ring 1", "A", "Ruby Ring"),
                item("Ring 2", "B", "Sapphire Ring"),
                item("Charm 1", "C", "Stone Charm"),
            ],
            vec![],
        );
        let target = sheet(
            vec![
                item("Ring 1", "B", "Sapphire Ring"),
                item("Charm 1", "D", "Silver Charm"),
                item("Charm 2", "C", "Stone Charm"),
            ],
            vec![],
        );

        let comparison = compare_sheets(&live, &target);

        assert_eq!(gear_status(&comparison, "Ring 1"), GearStatus::Same);
        assert_eq!(
            gear_status(&comparison, "Ring 2"),
            GearStatus::EmptyInTarget
        );
        assert_eq!(
            gear_status(&comparison, "Charm 1"),
            GearStatus::MissingInLive
        );
        assert_eq!(gear_status(&comparison, "Charm 2"), GearStatus::Same);
        assert_eq!(comparison.gear.len(), 4);

        // The charm to add is tried in the empty place, not over the one that is already right.
        assert_eq!(
            empty_place("Charm 1", &live.items, &target.items),
            "Charm 2"
        );
        assert_eq!(empty_place("Belt", &live.items, &target.items), "Belt");
    }

    #[test]
    fn each_line_of_the_target_item_says_what_yours_has() {
        let base = |name: &str| item("Belt", name, "Heavy Belt");
        let live = with_mods(
            base("Mine"),
            &[
                "+30 to maximum Life",
                "+22% to Fire Resistance",
                "Adds 3 to 9 Cold Damage",
                "-5% to Chaos Resistance",
                "10% increased Armour",
            ],
        );
        let target = with_mods(
            base("Theirs"),
            &[
                "+80 to maximum Life",
                "+15% to Fire Resistance",
                "Adds 3 to 9 Cold Damage",
                "+4% to Chaos Resistance",
                "+12 to Strength",
            ],
        );

        let gear = compare_sheets(&sheet(vec![live], vec![]), &sheet(vec![target], vec![])).gear;

        let states: Vec<ModState> = gear[0].mods.iter().map(|line| line.state).collect();
        assert_eq!(
            states,
            [
                ModState::Lower,
                ModState::Better,
                ModState::Same,
                ModState::Lower,
                ModState::Missing,
            ]
        );
        assert_eq!(
            gear[0].mods[0].yours.as_deref(),
            Some("+30 to maximum Life")
        );
        assert_eq!(gear[0].extra, ["10% increased Armour"]);
    }

    #[test]
    fn the_same_lines_make_the_same_item_even_when_the_texts_differ() {
        let mut live = with_mods(item("Belt", "Loop", "Heavy Belt"), &["+30 to maximum Life"]);
        live.raw = "Item Class: Belts\nRarity: Unique\nLoop\nHeavy Belt\nItem Level: 80".to_owned();
        let target = with_mods(item("Belt", "Loop", "Heavy Belt"), &["+30 to maximum Life"]);

        let comparison = compare_sheets(&sheet(vec![live], vec![]), &sheet(vec![target], vec![]));

        assert_eq!(gear_status(&comparison, "Belt"), GearStatus::Same);
    }

    #[test]
    fn numbers_are_set_apart_from_the_words() {
        for (line, shape, sum) in [
            (
                "+1.5% to Critical Hit Chance",
                "#% to Critical Hit Chance",
                1.5,
            ),
            ("Adds 3 to 9 Damage", "Adds # to # Damage", 12.0),
            ("Non-Channelling Skills", "Non-Channelling Skills", 0.0),
            ("Level 12", "Level #", 12.0),
        ] {
            let (found, total) = without_numbers(line);
            assert_eq!(found, shape, "{line}");
            assert!((total - sum).abs() < f64::EPSILON, "{line}: {total}");
        }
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
