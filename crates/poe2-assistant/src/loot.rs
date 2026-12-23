//! Loot filter from prices: which items get which look, written as rules placed before those of
//! the player's own filter. The game stops at the first rule that fits, so ours win and every
//! item without a price keeps the look the player's filter gives it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use anyhow::{Context, Result};
use poe2_filter::{Beam, Colour, Edit, Filter, Icon, Look, Sound, base_types, write_rule};
use poe2_market::{NinjaClient, Transport};
use serde::{Deserialize, Serialize};

use crate::market::{
    EXCHANGE_CATEGORIES, SMALL_CURRENCY, UNIQUE_CATEGORIES, format_value, present,
};

/// First words of a filter written by the app: it never writes over another one.
pub const MARK: &str = "# Written by POE2 Manager";
/// Sizes a stack is counted by: one rule for each would be too many.
const STACKS: [u32; 7] = [30, 20, 10, 5, 3, 2, 1];
/// Never hidden, however cheap: losing one would cost more than its price.
const NEVER_HIDDEN: [&str; 1] = ["Quest Items"];
/// Name of an uncut gem before its level: the game's filter reads the level apart.
const UNCUT: &str = "Uncut ";

/// What the player wants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootPlan {
    /// Filter the copy is made from; `None`: only our rules.
    pub source: Option<String>,
    /// Looks by price, the dearest first.
    pub tiers: Vec<Tier>,
    /// Exchange items worth less, in exalted orbs, are hidden (0: none).
    pub hide_below: f64,
    /// Currency, runes, essences and the like get the look of their price.
    pub exchange: bool,
    /// So do uniques, by the best one they could be.
    pub uniques: bool,
    /// Items the player chose one by one.
    pub personal: Vec<Personal>,
    /// Changes to the rules of the source, by rule key.
    pub edits: BTreeMap<String, Edit>,
}

/// One look, and the price it starts from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    /// In exalted orbs.
    pub from: f64,
    /// Look.
    pub look: Look,
}

/// An item with the look the player gave it, whatever its price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Personal {
    /// Base type, in English.
    pub name: String,
    /// Only when it is unique.
    #[serde(default)]
    pub unique: bool,
    /// Place of its look in [`LootPlan::tiers`]; `None`: hidden.
    pub tier: Option<usize>,
}

/// An item that can drop, with its price.
#[derive(Debug, Clone, PartialEq)]
pub struct Priced {
    /// Base type.
    pub name: String,
    /// Class of the game.
    pub class: String,
    /// The unique this price is for.
    pub unique: Option<String>,
    /// In exalted orbs, for one.
    pub value: f64,
    /// The same in words.
    pub text: String,
}

/// Where the items go.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Sorted {
    /// Items of each tier, the dearest first.
    pub tiers: Vec<Vec<Shown>>,
    /// Hidden ones.
    pub hidden: Vec<Shown>,
    /// Priced items left to the player's filter.
    pub left: usize,
}

/// An item as the page shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    /// Base type.
    pub name: String,
    /// The best unique it could be.
    pub unique: Option<String>,
    /// Price of one.
    pub price: String,
}

impl Default for LootPlan {
    fn default() -> Self {
        Self {
            source: None,
            tiers: default_tiers(),
            hide_below: 0.0,
            exchange: true,
            uniques: true,
            personal: Vec::new(),
            edits: BTreeMap::new(),
        }
    }
}

fn default_tiers() -> Vec<Tier> {
    let look =
        |size, text, border, background, sound: (u8, u16), beam: &str, icon: (u8, &str)| Look {
            font_size: Some(size),
            text: Some(Colour(text)),
            border: Some(Colour(border)),
            background: Some(Colour(background)),
            sound: Some(Sound::Game {
                id: sound.0,
                volume: sound.1,
            }),
            beam: Some(Beam {
                colour: beam.to_owned(),
                brief: false,
            }),
            icon: Some(Icon {
                size: icon.0,
                colour: beam.to_owned(),
                shape: icon.1.to_owned(),
            }),
        };
    let (gold, dark) = ([255, 214, 110, 255], [24, 20, 16, 255]);
    let mut small = look(
        36,
        gold,
        [120, 100, 60, 255],
        dark,
        (2, 100),
        "White",
        (2, "Circle"),
    );
    (small.sound, small.beam) = (None, None);
    vec![
        Tier {
            from: 100.0,
            look: look(
                45,
                [255; 4],
                [255; 4],
                [150, 20, 90, 255],
                (6, 300),
                "Pink",
                (0, "Star"),
            ),
        },
        Tier {
            from: 10.0,
            look: look(
                45,
                dark,
                dark,
                [255, 190, 60, 255],
                (1, 300),
                "Orange",
                (0, "Diamond"),
            ),
        },
        Tier {
            from: 1.0,
            look: look(
                40,
                gold,
                gold,
                [70, 50, 20, 255],
                (2, 200),
                "Yellow",
                (1, "Circle"),
            ),
        },
        Tier {
            from: 0.2,
            look: small,
        },
    ]
}

/// Prices of everything poe.ninja lists that can drop. `class_of` gives the class of a base
/// type of the game; a name it does not know is left out, for one unknown name makes the game
/// refuse the whole filter.
///
/// # Errors
///
/// Network failure, or no exchange rate between the currencies.
pub fn loot_prices<T: Transport>(
    client: &mut NinjaClient<T>,
    league: &str,
    class_of: impl Fn(&str) -> Option<String>,
) -> Result<Vec<Priced>> {
    let rates = client.currency(league, "Currency")?;
    let exalted = |value: f64| rates.convert(value, &rates.primary, SMALL_CURRENCY);
    let mut found = Vec::new();
    let mut add = |name: &str, unique: Option<&str>, value: f64| -> Result<()> {
        if let Some(class) = class_of(name) {
            found.push(Priced {
                name: name.to_owned(),
                class,
                unique: unique.map(str::to_owned),
                value: exalted(value).context("poe.ninja gives no rate for the Exalted Orb")?,
                text: format_value(value, &rates),
            });
        }
        Ok(())
    };
    for category in EXCHANGE_CATEGORIES {
        if let Some(overview) = present(category, client.currency(league, category))? {
            for price in overview.prices() {
                add(&price.name, None, price.value)?;
            }
        }
    }
    let mut best: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for category in UNIQUE_CATEGORIES {
        let items = present(category, client.items(league, category))?;
        for item in items.map(|overview| overview.items).unwrap_or_default() {
            let known = best
                .entry(item.base_type)
                .or_insert_with(|| (item.name.clone(), item.value));
            if item.value > known.1 {
                *known = (item.name, item.value);
            }
        }
    }
    for (base, (unique, value)) in best {
        add(&base, Some(&unique), value)?;
    }
    Ok(found)
}

impl LootPlan {
    /// Whether `item` is among those the player wants sorted by price.
    fn covers(&self, item: &Priced) -> bool {
        if item.unique.is_some() {
            self.uniques
        } else {
            self.exchange
        }
    }

    /// Smallest stack of `item` worth `from`; `None`: more than ever drops at once.
    fn stack_for(item: &Priced, from: f64) -> Option<u32> {
        let largest = f64::from(STACKS[0]);
        if item.value <= 0.0 || item.value * largest < from {
            return None;
        }
        // Rounded down: better show a little too much than miss a stack.
        STACKS
            .into_iter()
            .find(|count| *count == 1 || item.value * f64::from(count - 1) < from)
            .filter(|count| *count == 1 || item.unique.is_none())
    }

    fn tier_of(&self, item: &Priced) -> Option<usize> {
        self.tiers.iter().position(|tier| item.value >= tier.from)
    }

    fn hides(&self, item: &Priced) -> bool {
        // An unidentified unique may be one nobody has priced: never hidden.
        item.unique.is_none()
            && item.value < self.hide_below
            && self.tier_of(item).is_none()
            && !NEVER_HIDDEN.contains(&item.class.as_str())
    }

    /// Where each priced item goes when it drops alone.
    #[must_use]
    pub fn sort(&self, prices: &[Priced]) -> Sorted {
        let mut sorted = Sorted {
            tiers: vec![Vec::new(); self.tiers.len()],
            ..Sorted::default()
        };
        let mut items: Vec<&Priced> = prices.iter().filter(|item| self.covers(item)).collect();
        items.sort_by(|a, b| b.value.total_cmp(&a.value));
        for item in items {
            let shown = Shown {
                name: item.name.clone(),
                unique: item.unique.clone(),
                price: item.text.clone(),
            };
            match self.tier_of(item) {
                Some(tier) => sorted.tiers[tier].push(shown),
                None if self.hides(item) => sorted.hidden.push(shown),
                None => sorted.left += 1,
            }
        }
        sorted
    }

    /// Our rules. The personal ones come first, then the looks by price, then what is hidden.
    #[must_use]
    pub fn rules(&self, prices: &[Priced]) -> String {
        let mut text = String::new();
        self.write_personal(&mut text);
        let covered: Vec<&Priced> = prices.iter().filter(|item| self.covers(item)).collect();
        for (place, tier) in self.tiers.iter().enumerate() {
            let _ = writeln!(text, "# Price: {} exalted or more", tier.from);
            let mut groups: BTreeMap<(bool, u32), Vec<&Priced>> = BTreeMap::new();
            for item in &covered {
                if let Some(count) = Self::stack_for(item, tier.from)
                    && (count > 1 || self.tier_of(item) == Some(place))
                {
                    let group = groups.entry((item.unique.is_some(), count)).or_default();
                    group.push(item);
                }
            }
            for ((unique, count), items) in groups {
                let mut conditions = Vec::new();
                if unique {
                    conditions.push("Rarity Unique".to_owned());
                }
                if count > 1 {
                    conditions.push(format!("StackSize >= {count}"));
                }
                write_items(&mut text, false, &conditions, &items, Some(&tier.look));
            }
        }
        let hidden: Vec<&Priced> = covered.into_iter().filter(|one| self.hides(one)).collect();
        if !hidden.is_empty() {
            let _ = writeln!(text, "# Hidden: under {} exalted", self.hide_below);
            write_items(&mut text, true, &[], &hidden, None);
        }
        text
    }

    fn write_personal(&self, text: &mut String) {
        let mut groups: BTreeMap<(Option<usize>, bool), Vec<&str>> = BTreeMap::new();
        for one in &self.personal {
            let tier = one.tier.filter(|tier| *tier < self.tiers.len());
            if tier == one.tier {
                let group = groups.entry((tier, one.unique)).or_default();
                group.push(&one.name);
            }
        }
        if !groups.is_empty() {
            let _ = writeln!(text, "# Chosen one by one");
        }
        for ((tier, unique), names) in groups {
            let mut conditions: Vec<String> = base_types(names).into_iter().collect();
            if conditions.is_empty() {
                continue;
            }
            if unique {
                conditions.insert(0, "Rarity Unique".to_owned());
            }
            let look = tier.map(|tier| &self.tiers[tier].look);
            text.push_str(&write_rule(look.is_none(), &conditions, look));
            text.push('\n');
        }
    }

    /// The whole filter: our rules, then `source` with the player's changes. `about` goes in the
    /// first lines (league, date).
    #[must_use]
    pub fn write(&self, source: Option<&str>, prices: &[Priced], about: &str) -> String {
        let about = about.replace(['\n', '\r'], " ");
        let name = self.source.as_deref().unwrap_or_default();
        let from = if source.is_some() {
            format!("\n# Copy of: {}", name.replace(['\n', '\r'], " "))
        } else {
            String::new()
        };
        let rest = source
            .map(|text| Filter::parse(text.trim_start_matches('\u{feff}')).edited(&self.edits))
            .unwrap_or_default();
        format!(
            "{MARK}. Change it in the app: this file is written again each time.{from}\n# {about}\n\n{}# End of the rules of POE2 Manager\n\n{rest}",
            self.rules(prices)
        )
    }
}

/// Rules for `items`, uncut gems apart: their level is a condition of its own.
fn write_items(
    text: &mut String,
    hidden: bool,
    conditions: &[String],
    items: &[&Priced],
    look: Option<&Look>,
) {
    let mut gems: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
    let mut names = Vec::new();
    for item in items {
        match uncut_level(&item.name) {
            Some((gem, level)) => {
                gems.entry(gem).or_default().insert(level);
            }
            None => names.push(item.name.as_str()),
        }
    }
    let mut write = |own: Vec<String>| {
        let all: Vec<String> = conditions.iter().cloned().chain(own).collect();
        text.push_str(&write_rule(hidden, &all, look));
        text.push('\n');
    };
    if let Some(line) = base_types(names) {
        write(vec![line]);
    }
    for (gem, levels) in gems {
        for (first, last) in runs(&levels) {
            let mut own = vec![
                format!("GemLevel >= {first}"),
                format!("GemLevel <= {last}"),
            ];
            // Without "==": the full name holds the level too.
            own.push(format!("BaseType \"{gem}\""));
            write(own);
        }
    }
}

/// `Uncut Skill Gem (Level 19)`: the gem and its level.
fn uncut_level(name: &str) -> Option<(&str, u32)> {
    let (gem, rest) = name.split_once(" (Level ")?;
    let level = rest.strip_suffix(')')?.parse().ok()?;
    gem.starts_with(UNCUT).then_some((gem, level))
}

/// Levels that follow each other, as first and last.
fn runs(levels: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for level in levels {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == *level => *last = *level,
            _ => runs.push((*level, *level)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn priced(name: &str, value: f64) -> Priced {
        Priced {
            name: name.to_owned(),
            class: "Stackable Currency".to_owned(),
            unique: None,
            value,
            text: format!("{value} exalted"),
        }
    }

    fn plan(from: &[f64], hide_below: f64) -> LootPlan {
        let tier = |(size, from): (usize, &f64)| Tier {
            from: *from,
            look: Look {
                font_size: u8::try_from(45 - size).ok(),
                ..Look::default()
            },
        };
        LootPlan {
            tiers: from.iter().enumerate().map(tier).collect(),
            hide_below,
            ..LootPlan::default()
        }
    }

    fn names(list: &[Shown]) -> Vec<&str> {
        list.iter().map(|one| one.name.as_str()).collect()
    }

    /// What the game would do with a stack of `count`: the first rule that fits wins.
    fn seen(text: &str, name: &str, count: u32) -> Option<(bool, Option<u8>)> {
        Filter::parse(text)
            .rules()
            .iter()
            .find(|rule| {
                rule.conditions
                    .iter()
                    .all(|(keyword, value)| match keyword.as_str() {
                        "BaseType" => value.contains(&format!("\"{name}\"")),
                        "StackSize" => value
                            .trim_start_matches(">= ")
                            .parse()
                            .is_ok_and(|least: u32| count >= least),
                        _ => false,
                    })
            })
            .map(|rule| (rule.hidden, rule.look.font_size))
    }

    #[test]
    fn each_price_gets_its_look() {
        let plan = plan(&[10.0, 1.0], 0.1);
        let prices = [
            priced("Dear", 50.0),
            priced("Fair", 1.0),
            priced("Cheap", 0.5),
            priced("Junk", 0.01),
        ];

        let sorted = plan.sort(&prices);
        assert_eq!(names(&sorted.tiers[0]), ["Dear"]);
        assert_eq!(names(&sorted.tiers[1]), ["Fair"]);
        assert_eq!((names(&sorted.hidden), sorted.left), (vec!["Junk"], 1));
        let text = plan.rules(&prices);
        assert_eq!(seen(&text, "Dear", 1), Some((false, Some(45))));
        assert_eq!(seen(&text, "Fair", 1), Some((false, Some(44))));
        assert_eq!(seen(&text, "Cheap", 1), None, "left to the player's filter");
        assert_eq!(seen(&text, "Junk", 1), Some((true, None)));
    }

    #[test]
    fn a_stack_is_worth_what_it_holds() {
        let plan = plan(&[10.0, 1.0], 0.1);
        let prices = [
            priced("Junk", 0.05),
            priced("Fair", 1.0),
            priced("Dust", 0.001),
        ];
        let text = plan.rules(&prices);

        assert_eq!(seen(&text, "Junk", 19), Some((true, None)));
        assert_eq!(seen(&text, "Junk", 20), Some((false, Some(44))));
        assert_eq!(seen(&text, "Fair", 9), Some((false, Some(44))));
        assert_eq!(seen(&text, "Fair", 10), Some((false, Some(45))));
        assert_eq!(seen(&text, "Dust", 5000), Some((true, None)));
    }

    #[test]
    fn a_stack_between_two_sizes_is_shown_early_never_late() {
        let plan = plan(&[1.0], 1.0);
        for value in [0.9, 0.4, 0.3, 0.14, 0.07, 0.04] {
            let text = plan.rules(&[priced("X", value)]);
            for count in 1..=40 {
                if value * f64::from(count) >= 1.0 {
                    assert_eq!(
                        seen(&text, "X", count),
                        Some((false, Some(45))),
                        "{value} {count}"
                    );
                }
            }
            assert_eq!(seen(&text, "X", 1), Some((true, None)), "{value}");
        }
    }

    #[test]
    fn uniques_and_quest_items_are_never_hidden() {
        let plan = plan(&[10.0], 5.0);
        let unique = Priced {
            unique: Some("Cheap Belt".to_owned()),
            ..priced("Heavy Belt", 0.1)
        };
        let quest = Priced {
            class: "Quest Items".to_owned(),
            ..priced("Breach Key", 0.1)
        };
        let dear = Priced {
            unique: Some("Headhunter".to_owned()),
            ..priced("Utility Belt", 900.0)
        };

        let prices = [unique, quest, dear];
        assert_eq!(
            (plan.sort(&prices).hidden.len(), plan.sort(&prices).left),
            (0, 2)
        );
        let text = plan.rules(&prices);
        assert!(!text.contains("Hide"), "{text}");
        assert!(text.contains("\tRarity Unique\n\tBaseType == \"Utility Belt\"\n"));
    }

    #[test]
    fn uncut_gems_are_told_by_their_level() {
        let gem = |level| priced(&format!("Uncut Skill Gem (Level {level})"), 20.0);
        let text = plan(&[10.0], 0.0).rules(&[gem(17), gem(18), gem(20)]);

        assert!(
            text.contains("\tGemLevel >= 17\n\tGemLevel <= 18\n\tBaseType \"Uncut Skill Gem\"\n")
        );
        assert!(text.contains("\tGemLevel >= 20\n\tGemLevel <= 20\n"));
        assert!(!text.contains("(Level"));
    }

    #[test]
    fn the_players_own_choices_come_first() {
        let mut plan = plan(&[10.0, 1.0], 5.0);
        let chosen = |name: &str, tier| Personal {
            name: name.to_owned(),
            unique: false,
            tier,
        };
        plan.personal = vec![
            chosen("Junk", Some(0)),
            chosen("Dear", None),
            chosen("Lost", Some(9)),
        ];
        let text = plan.rules(&[priced("Junk", 0.01), priced("Dear", 50.0)]);

        assert_eq!(seen(&text, "Junk", 1), Some((false, Some(45))));
        assert_eq!(seen(&text, "Dear", 1), Some((true, None)));
        assert!(!text.contains("Lost"));
    }

    #[test]
    fn the_copy_keeps_the_players_filter_behind_our_rules() {
        let source = "\u{feff}# Mine\nShow\n\tClass Rings\n";
        let mut plan = plan(&[10.0], 0.0);
        plan.source = Some("mine.filter".to_owned());
        let text = plan.write(Some(source), &[priced("Dear", 50.0)], "Standard\nHide");

        assert!(text.starts_with(MARK));
        assert!(text.contains("# Copy of: mine.filter\n# Standard Hide\n"));
        assert!(text.ends_with("\n\n# Mine\nShow\n\tClass Rings\n"));
        assert!(text.find("Dear") < text.find("# Mine"));
    }

    #[test]
    fn a_plan_saved_by_an_older_version_still_opens() {
        let plan: LootPlan = serde_json::from_str(r#"{"hide_below":0.5}"#).expect("plan");

        assert_eq!(plan.tiers, default_tiers());
        let text = serde_json::to_string(&plan).expect("json");
        assert_eq!(serde_json::from_str::<LootPlan>(&text).expect("same"), plan);
    }
}
