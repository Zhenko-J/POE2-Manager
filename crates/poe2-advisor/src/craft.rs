//! What to do next to craft an item, in plain words.
//!
//! The gains come from PoB2 ([`CraftItem`]); the steps follow the text of the currencies in
//! the game. The game does not publish how likely each affix is, so no chance is given here,
//! only how many kinds of affixes help among those that can come: see `orb_odds` for estimates.

use poe2_model::{
    CraftAffix, CraftEssence, CraftItem, CraftOption, ModGain, Side, Stats, SureSource,
};

use crate::{Weights, other_ways};

/// Below this gain in score an affix makes no difference worth paying for.
pub(crate) const HELPS: f64 = 0.005;
/// Gain in score from perfect rolls that makes a Divine Orb worth trying.
const DIVINE_HELPS: f64 = 0.03;
/// An affix is replaced only by one that can bring at least this many times more.
const CLEARLY_BETTER: f64 = 2.0;
/// Words of the affixes PoB2 does not turn into damage or survival, and that players pay for.
const NOT_MEASURED: [&str; 3] = ["Spirit", "Movement Speed", "Rarity of Items"];
/// Item level the Greater and Perfect orbs ask for: also the lowest level of the affix they
/// add. Transmutation and Augmentation, then Regal, Exalted and Chaos.
pub(crate) const LOW_ORB_LEVELS: [(u32, &str); 2] = [(44, "Greater"), (70, "Perfect")];
pub(crate) const HIGH_ORB_LEVELS: [(u32, &str); 2] = [(35, "Greater"), (50, "Perfect")];

/// Advice for one item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftPlan {
    /// The situation in one sentence.
    pub summary: String,
    /// What to do, in order. Empty when nothing is worth doing.
    pub steps: Vec<CraftStep>,
}

/// One step.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CraftStep {
    /// What to do.
    pub title: String,
    /// Why, and what to expect.
    pub why: String,
    /// What the step uses up, by its name in the game.
    pub uses: Vec<String>,
    /// Dearer versions that leave out the low tiers.
    pub better: Vec<String>,
    /// What can go wrong.
    pub risk: Option<String>,
}

/// What `gain` is worth for the build, on the scale of [`crate::score`].
#[must_use]
pub fn worth(gain: &ModGain, base: &Stats, weights: &Weights) -> f64 {
    let share = |delta: f64, of: f64| if of < 1.0 { 0.0 } else { delta / of };
    let total = weights.damage * share(gain.damage, base.combined_dps)
        + weights.defence * share(gain.survival, base.total_ehp);
    if total.is_finite() { total } else { 0.0 }
}

/// Whether `gain` makes a difference worth paying for.
#[must_use]
pub fn helps(gain: &ModGain, base: &Stats, weights: &Weights) -> bool {
    worth(gain, base, weights) >= HELPS
}

/// Whether PoB2's numbers say nothing of an affix that may matter all the same.
#[must_use]
pub fn not_measured(gain: &ModGain) -> bool {
    NOT_MEASURED.iter().any(|word| gain.text.contains(word))
}

/// The advice for `item`, for the build whose stats are `base`.
#[must_use]
pub fn plan_craft(item: &CraftItem, base: &Stats, weights: &Weights) -> CraftPlan {
    let view = View {
        item,
        base,
        weights,
    };
    if let Some(reason) = &item.locked {
        return summary(format!(
            "This item is {reason}: it can no longer be crafted."
        ));
    }
    match item.rarity.as_str() {
        "NORMAL" => view.normal(),
        "MAGIC" => view.magic(),
        _ => view.rare(),
    }
}

fn summary(text: String) -> CraftPlan {
    CraftPlan {
        summary: text,
        steps: Vec::new(),
    }
}

pub(crate) struct View<'a> {
    pub(crate) item: &'a CraftItem,
    pub(crate) base: &'a Stats,
    pub(crate) weights: &'a Weights,
}

impl<'a> View<'a> {
    pub(crate) fn worth(&self, gain: &ModGain) -> f64 {
        worth(gain, self.base, self.weights)
    }

    /// An affix to keep: it helps, or its use does not show in the numbers.
    pub(crate) fn is_useful(&self, affix: &CraftAffix) -> bool {
        affix.gain.needed || not_measured(&affix.gain) || self.worth(&affix.gain) >= HELPS
    }

    fn on(&self, side: Side) -> usize {
        self.item.affixes.iter().filter(|a| a.side == side).count()
    }

    pub(crate) fn free(&self, side: Side) -> usize {
        let places = match side {
            Side::Prefix => self.item.max_prefix,
            Side::Suffix => self.item.max_suffix,
        };
        places.saturating_sub(self.on(side))
    }

    fn options(&self, side: Side) -> impl Iterator<Item = &CraftOption> {
        self.item.options.iter().filter(move |o| o.side == side)
    }

    fn best_option(&self, side: Side) -> Option<&CraftOption> {
        self.options(side)
            .max_by(|a, b| self.worth(&a.gain).total_cmp(&self.worth(&b.gain)))
            .filter(|o| self.worth(&o.gain) >= HELPS)
    }

    /// "3 of the 12 kinds of suffixes that can come help you, best of all +43% to…".
    fn hopes(&self, side: Side) -> String {
        let all = self.options(side).count();
        let good = self
            .options(side)
            .filter(|o| self.worth(&o.gain) >= HELPS)
            .count();
        match self.best_option(side) {
            Some(best) => format!(
                "{good} of the {all} kinds of {} that can come help this build, best of all: {}.",
                plural(side),
                one_line(&best.gain.text)
            ),
            None => format!(
                "None of the {all} kinds of {} that can come helps this build.",
                plural(side)
            ),
        }
    }

    fn best_essence(&self, wanted: impl Fn(&CraftEssence) -> bool) -> Option<&CraftEssence> {
        self.item
            .essences
            .iter()
            .filter(|e| wanted(e) && self.worth(&e.gain) >= HELPS)
            .max_by(|a, b| self.worth(&a.gain).total_cmp(&self.worth(&b.gain)))
    }

    /// Dearer versions of `orb` this item level allows.
    fn better(&self, orb: &str, levels: &[(u32, &str)]) -> Vec<String> {
        levels
            .iter()
            .filter(|(level, _)| self.item.item_level.is_some_and(|own| own >= *level))
            .map(|(_, grade)| format!("{grade} {orb}"))
            .collect()
    }

    fn normal(&self) -> CraftPlan {
        let mut steps = vec![
            CraftStep {
                title: "Make it magic".to_owned(),
                why: format!(
                    "It gets one affix. {} {}",
                    self.hopes(Side::Prefix),
                    self.hopes(Side::Suffix)
                ),
                uses: vec!["Orb of Transmutation".to_owned()],
                better: self.better("Orb of Transmutation", &LOW_ORB_LEVELS),
                risk: Some("If the affix is useless, start again on another plain base: it is cheaper than repairing this one.".to_owned()),
            },
            self.augment(),
        ];
        if self.item.can_be_rare {
            steps.extend(self.make_rare());
            steps.push(self.fill_later());
        }
        CraftPlan {
            summary: "A plain base: everything is still open. Check its item level first, since it limits the tiers.".to_owned(),
            steps,
        }
    }

    fn augment(&self) -> CraftStep {
        CraftStep {
            title: "Fill the free place".to_owned(),
            why: "A magic item holds one prefix and one suffix: the free one gets a random affix."
                .to_owned(),
            uses: vec!["Orb of Augmentation".to_owned()],
            better: self.better("Orb of Augmentation", &LOW_ORB_LEVELS),
            risk: None,
        }
    }

    /// From magic to rare: an essence when one helps, a Regal Orb otherwise.
    fn make_rare(&self) -> Option<CraftStep> {
        if let Some(essence) = self.best_essence(|e| !e.replaces) {
            return Some(CraftStep {
                title: "Make it rare with a sure affix".to_owned(),
                why: format!(
                    "This essence always adds {}. A Regal Orb also makes it rare, with a random affix.",
                    one_line(&essence.gain.text)
                ),
                uses: vec![essence.name.clone()],
                better: Vec::new(),
                risk: None,
            });
        }
        Some(CraftStep {
            title: "Make it rare".to_owned(),
            why: "It keeps its affixes and gets a random one. No essence gives this build something useful here.".to_owned(),
            uses: vec!["Regal Orb".to_owned()],
            better: self.better("Regal Orb", &HIGH_ORB_LEVELS),
            risk: None,
        })
    }

    fn fill_later(&self) -> CraftStep {
        CraftStep {
            title: "Fill the last places".to_owned(),
            why: "One Exalted Orb per free place. Copy the item again after each one: the advice follows what you got.".to_owned(),
            uses: vec!["Exalted Orb".to_owned()],
            better: self.better("Exalted Orb", &HIGH_ORB_LEVELS),
            risk: None,
        }
    }

    fn magic(&self) -> CraftPlan {
        let useful = self.useful();
        let has_place = self.free(Side::Prefix) + self.free(Side::Suffix) > 0;
        if useful == 0 && !has_place {
            return summary(
                "Neither affix helps this build: start again on another plain base, it is cheaper."
                    .to_owned(),
            );
        }
        let mut steps = Vec::new();
        if has_place {
            let mut step = self.augment();
            let side = if self.free(Side::Prefix) > 0 {
                Side::Prefix
            } else {
                Side::Suffix
            };
            step.why = format!("It adds a {}. {}", name(side), self.hopes(side));
            steps.push(step);
        }
        if self.item.can_be_rare {
            steps.extend(self.make_rare());
            steps.push(self.fill_later());
        }
        CraftPlan {
            summary: if useful == 0 {
                "Nothing useful on it yet: go on only if the next affix is a good one.".to_owned()
            } else {
                format!("{} on it: a fair start.", count(useful, "useful affix"))
            },
            steps,
        }
    }

    fn useful(&self) -> usize {
        self.item
            .affixes
            .iter()
            .filter(|a| self.is_useful(a))
            .count()
    }

    fn rare(&self) -> CraftPlan {
        let useful = self.useful();
        let total = self.item.affixes.len();
        let free = self.free(Side::Prefix) + self.free(Side::Suffix);
        // Half of the item or more is wasted: every orb would be spent around dead weight.
        if total >= 3 && useful * 3 < total {
            return summary(format!(
                "Only {useful} of its {total} affixes help this build: buying or finding another item costs less than repairing this one."
            ));
        }
        let mut steps = Vec::new();
        if free > 0 {
            steps.extend(self.exalt());
        }
        if free == 0 || steps.is_empty() {
            steps.extend(self.replace());
        }
        steps.extend(self.divine());
        let state = format!("{useful} of its {total} affixes help this build");
        let places = if free == 0 {
            "it is full".to_owned()
        } else {
            count(free, "free place")
        };
        CraftPlan {
            summary: if steps.is_empty() {
                let rest = if other_ways(self.item, self.base, self.weights).is_empty() {
                    "Nothing more is worth paying for: keep it as it is."
                } else {
                    "No orb is worth paying for: keep it as it is, or see the other ways below."
                };
                format!("{state}, {places}. {rest}")
            } else {
                format!("{state}, {places}.")
            },
            steps,
        }
    }

    /// Fill a free place, on the side with the most to gain.
    fn exalt(&self) -> Option<CraftStep> {
        let promise = |side: Side| {
            let values: Vec<f64> = self
                .options(side)
                .map(|o| self.worth(&o.gain).max(0.0))
                .collect();
            #[allow(clippy::cast_precision_loss)] // a few dozen kinds of affixes
            let mean = values.iter().sum::<f64>() / values.len().max(1) as f64;
            mean
        };
        let side = [Side::Prefix, Side::Suffix]
            .into_iter()
            .filter(|side| self.free(*side) > 0 && self.best_option(*side).is_some())
            .max_by(|a, b| promise(*a).total_cmp(&promise(*b)))?;
        let other = other(side);
        let mut uses = vec!["Exalted Orb".to_owned()];
        let mut why = format!(
            "It adds a random affix to a free place. {}",
            self.hopes(side)
        );
        if self.free(other) > 0 {
            uses.push(format!("Omen of {} Exaltation", omen(side)));
            why.push_str(&format!(
                " The omen forbids a {}; without it the orb can add either.",
                name(other)
            ));
        }
        Some(CraftStep {
            title: format!("Add a {}", name(side)),
            why,
            uses,
            better: self.better("Exalted Orb", &HIGH_ORB_LEVELS),
            risk: Some(
                "The affix is random: a useless one takes the place, and removing it is a gamble."
                    .to_owned(),
            ),
        })
    }

    /// The least useful affix of a side that can be removed.
    pub(crate) fn weakest(&self, side: Option<Side>) -> Option<&'a CraftAffix> {
        self.item
            .affixes
            .iter()
            .filter(|a| !a.fractured && side.is_none_or(|side| a.side == side))
            // Its use does not show in the numbers: never the one to give up.
            .filter(|a| !a.gain.needed && !not_measured(&a.gain))
            .min_by(|a, b| self.worth(&a.gain).total_cmp(&self.worth(&b.gain)))
    }

    /// Replace the least useful affix of a full item.
    fn replace(&self) -> Vec<CraftStep> {
        let mut steps = Vec::new();
        // The affix an essence adds needs its place on the same side.
        // An item holds a single crafted affix.
        let crafted = self.item.affixes.iter().any(|a| a.crafted);
        let sure = self.best_essence(|e| {
            e.replaces
                && !crafted
                && self.weakest(Some(e.side)).is_some_and(|weak| {
                    self.worth(&e.gain) >= CLEARLY_BETTER * self.worth(&weak.gain).max(HELPS)
                })
        });
        if let Some(essence) = sure {
            let mut why = format!(
                "It removes a random affix and always adds {}.",
                one_line(&essence.gain.text)
            );
            let mut uses = vec![essence.name.clone()];
            // The omen names essences and alloys, not emotions.
            let omen_works = essence.source != SureSource::Emotion;
            if omen_works {
                uses.push(format!("Omen of {} Crystallisation", omen(essence.side)));
                why.push_str(&format!(
                    " The omen makes it remove a {}.",
                    name(essence.side)
                ));
            }
            steps.push(CraftStep {
                title: format!("Trade a {} for a sure one", name(essence.side)),
                why,
                uses,
                better: Vec::new(),
                risk: self.wrong_one(omen_works.then_some(essence.side)),
            });
        }
        let Some(weak) = self.weakest(None) else {
            return steps;
        };
        let better = self.best_option(weak.side).is_some_and(|best| {
            self.worth(&best.gain) >= CLEARLY_BETTER * self.worth(&weak.gain).max(HELPS)
        });
        if !better {
            return steps;
        }
        // Whittling removes the affix of the lowest level: a sure hit when that is this one.
        let lowest = weak.level.is_some_and(|level| {
            self.item
                .affixes
                .iter()
                .filter(|a| !a.fractured && *a != weak)
                .all(|a| a.level.is_some_and(|other| other > level))
        });
        let line = one_line(&weak.gain.text);
        steps.push(if lowest && self.item.certain {
            CraftStep {
                title: format!("Replace \"{line}\""),
                why: format!(
                    "It is the least useful affix, and also the one of the lowest level: with this omen the Chaos Orb removes that one. The new affix is random. {}",
                    self.hopes(weak.side)
                ),
                uses: vec!["Chaos Orb".to_owned(), "Omen of Whittling".to_owned()],
                better: self.better("Chaos Orb", &HIGH_ORB_LEVELS),
                risk: Some("The new affix can be as useless as the old one.".to_owned()),
            }
        } else {
            CraftStep {
                title: format!("Try to replace \"{line}\""),
                why: format!(
                    "It is the least useful affix. With this omen the Chaos Orb removes a {} at random, then adds a random affix. {}",
                    name(weak.side),
                    self.hopes(weak.side)
                ),
                uses: vec![
                    "Chaos Orb".to_owned(),
                    format!("Omen of {} Erasure", omen(weak.side)),
                ],
                better: self.better("Chaos Orb", &HIGH_ORB_LEVELS),
                risk: self.wrong_one(Some(weak.side)),
            }
        });
        steps
    }

    /// The chance of losing a useful affix, when the one removed is drawn at random.
    fn wrong_one(&self, side: Option<Side>) -> Option<String> {
        let at_stake = || {
            let on_side = |a: &&CraftAffix| side.is_none_or(|side| a.side == side);
            self.item
                .affixes
                .iter()
                .filter(|a| !a.fractured)
                .filter(on_side)
        };
        let among = at_stake().count();
        let kept = at_stake().filter(|a| self.is_useful(a)).count();
        (kept > 0).then(|| {
            format!(
                "The one removed is drawn at random: {kept} of the {among} {} that can go are useful to you.",
                side.map_or("affixes", plural)
            )
        })
    }

    fn divine(&self) -> Option<CraftStep> {
        let perfect = self.item.perfect.as_ref()?;
        (self.worth(perfect) >= DIVINE_HELPS).then(|| CraftStep {
            title: "Last, improve the values".to_owned(),
            why: "The affixes are good but not at the top of their range. This orb draws every value again within its tier.".to_owned(),
            uses: vec!["Divine Orb".to_owned()],
            better: Vec::new(),
            risk: Some("Values can also go down. Do it only once the affixes are final.".to_owned()),
        })
    }
}

pub(crate) fn other(side: Side) -> Side {
    match side {
        Side::Prefix => Side::Suffix,
        Side::Suffix => Side::Prefix,
    }
}

pub(crate) fn name(side: Side) -> &'static str {
    match side {
        Side::Prefix => "prefix",
        Side::Suffix => "suffix",
    }
}

fn plural(side: Side) -> &'static str {
    match side {
        Side::Prefix => "prefixes",
        Side::Suffix => "suffixes",
    }
}

/// The word the omens use for a side.
pub(crate) fn omen(side: Side) -> &'static str {
    match side {
        Side::Prefix => "Sinistral",
        Side::Suffix => "Dextral",
    }
}

fn count(number: usize, what: &str) -> String {
    let ending = match (number, what.ends_with('x')) {
        (0 | 1, _) => "",
        (_, true) => "es",
        (_, false) => "s",
    };
    format!("{number} {what}{ending}")
}

pub(crate) fn one_line(text: &str) -> String {
    text.replace('\n', " and ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Stats {
        Stats {
            combined_dps: 1000.0,
            total_ehp: 1000.0,
            ..Stats::default()
        }
    }

    /// An affix worth `percent` of the build's survival.
    fn affix(side: Side, percent: f64, level: u32) -> CraftAffix {
        CraftAffix {
            gain: gain(&format!("affix {percent}"), percent),
            side,
            level: Some(level),
            ..CraftAffix::default()
        }
    }

    fn gain(text: &str, percent: f64) -> ModGain {
        ModGain {
            text: text.to_owned(),
            survival: percent * 10.0,
            ..ModGain::default()
        }
    }

    fn option(side: Side, percent: f64) -> CraftOption {
        CraftOption {
            gain: gain(&format!("option {percent}"), percent),
            side,
            ..CraftOption::default()
        }
    }

    fn rare(affixes: Vec<CraftAffix>) -> CraftItem {
        CraftItem {
            rarity: "RARE".to_owned(),
            item_level: Some(80),
            can_be_rare: true,
            max_prefix: 3,
            max_suffix: 3,
            certain: true,
            affixes,
            options: vec![
                option(Side::Prefix, 2.0),
                option(Side::Prefix, 0.0),
                option(Side::Suffix, 20.0),
                option(Side::Suffix, 0.0),
            ],
            ..CraftItem::default()
        }
    }

    fn plan(item: &CraftItem) -> CraftPlan {
        plan_craft(item, &base(), &Weights::default())
    }

    #[test]
    fn a_locked_item_gets_no_step() {
        let item = CraftItem {
            locked: Some("corrupted".to_owned()),
            ..rare(vec![affix(Side::Prefix, 10.0, 1)])
        };
        let plan = plan(&item);
        assert!(plan.steps.is_empty());
        assert!(plan.summary.contains("corrupted"));
    }

    #[test]
    fn a_free_place_is_filled_on_the_side_with_the_most_to_gain() {
        let plan = plan(&rare(vec![
            affix(Side::Prefix, 10.0, 60),
            affix(Side::Suffix, 10.0, 60),
        ]));
        let step = &plan.steps[0];
        assert_eq!(step.title, "Add a suffix");
        assert_eq!(step.uses, ["Exalted Orb", "Omen of Dextral Exaltation"]);
        assert_eq!(step.better, ["Greater Exalted Orb", "Perfect Exalted Orb"]);
        assert!(step.why.contains("1 of the 2 kinds"), "{}", step.why);
    }

    #[test]
    fn no_omen_when_only_one_side_is_free() {
        let mut item = rare(vec![
            affix(Side::Prefix, 10.0, 60),
            affix(Side::Prefix, 10.0, 60),
            affix(Side::Prefix, 10.0, 60),
        ]);
        item.item_level = Some(40);
        let step = &plan(&item).steps[0];
        assert_eq!(step.uses, ["Exalted Orb"]);
        assert_eq!(step.better, ["Greater Exalted Orb"]);
    }

    fn full(weak_level: u32) -> CraftItem {
        rare(vec![
            affix(Side::Prefix, 10.0, 60),
            affix(Side::Prefix, 10.0, 61),
            affix(Side::Prefix, 10.0, 62),
            affix(Side::Suffix, 10.0, 63),
            affix(Side::Suffix, 10.0, 64),
            affix(Side::Suffix, 0.0, weak_level),
        ])
    }

    #[test]
    fn the_weak_affix_of_the_lowest_level_is_removed_for_sure() {
        let step = &plan(&full(5)).steps[0];
        assert_eq!(step.uses, ["Chaos Orb", "Omen of Whittling"]);
    }

    #[test]
    fn otherwise_the_risk_is_said() {
        let step = &plan(&full(80)).steps[0];
        assert_eq!(step.uses, ["Chaos Orb", "Omen of Dextral Erasure"]);
        let risk = step.risk.as_deref().expect("risk");
        assert!(risk.contains("2 of the 3 suffixes"), "{risk}");
    }

    #[test]
    fn a_fractured_affix_is_never_the_one_to_replace() {
        let mut item = full(5);
        item.affixes[5].fractured = true;
        assert!(
            plan(&item)
                .steps
                .iter()
                .all(|s| !s.title.contains("affix 0"))
        );
    }

    #[test]
    fn what_the_numbers_do_not_show_is_never_given_up() {
        let mut spirit = full(5);
        spirit.affixes[5].gain.text = "+41 to Spirit".to_owned();
        assert!(plan(&spirit).steps.is_empty());
        let mut needed = full(5);
        needed.affixes[5].gain.needed = true;
        assert!(plan(&needed).steps.is_empty());
    }

    #[test]
    fn a_sure_affix_comes_before_a_random_one() {
        let mut item = full(80);
        item.essences = vec![CraftEssence {
            name: "Perfect Essence of Testing".to_owned(),
            gain: gain("+1 to Testing", 15.0),
            side: Side::Suffix,
            replaces: true,
            ..CraftEssence::default()
        }];
        let plan = plan(&item);
        assert_eq!(
            plan.steps[0].uses,
            [
                "Perfect Essence of Testing",
                "Omen of Dextral Crystallisation"
            ]
        );
        assert_eq!(plan.steps.len(), 2);
    }

    #[test]
    fn a_good_item_is_left_alone_until_its_values_can_improve() {
        let mut item = full(80);
        item.affixes[5].gain.survival = 200.0;
        assert!(plan(&item).steps.is_empty(), "{:?}", plan(&item));
        item.perfect = Some(gain("", 5.0));
        assert_eq!(plan(&item).steps[0].uses, ["Divine Orb"]);
    }

    #[test]
    fn a_bad_rare_is_not_worth_repairing() {
        let plan = plan(&rare(vec![
            affix(Side::Prefix, 0.0, 1),
            affix(Side::Prefix, 0.0, 1),
            affix(Side::Suffix, 0.0, 1),
        ]));
        assert!(plan.steps.is_empty());
        assert!(plan.summary.contains("another item"));
    }

    #[test]
    fn a_magic_item_becomes_rare_with_the_most_useful_essence() {
        let mut item = rare(vec![affix(Side::Prefix, 10.0, 1)]);
        item.rarity = "MAGIC".to_owned();
        (item.max_prefix, item.max_suffix) = (1, 1);
        let essence = |name: &str, percent, replaces| CraftEssence {
            name: name.to_owned(),
            gain: gain(name, percent),
            replaces,
            ..CraftEssence::default()
        };
        item.essences = vec![
            essence("Lesser", 1.0, false),
            essence("Greater", 5.0, false),
            essence("Perfect", 9.0, true),
        ];
        let plan = plan(&item);
        let uses: Vec<_> = plan.steps.iter().map(|s| s.uses[0].as_str()).collect();
        assert_eq!(uses, ["Orb of Augmentation", "Greater", "Exalted Orb"]);
    }

    #[test]
    fn a_flask_never_becomes_rare() {
        let mut item = rare(Vec::new());
        item.rarity = "NORMAL".to_owned();
        (item.max_prefix, item.max_suffix, item.can_be_rare) = (0, 0, false);
        assert_eq!(plan(&item).steps.len(), 2);
    }
}
