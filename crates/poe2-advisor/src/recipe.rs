//! How an item was most likely made, and how to make one like it.
//!
//! An item keeps the trace of some crafts (marks, bones, essences, locked affixes) but not of
//! ordinary orbs: those affixes look the same as on an item found as it is.

use poe2_model::{CraftAffix, CraftItem, CraftRoll, ExtraSource, Stats};

use crate::{
    CraftStep, Weights,
    craft::{HIGH_ORB_LEVELS, LOW_ORB_LEVELS, View, one_line, other},
    orb_odds::{Pool, WeightOf},
    ways::{bone, vial},
};

/// One step of the story, or of the recipe.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecipeStep {
    /// What was done and what shows it, or what to do and what can go wrong.
    pub step: CraftStep,
    /// Chance that one try works; `None` when nobody knows it.
    pub chance: Option<f64>,
}

impl RecipeStep {
    fn new(title: impl Into<String>, why: impl Into<String>, uses: Vec<String>) -> Self {
        Self {
            step: CraftStep {
                title: title.into(),
                why: why.into(),
                uses,
                ..CraftStep::default()
            },
            chance: None,
        }
    }

    fn likely(mut self, chance: Option<f64>, better: Vec<String>) -> Self {
        self.chance = chance;
        self.step.better = better;
        self
    }
}

/// An affix orbs can give.
fn ordinary(affix: &CraftAffix) -> bool {
    affix.origin.is_none() && affix.tier.is_some() && !affix.crafted
}

fn quoted(affix: &CraftAffix) -> String {
    one_line(&affix.gain.text)
}

/// What the item itself tells about how it was made, in the likely order.
#[must_use]
pub fn how_it_was_made(item: &CraftItem) -> Vec<RecipeStep> {
    let mut steps = Vec::new();
    let level = item
        .affixes
        .iter()
        .filter(|a| ordinary(a))
        .filter_map(|a| a.level)
        .max();
    let plain = item.base.strip_prefix("Runeforged ").unwrap_or(&item.base);
    steps.push(RecipeStep::new(
        format!("It started as a plain base: {plain}"),
        level.map_or_else(
            || "Nothing on it asks for a high item level.".to_owned(),
            |level| format!("Its highest affix needs item level {level} at least."),
        ),
        Vec::new(),
    ));
    if item.affixes.iter().any(ordinary) {
        steps.push(RecipeStep::new(
            "Its ordinary affixes came from orbs, or it was found like that",
            "Nothing on the item tells one from the other.",
            Vec::new(),
        ));
    }
    for affix in item.affixes.iter().filter(|a| !ordinary(a)) {
        steps.extend(trace(item, affix));
    }
    for affix in item.affixes.iter().filter(|a| a.fractured) {
        if affix.origin.is_none() {
            steps.push(RecipeStep::new(
                format!("\"{}\" was locked", quoted(affix)),
                "A Fracturing Orb, a Forgemark, or luck when it dropped: all three look the same.",
                vec!["Fracturing Orb".to_owned()],
            ));
        }
    }
    if item.has_catalyst {
        steps.push(RecipeStep::new(
            "A catalyst raised some of its values",
            "Its quality names the kind of affixes.",
            Vec::new(),
        ));
    }
    if plain != item.base {
        steps.push(RecipeStep::new(
            "Its base was changed at the Verisium Anvil",
            "Its base is a runeforged one.",
            vec!["Verisium".to_owned()],
        ));
    }
    if item.sockets > item.empty_sockets {
        steps.push(RecipeStep::new(
            "Runes were put in its sockets",
            "They can be replaced at any time.",
            Vec::new(),
        ));
    }
    if item.locked.as_deref() == Some("corrupted") {
        steps.push(RecipeStep::new(
            "Last, it was corrupted",
            "Nothing can be changed on it any more.",
            vec!["Vaal Orb".to_owned()],
        ));
    }
    steps
}

/// Where an affix that no orb gives comes from.
fn trace(item: &CraftItem, affix: &CraftAffix) -> Option<RecipeStep> {
    let line = quoted(affix);
    Some(match affix.origin {
        Some(ExtraSource::Abyss) => RecipeStep::new(
            format!("\"{line}\" comes from the Abyss"),
            "A bone added it hidden, and the Well of Souls revealed it.",
            bone(&item.kind, item.item_level).into_iter().collect(),
        ),
        Some(ExtraSource::Bloodmark) => RecipeStep::new(
            format!("\"{line}\" is a Bloodforged affix"),
            "A Bloodmark took the place of a suffix, then the Reforging Bench revealed it.",
            vial(&affix.from, &item.kind)
                .map(str::to_owned)
                .into_iter()
                .collect(),
        ),
        _ => RecipeStep::new(
            format!("\"{line}\" was added for sure"),
            "Only this gives that affix with certainty.",
            vec![affix.makers.first()?.clone()],
        ),
    })
}

/// How to make an item like this one, for the build whose stats are `base`: only the affixes
/// that help it are aimed at. Empty when none does. `weight_of`: see [`crate::craft_odds`].
#[must_use]
pub fn make_one_like_it(
    item: &CraftItem,
    base: &Stats,
    weights: &Weights,
    weight_of: Option<WeightOf>,
) -> Vec<RecipeStep> {
    let view = View {
        item,
        base,
        weights,
    };
    let wanted: Vec<&CraftAffix> = item.affixes.iter().filter(|a| view.is_useful(a)).collect();
    if wanted.is_empty() || !item.certain {
        return Vec::new();
    }
    let recipe = Recipe {
        item,
        pool: weight_of.and_then(|weight| Pool::new(item, weight)),
    };
    recipe.steps(&wanted)
}

struct Recipe<'a> {
    item: &'a CraftItem,
    pool: Option<Pool<'a>>,
}

impl<'a> Recipe<'a> {
    /// Chance that an orb gives one of `aims`, at their tier or better, beside `on_item`.
    fn chance(&self, on_item: &[&CraftAffix], places: usize, aims: &[&CraftAffix]) -> Option<f64> {
        let drawn = self.pool.as_ref()?.draw(on_item, [places, places], None, 0);
        let good = |roll: &CraftRoll| {
            aims.iter().any(|aim| {
                aim.family.as_ref() == Some(&roll.family)
                    && aim.level.is_none_or(|level| roll.level >= level)
            })
        };
        Some(
            drawn
                .iter()
                .filter(|(roll, _)| good(roll))
                .map(|(_, chance)| chance)
                .sum(),
        )
    }

    /// An ordinary essence that gives `affix` at its tier or better.
    fn essence(&self, affix: &CraftAffix) -> Option<&'a str> {
        self.item
            .essences
            .iter()
            .find(|e| {
                !e.replaces
                    && affix.family.as_ref() == Some(&e.family)
                    && affix.level.is_none_or(|level| e.level >= level)
            })
            .map(|e| e.name.as_str())
    }

    fn steps(&self, wanted: &[&'a CraftAffix]) -> Vec<RecipeStep> {
        let mut orbs: Vec<&CraftAffix> = wanted.iter().copied().filter(|a| ordinary(a)).collect();
        // The rarest first: a plain base costs nothing to start again.
        orbs.sort_by(|a, b| {
            let chance = |aim: &&CraftAffix| self.chance(&[], 1, &[*aim]).unwrap_or(0.0);
            chance(a).total_cmp(&chance(b))
        });
        let level = orbs.iter().filter_map(|a| a.level).max().unwrap_or(1);
        let plain = self.item.base.strip_prefix("Runeforged ");
        let mut steps = vec![RecipeStep::new(
            format!("Get plain bases: {}", plain.unwrap_or(&self.item.base)),
            format!("Item level {level} at least, or the best affix cannot come."),
            Vec::new(),
        )];
        let essence = orbs
            .iter()
            .position(|a| self.essence(a).is_some())
            .filter(|_| self.item.can_be_rare && orbs.len() > 1)
            .map(|at| orbs.remove(at));
        let mut made: Vec<&CraftAffix> = Vec::new();
        self.magic(&mut orbs, &mut made, &mut steps);
        if self.item.can_be_rare && self.item.rarity == "RARE" {
            self.rare(essence, &mut orbs, &mut made, &mut steps);
        }
        for affix in wanted.iter().filter(|a| !ordinary(a)) {
            steps.extend(trace(self.item, affix).map(|told| {
                RecipeStep::new(
                    format!("Get \"{}\"", quoted(affix)),
                    "Keep a useless affix for this step: it takes the place of another one.",
                    told.step.uses,
                )
            }));
        }
        steps
    }

    fn magic(
        &self,
        orbs: &mut Vec<&'a CraftAffix>,
        made: &mut Vec<&'a CraftAffix>,
        steps: &mut Vec<RecipeStep>,
    ) {
        if orbs.is_empty() {
            return;
        }
        let first = orbs.remove(0);
        steps.push(
            RecipeStep::new(
                format!("Look for the rarest affix first: \"{}\"", quoted(first)),
                "If something else comes, take another plain base: it is the cheapest place to fail.",
                vec!["Orb of Transmutation".to_owned()],
            )
            .likely(
                self.chance(&[], 1, &[first]),
                self.better("Orb of Transmutation", &LOW_ORB_LEVELS, first),
            ),
        );
        made.push(first);
        let Some(at) = orbs.iter().position(|a| a.side == other(first.side)) else {
            return;
        };
        let second = orbs.remove(at);
        steps.push(
            RecipeStep::new(
                format!("Then add \"{}\"", quoted(second)),
                "If something else comes, an Orb of Annulment removes one of the two at random; starting again is often cheaper.",
                vec!["Orb of Augmentation".to_owned()],
            )
            .likely(
                self.chance(&[first], 1, &[second]),
                self.better("Orb of Augmentation", &LOW_ORB_LEVELS, second),
            ),
        );
        made.push(second);
    }

    fn rare(
        &self,
        essence: Option<&'a CraftAffix>,
        orbs: &mut Vec<&'a CraftAffix>,
        made: &mut Vec<&'a CraftAffix>,
        steps: &mut Vec<RecipeStep>,
    ) {
        let places = if self.item.kind == "Jewel" { 2 } else { 3 };
        if let Some((affix, name)) = essence.and_then(|a| Some((a, self.essence(a)?))) {
            steps.push(
                RecipeStep::new(
                    format!("Make it rare with \"{}\"", quoted(affix)),
                    "This essence always adds it.",
                    vec![name.to_owned()],
                )
                .likely(Some(1.0), Vec::new()),
            );
            made.push(affix);
        } else {
            let lines: Vec<String> = orbs.iter().map(|a| quoted(a)).collect();
            let hoped = (!orbs.is_empty())
                .then(|| self.chance(made, 2, orbs))
                .flatten();
            steps.push(
                RecipeStep::new(
                    "Make it rare",
                    if lines.is_empty() {
                        "It keeps its affixes and gets a random one.".to_owned()
                    } else {
                        format!("Hope for one of these: {}", lines.join(" · "))
                    },
                    vec!["Regal Orb".to_owned()],
                )
                .likely(hoped, Vec::new()),
            );
            // The rest of the recipe supposes that the likeliest one came.
            made.extend(orbs.pop());
        }
        while let Some(next) = orbs.pop() {
            let mut aims = orbs.clone();
            aims.push(next);
            steps.push(
                RecipeStep::new(
                    format!("Fill a place, hoping for \"{}\"", quoted(next)),
                    "If a useless affix comes, replace it with a Chaos Orb: an Omen of Whittling removes the affix of the lowest level for sure.",
                    vec!["Exalted Orb".to_owned()],
                )
                .likely(
                    self.chance(made, places, &aims),
                    self.better("Exalted Orb", &HIGH_ORB_LEVELS, next),
                ),
            );
            made.push(next);
        }
    }

    /// Dearer versions of `orb` that can still give the tier of `aim`.
    fn better(&self, orb: &str, grades: &[(u32, &str)], aim: &CraftAffix) -> Vec<String> {
        let reaches = |level: u32| {
            aim.level.is_some_and(|wanted| wanted >= level)
                && self.item.item_level.is_none_or(|own| own >= level)
        };
        grades
            .iter()
            .filter(|(level, _)| reaches(*level))
            .map(|(_, grade)| format!("{grade} {orb}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{ModGain, Side};

    use super::*;

    fn affix(name: &str, side: Side, survival: f64) -> CraftAffix {
        CraftAffix {
            gain: ModGain {
                text: name.to_owned(),
                survival,
                ..ModGain::default()
            },
            side,
            level: Some(20),
            tier: Some(1),
            group: Some(name.to_owned()),
            family: Some(name.to_owned()),
            ..CraftAffix::default()
        }
    }

    fn roll(name: &str, side: Side) -> CraftRoll {
        CraftRoll {
            name: name.to_owned(),
            family: name.to_owned(),
            group: name.to_owned(),
            side,
            level: 20,
            ..CraftRoll::default()
        }
    }

    fn item() -> CraftItem {
        CraftItem {
            base: "Runeforged Vest".to_owned(),
            rarity: "RARE".to_owned(),
            kind: "Body Armour".to_owned(),
            item_level: Some(80),
            can_be_rare: true,
            certain: true,
            max_prefix: 3,
            max_suffix: 3,
            affixes: vec![
                affix("life", Side::Prefix, 100.0),
                affix("fire", Side::Suffix, 100.0),
                affix("cold", Side::Suffix, 100.0),
                affix("light", Side::Suffix, 0.0),
            ],
            rolls: vec![
                roll("life", Side::Prefix),
                roll("mana", Side::Prefix),
                roll("fire", Side::Suffix),
                roll("cold", Side::Suffix),
                roll("light", Side::Suffix),
            ],
            ..CraftItem::default()
        }
    }

    fn base() -> Stats {
        Stats {
            total_ehp: 1000.0,
            ..Stats::default()
        }
    }

    #[test]
    fn traces_are_told_and_orbs_are_not_guessed() {
        let mut item = item();
        item.affixes[0].origin = Some(ExtraSource::Bloodmark);
        item.affixes[0].from = "karui".to_owned();
        item.affixes[1].fractured = true;
        item.locked = Some("corrupted".to_owned());
        let story = how_it_was_made(&item);
        let titles: Vec<_> = story.iter().map(|s| s.step.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "It started as a plain base: Vest",
                "Its ordinary affixes came from orbs, or it was found like that",
                "\"life\" is a Bloodforged affix",
                "\"fire\" was locked",
                "Its base was changed at the Verisium Anvil",
                "Last, it was corrupted",
            ]
        );
        assert_eq!(story[2].step.uses, ["Bloodvial of Komaki"]);
    }

    #[test]
    fn the_recipe_aims_only_at_what_helps() {
        let item = item();
        let even = |_: &CraftRoll| Some(1.0);
        let steps = make_one_like_it(&item, &base(), &Weights::default(), Some(&even));
        let uses: Vec<_> = steps.iter().flat_map(|s| s.step.uses.clone()).collect();
        assert_eq!(
            uses,
            ["Orb of Transmutation", "Orb of Augmentation", "Regal Orb"]
        );
        assert!(steps.iter().all(|s| !s.step.title.contains("light")));
        // One of five rolls, then one of the three of the other side… or of both sides.
        assert_eq!(steps[1].chance, Some(0.2));
        assert!(steps[2..].iter().all(|s| s.chance.is_some_and(|c| c > 0.0)));
    }

    #[test]
    fn nothing_useful_means_no_recipe() {
        let mut item = item();
        for affix in &mut item.affixes {
            affix.gain.survival = 0.0;
        }
        assert!(make_one_like_it(&item, &base(), &Weights::default(), None).is_empty());
    }
}
