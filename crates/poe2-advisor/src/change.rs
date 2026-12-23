//! Crafting it yourself: the player says what an item should become, this module says whether it
//! can be done, how, and with what chance.
//!
//! The rules are those of the game's own texts (currency descriptions and glossary, read on
//! 2026-12-23). How often an affix comes is an estimate given by the caller, as in
//! [`crate::craft_odds`]; which affix an orb removes is an even draw.

use poe2_model::{
    AffixRange, CraftAffix, CraftExtra, CraftItem, ExtraSource, ModGain, Side, SureSource,
};

use crate::{
    craft::{HIGH_ORB_LEVELS, LOW_ORB_LEVELS, name, omen, one_line, other},
    orb_odds::{Pool, WeightOf},
    takes_a_mark,
    ways::{bone, forgemarks, lord_omen, vial},
};

/// What the player wants to do with an item.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Take off the affix at this place in [`CraftItem::affixes`].
    Remove(usize),
    /// Put another affix in its place.
    Replace(usize, Wanted),
    /// Fill a free place.
    Add(Wanted),
    /// Bring its first value to this one at least.
    Improve(usize, f64),
}

/// The affix the player wants.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wanted {
    /// [`Choice::id`].
    pub id: String,
    /// Level of the lowest tier that will do.
    pub level: u32,
}

/// A kind of affix the item could have.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// What tells it from the others.
    pub id: String,
    /// Side.
    pub side: Side,
    /// Affixes of the same group exclude each other.
    pub group: String,
    /// Where it comes from when no orb gives it: what it takes, or who gives it.
    pub only_from: Option<String>,
    /// Its tiers, the best first.
    pub tiers: Vec<ChoiceTier>,
    extra: Option<(ExtraSource, String)>,
}

/// One tier of a [`Choice`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceTier {
    /// Name of the affix.
    pub name: String,
    /// Item level it asks for.
    pub level: u32,
    /// Middle values, and what they would bring.
    pub gain: ModGain,
}

/// Something a way uses up.
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    /// Name.
    pub name: String,
    /// How many one try takes on average: the second orb is kept when the first one fails.
    pub per_try: f64,
}

/// One way to make a [`Change`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChangeWay {
    /// What to do.
    pub how: String,
    /// What one try uses up.
    pub uses: Vec<Use>,
    /// Chance that one try gives exactly this; `None` when nobody knows it.
    pub chance: Option<f64>,
    /// What can go wrong.
    pub risk: Option<String>,
}

/// The answer to a [`Change`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChangePlan {
    /// Why it cannot be done.
    pub refusal: Option<String>,
    /// The ways, the most likely first.
    pub ways: Vec<ChangeWay>,
}

impl ChangePlan {
    fn no(reason: impl Into<String>) -> Self {
        Self {
            refusal: Some(reason.into()),
            ways: Vec::new(),
        }
    }
}

/// Every kind of affix `item` could have, whatever is on it now. Its [`CraftItem::rolls`] must
/// be filled.
#[must_use]
pub fn choices(item: &CraftItem) -> Vec<Choice> {
    let mut all: Vec<Choice> = Vec::new();
    for roll in &item.rolls {
        let tier = ChoiceTier {
            name: roll.name.clone(),
            level: roll.level,
            gain: roll.gain.clone(),
        };
        match all.iter_mut().find(|choice| choice.id == roll.family) {
            Some(choice) => choice.tiers.push(tier),
            None => all.push(Choice {
                id: roll.family.clone(),
                side: roll.side,
                group: roll.group.clone(),
                only_from: None,
                tiers: vec![tier],
                extra: None,
            }),
        }
    }
    for sure in &item.essences {
        if all.iter().any(|choice| choice.id == sure.family) {
            continue; // an orb gives it too: one more way, not one more choice
        }
        all.push(Choice {
            id: sure.family.clone(),
            side: sure.side,
            group: sure.group.clone(),
            only_from: Some(sure.name.clone()),
            tiers: vec![ChoiceTier {
                name: sure.affix.clone(),
                level: sure.level,
                gain: sure.gain.clone(),
            }],
            extra: None,
        });
    }
    all.extend(
        item.extras
            .iter()
            .filter_map(|extra| special_choice(extra, &item.kind)),
    );
    for choice in &mut all {
        choice
            .tiers
            .sort_by_key(|tier| std::cmp::Reverse(tier.level));
    }
    all
}

fn special_choice(extra: &CraftExtra, kind: &str) -> Option<Choice> {
    let from = match extra.source {
        ExtraSource::Abyss => "Abyss".to_owned(),
        ExtraSource::Bloodmark => vial(&extra.from, kind)?.to_owned(),
        _ => return None,
    };
    Some(Choice {
        id: format!("{from}|{}|{}", extra.from, extra.gain.text),
        side: extra.side,
        group: extra.group.clone()?,
        only_from: Some(from),
        tiers: vec![ChoiceTier {
            name: extra.affix.clone(),
            level: 0,
            gain: extra.gain.clone(),
        }],
        extra: Some((extra.source, extra.from.clone())),
    })
}

/// How to make `change` on `item`. `weight_of` tells how often a roll comes, compared with the
/// others; `None` when the player has no estimate: the ways are the same, without that chance.
#[must_use]
pub fn plan_change(item: &CraftItem, change: &Change, weight_of: Option<WeightOf>) -> ChangePlan {
    if let Some(reason) = &item.locked {
        return ChangePlan::no(format!(
            "This item is {reason}: it can no longer be crafted."
        ));
    }
    // A wrong count of affixes would make every chance below wrong.
    if !item.certain || !item.unread.is_empty() {
        return ChangePlan::no(
            "The affixes of this item are not all certain: paste its detailed text (Ctrl+Alt+C in game).",
        );
    }
    let bench = Bench {
        item,
        pool: weight_of.and_then(|weight| Pool::new(item, weight)),
    };
    let affix = |index: usize| item.affixes.get(index);
    let plan = match change {
        Change::Remove(index) => affix(*index).map(|gone| bench.remove(gone)),
        Change::Replace(index, wanted) => affix(*index).map(|gone| bench.replace(gone, wanted)),
        Change::Add(wanted) => Some(bench.add(wanted)),
        Change::Improve(index, value) => affix(*index).map(|kept| improve(kept, *value)),
    };
    let mut plan = plan.unwrap_or_else(|| ChangePlan::no("This affix is no longer on the item."));
    plan.ways.retain(|way| way.chance.is_none_or(|c| c > 0.0));
    plan.ways.sort_by(|a, b| {
        let chance = |way: &ChangeWay| way.chance.unwrap_or(-1.0);
        chance(b).total_cmp(&chance(a))
    });
    if plan.ways.is_empty() && plan.refusal.is_none() {
        plan.refusal = Some("Nothing in the game does this on this item.".to_owned());
    }
    plan
}

/// Sides where another affix can go, once the one at place `without` has made way for it.
#[must_use]
pub fn open_sides(item: &CraftItem, without: Option<usize>) -> Vec<Side> {
    let bench = Bench { item, pool: None };
    let left: Vec<&CraftAffix> = item
        .affixes
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != without)
        .map(|(_, affix)| affix)
        .collect();
    let Some(adder) = bench.adder(left.len()) else {
        return Vec::new();
    };
    [Side::Prefix, Side::Suffix]
        .into_iter()
        .filter(|side| {
            left.iter().filter(|a| a.side == *side).count() < adder.places[place_of(*side)]
        })
        .collect()
}

const LOCKED: &str = "This affix is locked for good: nothing can remove it or change its value.";

/// Bringing a value higher within its tier.
fn improve(affix: &CraftAffix, at_least: f64) -> ChangePlan {
    if affix.fractured {
        return ChangePlan::no(LOCKED);
    }
    let Some(AffixRange { low, high, .. }) = affix.range else {
        return ChangePlan::no("The value of this affix never varies.");
    };
    if at_least > high {
        return ChangePlan::no(format!(
            "This tier stops at {high}: replace it with a higher tier instead."
        ));
    }
    let whole = low.fract() == 0.0 && high.fract() == 0.0;
    let chance = if at_least <= low {
        1.0
    } else if whole {
        (high - at_least.ceil() + 1.0) / (high - low + 1.0)
    } else {
        (high - at_least) / (high - low)
    };
    ChangePlan {
        refusal: None,
        ways: vec![ChangeWay {
            how: "It draws every value of the item again, each within its tier.".to_owned(),
            uses: vec![one("Divine Orb")],
            chance: Some(chance),
            risk: Some(
                "The other values change too, up or down. The chance supposes that every value is as likely as the others."
                    .to_owned(),
            ),
        }],
    }
}

fn one(name: impl Into<String>) -> Use {
    Use {
        name: name.into(),
        per_try: 1.0,
    }
}

#[allow(clippy::cast_precision_loss)] // six affixes at most
fn share(among: usize) -> f64 {
    1.0 / among.max(1) as f64
}

struct Bench<'a> {
    item: &'a CraftItem,
    pool: Option<Pool<'a>>,
}

/// What an orb that adds an affix is called here, with its dearer versions.
struct Adder {
    orb: &'static str,
    grades: [(u32, &'static str); 2],
    omen: Option<&'static str>,
    places: [usize; 2],
}

impl Adder {
    /// Name and lowest level of the plain orb, then of its dearer versions.
    fn versions(&self, item_level: Option<u32>) -> Vec<(u32, String)> {
        let better = self
            .grades
            .iter()
            .filter(|(level, _)| item_level.is_none_or(|own| own >= *level))
            .map(|(level, grade)| (*level, format!("{grade} {}", self.orb)));
        std::iter::once((0, self.orb.to_owned()))
            .chain(better)
            .collect()
    }
}

fn place_of(side: Side) -> usize {
    usize::from(side == Side::Suffix)
}

impl<'a> Bench<'a> {
    fn removable(&self, side: Option<Side>) -> usize {
        self.item
            .affixes
            .iter()
            .filter(|a| !a.fractured && side.is_none_or(|side| a.side == side))
            .count()
    }

    /// Orbs that take `gone` off, with their chance: alone, then with the omen of its side.
    fn annulments(&self, gone: &CraftAffix) -> Vec<(Vec<Use>, f64)> {
        let (all, on_side) = (self.removable(None), self.removable(Some(gone.side)));
        let mut found = vec![(vec![one("Orb of Annulment")], share(all))];
        if on_side < all {
            let omen = format!("Omen of {} Annulment", omen(gone.side));
            found.push((vec![one("Orb of Annulment"), one(omen)], share(on_side)));
        }
        if gone.origin == Some(ExtraSource::Abyss) {
            let uses = vec![one("Orb of Annulment"), one("Omen of Light")];
            found.push((uses, 1.0));
        }
        found
    }

    fn remove(&self, gone: &CraftAffix) -> ChangePlan {
        if gone.fractured {
            return ChangePlan::no(LOCKED);
        }
        let ways = self
            .annulments(gone)
            .into_iter()
            .map(|(uses, chance)| ChangeWay {
                how: match uses.get(1).map(|omen| omen.name.as_str()) {
                    None => "It removes one affix at random.".to_owned(),
                    Some("Omen of Light") => {
                        "With this omen it only removes the affix of the Abyss.".to_owned()
                    }
                    Some(_) => format!("With this omen it only removes a {}.", name(gone.side)),
                },
                uses,
                chance: Some(chance),
                risk: (chance < 1.0).then(|| LOSES_ANOTHER.to_owned()),
            })
            .collect();
        ChangePlan {
            refusal: None,
            ways,
        }
    }

    /// The orb that fills a free place now.
    fn adder(&self, on_item: usize) -> Option<Adder> {
        Some(match self.item.rarity.as_str() {
            "NORMAL" => Adder {
                orb: "Orb of Transmutation",
                grades: LOW_ORB_LEVELS,
                omen: None,
                places: [1, 1],
            },
            "MAGIC" if on_item < 2 => Adder {
                orb: "Orb of Augmentation",
                grades: LOW_ORB_LEVELS,
                omen: None,
                places: [1, 1],
            },
            "MAGIC" if self.item.can_be_rare => Adder {
                orb: "Regal Orb",
                grades: HIGH_ORB_LEVELS,
                omen: Some("Coronation"),
                places: [2, 2],
            },
            "RARE" => Adder {
                orb: "Exalted Orb",
                grades: HIGH_ORB_LEVELS,
                omen: Some("Exaltation"),
                places: [self.item.max_prefix, self.item.max_suffix],
            },
            _ => return None,
        })
    }

    /// Why `wanted` cannot go beside `others`, or its choice.
    fn fits(
        &self,
        wanted: &Wanted,
        others: &[&CraftAffix],
        places: [usize; 2],
    ) -> Result<Choice, ChangePlan> {
        let choice = choices(self.item)
            .into_iter()
            .find(|choice| choice.id == wanted.id)
            .ok_or_else(|| ChangePlan::no("This item can never have this affix."))?;
        if let Some(twin) = others
            .iter()
            .find(|a| a.group.as_ref() == Some(&choice.group))
        {
            return Err(ChangePlan::no(format!(
                "\"{}\" is of the same kind: an item never has both.",
                one_line(&twin.gain.text)
            )));
        }
        let taken = others.iter().filter(|a| a.side == choice.side).count();
        if taken >= places[place_of(choice.side)] {
            return Err(ChangePlan::no(format!(
                "There is no free place for a {0}: replace a {0} instead.",
                name(choice.side)
            )));
        }
        Ok(choice)
    }

    /// Chance that an orb adds `wanted` beside `others`.
    fn chance(
        &self,
        others: &[&CraftAffix],
        places: [usize; 2],
        only: Option<Side>,
        min_level: u32,
        wanted: &Wanted,
    ) -> Option<f64> {
        let pool = self.pool.as_ref()?;
        let drawn = pool.draw(others, places, only, min_level);
        Some(
            drawn
                .iter()
                .filter(|(roll, _)| roll.family == wanted.id && roll.level >= wanted.level)
                .map(|(_, chance)| chance)
                .sum(),
        )
    }

    /// Orbs that add `choice` beside `others`: each version, with the omen of its side when that
    /// helps, and the chance.
    fn additions(
        &self,
        adder: &Adder,
        choice: &Choice,
        wanted: &Wanted,
        others: &[&CraftAffix],
    ) -> Vec<(Vec<Use>, Option<f64>)> {
        let away = other(choice.side);
        let on_away = others.iter().filter(|a| a.side == away).count();
        let omen_helps = on_away < adder.places[place_of(away)];
        let mut found = Vec::new();
        for (level, orb) in adder.versions(self.item.item_level) {
            let chance = self.chance(others, adder.places, None, level, wanted);
            found.push((vec![one(orb.clone())], chance));
            if let (true, Some(kind)) = (omen_helps, adder.omen) {
                let omen = format!("Omen of {} {kind}", omen(choice.side));
                let only = Some(choice.side);
                let chance = self.chance(others, adder.places, only, level, wanted);
                found.push((vec![one(orb), one(omen)], chance));
            }
        }
        found
    }

    fn add(&self, wanted: &Wanted) -> ChangePlan {
        let others: Vec<&CraftAffix> = self.item.affixes.iter().collect();
        let Some(adder) = self.adder(others.len()) else {
            return ChangePlan::no("This item is full and can never be rare.");
        };
        let choice = match self.fits(wanted, &others, adder.places) {
            Ok(choice) => choice,
            Err(no) => return no,
        };
        let mut ways = Vec::new();
        if let Some((source, giver)) = &choice.extra {
            ways.extend(self.special(*source, giver, choice.side));
        } else if choice.only_from.is_none() {
            ways.extend(
                self.additions(&adder, &choice, wanted, &others)
                    .into_iter()
                    .map(|(uses, chance)| ChangeWay {
                        how: added_by(&uses, choice.side),
                        uses,
                        chance,
                        risk: Some(TAKES_THE_PLACE.to_owned()),
                    }),
            );
        }
        if self.item.rarity == "MAGIC" && self.item.can_be_rare {
            ways.extend(
                self.sure(&choice, wanted, false)
                    .map(|(essence, _)| ChangeWay {
                        how: "It makes the item rare and always adds this affix.".to_owned(),
                        uses: vec![one(essence)],
                        chance: Some(1.0),
                        risk: None,
                    }),
            );
        }
        if ways.is_empty() && choice.only_from.is_some() {
            return ChangePlan::no(
                "What gives this affix removes another one first: choose the affix to replace.",
            );
        }
        ChangePlan {
            refusal: None,
            ways,
        }
    }

    /// Essences, alloys and emotions that always add `choice` at the wanted tier or better.
    fn sure<'b>(
        &'b self,
        choice: &'b Choice,
        wanted: &'b Wanted,
        replaces: bool,
    ) -> impl Iterator<Item = (String, SureSource)> + 'b {
        self.item
            .essences
            .iter()
            .filter(move |e| {
                e.replaces == replaces && e.family == choice.id && e.level >= wanted.level
            })
            .map(|e| (e.name.clone(), e.source))
    }

    /// What no orb gives, once there is a place for it.
    fn special(&self, source: ExtraSource, giver: &str, side: Side) -> Option<ChangeWay> {
        if source != ExtraSource::Abyss || self.item.desecrated || self.item.rarity != "RARE" {
            return None;
        }
        let bone = bone(&self.item.kind, self.item.item_level)?;
        let mut uses = vec![one(bone), one(format!("Omen of {} Necromancy", omen(side)))];
        uses.extend(lord_omen(giver, &self.item.kind).map(one));
        Some(ChangeWay {
            how: "The bone adds a hidden affix; at the Well of Souls you choose it among several. The game does not say how often this one is offered.".to_owned(),
            uses,
            chance: None,
            risk: Some("It works only once per item.".to_owned()),
        })
    }

    fn replace(&self, gone: &'a CraftAffix, wanted: &Wanted) -> ChangePlan {
        if gone.fractured {
            return ChangePlan::no(LOCKED);
        }
        let others: Vec<&CraftAffix> = self
            .item
            .affixes
            .iter()
            .filter(|a| !std::ptr::eq(*a, gone))
            .collect();
        let Some(adder) = self.adder(others.len()) else {
            return ChangePlan::no("Nothing in the game does this on this item.");
        };
        let choice = match self.fits(wanted, &others, adder.places) {
            Ok(choice) => choice,
            Err(no) => return no,
        };
        let rare = self.item.rarity == "RARE";
        let mut ways = Vec::new();
        if let Some((source, giver)) = &choice.extra {
            ways.extend(self.replace_by_special(gone, *source, giver, &choice));
        } else if choice.only_from.is_none() {
            ways.extend(self.remove_then_add(gone, &adder, &choice, wanted, &others));
            if rare {
                ways.extend(self.chaos(gone, &adder, wanted, &others));
                ways.extend(self.forgemark(wanted, &others, adder.places));
            }
        }
        if rare {
            let crafted = others.iter().any(|a| a.crafted);
            if !crafted {
                ways.extend(self.replace_for_sure(gone, &choice, wanted));
            } else if ways.is_empty() {
                return ChangePlan::no(
                    "An item holds a single crafted affix, and this one already has another.",
                );
            }
        }
        ChangePlan {
            refusal: None,
            ways,
        }
    }

    fn remove_then_add(
        &self,
        gone: &CraftAffix,
        adder: &Adder,
        choice: &Choice,
        wanted: &Wanted,
        others: &[&CraftAffix],
    ) -> Vec<ChangeWay> {
        let additions = self.additions(adder, choice, wanted, others);
        let mut ways = Vec::new();
        for (first, removed) in self.annulments(gone) {
            for (second, added) in &additions {
                let mut uses = first.clone();
                uses.extend(second.iter().map(|used| Use {
                    name: used.name.clone(),
                    per_try: removed,
                }));
                ways.push(ChangeWay {
                    how: "The first orb removes the old affix, the second one adds a random one. If the first one removes another affix, stop there.".to_owned(),
                    uses,
                    chance: added.map(|added| removed * added),
                    risk: (removed < 1.0).then(|| LOSES_ANOTHER.to_owned()),
                });
            }
        }
        ways
    }

    fn chaos(
        &self,
        gone: &CraftAffix,
        adder: &Adder,
        wanted: &Wanted,
        others: &[&CraftAffix],
    ) -> Vec<ChangeWay> {
        let free: Vec<_> = self.item.affixes.iter().filter(|a| !a.fractured).collect();
        let on_side = self.removable(Some(gone.side));
        let mut removals = vec![(None, share(free.len()))];
        if on_side < free.len() {
            let omen = format!("Omen of {} Erasure", omen(gone.side));
            removals.push((Some(omen), share(on_side)));
        }
        let lowest = free.iter().filter_map(|a| a.level).min();
        if lowest.is_some() && gone.level == lowest && free.iter().all(|a| a.level.is_some()) {
            let equal = free.iter().filter(|a| a.level == lowest).count();
            removals.push((Some("Omen of Whittling".to_owned()), share(equal)));
        }
        let mut ways = Vec::new();
        for (level, orb) in [(0, "Chaos Orb".to_owned())].into_iter().chain(
            HIGH_ORB_LEVELS
                .iter()
                .filter(|(level, _)| self.item.item_level.is_none_or(|own| own >= *level))
                .map(|(level, grade)| (*level, format!("{grade} Chaos Orb"))),
        ) {
            let added = self.chance(others, adder.places, None, level, wanted);
            for (omen, removed) in &removals {
                let mut uses = vec![one(orb.clone())];
                uses.extend(omen.clone().map(one));
                ways.push(ChangeWay {
                    how: if *removed >= 1.0 {
                        "It removes this affix and adds a random one.".to_owned()
                    } else {
                        "It removes an affix at random and adds a random one.".to_owned()
                    },
                    uses,
                    chance: added.map(|added| removed * added),
                    risk: Some(if *removed >= 1.0 {
                        TAKES_THE_PLACE.to_owned()
                    } else {
                        LOSES_ANOTHER.to_owned()
                    }),
                });
            }
        }
        ways
    }

    fn forgemark(
        &self,
        wanted: &Wanted,
        others: &[&CraftAffix],
        places: [usize; 2],
    ) -> Vec<ChangeWay> {
        if !takes_a_mark(self.item) {
            return Vec::new();
        }
        let levels = std::iter::once(0).chain(HIGH_ORB_LEVELS.map(|(level, _)| level));
        forgemarks(&self.item.kind)
            .iter()
            .zip(levels)
            .filter(|(_, level)| self.item.item_level.is_none_or(|own| own >= *level))
            .map(|(mark, level)| ChangeWay {
                how: "You choose the affix it takes. At the Reforging Bench it becomes a random affix.".to_owned(),
                uses: vec![one(*mark)],
                chance: self.chance(others, places, None, level, wanted),
                risk: Some("Whatever comes is locked for good, and the item takes no other mark afterwards.".to_owned()),
            })
            .collect()
    }

    fn replace_for_sure(
        &self,
        gone: &CraftAffix,
        choice: &Choice,
        wanted: &Wanted,
    ) -> Vec<ChangeWay> {
        let (all, on_side) = (self.removable(None), self.removable(Some(gone.side)));
        let mut ways = Vec::new();
        for (currency, source) in self.sure(choice, wanted, true) {
            let mut add = |uses, chance: f64| {
                ways.push(ChangeWay {
                    how: "It removes an affix at random and always adds this one.".to_owned(),
                    uses,
                    chance: Some(chance),
                    risk: (chance < 1.0).then(|| LOSES_ANOTHER.to_owned()),
                });
            };
            add(vec![one(currency.clone())], share(all));
            // The omen names essences and alloys, not emotions.
            if on_side < all && source != SureSource::Emotion {
                let omen = format!("Omen of {} Crystallisation", omen(gone.side));
                add(vec![one(currency), one(omen)], share(on_side));
            }
        }
        ways
    }

    fn replace_by_special(
        &self,
        gone: &CraftAffix,
        source: ExtraSource,
        giver: &str,
        choice: &Choice,
    ) -> Vec<ChangeWay> {
        if source == ExtraSource::Bloodmark {
            let vial = vial(giver, &self.item.kind)
                .filter(|_| takes_a_mark(self.item) && gone.side == Side::Suffix);
            return vial
                .map(|vial| ChangeWay {
                    how: "You choose the suffix it takes. At the Reforging Bench it becomes one of its special affixes; the game does not say how often each one comes.".to_owned(),
                    uses: vec![one(vial)],
                    chance: None,
                    risk: Some("Whatever comes is locked for good, and the item takes no other mark afterwards.".to_owned()),
                })
                .into_iter()
                .collect();
        }
        let Some(bone) = self.special(source, giver, choice.side) else {
            return Vec::new();
        };
        self.annulments(gone)
            .into_iter()
            .map(|(mut uses, removed)| {
                uses.extend(bone.uses.iter().map(|used| Use {
                    name: used.name.clone(),
                    per_try: removed,
                }));
                ChangeWay {
                    uses,
                    ..bone.clone()
                }
            })
            .collect()
    }
}

const LOSES_ANOTHER: &str = "Otherwise another affix goes, and the item is no longer the same.";
const TAKES_THE_PLACE: &str = "Otherwise another affix takes the place.";

fn added_by(uses: &[Use], side: Side) -> String {
    if uses.len() > 1 {
        format!("With this omen it only adds a {}.", name(side))
    } else {
        "It adds one affix at random.".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{CraftEssence, CraftRoll};

    use super::*;

    fn roll(name: &str, side: Side, level: u32) -> CraftRoll {
        CraftRoll {
            name: format!("{name}{level}"),
            side,
            level,
            group: name.to_owned(),
            family: name.to_owned(),
            ..CraftRoll::default()
        }
    }

    fn affix(name: &str, side: Side, level: u32) -> CraftAffix {
        CraftAffix {
            gain: ModGain {
                text: name.to_owned(),
                ..ModGain::default()
            },
            side,
            level: Some(level),
            group: Some(name.to_owned()),
            family: Some(name.to_owned()),
            ..CraftAffix::default()
        }
    }

    /// One prefix, one suffix free on each side; four kinds of affixes, all as likely.
    fn ring() -> CraftItem {
        CraftItem {
            rarity: "RARE".to_owned(),
            kind: "Ring".to_owned(),
            item_level: Some(80),
            can_be_rare: true,
            certain: true,
            max_prefix: 2,
            max_suffix: 2,
            affixes: vec![
                affix("mana", Side::Prefix, 40),
                affix("light", Side::Suffix, 10),
            ],
            rolls: vec![
                roll("life", Side::Prefix, 60),
                roll("life", Side::Prefix, 1),
                roll("mana", Side::Prefix, 60),
                roll("fire", Side::Suffix, 60),
                roll("light", Side::Suffix, 10),
            ],
            ..CraftItem::default()
        }
    }

    fn want(id: &str, level: u32) -> Wanted {
        Wanted {
            id: id.to_owned(),
            level,
        }
    }

    fn plan(item: &CraftItem, change: &Change) -> ChangePlan {
        plan_change(item, change, Some(&|_| Some(1.0)))
    }

    fn chance(plan: &ChangePlan, uses: &[&str]) -> f64 {
        plan.ways
            .iter()
            .find(|way| {
                way.uses
                    .iter()
                    .map(|u| u.name.as_str())
                    .eq(uses.iter().copied())
            })
            .and_then(|way| way.chance)
            .unwrap_or_else(|| panic!("{uses:?} in {plan:#?}"))
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn removing_is_a_draw_that_an_omen_narrows() {
        let mut item = ring();
        item.affixes.push(affix("fire", Side::Suffix, 60));
        let mana = plan(&item, &Change::Remove(0));
        assert!(close(chance(&mana, &["Orb of Annulment"]), 1.0 / 3.0));
        let sure = ["Orb of Annulment", "Omen of Sinistral Annulment"];
        assert!(close(chance(&mana, &sure), 1.0));
        assert_eq!(mana.ways[0].uses.len(), 2, "the most likely first");
        assert_eq!(mana.ways[0].risk, None);

        item.affixes[0].fractured = true;
        assert!(plan(&item, &Change::Remove(0)).refusal.is_some());
        assert!(close(
            chance(&plan(&item, &Change::Remove(1)), &["Orb of Annulment"]),
            0.5
        ));
    }

    #[test]
    fn adding_counts_the_tiers_that_will_do() {
        // "life" 60 and 1, "fire" can come: three rolls.
        let any = plan(&ring(), &Change::Add(want("life", 1)));
        assert!(close(chance(&any, &["Exalted Orb"]), 2.0 / 3.0));
        let high = plan(&ring(), &Change::Add(want("life", 60)));
        assert!(close(chance(&high, &["Exalted Orb"]), 1.0 / 3.0));
        assert!(close(chance(&high, &["Perfect Exalted Orb"]), 0.5));
        let omen = ["Perfect Exalted Orb", "Omen of Sinistral Exaltation"];
        assert!(close(chance(&high, &omen), 1.0));
    }

    #[test]
    fn what_can_never_be_is_said_with_its_reason() {
        let twin = plan(&ring(), &Change::Add(want("mana", 1)));
        assert!(twin.refusal.is_some_and(|r| r.contains("same kind")));
        let mut full = ring();
        full.max_prefix = 1;
        let no_place = plan(&full, &Change::Add(want("life", 1)));
        assert!(no_place.refusal.is_some_and(|r| r.contains("free place")));
        let unknown = plan(&ring(), &Change::Add(want("spell", 1)));
        assert!(unknown.refusal.is_some_and(|r| r.contains("never")));
        full.locked = Some("corrupted".to_owned());
        assert!(plan(&full, &Change::Remove(0)).refusal.is_some());
        assert!(plan(&ring(), &Change::Remove(9)).refusal.is_some());
    }

    #[test]
    fn replacing_multiplies_both_draws() {
        let found = plan(&ring(), &Change::Replace(1, want("fire", 60)));
        // Half a chance to remove "light"; then life ×2, fire, light.
        assert!(close(chance(&found, &["Chaos Orb"]), 0.5 * 0.25));
        // "light" has the lowest level.
        let whittling = ["Chaos Orb", "Omen of Whittling"];
        assert!(close(chance(&found, &whittling), 0.25));
        assert!(close(chance(&found, &["Vermilion Gold"]), 0.25), "chosen");
        let both = ["Orb of Annulment", "Exalted Orb"];
        assert!(close(chance(&found, &both), 0.5 * 0.25));
        let way = found
            .ways
            .iter()
            .find(|w| w.uses.len() == 2 && w.uses[1].name == "Exalted Orb");
        assert!(way.is_some_and(|w| close(w.uses[1].per_try, 0.5)));
    }

    #[test]
    fn an_essence_is_sure_of_what_it_adds_not_of_what_it_removes() {
        let mut item = ring();
        item.essences = vec![CraftEssence {
            name: "Runic Alloy".to_owned(),
            source: SureSource::Alloy,
            replaces: true,
            family: "ward".to_owned(),
            group: "ward".to_owned(),
            level: 13,
            ..CraftEssence::default()
        }];
        let choice = choices(&item).into_iter().find(|c| c.id == "ward");
        assert!(choice.is_some_and(|c| c.only_from.as_deref() == Some("Runic Alloy")));
        let found = plan(&item, &Change::Replace(0, want("ward", 0)));
        assert!(close(chance(&found, &["Runic Alloy"]), 0.5));
        let omen = ["Runic Alloy", "Omen of Sinistral Crystallisation"];
        assert!(close(chance(&found, &omen), 1.0));
        let add = plan(&item, &Change::Add(want("ward", 0)));
        assert!(add.refusal.is_some_and(|r| r.contains("choose the affix")));
        item.affixes[1].crafted = true;
        let second = plan(&item, &Change::Replace(0, want("ward", 0)));
        assert!(second.refusal.is_some_and(|r| r.contains("single crafted")));
    }

    #[test]
    fn the_sides_with_a_place_are_known() {
        let mut item = ring();
        item.max_prefix = 1;
        assert_eq!(open_sides(&item, None), [Side::Suffix]);
        assert_eq!(open_sides(&item, Some(0)), [Side::Prefix, Side::Suffix]);
        item.rarity = "MAGIC".to_owned();
        assert_eq!(open_sides(&item, Some(1)), [Side::Suffix]);
        assert_eq!(open_sides(&item, None).len(), 2, "a Regal Orb makes room");
        item.can_be_rare = false;
        assert!(open_sides(&item, None).is_empty());
    }

    #[test]
    fn a_value_is_drawn_within_its_tier() {
        let mut item = ring();
        item.affixes[0].range = Some(AffixRange {
            low: 40.0,
            high: 49.0,
            value: 41.0,
        });
        let good = plan(&item, &Change::Improve(0, 48.0));
        assert!(close(chance(&good, &["Divine Orb"]), 0.2));
        let too_high = plan(&item, &Change::Improve(0, 50.0));
        assert!(too_high.refusal.is_some_and(|r| r.contains("49")));
        assert!(plan(&item, &Change::Improve(1, 5.0)).refusal.is_some());
    }

    #[test]
    fn without_estimates_the_ways_stay_and_only_the_draw_is_unknown() {
        let found = plan_change(&ring(), &Change::Add(want("fire", 1)), None);
        assert!(!found.ways.is_empty() && found.ways.iter().all(|w| w.chance.is_none()));
        let removed = plan_change(&ring(), &Change::Remove(0), None);
        assert!(removed.ways[0].chance.is_some());
    }

    #[test]
    fn what_comes_from_the_abyss_has_no_known_chance() {
        let mut item = ring();
        item.extras = vec![CraftExtra {
            source: ExtraSource::Abyss,
            from: "ulaman".to_owned(),
            side: Side::Prefix,
            group: Some("abyss".to_owned()),
            ..CraftExtra::default()
        }];
        let id = choices(&item)
            .last()
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let found = plan(&item, &Change::Add(want(&id, 0)));
        let names: Vec<_> = found.ways[0].uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Preserved Collarbone",
                "Omen of Sinistral Necromancy",
                "Omen of the Sovereign"
            ]
        );
        assert_eq!(found.ways[0].chance, None);
        item.desecrated = true;
        assert!(plan(&item, &Change::Add(want(&id, 0))).refusal.is_some());
    }
}
