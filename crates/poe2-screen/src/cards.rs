//! The cards of the army of Conquerors: a portrait, and how many troops there are.
//!
//! The mission shows larger cards than the battlefield, so both sizes are tried.

use crate::{
    find::{Finder, Known},
    number::{Written, read_card_count},
    picture::Picture,
};

/// Heights of a card, as shares of the screen's: on the battlefield and on the mission.
const HEIGHTS: [(View, f32); 2] = [(View::Battlefield, 0.1185), (View::Mission, 0.1475)];
/// Cases its middle square is compared with: more pixels than one item.
const CASES: u8 = 2;
/// Alikeness from which a portrait is recognised, and how far ahead of the next one.
const SURE: (f32, f32) = (0.78, 0.10);

/// Which page of the game shows the cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The player's troops, before a battle.
    Battlefield,
    /// The enemies of a mission.
    Mission,
}

/// A card of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    /// The number given to [`Cards::new`] with the portrait.
    pub id: usize,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub alike: f32,
    pub count: Written,
}

/// The portraits, ready for any screen.
pub struct Cards {
    finder: Finder,
    /// Width of a portrait for a height of 1.
    ratio: f32,
}

impl Cards {
    /// Prepares the portraits, all of the same shape and wider than high.
    #[must_use]
    pub fn new(portraits: &[(usize, Picture)]) -> Self {
        let known: Vec<Known> = portraits
            .iter()
            .map(|(id, picture)| Known {
                id: *id,
                cases: (CASES, CASES),
                picture: middle(picture),
            })
            .collect();
        let ratio = portraits
            .first()
            .map_or(1.0, |(_, one)| one.width as f32 / one.height.max(1) as f32);
        Self {
            finder: Finder::with_hidden(&known, is_written_on),
            ratio,
        }
    }

    /// Every card on the screen, column by column, and the page they are on.
    #[must_use]
    pub fn find(&self, screen: &Picture) -> (View, Vec<Card>) {
        let case = Finder::case(screen.height);
        let mut best: (View, Vec<Card>) = (View::Mission, Vec::new());
        let mut total = 0.0;
        // The cards of one screen have one size: the one that recognises them best.
        for (view, height) in HEIGHTS {
            let high = height * screen.height as f32;
            let found: Vec<Card> = self
                .finder
                .find(screen, high / f32::from(CASES) / case)
                .into_iter()
                .filter(|one| one.alike >= SURE.0 && one.ahead >= SURE.1)
                .map(|one| {
                    let width = one.height * self.ratio;
                    let left = one.left - (width - one.width) / 2.0;
                    Card {
                        id: one.id,
                        left,
                        top: one.top,
                        width,
                        height: one.height,
                        alike: one.alike,
                        count: Written::Nothing,
                    }
                })
                .collect();
            let sum: f32 = found.iter().map(|one| one.alike - SURE.0 / 2.0).sum();
            if sum > total {
                (best, total) = ((view, found), sum);
            }
        }
        let (view, mut best) = best;
        for card in &mut best {
            card.count = read_card_count(screen, (card.left, card.top, card.width, card.height));
        }
        // Every card has a number: what has none is something else.
        best.retain(|card| card.count != Written::Nothing);
        let half = best.first().map_or(1.0, |one| one.width / 2.0);
        best.sort_by(|a, b| {
            let column = |one: &Card| (one.left / half).round();
            if (a.left - b.left).abs() < half {
                a.top.total_cmp(&b.top)
            } else {
                column(a).total_cmp(&column(b))
            }
        });
        (view, best)
    }
}

/// Where the game writes the number, and the tick of a troop already placed.
fn is_written_on(across: f32, down: f32) -> bool {
    let number = (1.35..1.85).contains(&down) && (0.5..1.5).contains(&across);
    let tick = down < 0.6 && across > 1.35;
    number || tick
}

/// The middle square of a portrait.
fn middle(picture: &Picture) -> Picture {
    let side = picture.width.min(picture.height);
    let left = (picture.width - side) / 2;
    Picture {
        width: side,
        height: side,
        rgba: picture
            .rgba
            .chunks_exact(picture.width * 4)
            .take(side)
            .flat_map(|row| row[left * 4..(left + side) * 4].iter().copied())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::write;

    /// A portrait of its own for each `seed`, of the shape of the game's.
    fn portrait(seed: usize) -> Picture {
        let (width, height) = (139, 119);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let (across, down) = (x as f32 / 20.0, y as f32 / 20.0);
                let wave = |step: usize| {
                    let turn = (seed * 7 + step * 3) as f32;
                    ((across * (1.0 + turn % 3.0) + down * (1.0 + turn % 5.0) + turn).sin() * 40.0
                        + 45.0) as u8
                };
                rgba.extend([wave(1), wave(2), wave(3), 255]);
            }
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    /// The card of `seed` at `(left, top)`, `high` pixels high, with its number.
    fn put(
        screen: &mut Picture,
        seed: usize,
        (left, top): (usize, usize),
        high: usize,
        text: &str,
    ) {
        let picture = portrait(seed);
        let scale = picture.height as f32 / high as f32;
        let wide = (picture.width as f32 / scale) as usize;
        for y in 0..high {
            for x in 0..wide {
                let from = |at: usize| (at as f32 * scale) as usize;
                let at = ((top + y) * screen.width + left + x) * 4;
                let pixel = (from(y) * picture.width + from(x)) * 4;
                screen.rgba[at..at + 4].copy_from_slice(&picture.rgba[pixel..pixel + 4]);
            }
        }
        write(screen, (left + wide / 2 - 14, top + high * 7 / 10), text);
    }

    fn cards() -> Cards {
        Cards::new(&(0..8).map(|id| (id, portrait(id))).collect::<Vec<_>>())
    }

    fn dark(width: usize, height: usize) -> Picture {
        Picture {
            width,
            height,
            rgba: [18, 16, 14, 255].repeat(width * height),
        }
    }

    #[test]
    fn a_mission_gives_its_enemies_column_by_column() {
        let mut screen = dark(900, 664);
        put(&mut screen, 2, (300, 200), 98, "18");
        put(&mut screen, 5, (300, 330), 98, "12");
        put(&mut screen, 7, (450, 330), 98, "35");

        let (view, found) = cards().find(&screen);

        let read: Vec<_> = found.iter().map(|card| (card.id, card.count)).collect();
        assert_eq!(view, View::Mission);
        assert_eq!(
            read,
            [
                (2, Written::Count(18)),
                (5, Written::Count(12)),
                (7, Written::Count(35))
            ]
        );
    }

    #[test]
    fn smaller_cards_are_those_of_the_battlefield() {
        let mut screen = dark(1200, 827);
        put(&mut screen, 1, (60, 700), 98, "152");
        put(&mut screen, 4, (200, 700), 98, "20");

        let (view, found) = cards().find(&screen);

        let ids: Vec<_> = found.iter().map(|card| card.id).collect();
        assert_eq!((view, ids), (View::Battlefield, vec![1, 4]));
    }

    #[test]
    fn a_portrait_without_a_number_is_not_a_card() {
        let mut screen = dark(900, 664);
        put(&mut screen, 3, (300, 200), 98, "");

        assert_eq!(cards().find(&screen).1, []);
        assert_eq!(cards().find(&dark(900, 664)).1, []);
    }
}
