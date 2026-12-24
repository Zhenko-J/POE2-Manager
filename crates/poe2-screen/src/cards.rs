//! The cards of the army of Conquerors: a portrait, how many troops there are, and whose they are.
//!
//! A part of the game's window is enough: what is around the cursor (ADR-0019). The same portraits
//! are drawn at three sizes, and a larger one opens beside the troop that is hovered: the sheet.
//! All sizes follow the height of the window; they were measured on public screenshots.

use crate::{
    card_number::{Place, read_number},
    find::{Finder, Known},
    number::Written,
    picture::Picture,
};

/// Height of a portrait, as a share of the window's: in the bar of the world map, on a mission of
/// the Atlas, and on the battlefield, the army page and the missions of the campaign.
const HEIGHTS: [f32; 3] = [0.0555, 0.0597, 0.0745];
/// Height of the portrait of the sheet.
const SHEET_HEIGHT: f32 = 0.2097;
/// Under this share of the window's height, the game only shows the player's own troops.
const OWN_BAR: f32 = 0.83;
/// How red the line around a card is from which it is an enemy's, and up to which it is the
/// player's: over 0.23 around the enemies of public screenshots, under 0.12 around the others.
const RED: f32 = 0.20;
const NOT_RED: f32 = 0.15;
/// Where the number is written.
const ON_CARD: Place = Place {
    middle: 0.838,
    high: [102.0, 118.0],
};
const ON_SHEET: Place = Place {
    middle: 0.944,
    high: [190.0, 175.0],
};
/// Cases the middle square of a portrait is compared with: more pixels than one item.
const CASES: u8 = 3;
/// Alikeness from which a portrait may be there, and how far ahead of the next one, for the
/// search; then from which it is, once compared whole.
const LIKELY: (f32, f32) = (0.74, 0.10);
const SURE: f32 = 0.80;
/// Two finds closer than this share of a card are the same card, seen at two sizes.
const SAME_PLACE: f32 = 0.5;

/// Whose troops a card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The player's.
    Own,
    Enemy,
}

/// A part of the game's window.
#[derive(Debug, Clone)]
pub struct Part {
    pub picture: Picture,
    /// Where it starts in the window, in pixels.
    pub left: f32,
    pub top: f32,
    /// Height of the whole window.
    pub window: usize,
}

impl Part {
    /// What is at most `reach` pixels from `middle`, a point of the window. `None`: nothing of it
    /// is on this part.
    #[must_use]
    pub fn around(&self, middle: (f32, f32), reach: (f32, f32)) -> Option<Self> {
        let span = |middle: f32, reach: f32, start: f32, length: usize| {
            let from = (middle - reach - start).max(0.0) as usize;
            let to = ((middle + reach - start).max(0.0) as usize).min(length);
            (from < to).then_some((from, to))
        };
        let (left, right) = span(middle.0, reach.0, self.left, self.picture.width)?;
        let (top, bottom) = span(middle.1, reach.1, self.top, self.picture.height)?;
        let rgba = self
            .picture
            .rgba
            .chunks_exact(self.picture.width * 4)
            .take(bottom)
            .skip(top)
            .flat_map(|row| &row[left * 4..right * 4])
            .copied()
            .collect();
        Some(Self {
            picture: Picture {
                width: right - left,
                height: bottom - top,
                rgba,
            },
            left: self.left + left as f32,
            top: self.top + top as f32,
            window: self.window,
        })
    }
}

/// A card of the screen, or a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    /// The number given to [`Cards::new`] with the portrait.
    pub id: usize,
    /// Place of the portrait in the window, in pixels.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub alike: f32,
    pub count: Written,
    /// `None`: it cannot be said, as for a sheet.
    pub side: Option<Side>,
    /// Chevrons of its rank: 0, 1 or 2. `None`: it cannot be said.
    pub chevrons: Option<u8>,
}

impl Card {
    /// Whether the point of the window is on the card.
    #[must_use]
    pub fn holds(&self, (x, y): (f32, f32)) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.top + self.height).contains(&y)
    }
}

/// Pictures of the same shape, ready for any screen.
struct Gallery {
    finder: Finder,
    whole: Vec<(usize, Whole)>,
    /// Width of a picture for a height of 1.
    ratio: f32,
}

impl Gallery {
    /// `written` and `hidden` say what the game draws on, for the search, then for the comparison
    /// of the whole picture. The search is rough: it cannot spare as much.
    fn new(
        pictures: &[(usize, Picture)],
        written: fn(f32, f32) -> bool,
        hidden: fn(f32, f32) -> bool,
    ) -> Self {
        let known: Vec<Known> = pictures
            .iter()
            .map(|(id, picture)| Known {
                id: *id,
                cases: (CASES, CASES),
                picture: middle(picture),
            })
            .collect();
        let ratio = pictures
            .first()
            .map_or(1.0, |(_, one)| one.width as f32 / one.height.max(1) as f32);
        Self {
            finder: Finder::with_hidden(&known, |across, down| {
                let halves = 2.0 / f32::from(CASES);
                written(across * halves, down * halves)
            }),
            whole: pictures
                .iter()
                .map(|(id, picture)| (*id, Whole::new(picture, hidden)))
                .collect(),
            ratio,
        }
    }

    /// Every picture whole on `part`, drawn at one of these heights, in pixels of the part.
    fn find(&self, part: &Picture, heights: impl Iterator<Item = f32>) -> Vec<Card> {
        let case = Finder::case(part.height);
        let mut cards: Vec<Card> = Vec::new();
        for high in heights {
            let side = high * self.ratio.min(1.0);
            let found = self.finder.find(part, side / f32::from(CASES) / case);
            for one in found {
                if one.alike < LIKELY.0 || one.ahead < LIKELY.1 {
                    continue;
                }
                let width = high * self.ratio;
                let card = Card {
                    id: one.id,
                    left: one.left - (width - one.width) / 2.0,
                    top: one.top,
                    width,
                    height: high,
                    alike: one.alike,
                    count: Written::Nothing,
                    side: None,
                    chevrons: None,
                };
                let same = cards.iter_mut().find(|other| {
                    (other.left - card.left).abs() < SAME_PLACE * width
                        && (other.top - card.top).abs() < SAME_PLACE * high
                });
                match same {
                    // The size that recognises it best is its own.
                    Some(other) if other.alike < card.alike => *other = card,
                    Some(_) => {}
                    None => cards.push(card),
                }
            }
        }
        cards.retain_mut(|card| {
            let known = self.whole.iter().find(|(id, _)| *id == card.id);
            known.is_some_and(|(_, whole)| {
                whole.settle(part, card);
                card.alike >= SURE
            })
        });
        cards
    }
}

/// The portraits, ready for any screen.
pub struct Cards {
    cards: Gallery,
    sheets: Option<Gallery>,
    corners: Vec<(usize, Corner)>,
}

impl Cards {
    /// Prepares the portraits, all of the same shape and wider than high.
    #[must_use]
    pub fn new(portraits: &[(usize, Picture)]) -> Self {
        Self {
            cards: Gallery::new(portraits, is_written_on, |across, down| {
                is_written_on(across, down) || is_mark(across, down)
            }),
            sheets: None,
            corners: Vec::new(),
        }
    }

    /// Adds the portraits of the sheets, higher than wide, with the same numbers.
    #[must_use]
    pub fn with_sheets(mut self, portraits: &[(usize, Picture)]) -> Self {
        self.sheets =
            (!portraits.is_empty()).then(|| Gallery::new(portraits, is_corner, is_corner));
        self
    }

    /// Adds the marks of the two ranks, which the game draws over the corner of `portraits`.
    #[must_use]
    pub fn with_ranks(mut self, portraits: &[(usize, Picture)], marks: &[Picture; 2]) -> Self {
        self.corners = portraits
            .iter()
            .map(|(id, picture)| (*id, Corner::new(picture, marks)))
            .collect();
        self
    }

    /// How far from the cursor to look so that the card under it is seen whole, whatever its
    /// size: pixels across and down, in a window this high.
    #[must_use]
    pub fn reach(&self, window: usize) -> (f32, f32) {
        /// The line around the card, and what the search needs beyond it.
        const ROOM: f32 = 1.12;
        let high = HEIGHTS.into_iter().fold(0.0, f32::max) * window as f32 * ROOM;
        (high * self.cards.ratio, high)
    }

    /// How far from the cursor the portrait of a sheet can go.
    #[must_use]
    pub fn sheet_reach(window: usize) -> (f32, f32) {
        (0.37 * window as f32, 0.29 * window as f32)
    }

    /// Every card that is whole on `part`, from left to right. One whose number is
    /// [`Written::Nothing`] is a siege weapon, or a card being dragged.
    #[must_use]
    pub fn find(&self, part: &Part) -> Vec<Card> {
        let screen = &part.picture;
        let window = part.window as f32;
        let mut cards = self
            .cards
            .find(screen, HEIGHTS.into_iter().map(|share| share * window));
        // No page shows both sides, apart from the bar at the bottom: the cards of a page answer
        // together, so that one under a sheet is not taken for the other side's.
        let in_bar = |card: &Card| part.top + card.top > OWN_BAR * window;
        let page = cards.iter().filter(|card| !in_bar(card));
        let page = median(page.filter_map(|card| redness(screen, card)).collect());
        let page = page.and_then(|red| match red {
            red if red >= RED => Some(Side::Enemy),
            red if red <= NOT_RED => Some(Side::Own),
            _ => None,
        });
        for card in &mut cards {
            let place = (card.left, card.top, card.width, card.height);
            card.count = read_number(screen, place, &ON_CARD);
            card.side = if in_bar(card) { Some(Side::Own) } else { page };
            let corner = self.corners.iter().find(|(id, _)| *id == card.id);
            card.chevrons = corner.and_then(|(_, corner)| corner.read(screen, card));
            card.left += part.left;
            card.top += part.top;
        }
        cards.sort_by(|a, b| a.left.total_cmp(&b.left).then(a.top.total_cmp(&b.top)));
        cards
    }

    /// The sheet the game opened, when there is one on `part`.
    #[must_use]
    pub fn sheet(&self, part: &Part) -> Option<Card> {
        let screen = &part.picture;
        let high = SHEET_HEIGHT * part.window as f32;
        let found = self.sheets.as_ref()?.find(screen, std::iter::once(high));
        let mut card = found
            .into_iter()
            .max_by(|a, b| a.alike.total_cmp(&b.alike))?;
        let place = (card.left, card.top, card.width, card.height);
        card.count = read_number(screen, place, &ON_SHEET);
        card.left += part.left;
        card.top += part.top;
        Some(card)
    }
}

/// The top left corner of a portrait, without a rank and with each of them.
struct Corner {
    looks: [Whole; 3],
}

impl Corner {
    /// Share of the portrait that is compared.
    const SIZE: (f32, f32) = (0.40, 0.44);
    /// Width of the mark, which starts at the corner itself.
    const MARK: f32 = 0.286;
    /// Alikeness from which the corner is seen, and how far ahead of the others the right one is.
    const SURE: (f32, f32) = (0.68, 0.035);

    fn new(portrait: &Picture, marks: &[Picture; 2]) -> Self {
        let look = |mark: Option<&Picture>| {
            let mut points = Vec::new();
            for row in 0..22 {
                for column in 0..24 {
                    let across = Self::SIZE.0 * (column as f32 + 0.5) / 24.0;
                    let down = Self::SIZE.1 * (row as f32 + 0.5) / 22.0;
                    let (width, height) = (portrait.width as f32, portrait.height as f32);
                    let Some(mut colour) = colour_at(portrait, (across * width, down * height))
                    else {
                        continue;
                    };
                    if let Some(mark) = mark {
                        let scale = mark.width as f32 / (Self::MARK * width);
                        let at = (across * width * scale, down * height * scale);
                        if let Some((over, part)) = mark_at(mark, at) {
                            for (under, over) in colour.iter_mut().zip(over) {
                                *under += (over - *under) * part;
                            }
                        }
                    }
                    points.push(((across, down), colour));
                }
            }
            Whole { points }
        };
        Self {
            looks: [look(None), look(Some(&marks[0])), look(Some(&marks[1]))],
        }
    }

    fn read(&self, screen: &Picture, card: &Card) -> Option<u8> {
        let place = (card.left, card.top);
        let mut alike: Vec<(f32, u8)> = (0..3)
            .map(|rank| {
                let look = &self.looks[usize::from(rank)];
                (look.alike(screen, place, (card.width, card.height)), rank)
            })
            .collect();
        alike.sort_by(|a, b| b.0.total_cmp(&a.0));
        (alike[0].0 >= Self::SURE.0 && alike[0].0 - alike[1].0 >= Self::SURE.1)
            .then_some(alike[0].1)
    }
}

/// Colour and opacity of a mark, between its pixels.
fn mark_at(mark: &Picture, at: (f32, f32)) -> Option<([f32; 3], f32)> {
    let colour = colour_at(mark, at)?;
    let column = (at.0 as usize).min(mark.width - 1);
    let row = (at.1 as usize).min(mark.height - 1);
    let opacity = mark.rgba[(row * mark.width + column) * 4 + 3];
    Some((colour, f32::from(opacity) / 255.0))
}

/// A whole portrait as points, to place a card to the pixel: the search only looked at its middle.
struct Whole {
    /// Place of each point on the card, from 0 to 1, then its colour.
    points: Vec<((f32, f32), [f32; 3])>,
}

impl Whole {
    fn new(picture: &Picture, hidden: fn(f32, f32) -> bool) -> Self {
        const POINTS: (usize, usize) = (34, 29);
        let mut points = Vec::with_capacity(POINTS.0 * POINTS.1);
        for row in 0..POINTS.1 {
            for column in 0..POINTS.0 {
                let share = |at: usize, count: usize| (at as f32 + 0.5) / count as f32;
                let (across, down) = (share(column, POINTS.0), share(row, POINTS.1));
                let (width, height) = (picture.width as f32, picture.height as f32);
                // The same places as in the middle square, which is two cases wide.
                let side = width.min(height);
                let from_middle = (across - 0.5) * width / side * 2.0;
                let hidden = hidden(1.0 + from_middle, down * height / side * 2.0);
                let at = (across * picture.width as f32, down * picture.height as f32);
                if !hidden && let Some(colour) = colour_at(picture, at) {
                    points.push(((across, down), colour));
                }
            }
        }
        Self { points }
    }

    /// How alike the screen is when the card is there.
    fn alike(&self, part: &Picture, (left, top): (f32, f32), (width, height): (f32, f32)) -> f32 {
        let (mut a, mut b, mut aa, mut bb, mut ab, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0_f32);
        for ((across, down), known) in &self.points {
            let Some(seen) = colour_at(part, (left + across * width, top + down * height)) else {
                return 0.0;
            };
            for (x, y) in seen.iter().zip(known) {
                a += x;
                b += y;
                aa += x * x;
                bb += y * y;
                ab += x * y;
                n += 1.0;
            }
        }
        let spread = ((aa - a * a / n) * (bb - b * b / n)).max(1.0).sqrt();
        (ab - a * b / n) / spread
    }

    /// Moves the card to where it is the most alike, a few pixels around.
    fn settle(&self, part: &Picture, card: &mut Card) {
        const STEPS: [f32; 4] = [0.02, 0.01, 0.005, 0.0025];
        let at = |card: &Card| self.alike(part, (card.left, card.top), (card.width, card.height));
        let mut best = at(card);
        for step in STEPS.map(|step| step * card.height) {
            let ratio = card.width / card.height;
            for _ in 0..4 {
                let start = *card;
                // Moved, or larger or smaller around its middle.
                for (x, y, more) in [
                    (step, 0.0, 0.0),
                    (-step, 0.0, 0.0),
                    (0.0, step, 0.0),
                    (0.0, -step, 0.0),
                    (-step * ratio / 2.0, -step / 2.0, step),
                    (step * ratio / 2.0, step / 2.0, -step),
                ] {
                    let tried = Card {
                        left: start.left + x,
                        top: start.top + y,
                        width: start.width + more * ratio,
                        height: start.height + more,
                        ..start
                    };
                    let alike = at(&tried);
                    if alike > best {
                        (*card, best) = (tried, alike);
                    }
                }
                if *card == start {
                    break;
                }
            }
        }
        card.alike = best;
    }
}

/// The colour of a point, between its four pixels. `None`: outside the picture.
fn colour_at(picture: &Picture, (x, y): (f32, f32)) -> Option<[f32; 3]> {
    let (x, y) = (x - 0.5, y - 0.5);
    if x < -0.5 || y < -0.5 || x > picture.width as f32 - 0.5 || y > picture.height as f32 - 0.5 {
        return None;
    }
    let (left, top) = (x.max(0.0) as usize, y.max(0.0) as usize);
    let (right, bottom) = (
        (left + 1).min(picture.width - 1),
        (top + 1).min(picture.height - 1),
    );
    let (across, down) = ((x - left as f32).max(0.0), (y - top as f32).max(0.0));
    let pixel = |x: usize, y: usize, colour: usize| {
        f32::from(picture.rgba[(y * picture.width + x) * 4 + colour])
    };
    Some([0, 1, 2].map(|colour| {
        let row =
            |y: usize| pixel(left, y, colour) * (1.0 - across) + pixel(right, y, colour) * across;
        row(top) * (1.0 - down) + row(bottom) * down
    }))
}

/// How red the line around a card is, whatever its brightness: red around an enemy, bronze around
/// the player's own troops. `None`: too little of it can be seen.
fn redness(part: &Picture, card: &Card) -> Option<f32> {
    /// Where the line is, outside the portrait, as shares of the card's height: not too close, a
    /// red portrait would show through.
    const LINE: [f32; 3] = [-0.06, -0.05, -0.04];
    /// What is nearly black has no colour.
    const BLACK: f32 = 20.0;
    /// Points looked at on each edge.
    const POINTS: usize = 24;
    let (left, top, width, height) = (card.left, card.top, card.width, card.height);
    let pixel = |x: f32, y: f32| -> Option<[f32; 3]> {
        if x < 0.0 || y < 0.0 || x >= part.width as f32 || y >= part.height as f32 {
            return None;
        }
        let at = (y as usize * part.width + x as usize) * 4;
        Some([0, 1, 2].map(|colour| f32::from(part.rgba[at + colour])))
    };
    // Along an edge, the line is as red all the way: its average is, whatever is beside it.
    let edge = |point: &dyn Fn(f32, f32) -> (f32, f32)| -> Option<f32> {
        let lines = LINE.iter().filter_map(|out| {
            let mut sum = [0.0; 3];
            for index in 0..POINTS {
                let along = 0.1 + 0.8 * index as f32 / (POINTS - 1) as f32;
                let (x, y) = point(along, out * height);
                for (sum, colour) in sum.iter_mut().zip(pixel(x, y)?) {
                    *sum += colour / POINTS as f32;
                }
            }
            let [r, g, b] = sum;
            Some((r - g) / ((r + g + b) / 3.0 + BLACK))
        });
        lines.max_by(f32::total_cmp)
    };
    let edges = [
        edge(&|along, out| (left + out, top + along * height)),
        edge(&|along, out| (left + width - out, top + along * height)),
        edge(&|along, out| (left + along * width, top + out)),
        edge(&|along, out| (left + along * width, top + height - out)),
    ];
    let edges: Vec<f32> = edges.into_iter().flatten().collect();
    // One edge can lie on something red, or be under a sheet: those in the middle decide.
    (edges.len() >= 3).then(|| median(edges)).flatten()
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    let last = values.len().checked_sub(1)?;
    Some(f32::midpoint(values[last / 2], values[last.div_ceil(2)]))
}

/// Where the game writes on a card, in halves of its height from the middle square: the number,
/// and the tick of a troop already placed.
fn is_written_on(across: f32, down: f32) -> bool {
    let number = (1.35..1.85).contains(&down) && (0.5..1.5).contains(&across);
    let tick = down < 0.6 && across > 1.35;
    number || tick
}

/// Where the mark of a rank is, the same way.
fn is_mark(across: f32, down: f32) -> bool {
    down < 0.62 && across < 0.5
}

/// The same for a sheet, in halves of its width: the mark of a rank, the kind, the number.
fn is_corner(across: f32, down: f32) -> bool {
    let above = down < 0.45 && !(0.45..1.55).contains(&across);
    let number = down > 2.2 && (0.6..1.4).contains(&across);
    above || number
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
    use crate::number::digit_shapes;

    /// Height of the window of these tests: the cards of a page are then 102 pixels high.
    const WINDOW: usize = 1369;
    const CARD: usize = 102;
    const MEDIUM: (usize, usize) = (139, 119);
    const LARGE: (usize, usize) = (259, 339);

    /// A portrait of its own for each `seed`: large patches of colour, and smaller ones on them.
    fn portrait(seed: usize, (width, height): (usize, usize)) -> Picture {
        let patch = |column: usize, row: usize, colour: usize| {
            let place = seed * 100_000 + row * 1_000 + column * 10 + colour;
            ((place + 1).wrapping_mul(2_654_435_761) >> 9) % 100
        };
        let soft = |x: usize, y: usize, colour: usize, patches: usize| {
            let across = (x * patches) as f32 / width as f32;
            let down = (y * patches) as f32 / height as f32;
            let (column, row) = (across as usize, down as usize);
            let (across, down) = (across.fract(), down.fract());
            let line = |row: usize| {
                let at = |column: usize| patch(column + patches, row, colour) as f32;
                at(column) * (1.0 - across) + at(column + 1) * across
            };
            line(row) * (1.0 - down) + line(row + 1) * down
        };
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                for colour in 0..3 {
                    let value = 1.3 * soft(x, y, colour, 5) + 0.6 * soft(x, y, colour, 19);
                    rgba.push(value as u8);
                }
                rgba.push(255);
            }
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    /// The mark of a rank: bands of this colour, the rest can be seen through.
    fn mark(colour: [u8; 3], bands: &[usize]) -> Picture {
        let mut rgba = Vec::new();
        for y in 0..40 {
            for x in 0..40 {
                let on = bands.iter().any(|top| (*top..top + 6).contains(&y));
                rgba.extend(colour);
                rgba.push(if on && (4..36).contains(&x) { 255 } else { 0 });
            }
        }
        Picture {
            width: 40,
            height: 40,
            rgba,
        }
    }

    fn marks() -> [Picture; 2] {
        [mark([150, 145, 130], &[12]), mark([170, 120, 30], &[8, 20])]
    }

    /// Draws `picture` over the screen at `(left, top)`, `high` pixels high.
    fn draw(screen: &mut Picture, picture: &Picture, (left, top): (usize, usize), high: usize) {
        let scale = picture.height as f32 / high as f32;
        let wide = (picture.width as f32 / scale) as usize;
        for y in 0..high {
            for x in 0..wide {
                let from = |at: usize| (at as f32 * scale) as usize;
                let at = ((top + y) * screen.width + left + x) * 4;
                let pixel = (from(y) * picture.width + from(x)) * 4;
                if picture.rgba[pixel + 3] > 0 {
                    screen.rgba[at..at + 3].copy_from_slice(&picture.rgba[pixel..pixel + 3]);
                }
            }
        }
    }

    /// Writes a number in its dark box, the digits `scale` times as large as on a card of these
    /// tests.
    fn write(screen: &mut Picture, (middle, line): (f32, f32), scale: f32, text: &str) {
        let shapes = digit_shapes();
        let digits: Vec<_> = text
            .chars()
            .filter_map(|digit| shapes.get(digit.to_digit(10)? as usize))
            .collect();
        let wide: usize = digits.iter().map(|one| one.advance + 1).sum();
        let left = middle - wide as f32 / 2.0 * scale;
        let top = line - 9.0 * scale;
        let mut fill = |x: f32, y: f32, shade: f32| {
            let light = 12 + (shade * 215.0) as u8;
            for row in (top + y * scale) as usize..(top + (y + 1.0) * scale) as usize {
                for column in (left + x * scale) as usize..(left + (x + 1.0) * scale) as usize {
                    let at = (row * screen.width + column) * 4;
                    screen.rgba[at..at + 3].fill(light);
                }
            }
        };
        // The box has the same width whatever the number.
        for y in 0..20 {
            for x in 0..46 {
                fill(x as f32 - (46 - wide) as f32 / 2.0, y as f32 - 1.0, 0.0);
            }
        }
        let mut start = 0;
        for one in digits {
            for (y, row) in one.rows.chunks_exact(one.width).enumerate() {
                for (x, shade) in row.iter().skip(2).take(one.advance).enumerate() {
                    fill((start + x) as f32, y as f32, shade.clamp(0.0, 1.0));
                }
            }
            start += one.advance + 1;
        }
    }

    /// The card of `seed`, with its number and the line around it.
    fn put(
        screen: &mut Picture,
        seed: usize,
        (left, top): (usize, usize),
        text: &str,
        line: [u8; 3],
    ) {
        const THICK: usize = 8;
        let wide = CARD * MEDIUM.0 / MEDIUM.1;
        for y in top - THICK..top + CARD + THICK {
            for x in left - THICK..left + wide + THICK {
                let at = (y * screen.width + x) * 4;
                screen.rgba[at..at + 3].copy_from_slice(&line);
            }
        }
        draw(screen, &portrait(seed, MEDIUM), (left, top), CARD);
        let middle = (left + wide / 2) as f32;
        write(
            screen,
            (middle, top as f32 + CARD as f32 * 0.838),
            1.0,
            text,
        );
    }

    const RED: [u8; 3] = [70, 20, 30];
    const BRONZE: [u8; 3] = [48, 44, 36];

    fn portraits(size: (usize, usize)) -> Vec<(usize, Picture)> {
        (0..8).map(|id| (id, portrait(id, size))).collect()
    }

    fn cards() -> Cards {
        Cards::new(&portraits(MEDIUM))
    }

    fn dark() -> Part {
        const WIDE: usize = 1200;
        Part {
            picture: Picture {
                width: WIDE,
                height: WINDOW,
                rgba: [18, 16, 14, 255].repeat(WIDE * WINDOW),
            },
            left: 0.0,
            top: 0.0,
            window: WINDOW,
        }
    }

    #[test]
    fn a_mission_gives_its_enemies() {
        let mut screen = dark();
        for (seed, place, text) in [
            (2, (300, 200), "18"),
            (5, (300, 330), "12"),
            (7, (450, 330), "35"),
        ] {
            put(&mut screen.picture, seed, place, text, RED);
        }

        let found = cards().find(&screen);

        let mut read: Vec<_> = found
            .iter()
            .map(|card| (card.id, card.count, card.side))
            .collect();
        read.sort_by_key(|one| one.0);
        let enemy = Some(Side::Enemy);
        assert_eq!(
            read,
            [
                (2, Written::Count(18), enemy),
                (5, Written::Count(12), enemy),
                (7, Written::Count(35), enemy)
            ]
        );
    }

    #[test]
    fn the_troops_at_the_bottom_or_without_a_red_line_are_the_players() {
        // The page of the army, then the bar at the bottom, whatever is around its cards.
        for (top, line) in [(500, BRONZE), (1150, BRONZE), (1150, RED)] {
            let mut screen = dark();
            put(&mut screen.picture, 1, (60, top), "152", line);
            put(&mut screen.picture, 4, (200, top), "20", line);

            let found = cards().find(&screen);

            let read: Vec<_> = found.iter().map(|card| (card.id, card.side)).collect();
            assert_eq!(read, [(1, Some(Side::Own)), (4, Some(Side::Own))]);
        }
    }

    #[test]
    fn the_card_under_the_cursor_is_read_wherever_the_cursor_is_on_it() {
        let cards = cards();
        let mut screen = dark();
        put(&mut screen.picture, 3, (500, 300), "152", RED);

        for cursor in [
            (503.0, 303.0),
            (610.0, 303.0),
            (503.0, 394.0),
            (610.0, 394.0),
            (556.0, 349.0),
        ] {
            let part = screen.around(cursor, cards.reach(WINDOW)).expect("a part");
            assert!(part.picture.width < 300, "only what is around the cursor");
            let found = cards.find(&part);
            let card = found
                .iter()
                .find(|card| card.holds(cursor))
                .expect("a card");
            assert_eq!(
                (card.id, card.count, card.side),
                (3, Written::Count(152), Some(Side::Enemy)),
                "{cursor:?}"
            );
            assert!((card.left - 500.0).abs() < 3.0 && (card.top - 300.0).abs() < 3.0);
        }
    }

    #[test]
    fn a_line_that_is_neither_red_nor_dark_gives_no_side() {
        let mut screen = dark();
        put(&mut screen.picture, 2, (300, 200), "18", [44, 34, 34]);

        let found = cards().find(&screen);

        let sides: Vec<_> = found.iter().map(|card| card.side).collect();
        assert_eq!(sides, [None]);
    }

    #[test]
    fn a_portrait_without_a_number_says_so_and_an_empty_page_has_no_card() {
        let mut screen = dark();
        put(&mut screen.picture, 3, (300, 200), "", BRONZE);
        let found = cards().find(&screen);
        let read: Vec<_> = found.iter().map(|card| (card.id, card.count)).collect();
        assert_eq!(read, [(3, Written::Nothing)]);

        assert_eq!(cards().find(&dark()), []);
        // The cursor in a corner of the window: a part smaller than a card.
        let corner = dark().around((5.0, 5.0), (30.0, 20.0)).expect("a part");
        assert_eq!(cards().find(&corner), []);
        assert_eq!(dark().around((-90.0, 5.0), (30.0, 20.0)).map(|_| ()), None);
    }

    #[test]
    fn the_mark_of_a_rank_is_told_from_none_and_from_the_other() {
        let cards = cards().with_ranks(&portraits(MEDIUM), &marks());
        let mut screen = dark();
        let size = CARD * 34 / 102;
        for (seed, left) in [(1, 100), (2, 260), (6, 420)] {
            put(&mut screen.picture, seed, (left, 200), "18", BRONZE);
        }
        draw(&mut screen.picture, &marks()[0], (260, 200), size);
        draw(&mut screen.picture, &marks()[1], (420, 200), size);

        let found = cards.find(&screen);

        let ranks: Vec<_> = found.iter().map(|card| (card.id, card.chevrons)).collect();
        assert_eq!(ranks, [(1, Some(0)), (2, Some(1)), (6, Some(2))]);
    }

    #[test]
    fn the_sheet_beside_the_cursor_gives_the_troop_and_its_number() {
        let cards = cards().with_sheets(&portraits(LARGE));
        let mut screen = dark();
        assert_eq!(cards.sheet(&screen), None);
        let high = (SHEET_HEIGHT * WINDOW as f32) as usize;
        let wide = high * LARGE.0 / LARGE.1;
        draw(&mut screen.picture, &portrait(4, LARGE), (400, 300), high);
        let number = ((400 + wide / 2) as f32, 300.0 + high as f32 * 0.944);
        write(&mut screen.picture, number, high as f32 / 190.0, "56");

        let part = screen
            .around((380.0, 320.0), Cards::sheet_reach(WINDOW))
            .expect("a part");
        let sheet = cards.sheet(&part).expect("a sheet");

        assert_eq!((sheet.id, sheet.count), (4, Written::Count(56)));
        assert!((sheet.left - 400.0).abs() < 2.0 && (sheet.top - 300.0).abs() < 2.0);
    }
}
