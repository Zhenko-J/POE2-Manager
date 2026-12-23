//! The campaign, as `tools/languages/build_campaign.py` wrote it from the game's tables.

use std::sync::OnceLock;

use serde::Deserialize;

const SOURCE: &str = include_str!("../data/campaign.json");

/// The six acts.
#[derive(Debug, Deserialize)]
pub struct Campaign {
    /// By act, the town first, then by level: the order they are met in.
    pub areas: Vec<Area>,
    pub bonuses: Vec<Bonus>,
    /// "Weapon Set Passive Skill Points" in every language of the game.
    pub points_words: Vec<String>,
}

/// An area. Names and steps are the English ones of the game.
#[derive(Debug, Deserialize)]
pub struct Area {
    pub id: String,
    /// Other identifiers of the same place, when the story comes back to it.
    pub also: Vec<String>,
    pub name: String,
    pub act: u32,
    pub level: u32,
    pub town: bool,
    pub waypoint: bool,
    /// No main quest needs it, and no main area is behind it.
    pub optional: bool,
    /// Areas it leads to.
    pub next: Vec<String>,
    pub quests: Vec<Quest>,
}

/// What a quest asks in an area.
#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
pub struct Quest {
    pub name: String,
    pub optional: bool,
    pub step: String,
}

/// A permanent bonus.
#[derive(Debug, Deserialize)]
pub struct Bonus {
    pub id: String,
    pub area: String,
    /// The boss, quest or object that gives it.
    pub who: String,
    /// Weapon set passive points; 0: see `effects`.
    pub points: u32,
    /// Several: the player chooses one.
    pub effects: Vec<String>,
    /// The effects in the other languages of the game, as the log may say them.
    pub wordings: Vec<String>,
    /// The reward is taken back in town.
    pub in_town: bool,
}

impl Campaign {
    /// The campaign of the game.
    ///
    /// # Panics
    ///
    /// Never: a test reads the same embedded text.
    #[must_use]
    pub fn get() -> &'static Self {
        static CAMPAIGN: OnceLock<Campaign> = OnceLock::new();
        CAMPAIGN.get_or_init(|| {
            serde_json::from_str(SOURCE).expect("invariant: the embedded campaign is valid")
        })
    }

    /// The area with this identifier of the game; `None` for maps, hideouts and side rooms.
    #[must_use]
    pub fn area(&self, id: &str) -> Option<&Area> {
        self.areas
            .iter()
            .find(|area| area.id == id || area.also.iter().any(|other| other == id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_campaign_holds_together() {
        let campaign = Campaign::get();
        for act in 1..=6 {
            let towns = campaign.areas.iter().filter(|a| a.act == act && a.town);
            assert_eq!(towns.count(), 1, "act {act}");
        }
        for area in &campaign.areas {
            assert!(!area.name.is_empty() && !area.next.is_empty(), "{area:?}");
            for next in &area.next {
                assert!(campaign.area(next).is_some(), "{next}");
            }
        }
        for bonus in &campaign.bonuses {
            assert!(campaign.area(&bonus.area).is_some(), "{bonus:?}");
            assert_eq!(bonus.points == 0, !bonus.effects.is_empty(), "{bonus:?}");
        }
        let points: u32 = campaign.bonuses.iter().map(|bonus| bonus.points).sum();
        assert_eq!(points, 24);
        assert_eq!(campaign.points_words.len(), 11, "one per language");
    }

    #[test]
    fn a_place_with_two_identifiers_is_one_area() {
        let campaign = Campaign::get();
        let name = |id| campaign.area(id).map(|area| area.name.as_str());
        assert_eq!(name("G4_8a"), Some("Arastas"));
        assert_eq!(name("G4_8b"), Some("Arastas"));
        assert_eq!(name("HideoutBattleground"), None);
    }
}
