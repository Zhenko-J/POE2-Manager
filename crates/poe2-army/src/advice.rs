//! What to do with an army: the chance to win, the best places, the first enemy to kill.

use serde::Serialize;

use crate::{
    Book,
    battle::{Army, Battlefield, COLUMNS, Dice, Group, Place},
    book::Enemy,
};

/// Battles fought for a chance, and to compare two placements.
const FOUGHT: u32 = 600;
const COMPARED: u32 = 40;
/// Turns of improvement of a placement.
const TURNS: usize = 12;
/// Troops tried in a placement, the strongest ones.
const MOST_TRIED: usize = 24;
/// A gain under this is noise, not advice.
const WORTH_SAYING: f64 = 0.02;
/// The model is never sure: nothing is said under 5 % or over 95 %.
const LEAST: f64 = 0.05;
const MOST: f64 = 0.95;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outlook {
    VeryLikely,
    Likely,
    Close,
    Unlikely,
    VeryUnlikely,
}

impl Outlook {
    fn of(chance: f64) -> Self {
        match chance {
            _ if chance >= 0.85 => Self::VeryLikely,
            _ if chance >= 0.62 => Self::Likely,
            _ if chance > 0.38 => Self::Close,
            _ if chance > 0.15 => Self::Unlikely,
            _ => Self::VeryUnlikely,
        }
    }
}

/// What a group is likely to lose.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Loss {
    /// Row of the player's list.
    pub group: usize,
    pub place: Place,
    /// Troops that die, on average.
    pub dead: f64,
}

/// A change between the player's placement and the one proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Swap {
    /// Row of the player's list.
    pub group: usize,
    pub from: Option<Place>,
    pub to: Option<Place>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    /// Rounded to 5 %, between 5 and 95.
    pub chance: u8,
    pub outlook: Outlook,
    /// Power of the troops placed, as the game counts it, and of the enemy.
    pub power: f64,
    pub enemy_power: f64,
    /// The placement it is about, by row of the player's list.
    pub placement: Vec<Loss>,
    /// The chance with the player's own placement, when there is one.
    pub now: Option<u8>,
    /// From the player's placement to this one; empty when theirs is as good.
    pub swaps: Vec<Swap>,
    /// Enemies whose death helps the most, best first: rows of the enemy's list and chance if
    /// the player kills them early.
    pub first: Vec<(usize, u8)>,
}

fn percent(chance: f64) -> u8 {
    let twentieths = (chance.clamp(LEAST, MOST) * 20.0).round();
    (twentieths * 5.0) as u8
}

struct Result {
    chance: f64,
    margin: f64,
    lost: [f64; 2 * COLUMNS],
}

fn estimate(own: &Army<'_>, enemy: &Army<'_>, battles: u32) -> Result {
    let field = Battlefield::new(own, enemy);
    // The same dice for every placement: two are compared, not two draws.
    let mut dice = Dice::new(20_261_223);
    let mut result = Result {
        chance: 0.0,
        margin: 0.0,
        lost: [0.0; 2 * COLUMNS],
    };
    let share = 1.0 / f64::from(battles);
    for _ in 0..battles {
        let end = field.fight(&mut dice);
        result.chance += share * f64::from(u8::from(end.won));
        result.margin += share * end.margin;
        for (sum, lost) in result.lost.iter_mut().zip(end.lost) {
            *sum += share * lost;
        }
    }
    result
}

/// Which row of the player's list is at each place.
type Seats = [Option<usize>; 2 * COLUMNS];

fn seated<'a>(seats: &Seats, own: &[Group<'a>]) -> Army<'a> {
    seats.map(|seat| seat.and_then(|row| own.get(row).copied()))
}

/// Contact in front, the others behind, the strongest first; then every exchange of two places,
/// or with the reserve, is tried until none helps.
fn best_seats(own: &[Group<'_>], enemy: &Army<'_>, places: usize, start: Option<Seats>) -> Seats {
    let score = |seats: &Seats| estimate(&seated(seats, own), enemy, COMPARED).margin;
    let mut rows: Vec<usize> = (0..own.len()).filter(|row| own[*row].count > 0).collect();
    rows.sort_by(|a, b| own[*b].power().total_cmp(&own[*a].power()));
    let mut seats = start.unwrap_or_else(|| {
        let mut seats: Seats = [None; 2 * COLUMNS];
        for row in rows.iter().copied().take(places) {
            let front = own[row].troop.is("Melee");
            let near = |index: &usize| (*index < COLUMNS) == front;
            let free = |index: &usize| seats[*index].is_none();
            let seat = (0..seats.len())
                .filter(near)
                .find(free)
                .or_else(|| (0..seats.len()).find(free));
            if let Some(seat) = seat {
                seats[seat] = Some(row);
            }
        }
        seats
    });
    let mut best = score(&seats);
    for _ in 0..TURNS {
        let mut found: Option<(f64, Seats)> = None;
        let mut consider = |tried: Seats| {
            let score = score(&tried);
            if score > found.as_ref().map_or(best + 0.002, |(best, _)| *best) {
                found = Some((score, tried));
            }
        };
        for one in 0..seats.len() {
            for other in one + 1..seats.len() {
                if seats[one] != seats[other] {
                    let mut tried = seats;
                    tried.swap(one, other);
                    consider(tried);
                }
            }
        }
        // The weakest of a long reserve would only take time.
        let strongest = rows.iter().copied().take(MOST_TRIED);
        for row in strongest.filter(|row| !seats.contains(&Some(*row))) {
            for seat in 0..seats.len() {
                let full = seats.iter().flatten().count() >= places;
                if seats[seat].is_some() || !full {
                    let mut tried = seats;
                    tried[seat] = Some(row);
                    consider(tried);
                }
            }
        }
        match found {
            Some((score, tried)) => (best, seats) = (score, tried),
            None => break,
        }
    }
    seats
}

/// What to expect of a battle, and how to do better.
///
/// `own` is every troop the player has; `placed` gives, by row, where they are now (`None`: in
/// reserve). `places` is 8, or 7 when a siege weapon takes one. `None` when either side is empty.
#[must_use]
pub fn advise(
    book: &Book,
    own: &[Group<'_>],
    placed: &[Option<Place>],
    enemies: &[Enemy],
    places: usize,
) -> Option<Advice> {
    let mut enemy: Army<'_> = [None; 2 * COLUMNS];
    let mut rows: Seats = [None; 2 * COLUMNS];
    for (row, one) in enemies.iter().enumerate().filter(|(_, one)| one.count > 0) {
        let wanted = Place {
            back: one.back,
            column: one.column,
        };
        // Two groups at the same place: the next free one, the same row first.
        let seat = std::iter::once(wanted.index())
            .chain((0..COLUMNS).map(|column| {
                Place {
                    back: one.back,
                    column,
                }
                .index()
            }))
            .chain(0..2 * COLUMNS)
            .find(|index| enemy[*index].is_none())?;
        enemy[seat] = Some(Group {
            troop: book.troop(&one.troop)?,
            count: one.count,
            rank: crate::Rank::Regular,
        });
        rows[seat] = Some(row);
    }
    if enemy.iter().all(Option::is_none) || own.iter().all(|one| one.count == 0) {
        return None;
    }

    let mut current: Seats = [None; 2 * COLUMNS];
    for (row, place) in placed.iter().enumerate().take(own.len()) {
        if let Some(place) = place
            && own[row].count > 0
            && current[place.index()].is_none()
        {
            current[place.index()] = Some(row);
        }
    }
    let current = current.iter().any(Option::is_some).then_some(current);
    let now = current.map(|seats| estimate(&seated(&seats, own), &enemy, FOUGHT));

    let mut seats = best_seats(own, &enemy, places, None);
    if let Some(start) = current {
        let from_theirs = best_seats(own, &enemy, places, Some(start));
        let score = |seats: &Seats| estimate(&seated(seats, own), &enemy, COMPARED).margin;
        // As good: the fewest changes.
        if score(&from_theirs) + WORTH_SAYING >= score(&seats) {
            seats = from_theirs;
        }
    }
    let mut best = estimate(&seated(&seats, own), &enemy, FOUGHT);
    let mut swaps = Vec::new();
    if let (Some(start), Some(now)) = (current, now.as_ref()) {
        if best.margin < now.margin + WORTH_SAYING {
            seats = start;
            best = estimate(&seated(&seats, own), &enemy, FOUGHT);
        }
        let place_of = |seats: &Seats, row: usize| {
            seats
                .iter()
                .position(|seat| *seat == Some(row))
                .map(Place::of)
        };
        swaps = (0..own.len())
            .map(|group| Swap {
                group,
                from: place_of(&start, group),
                to: place_of(&seats, group),
            })
            .filter(|swap| swap.from != swap.to)
            .collect();
    }

    let army = seated(&seats, own);
    let mut first: Vec<(usize, f64, f64)> = (0..enemy.len())
        .filter_map(|seat| {
            let row = rows[seat]?;
            let mut without = enemy;
            without[seat] = None;
            if without.iter().all(Option::is_none) {
                return None;
            }
            let then = estimate(&army, &without, FOUGHT / 3);
            Some((row, then.margin - best.margin, then.chance))
        })
        .filter(|(_, gain, _)| *gain > WORTH_SAYING)
        .collect();
    first.sort_by(|a, b| b.1.total_cmp(&a.1));

    let power = |army: &Army<'_>| army.iter().flatten().map(Group::power).sum::<f64>();
    Some(Advice {
        chance: percent(best.chance),
        outlook: Outlook::of(best.chance),
        power: power(&army),
        enemy_power: power(&enemy),
        placement: seats
            .iter()
            .enumerate()
            .filter_map(|(seat, row)| {
                let group = (*row)?;
                Some(Loss {
                    group,
                    place: Place::of(seat),
                    dead: best.lost[seat] * f64::from(own[group].count),
                })
            })
            .collect(),
        now: now.map(|one| percent(one.chance)),
        swaps,
        first: first
            .into_iter()
            .take(3)
            .map(|(row, _, chance)| (row, percent(chance)))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rank;

    fn own(groups: &[(&str, u32)]) -> Vec<Group<'static>> {
        groups
            .iter()
            .map(|(name, count)| Group {
                troop: Book::get().troop(name).expect("a troop of the game"),
                count: *count,
                rank: Rank::Regular,
            })
            .collect()
    }

    fn village() -> &'static [Enemy] {
        &Book::get()
            .battle("Threatened Village")
            .expect("known")
            .enemies
    }

    #[test]
    fn a_strong_army_is_likely_to_win_and_a_weak_one_is_not() {
        let book = Book::get();
        let strong = own(&[("Ezomyte Soldier", 60), ("Ezomyte Sharpshooter", 40)]);
        let advice = advise(book, &strong, &[], village(), 8).expect("both sides fight");
        assert_eq!((advice.chance, advice.outlook), (95, Outlook::VeryLikely));
        let weak = own(&[("Ezomyte Soldier", 10)]);
        let advice = advise(book, &weak, &[], village(), 8).expect("both sides fight");
        assert_eq!((advice.chance, advice.outlook), (5, Outlook::VeryUnlikely));
        assert_eq!((advice.power, advice.enemy_power), (40.0, 234.0));
    }

    #[test]
    fn a_bad_placement_is_improved_and_a_good_one_is_kept() {
        let book = Book::get();
        let mine = own(&[("Ezomyte Soldier", 25), ("Ezomyte Sharpshooter", 25)]);
        let at = |back, column| Some(Place { back, column });
        // Archers in front of the shields.
        let bad = advise(book, &mine, &[at(true, 0), at(false, 0)], village(), 8).expect("fight");
        assert!(!bad.swaps.is_empty());
        assert!(bad.now.expect("they are placed") <= bad.chance);
        let mut places = vec![None; mine.len()];
        for loss in &bad.placement {
            places[loss.group] = Some(loss.place);
        }
        let good = advise(book, &mine, &places, village(), 8).expect("fight");
        assert_eq!(good.swaps, []);
        assert_eq!(good.now, Some(good.chance));
    }

    #[test]
    fn a_siege_leaves_seven_places_and_the_rest_in_reserve() {
        let mine: Vec<_> = own(&[("Karui Warrior", 10); 10]);
        let advice = advise(Book::get(), &mine, &[], village(), 7).expect("fight");
        assert_eq!(advice.placement.len(), 7);
    }

    #[test]
    fn an_empty_side_gives_no_advice() {
        let book = Book::get();
        assert_eq!(
            advise(book, &own(&[("Karui Warrior", 0)]), &[], village(), 8),
            None
        );
        assert_eq!(
            advise(book, &own(&[("Karui Warrior", 5)]), &[], &[], 8),
            None
        );
    }
}
