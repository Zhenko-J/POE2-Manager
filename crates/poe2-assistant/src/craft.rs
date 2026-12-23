//! Crafting advice for one item, ready to show.

use poe2_advisor::{
    CraftPlan, CraftStep, CraftWay, Weights, helps, not_measured, other_ways, plan_craft, worth,
};
use poe2_model::{CraftItem, ExtraSource, ModGain, Side, Stats};
use serde::Serialize;

use crate::upgrade::{ModView, mod_view};

/// Affixes shown among those that can still come.
const OPTIONS_SHOWN: usize = 12;

/// The item, what can still come on it and what to do.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CraftReport {
    /// Text of the item, for what is asked next about the same one.
    pub text: String,
    /// Name of the item.
    pub name: String,
    /// Slot the gains are measured in.
    pub slot: String,
    /// Base type.
    pub base: String,
    /// `normal`, `magic` or `rare`.
    pub rarity: String,
    /// Item level, when the text gives it.
    pub item_level: Option<u32>,
    /// Free places for prefixes.
    pub free_prefix: usize,
    /// Free places for suffixes.
    pub free_suffix: usize,
    /// Whether prefixes and suffixes could be told apart without a doubt.
    pub certain: bool,
    /// Affixes on the item.
    pub affixes: Vec<AffixView>,
    /// Lines that are not affixes PoB2 knows.
    pub unread: Vec<String>,
    /// Affixes that can still come and help, the most useful first.
    pub options: Vec<AffixView>,
    /// The situation in one sentence.
    pub summary: String,
    /// What to do, in order.
    pub steps: Vec<StepView>,
    /// Ways beyond orbs and essences.
    pub ways: Vec<WayView>,
}

/// A way beyond orbs and essences.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WayView {
    /// What to do.
    #[serde(flatten)]
    pub step: StepView,
    /// Results that help, the best first.
    pub results: Vec<ResultView>,
}

/// One possible result of a [`WayView`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResultView {
    /// Text and effect.
    #[serde(flatten)]
    pub effect: ModView,
    /// The rune that gives it.
    pub rune: Option<String>,
}

/// An affix, on the item or to come.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AffixView {
    /// Text and effect.
    #[serde(flatten)]
    pub effect: ModView,
    /// `prefix` or `suffix`.
    pub side: &'static str,
    /// Tier, 1 the best.
    pub tier: Option<u32>,
    /// Number of tiers.
    pub tiers: Option<u32>,
    /// Cannot be removed.
    pub fractured: bool,
    /// Makes a difference for this build.
    pub useful: bool,
}

/// One step of the advice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepView {
    /// What to do.
    pub title: String,
    /// Why, and what to expect.
    pub why: String,
    /// What it uses up.
    pub uses: Vec<String>,
    /// Dearer versions that leave out the low tiers.
    pub better: Vec<String>,
    /// What can go wrong.
    pub risk: Option<String>,
}

impl From<CraftStep> for StepView {
    fn from(step: CraftStep) -> Self {
        let CraftStep {
            title,
            why,
            uses,
            better,
            risk,
        } = step;
        Self {
            title,
            why,
            uses,
            better,
            risk,
        }
    }
}

/// What the omens made for waystones do; nothing is measured.
fn waystone_plan(item: &CraftItem) -> CraftPlan {
    let steps = (item.kind.contains("Waystone") && item.rarity == "RARE").then(|| CraftStep {
        title: "Replace every affix at once".to_owned(),
        why: "With one of these omens the Chaos Orb replaces all the affixes: Rarity leaves out those that give Item Rarity, Quantity those that give Pack Size, Monsters those that give Monster Rarity, Effectiveness those that give Monster Effectiveness.".to_owned(),
        uses: vec!["Chaos Orb".to_owned(), "Omen of Chaotic Rarity".to_owned()],
        better: Vec::new(),
        risk: Some("The new affixes are random.".to_owned()),
    });
    CraftPlan {
        summary: "PoB2 does not measure this kind of item: you see what can be changed on it, not what it brings you.".to_owned(),
        steps: steps.into_iter().collect(),
    }
}

/// Puts PoB2's answer in proportion to the build whose stats are `base`.
#[must_use]
pub fn craft_report(
    name: &str,
    slot: &str,
    item: &CraftItem,
    base: &Stats,
    weights: &Weights,
) -> CraftReport {
    let free = |side: Side, places: usize| {
        places.saturating_sub(item.affixes.iter().filter(|a| a.side == side).count())
    };
    let view = |gain: &ModGain, side: Side, tier, tiers, fractured| AffixView {
        effect: mod_view(gain, base),
        side: match side {
            Side::Prefix => "prefix",
            Side::Suffix => "suffix",
        },
        tier,
        tiers,
        fractured,
        useful: slot.is_empty() || gain.needed || not_measured(gain) || helps(gain, base, weights),
    };
    let mut affixes: Vec<_> = item
        .affixes
        .iter()
        .map(|a| view(&a.gain, a.side, a.tier, a.tiers, a.fractured))
        .collect();
    // Prefixes first, as the detailed text of the game shows them.
    affixes.sort_by_key(|a| a.side);
    let mut options: Vec<_> = item.options.iter().collect();
    options.sort_by(|a, b| worth(&b.gain, base, weights).total_cmp(&worth(&a.gain, base, weights)));
    // PoB2 measures nothing on a waystone or a tablet: no advice, only what can be changed.
    let measured = !slot.is_empty();
    let CraftPlan { summary, steps } = if measured || item.locked.is_some() {
        plan_craft(item, base, weights)
    } else {
        waystone_plan(item)
    };
    CraftReport {
        text: String::new(),
        name: name.to_owned(),
        slot: slot.to_owned(),
        base: item.base.clone(),
        rarity: item.rarity.to_lowercase(),
        item_level: item.item_level,
        free_prefix: free(Side::Prefix, item.max_prefix),
        free_suffix: free(Side::Suffix, item.max_suffix),
        certain: item.certain,
        affixes,
        unread: item.unread.clone(),
        options: options
            .into_iter()
            .filter(|o| helps(&o.gain, base, weights) || not_measured(&o.gain))
            .map(|o| view(&o.gain, o.side, Some(o.tier), Some(o.tiers), false))
            .take(OPTIONS_SHOWN)
            .collect(),
        summary,
        steps: steps.into_iter().map(StepView::from).collect(),
        ways: other_ways(item, base, weights)
            .into_iter()
            .map(|CraftWay { step, results }| WayView {
                step: step.into(),
                results: results
                    .into_iter()
                    .map(|result| ResultView {
                        effect: mod_view(&result.gain, base),
                        rune: (result.source == ExtraSource::Rune).then_some(result.from),
                    })
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::{CraftAffix, CraftOption};

    use super::*;

    #[test]
    fn the_report_counts_free_places_and_keeps_only_what_helps() {
        let base = Stats {
            total_ehp: 1000.0,
            ..Stats::default()
        };
        let gain = |survival| ModGain {
            text: format!("{survival}"),
            survival,
            ..ModGain::default()
        };
        let option = |survival| CraftOption {
            gain: gain(survival),
            ..CraftOption::default()
        };
        let item = CraftItem {
            rarity: "RARE".to_owned(),
            max_prefix: 3,
            max_suffix: 3,
            affixes: vec![
                CraftAffix {
                    gain: gain(100.0),
                    side: Side::Suffix,
                    ..CraftAffix::default()
                },
                CraftAffix::default(),
            ],
            options: vec![option(10.0), option(0.0), option(50.0)],
            ..CraftItem::default()
        };

        let report = craft_report("Doom Loop", "Ring 1", &item, &base, &Weights::default());

        assert_eq!((report.free_prefix, report.free_suffix), (2, 2));
        assert_eq!(report.affixes[0].side, "prefix");
        assert!(report.affixes[1].useful && !report.affixes[0].useful);
        let kept: Vec<_> = report.options.iter().map(|o| o.effect.survival).collect();
        assert_eq!(kept, [Some(5.0), Some(1.0)]);
        assert_eq!(report.rarity, "rare");
    }
}
