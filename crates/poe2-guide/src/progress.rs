//! What is remembered of each character: areas entered and bonuses taken. No name.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    campaign::{Bonus, Campaign},
    log::{Entry, Event},
};

/// Characters remembered: the oldest one leaves.
const MAX_RUNS: usize = 20;
/// Points each book of the campaign gives; the other messages about points are not about one.
const BOOK_POINTS: u32 = 2;

/// Every character followed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub runs: Vec<Run>,
    /// Number of the one being played.
    pub current: Option<u32>,
    /// A login was read, and no area since.
    just_logged: bool,
}

/// One character's campaign.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    pub number: u32,
    /// Date and time of its first and last lines, as the game writes them.
    pub first_seen: String,
    pub last_seen: String,
    /// Where it was first seen: what comes before is not known.
    pub from: String,
    /// The area it is in; `None` in a map or a hideout.
    pub area: Option<String>,
    pub visited: BTreeSet<String>,
    /// Bonuses taken.
    pub taken: BTreeSet<String>,
    /// Books read that could be several bonuses: the player says which.
    pub unplaced: u32,
}

impl Progress {
    /// Follows one line of the log; `false`: nothing changed.
    pub fn follow(&mut self, entry: &Entry<'_>, campaign: &Campaign) -> bool {
        match entry.event {
            Event::Login => {
                self.just_logged = true;
                false
            }
            Event::Area(id) => self.enter(id, entry.at, campaign),
            Event::System(said) => self.receive(said, campaign),
        }
    }

    /// The character being played.
    #[must_use]
    pub fn run(&self) -> Option<&Run> {
        self.runs
            .iter()
            .find(|run| Some(run.number) == self.current)
    }

    fn run_mut(&mut self) -> Option<&mut Run> {
        let current = self.current;
        self.runs.iter_mut().find(|run| Some(run.number) == current)
    }

    /// Chooses the character being played; `false`: there is no such one.
    pub fn choose(&mut self, number: u32) -> bool {
        let known = self.runs.iter().any(|run| run.number == number);
        if known {
            self.current = Some(number);
        }
        known
    }

    /// Another log is read from now on: the character it was last about, or none when it was
    /// never read. The next area can then be another character's. `false`: nothing changed.
    pub fn go_back_to(&mut self, run: Option<u32>) -> bool {
        self.just_logged = true;
        let known = run.filter(|number| self.runs.iter().any(|run| run.number == *number));
        let changed = self.current != known;
        self.current = known;
        changed
    }

    /// Forgets a character.
    pub fn forget(&mut self, number: u32) {
        self.runs.retain(|run| run.number != number);
        if self.current == Some(number) {
            let last = self
                .runs
                .iter()
                .max_by(|a, b| a.last_seen.cmp(&b.last_seen));
            self.current = last.map(|run| run.number);
        }
    }

    /// Ticks or unticks a bonus of the character being played.
    pub fn tick(&mut self, bonus: &str, taken: bool, campaign: &Campaign) {
        let Some(known) = campaign.bonuses.iter().find(|one| one.id == bonus) else {
            return;
        };
        if let Some(run) = self.run_mut() {
            if !taken {
                run.taken.remove(bonus);
            } else if run.taken.insert(bonus.to_owned()) && known.points > 0 {
                run.unplaced = run.unplaced.saturating_sub(1);
            }
        }
    }

    fn enter(&mut self, id: &str, at: &str, campaign: &Campaign) -> bool {
        let logged = std::mem::take(&mut self.just_logged);
        let Some(area) = campaign.area(id) else {
            // A map or a hideout: the character stays, its place in the campaign is not shown.
            return self.run_mut().is_some_and(|run| run.area.take().is_some());
        };
        let first = campaign.areas.iter().find(|one| !one.town);
        let is_first = first.is_some_and(|first| first.id == area.id);
        let beyond = |run: &Run| run.visited.iter().any(|one| *one != area.id);
        let current = self.run();
        let known_by_current = current.is_some_and(|run| run.visited.contains(&area.id));
        let chosen = if is_first && (current.is_none() || (logged && current.is_some_and(&beyond)))
        {
            // The campaign starts again. Without a login it is the same character going back there.
            None
        } else if logged && !known_by_current {
            // The latest other character that has been here, otherwise the same one going on.
            let been_here = self
                .runs
                .iter()
                .filter(|run| run.visited.contains(&area.id));
            been_here
                .max_by(|a, b| a.last_seen.cmp(&b.last_seen))
                .or(current)
                .map(|run| run.number)
        } else {
            self.current
        };
        match chosen {
            Some(number) => self.current = Some(number),
            None => self.start(&area.id, at),
        }
        if let Some(run) = self.run_mut() {
            run.visited.insert(area.id.clone());
            run.area = Some(area.id.clone());
            at.clone_into(&mut run.last_seen);
        }
        true
    }

    fn start(&mut self, area: &str, at: &str) {
        if self.runs.len() >= MAX_RUNS {
            let oldest = self
                .runs
                .iter()
                .min_by(|a, b| a.last_seen.cmp(&b.last_seen));
            if let Some(number) = oldest.map(|run| run.number) {
                self.runs.retain(|run| run.number != number);
            }
        }
        let number = self.runs.iter().map(|run| run.number).max().unwrap_or(0) + 1;
        self.runs.push(Run {
            number,
            first_seen: at.to_owned(),
            from: area.to_owned(),
            ..Run::default()
        });
        self.current = Some(number);
    }

    fn receive(&mut self, said: &str, campaign: &Campaign) -> bool {
        // Most messages of the game have no number: nothing more to do for them.
        if !said.bytes().any(|byte| byte.is_ascii_digit()) {
            return false;
        }
        let Some(run) = self.run_mut() else {
            return false;
        };
        let said = plain(said);
        let points = campaign
            .points_words
            .iter()
            .any(|words| said.contains(&words.to_lowercase()));
        if points && number_in(&said) != Some(BOOK_POINTS) {
            return false;
        }
        let gives = |bonus: &&Bonus| {
            if points {
                return bonus.points > 0;
            }
            let mut texts = bonus.effects.iter().chain(&bonus.wordings);
            texts.any(|text| holds(&said, &plain(text)))
        };
        let open: Vec<&Bonus> = campaign
            .bonuses
            .iter()
            .filter(|bonus| !run.taken.contains(&bonus.id))
            .filter(gives)
            .collect();
        let here = run.area.as_deref().and_then(|id| campaign.area(id));
        let is_here = |bonus: &&&Bonus| {
            here.is_some_and(|here| {
                let turned_in = here.town
                    && bonus.in_town
                    && campaign
                        .area(&bonus.area)
                        .is_some_and(|area| area.act == here.act);
                bonus.area == here.id || turned_in && run.visited.contains(&bonus.area)
            })
        };
        let been = |bonus: &&&Bonus| run.visited.contains(&bonus.area);
        let places: [Vec<&&Bonus>; 3] = [
            open.iter().filter(is_here).collect(),
            open.iter().filter(been).collect(),
            open.iter().collect(),
        ];
        // The nearest place that leaves no doubt.
        let sure = places
            .iter()
            .find(|found| !found.is_empty())
            .filter(|found| found.len() == 1);
        if let Some(bonus) = sure.and_then(|found| found.first()) {
            run.taken.insert(bonus.id.clone());
            return true;
        }
        if points && !open.is_empty() {
            run.unplaced += 1;
            return true;
        }
        false
    }
}

/// In small letters, with what `[Tag|shown]` and `[Tag]` show.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, end)) = after.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push_str(inside.rsplit('|').next().unwrap_or(inside));
        rest = end;
    }
    out.push_str(rest);
    out.to_lowercase()
}

/// Whether `text` holds `part`, and not as the end of a longer number ("15%" for "5%").
fn holds(text: &str, part: &str) -> bool {
    text.match_indices(part).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(|before| before.is_ascii_digit() || before == '.')
    })
}

fn number_in(text: &str) -> Option<u32> {
    text.split(|letter: char| !letter.is_ascii_digit())
        .find(|part| !part.is_empty())?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn follow(progress: &mut Progress, events: &[Event<'_>]) {
        let campaign = Campaign::get();
        for event in events {
            let at = format!("2026/01/02 09:00:{:02}", progress.runs.len());
            let entry = Entry {
                at: &at,
                event: event.clone(),
            };
            progress.follow(&entry, campaign);
        }
    }

    fn taken(progress: &Progress) -> Vec<&str> {
        let run = progress.run().expect("a character");
        run.taken.iter().map(String::as_str).collect()
    }

    const POINTS: Event<'_> = Event::System("You have received 2 Weapon Set Passive Skill Points.");

    #[test]
    fn a_message_ticks_the_bonus_of_the_area() {
        let mut progress = Progress::default();
        follow(
            &mut progress,
            &[
                Event::Area("G1_1"),
                Event::Area("G1_2"),
                Event::System("Hero (Witch) is now level 2"),
                Event::System("You have received 2 Passive Skill Points."),
                Event::System("Hero has received +10% to [Resistances|Cold Resistance]."),
                Event::Area("G1_11"),
                POINTS,
                Event::Area("G1_12"),
                Event::System("Hero a reçu +30 d'[Spirit|Esprit]."),
            ],
        );
        assert_eq!(
            taken(&progress),
            [
                "CroneDropUsed",
                "CrowbellSkillBookUsed",
                "SpiritDraught1Used"
            ]
        );
    }

    #[test]
    fn a_reward_taken_in_town_is_the_one_of_the_area_visited() {
        let mut progress = Progress::default();
        follow(
            &mut progress,
            &[Event::Area("G1_13_1"), Event::Area("G1_town"), POINTS],
        );
        assert_eq!(taken(&progress), ["UnaSkillBookUsed"]);
    }

    #[test]
    fn a_doubt_is_left_to_the_player() {
        let campaign = Campaign::get();
        let mut progress = Progress::default();
        follow(
            &mut progress,
            &[
                Event::Area("G1_11"),
                Event::Area("G2_4_1"),
                Event::Area("G2_5_1"),
                POINTS,
            ],
        );
        assert!(taken(&progress).is_empty());
        assert_eq!(progress.run().map(|run| run.unplaced), Some(1));
        progress.tick("CrowbellSkillBookUsed", true, campaign);
        progress.tick("not a bonus", true, campaign);
        assert_eq!(taken(&progress), ["CrowbellSkillBookUsed"]);
        assert_eq!(progress.run().map(|run| run.unplaced), Some(0));
        progress.tick("CrowbellSkillBookUsed", false, campaign);
        assert!(taken(&progress).is_empty());
    }

    #[test]
    fn a_new_campaign_is_another_character_and_a_login_finds_the_old_one() {
        let mut progress = Progress::default();
        follow(
            &mut progress,
            &[
                Event::Area("G1_1"),
                Event::Area("G1_town"),
                Event::Area("G3_1"),
                Event::Area("G1_1"),
            ],
        );
        assert_eq!(progress.runs.len(), 1, "it only went back there");
        follow(
            &mut progress,
            &[Event::Login, Event::Area("G1_1"), Event::Area("G1_town")],
        );
        assert_eq!(progress.runs.len(), 2);
        assert_eq!(progress.current, Some(2));

        follow(&mut progress, &[Event::Login, Event::Area("G3_1")]);
        assert_eq!(progress.current, Some(1), "only the first one was there");
        follow(&mut progress, &[Event::Login, Event::Area("G3_3")]);
        assert_eq!(progress.current, Some(1), "nobody was there: it goes on");

        follow(&mut progress, &[Event::Area("MapHideout")]);
        assert_eq!(progress.run().and_then(|run| run.area.clone()), None);
        assert!(progress.choose(2) && !progress.choose(9));
        progress.forget(2);
        assert_eq!(progress.current, Some(1));
    }

    #[test]
    fn a_number_is_read_whole() {
        assert!(holds(
            "x received 5% increased maximum life.",
            "5% increased maximum life"
        ));
        assert!(!holds(
            "x received 15% increased maximum life.",
            "5% increased maximum life"
        ));
        assert_eq!(plain("a [B] [C|D e] f"), "a b d e f");
        assert_eq!(plain("a [b"), "a [b");
    }
}
