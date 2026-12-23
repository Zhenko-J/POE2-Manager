//! Changing an item on its card: what it could have, how to get there, and the item as it
//! would then be, to try the next step on a copy.

use std::collections::BTreeMap;

use poe2_advisor::{
    Change, ChangePlan, ChangeWay, Choice, RecipeStep, Use, Wanted, WeightOf, choices, helps,
    how_it_was_made, make_one_like_it, open_sides, plan_change, worth,
};
use poe2_market::AffixWeight;
use poe2_model::{CraftAffix, CraftItem, CraftRoll, Side};
use serde::{Deserialize, Serialize};

use crate::{
    chances::CraftPool,
    craft::StepView,
    upgrade::{ModView, mod_view},
};

/// What can be changed on an item, and how it was made.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Workbench {
    /// Its affixes, prefixes first.
    pub affixes: Vec<BenchAffix>,
    /// Every kind of affix it could have, the most useful first.
    pub choices: Vec<ChoiceView>,
    /// Sides with a free place.
    pub open_sides: Vec<&'static str>,
    /// How it was most likely made.
    pub story: Vec<RecipeView>,
    /// How to make one like it for this build; empty when nothing on it helps.
    pub recipe: Vec<RecipeView>,
    /// Whether the chances of each affix are known.
    pub estimated: bool,
}

/// An affix of the item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchAffix {
    /// Place in the item: what [`Wish`] names.
    pub index: usize,
    /// Its text.
    pub text: String,
    /// `prefix` or `suffix`.
    pub side: &'static str,
    /// Locked for good.
    pub fractured: bool,
    /// Lowest, highest and present value of its first number that varies.
    pub range: Option<[f64; 3]>,
    /// Sides of the affixes that can take its place.
    pub sides: Vec<&'static str>,
}

/// A kind of affix the item could have.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChoiceView {
    /// What [`Wish`] names.
    pub id: String,
    /// `prefix` or `suffix`.
    pub side: &'static str,
    /// What gives it when no orb does.
    pub only_from: Option<String>,
    /// Place of the affix of the same kind on the item: an item never has both.
    pub twin: Option<usize>,
    /// Makes a difference for this build.
    pub useful: bool,
    /// Its tiers, the best first.
    pub tiers: Vec<TierView>,
}

/// One tier of a [`ChoiceView`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TierView {
    /// Level of the affix.
    pub level: u32,
    /// Text and effect.
    #[serde(flatten)]
    pub effect: ModView,
}

/// A step of the story or of the recipe.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecipeView {
    /// The step.
    #[serde(flatten)]
    pub step: StepView,
    /// Chance that one try works, in percent.
    pub chance: Option<f64>,
}

impl From<RecipeStep> for RecipeView {
    fn from(RecipeStep { step, chance }: RecipeStep) -> Self {
        Self {
            step: step.into(),
            chance: chance.map(|chance| chance * 100.0),
        }
    }
}

/// What the player asks for.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Wish {
    /// Take an affix off.
    Remove {
        /// [`BenchAffix::index`].
        index: usize,
    },
    /// Put another one in its place.
    Replace {
        /// [`BenchAffix::index`].
        index: usize,
        /// [`ChoiceView::id`].
        id: String,
        /// Lowest tier that will do: [`TierView::level`].
        level: u32,
    },
    /// Fill a free place.
    Add {
        /// [`ChoiceView::id`].
        id: String,
        /// Lowest tier that will do: [`TierView::level`].
        level: u32,
    },
    /// Raise a value.
    Improve {
        /// [`BenchAffix::index`].
        index: usize,
        /// Lowest value that will do.
        value: f64,
    },
}

impl From<&Wish> for Change {
    fn from(wish: &Wish) -> Self {
        let wanted = |id: &str, level| Wanted {
            id: id.to_owned(),
            level,
        };
        match wish {
            Wish::Remove { index } => Self::Remove(*index),
            Wish::Replace { index, id, level } => Self::Replace(*index, wanted(id, *level)),
            Wish::Add { id, level } => Self::Add(wanted(id, *level)),
            Wish::Improve { index, value } => Self::Improve(*index, *value),
        }
    }
}

/// The answer to a [`Wish`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangeView {
    /// Why it cannot be done.
    pub refusal: Option<String>,
    /// The ways, the most likely first.
    pub ways: Vec<ChangeWayView>,
    /// Text of the item once it is done; `None` when it cannot be written.
    pub after: Option<String>,
}

/// One way.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangeWayView {
    /// What to do.
    pub how: String,
    /// What one try uses up.
    pub uses: Vec<UseView>,
    /// Chance of one try, in percent.
    pub chance: Option<f64>,
    /// Tries on average, each on an item like this one.
    pub tries: Option<f64>,
    /// What can go wrong.
    pub risk: Option<String>,
}

/// Something used up.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UseView {
    /// Name.
    pub name: String,
    /// How many one try takes on average.
    pub per_try: f64,
}

impl From<ChangeWay> for ChangeWayView {
    fn from(way: ChangeWay) -> Self {
        Self {
            how: way.how,
            uses: way
                .uses
                .into_iter()
                .map(|Use { name, per_try }| UseView { name, per_try })
                .collect(),
            chance: way.chance.map(|chance| chance * 100.0),
            tries: way.chance.map(|chance| 1.0 / chance),
            risk: way.risk,
        }
    }
}

/// Reads how often each roll comes in the estimates.
pub(crate) fn weights_in(estimates: &[AffixWeight]) -> impl Fn(&CraftRoll) -> Option<f64> {
    let known: BTreeMap<_, _> = estimates
        .iter()
        .map(|e| ((e.prefix, e.level, e.name.to_lowercase()), e.weight))
        .collect();
    move |roll| {
        let key = (
            roll.side == Side::Prefix,
            roll.level,
            roll.name.to_lowercase(),
        );
        known.get(&key).copied().flatten().map(f64::from)
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Prefix => "prefix",
        Side::Suffix => "suffix",
    }
}

impl CraftPool {
    /// What can be changed on the item. `estimates`: none when the player has not asked for them.
    #[must_use]
    pub fn workbench(&self, estimates: Option<&[AffixWeight]>) -> Workbench {
        let weight_of = estimates.map(weights_in);
        let weight_of = weight_of.as_ref().map(|weight| weight as WeightOf);
        let sides = |without| {
            let open = open_sides(&self.item, without);
            open.into_iter().map(side_name).collect::<Vec<_>>()
        };
        let mut affixes: Vec<_> = self
            .item
            .affixes
            .iter()
            .enumerate()
            .map(|(index, affix)| BenchAffix {
                index,
                text: affix.gain.text.clone(),
                side: side_name(affix.side),
                fractured: affix.fractured,
                range: affix.range.map(|r| [r.low, r.high, r.value]),
                sides: sides(Some(index)),
            })
            .collect();
        affixes.sort_by_key(|a| a.side);
        let mut choices = choices(&self.item);
        let value = |choice: &Choice| {
            let worths = choice
                .tiers
                .iter()
                .map(|tier| worth(&tier.gain, &self.base, &self.weights));
            worths.fold(f64::MIN, f64::max)
        };
        choices.sort_by(|a, b| value(b).total_cmp(&value(a)));
        Workbench {
            affixes,
            choices: choices.iter().map(|c| self.choice_view(c)).collect(),
            open_sides: sides(None),
            story: how_it_was_made(&self.item)
                .into_iter()
                .map(RecipeView::from)
                .collect(),
            recipe: make_one_like_it(&self.item, &self.base, &self.weights, weight_of)
                .into_iter()
                .map(RecipeView::from)
                .collect(),
            estimated: weight_of.is_some(),
        }
    }

    fn choice_view(&self, choice: &Choice) -> ChoiceView {
        ChoiceView {
            id: choice.id.clone(),
            side: side_name(choice.side),
            only_from: choice.only_from.clone(),
            twin: self
                .item
                .affixes
                .iter()
                .position(|a| a.group.as_ref() == Some(&choice.group)),
            useful: choice
                .tiers
                .iter()
                .any(|tier| helps(&tier.gain, &self.base, &self.weights)),
            tiers: choice
                .tiers
                .iter()
                .map(|tier| TierView {
                    level: tier.level,
                    effect: mod_view(&tier.gain, &self.base),
                })
                .collect(),
        }
    }

    /// How to do what the player asks, and the item afterwards. `text`: the item as copied.
    #[must_use]
    pub fn plan(&self, text: &str, wish: &Wish, estimates: Option<&[AffixWeight]>) -> ChangeView {
        let weight_of = estimates.map(weights_in);
        let weight_of = weight_of.as_ref().map(|weight| weight as WeightOf);
        let ChangePlan { refusal, ways } = plan_change(&self.item, &Change::from(wish), weight_of);
        ChangeView {
            after: refusal
                .is_none()
                .then(|| after(text, &self.item, wish))
                .flatten(),
            refusal,
            ways: ways.into_iter().map(ChangeWayView::from).collect(),
        }
    }
}

/// Text of `item` once the wish is granted.
fn after(text: &str, item: &CraftItem, wish: &Wish) -> Option<String> {
    let mut page = Page::new(text);
    let affix = |index: usize| item.affixes.get(index);
    let count = item.affixes.len();
    match wish {
        Wish::Remove { index } => {
            page.remove(affix(*index)?)?;
        }
        Wish::Replace { index, id, level } => {
            let at = page.remove(affix(*index)?)?;
            page.insert(at, item, id, *level)?;
        }
        Wish::Add { id, level } => {
            let last = item.affixes.iter().filter_map(|a| page.find(a)).flatten();
            let at = last.max().map_or(page.lines.len(), |line| line + 1);
            page.insert(at, item, id, *level)?;
            page.raise_rarity(item, count + 1);
        }
        Wish::Improve { index, value } => page.improve(affix(*index)?, *value)?,
    }
    Some(page.lines.join("\n"))
}

/// The lines of an item text.
struct Page {
    lines: Vec<String>,
}

impl Page {
    fn new(text: &str) -> Self {
        Self {
            lines: text.lines().map(|l| l.trim_end().to_owned()).collect(),
        }
    }

    /// Places of the lines of `affix`, in its order.
    fn find(&self, affix: &CraftAffix) -> Option<Vec<usize>> {
        let mut found: Vec<usize> = Vec::new();
        for wanted in affix.gain.text.lines() {
            let place = self.lines.iter().enumerate().position(|(at, line)| {
                !found.contains(&at) && !self.is_fixed(at) && bare(line) == wanted
            })?;
            found.push(place);
        }
        Some(found)
    }

    /// Whether the line at `at` is an implicit, a rune or an enchant, which can say the same
    /// words as an affix: written behind it, or in the header above it in a detailed copy.
    fn is_fixed(&self, at: usize) -> bool {
        let line = without_ending(&self.lines[at]);
        let marked = ["(implicit)", "(rune)", "(enchant)"];
        let header = self.lines[..at]
            .iter()
            .rev()
            .take_while(|l| !l.starts_with("---"));
        marked.iter().any(|mark| line.ends_with(mark))
            || header
                .into_iter()
                .find(|l| l.starts_with("{ "))
                .is_some_and(|l| {
                    ["{ Implicit", "{ Rune", "{ Enchant"]
                        .iter()
                        .any(|w| l.starts_with(w))
                })
    }

    /// Takes `affix` off and tells where it was.
    fn remove(&mut self, affix: &CraftAffix) -> Option<usize> {
        let mut gone = self.find(affix)?;
        let first = *gone.iter().min()?;
        if first > 0 && self.lines[first - 1].starts_with("{ ") {
            gone.push(first - 1);
        }
        gone.sort_unstable();
        for at in gone.iter().rev() {
            self.lines.remove(*at);
        }
        gone.first().copied()
    }

    fn insert(&mut self, at: usize, item: &CraftItem, id: &str, level: u32) -> Option<()> {
        let choice = choices(item).into_iter().find(|c| c.id == id)?;
        // The lowest tier that will do is what the player can count on.
        let tier = choice.tiers.iter().rev().find(|t| t.level >= level)?;
        let mut added = Vec::new();
        if self.lines.iter().any(|line| line.starts_with("{ ")) {
            let side = match choice.side {
                Side::Prefix => "Prefix",
                Side::Suffix => "Suffix",
            };
            added.push(format!("{{ {side} Modifier \"{}\" }}", tier.name));
        }
        let mark = match choice.only_from.as_deref() {
            Some("Abyss") => " (desecrated)",
            _ => "",
        };
        added.extend(tier.gain.text.lines().map(|line| format!("{line}{mark}")));
        self.lines.splice(at..at, added);
        Some(())
    }

    /// A normal item with an affix is magic; a magic one with three is rare.
    fn raise_rarity(&mut self, item: &CraftItem, affixes: usize) {
        let rarity = match item.rarity.as_str() {
            "NORMAL" => "Magic",
            "MAGIC" if affixes > 2 => "Rare",
            _ => return,
        };
        let Some(at) = self.lines.iter().position(|l| l.starts_with("Rarity:")) else {
            return;
        };
        let shouted = self.lines[at].ends_with(|c: char| c.is_ascii_uppercase());
        self.lines[at] = if shouted {
            format!("Rarity: {}", rarity.to_uppercase())
        } else {
            format!("Rarity: {rarity}")
        };
        if rarity == "Rare" && at + 1 < self.lines.len() {
            // A rare item has its name and its base on two lines.
            let names = ["New Item".to_owned(), item.base.clone()];
            self.lines.splice(at + 1..at + 2, names);
        }
    }

    fn improve(&mut self, affix: &CraftAffix, value: f64) -> Option<()> {
        let old = affix.range?.value.to_string();
        for at in self.find(affix)? {
            let line = &self.lines[at];
            if let Some(place) = number_at(line, &old) {
                self.lines[at] = format!("{}{value}{}", &line[..place], &line[place + old.len()..]);
                return Some(());
            }
        }
        None
    }
}

/// Where `number` stands on its own in `line`.
fn number_at(line: &str, number: &str) -> Option<usize> {
    line.match_indices(number).map(|(at, _)| at).find(|at| {
        let part = |c: char| c.is_ascii_digit() || c == '.';
        !line[..*at].ends_with(part) && !line[at + number.len()..].starts_with(part)
    })
}

/// A line without what the game writes after a value that nothing can raise.
fn without_ending(line: &str) -> &str {
    let line = line.trim_end();
    line.strip_suffix(" \u{2014} Unscalable Value")
        .or_else(|| line.strip_suffix(" - Unscalable Value"))
        .unwrap_or(line)
}

/// A line without PoB2's tags, the ranges of the detailed copy and the final mark:
/// `{fractured}+12(10-15)% to X (fractured)` gives `+12% to X`.
pub(crate) fn bare(line: &str) -> String {
    let mut rest = without_ending(line).trim_start();
    while let Some((_, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
        rest = after.trim_start();
    }
    if let Some((before, mark)) = rest.rsplit_once(" (") {
        let word = mark.strip_suffix(')').unwrap_or_default();
        if !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase()) {
            rest = before;
        }
    }
    let mut plain = String::with_capacity(rest.len());
    while let Some((before, after)) = rest.split_once('(') {
        plain.push_str(before);
        let inside = after.split_once(')').filter(|(inside, _)| {
            plain.ends_with(|c: char| c.is_ascii_digit()) && range_of(inside).is_some()
        });
        match inside {
            Some((_, after)) => rest = after,
            None => {
                plain.push('(');
                rest = after;
            }
        }
    }
    plain + rest
}

/// `10-15` or `-15--10`.
pub(crate) fn range_of(text: &str) -> Option<(f64, f64)> {
    let dash = text.char_indices().skip(1).find(|(_, c)| *c == '-')?.0;
    let (low, high) = (text[..dash].parse().ok()?, text[dash + 1..].parse().ok()?);
    Some((low, high))
}

#[cfg(test)]
mod tests {
    use poe2_model::{AffixRange, ModGain};

    use super::*;

    const DETAILED: &str = "Item Class: Rings\nRarity: Rare\nDoom Loop\nSapphire Ring\n--------\nItem Level: 60\n--------\n{ Prefix Modifier \"Robust\" (Tier: 5) }\n+55(50-59) to maximum Life\n{ Suffix Modifier \"of the Magma\" }\n+38(36-40)% to Fire Resistance (fractured)";

    fn affix(text: &str, side: Side) -> CraftAffix {
        CraftAffix {
            gain: ModGain {
                text: text.to_owned(),
                ..ModGain::default()
            },
            side,
            group: Some(text.to_owned()),
            ..CraftAffix::default()
        }
    }

    fn ring() -> CraftItem {
        let mut life = affix("+55 to maximum Life", Side::Prefix);
        life.range = Some(AffixRange {
            low: 50.0,
            high: 59.0,
            value: 55.0,
        });
        CraftItem {
            base: "Sapphire Ring".to_owned(),
            rarity: "RARE".to_owned(),
            certain: true,
            can_be_rare: true,
            max_prefix: 3,
            max_suffix: 3,
            affixes: vec![life, affix("+38% to Fire Resistance", Side::Suffix)],
            rolls: vec![CraftRoll {
                name: "Humming".to_owned(),
                side: Side::Prefix,
                level: 8,
                family: "mana".to_owned(),
                group: "mana".to_owned(),
                gain: ModGain {
                    text: "+20 to maximum Mana".to_owned(),
                    ..ModGain::default()
                },
            }],
            ..CraftItem::default()
        }
    }

    #[test]
    fn a_line_is_read_whatever_its_decoration() {
        for (line, plain) in [
            ("+12(10-15)% to X (fractured)", "+12% to X"),
            ("{fractured}{crafted}+12% to X", "+12% to X"),
            ("-12(-15--10) to X", "-12 to X"),
            (
                "Gain 5(3-6) to 9(8-10) X (see below)",
                "Gain 5 to 9 X (see below)",
            ),
        ] {
            assert_eq!(bare(line), plain);
        }
    }

    #[test]
    fn each_wish_is_written_in_the_text() {
        let item = ring();
        let removed = after(DETAILED, &item, &Wish::Remove { index: 0 }).expect("removed");
        assert!(!removed.contains("Life") && !removed.contains("Robust"));
        let mana = Wish::Replace {
            index: 0,
            id: "mana".to_owned(),
            level: 1,
        };
        let replaced = after(DETAILED, &item, &mana).expect("replaced");
        assert!(
            replaced.contains(
                "{ Prefix Modifier \"Humming\" }\n+20 to maximum Mana\n{ Suffix Modifier"
            ),
            "{replaced}"
        );
        let better = Wish::Improve {
            index: 0,
            value: 58.0,
        };
        let improved = after(DETAILED, &item, &better).expect("improved");
        assert!(improved.contains("+58(50-59) to maximum Life"));
        assert_eq!(
            after("Rarity: Rare", &item, &Wish::Remove { index: 0 }),
            None
        );
    }

    #[test]
    fn a_third_affix_makes_a_magic_item_rare() {
        let mut item = ring();
        item.rarity = "MAGIC".to_owned();
        let text = "Rarity: Magic\nRobust Sapphire Ring of the Magma\n--------\n+55 to maximum Life\n+38% to Fire Resistance\n--------\nNote: x";
        let add = Wish::Add {
            id: "mana".to_owned(),
            level: 1,
        };
        assert_eq!(
            after(text, &item, &add).as_deref(),
            Some(
                "Rarity: Rare\nNew Item\nSapphire Ring\n--------\n+55 to maximum Life\n+38% to Fire Resistance\n+20 to maximum Mana\n--------\nNote: x"
            )
        );
    }

    #[test]
    fn the_answer_is_in_percent_with_the_average_number_of_tries() {
        let pool = CraftPool {
            item: ring(),
            base: poe2_model::Stats::default(),
            weights: poe2_advisor::Weights::default(),
        };
        let view = pool.plan(DETAILED, &Wish::Remove { index: 0 }, None);
        let plain = view.ways.iter().find(|w| w.uses.len() == 1);
        assert_eq!(
            plain.map(|w| (w.chance, w.tries)),
            Some((Some(50.0), Some(2.0)))
        );
        assert!(view.after.is_some());
        let bench = pool.workbench(None);
        assert_eq!((bench.affixes.len(), bench.choices.len()), (2, 1));
        assert!(!bench.estimated);
        assert_eq!(bench.affixes[0].range, Some([50.0, 59.0, 55.0]));
    }
}
