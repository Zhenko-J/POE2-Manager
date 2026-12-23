//! What the Guide tab and the panel show.

use serde::Serialize;

use crate::{
    campaign::{Area, Bonus, Campaign, Quest},
    progress::{Progress, Run},
};

/// Stops offered at once.
const STOPS: usize = 4;

/// How far the character is from an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Here,
    Visited,
    /// Before the first area read in the log: nobody knows.
    Unknown,
    Ahead,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BonusView {
    pub id: String,
    pub who: String,
    pub points: u32,
    pub effects: Vec<String>,
    pub in_town: bool,
    pub taken: bool,
    /// Area it is in, for the lists that mix them.
    pub area: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AreaView {
    pub id: String,
    pub name: String,
    pub level: u32,
    pub town: bool,
    pub waypoint: bool,
    pub optional: bool,
    pub reach: Reach,
    pub quests: Vec<Quest>,
    pub bonuses: Vec<BonusView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActView {
    pub act: u32,
    pub areas: Vec<AreaView>,
}

/// A character, for the list to choose from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunView {
    pub number: u32,
    pub first_seen: String,
    pub act: u32,
    pub taken: usize,
}

/// The whole guide of the character being played.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuideView {
    pub runs: Vec<RunView>,
    pub current: Option<u32>,
    /// `None`: a map, a hideout, or nothing read yet.
    pub here: Option<AreaView>,
    pub act: u32,
    /// Where to go next, the main way first.
    pub next: Vec<AreaView>,
    /// Bonuses of the areas already visited, still to take.
    pub left: Vec<BonusView>,
    pub unplaced: u32,
    pub acts: Vec<ActView>,
}

impl GuideView {
    #[must_use]
    pub fn new(progress: &Progress, campaign: &Campaign) -> Self {
        let nobody = Run::default();
        let run = progress.run().unwrap_or(&nobody);
        let one = Follow { run, campaign };
        let here = run.area.as_deref().and_then(|id| campaign.area(id));
        let last_act = campaign.areas.last().map_or(1, |area| area.act);
        Self {
            runs: progress
                .runs
                .iter()
                .map(|run| run_view(run, campaign))
                .collect(),
            current: progress.current,
            here: here.map(|area| one.area(area)),
            act: act_of(run, campaign),
            next: here.map_or_else(Vec::new, |here| one.next(here)),
            left: campaign
                .bonuses
                .iter()
                .filter(|bonus| run.visited.contains(&bonus.area) && !run.taken.contains(&bonus.id))
                .filter(|bonus| here.is_none_or(|here| here.id != bonus.area))
                .map(|bonus| one.bonus(bonus))
                .collect(),
            unplaced: run.unplaced,
            acts: (1..=last_act)
                .map(|act| ActView {
                    act,
                    areas: campaign
                        .areas
                        .iter()
                        .filter(|area| area.act == act)
                        .map(|area| one.area(area))
                        .collect(),
                })
                .collect(),
        }
    }
}

/// Act of the area it is in, otherwise the furthest one.
fn act_of(run: &Run, campaign: &Campaign) -> u32 {
    let act = |id: &String| campaign.area(id).map(|area| area.act);
    run.area
        .as_ref()
        .and_then(act)
        .or_else(|| run.visited.iter().filter_map(act).max())
        .unwrap_or(1)
}

fn run_view(run: &Run, campaign: &Campaign) -> RunView {
    RunView {
        number: run.number,
        first_seen: run.first_seen.clone(),
        act: act_of(run, campaign),
        taken: run.taken.len(),
    }
}

/// How far in the campaign an area is. A town is entered long before its level says.
fn rank(area: &Area) -> (u32, u32) {
    (area.act, if area.town { 0 } else { area.level })
}

struct Follow<'a> {
    run: &'a Run,
    campaign: &'a Campaign,
}

impl Follow<'_> {
    fn reach(&self, area: &Area) -> Reach {
        let from = self.campaign.area(&self.run.from).map(rank);
        if self.run.area.as_deref() == Some(&area.id) {
            Reach::Here
        } else if self.run.visited.contains(&area.id) {
            Reach::Visited
        } else if from.is_some_and(|from| rank(area) < from) {
            Reach::Unknown
        } else {
            Reach::Ahead
        }
    }

    fn bonus(&self, bonus: &Bonus) -> BonusView {
        let area = self.campaign.area(&bonus.area);
        BonusView {
            id: bonus.id.clone(),
            who: bonus.who.clone(),
            points: bonus.points,
            effects: bonus.effects.clone(),
            in_town: bonus.in_town,
            taken: self.run.taken.contains(&bonus.id),
            area: area.map(|area| area.name.clone()).unwrap_or_default(),
        }
    }

    fn area(&self, area: &Area) -> AreaView {
        AreaView {
            id: area.id.clone(),
            name: area.name.clone(),
            level: area.level,
            town: area.town,
            waypoint: area.waypoint,
            optional: area.optional,
            reach: self.reach(area),
            quests: area.quests.clone(),
            bonuses: self
                .campaign
                .bonuses
                .iter()
                .filter(|bonus| bonus.area == area.id)
                .map(|bonus| self.bonus(bonus))
                .collect(),
        }
    }

    /// The first main area not entered yet, then those `here` leads to.
    fn next(&self, here: &Area) -> Vec<AreaView> {
        let ahead = |area: &&Area| self.reach(area) == Reach::Ahead;
        let to_do = |area: &&Area| {
            let bonuses = &self.campaign.bonuses;
            !area.optional
                || !area.quests.is_empty()
                || bonuses.iter().any(|bonus| bonus.area == area.id)
        };
        let main = self
            .campaign
            .areas
            .iter()
            .filter(|area| area.act >= here.act && !area.optional && !area.town)
            .find(ahead);
        let mut stops: Vec<&Area> = main.into_iter().collect();
        for id in &here.next {
            if let Some(area) = self.campaign.area(id)
                && area.act == here.act
                && !area.town
                && ahead(&area)
                && to_do(&area)
                && stops.iter().all(|stop| stop.id != area.id)
            {
                stops.push(area);
            }
        }
        // A town leads everywhere: the nearest in level first.
        if let Some(others) = stops.get_mut(1..) {
            others.sort_by_key(|area| area.level);
        }
        stops.truncate(STOPS);
        stops.into_iter().map(|area| self.area(area)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{Entry, Event};

    fn after(areas: &[&str]) -> GuideView {
        let campaign = Campaign::get();
        let mut progress = Progress::default();
        for id in areas {
            let entry = Entry {
                at: "2026/01/02 09:00:00",
                event: Event::Area(id),
            };
            progress.follow(&entry, campaign);
        }
        GuideView::new(&progress, campaign)
    }

    fn names(areas: &[AreaView]) -> Vec<&str> {
        areas.iter().map(|area| area.name.as_str()).collect()
    }

    #[test]
    fn the_way_goes_on_and_the_side_areas_follow() {
        let view = after(&["G1_1", "G1_town", "G1_2"]);
        assert_eq!(names(&view.next), ["The Grelwood", "Mud Burrow"]);
        assert!(view.next[1].optional);
        assert_eq!(view.act, 1);
        assert!(view.left.is_empty(), "Clearfell is where the character is");

        let view = after(&["G1_1", "G1_town", "G1_2", "G1_4"]);
        assert_eq!(view.left.len(), 1);
        assert_eq!(view.left[0].who, "Beira of the Rotten Pack");
        assert_eq!(names(&view.next)[0], "The Red Vale");
    }

    #[test]
    fn what_came_before_the_log_is_not_called_missed() {
        let view = after(&["G3_town", "G3_3"]);
        let first = &view.acts[0].areas[1];
        assert_eq!(first.reach, Reach::Unknown);
        assert!(view.left.is_empty());
        assert_eq!(view.act, 3);
        let last = view.acts.last().and_then(|act| act.areas.last());
        assert_eq!(last.map(|area| area.reach), Some(Reach::Ahead));
    }

    #[test]
    fn nothing_read_yet_still_shows_the_whole_campaign() {
        let view = after(&[]);
        assert_eq!(view.acts.len(), 6);
        assert!(view.here.is_none() && view.next.is_empty() && view.runs.is_empty());
    }

    #[test]
    fn the_end_of_an_act_leads_to_the_next_one() {
        let campaign = Campaign::get();
        let act: Vec<&str> = campaign
            .areas
            .iter()
            .filter(|area| area.act == 1 && !area.town)
            .map(|area| area.id.as_str())
            .collect();
        let view = after(&act);
        assert_eq!(names(&view.next), ["Vastiri Outskirts"]);
    }
}
