//! The number of a troop's card: white digits in a dark box, in the middle of its lower part.
//!
//! The digits are about ten pixels high, or five on a small screen: too few to be told apart one
//! by one. So the numbers that could be there are written again, as blurred as the screen is, and
//! the most alike wins, if it is far enough ahead of every other number.

use crate::{
    number::{Written, digit_shapes},
    picture::{Picture, Plane},
};

/// Where a number is written on a portrait.
pub(crate) struct Place {
    /// Middle of the number, from the top, for a height of 1.
    pub middle: f32,
    /// Pixels the portrait is high when the digits have the size of their shapes, then a second
    /// size, tried when nothing can be read at the first.
    pub high: [f32; 2],
}

/// Columns and rows read: the inside of the box.
const WIDE: usize = 47;
const TALL: usize = 19;
/// Rows from the top of the shapes to the top of the window: the card is placed to a pixel.
const OVER: std::ops::RangeInclusive<isize> = -2..=2;
/// Row of a shape its digit stands on.
const FOOT: isize = 14;
/// Columns a shape has on each side of its digit.
const SIDE: usize = 2;
/// Most digits of a number. The game separates the thousands: `18,510`, `18.510` or `18 510`.
const LONGEST: usize = 5;
/// Columns between two digits, and between two digits with a separator.
const GAPS: std::ops::RangeInclusive<usize> = 0..=3;
const SEPARATED: std::ops::RangeInclusive<usize> = 4..=7;
/// Numbers kept at each place while they are being written, then compared whole.
const KEPT: usize = 5;
const COMPARED: usize = 14;
/// Alikeness from which a number is there at all, and from which it can be read at each size: the
/// second one is only for digits that are clearly smaller, not for those of another alphabet.
const THERE: f32 = 0.60;
const CLEAR: [f32; 2] = [0.80, 0.88];
/// How far ahead of any other number it has to be, on a card and on a small one: under so many
/// pixels, a 5 and an 8 are nearly the same.
const AHEAD: f32 = 0.015;
const AHEAD_SMALL: f32 = 0.02;
const SMALL: f32 = 48.0;
/// How many times further ahead when it took several places to read it: with less, two numbers of
/// the public screenshots were wrong.
const AHEAD_BETWEEN: f32 = 1.4;
/// How much each column away from the middle of the box counts against a number.
const OFF_CENTRE: f32 = 0.012;
/// Under this difference between the lightest and the darkest, nothing is written.
const FAINT: f32 = 45.0;

/// Other places to read a number that is not clear, in pixels of the shapes: the card is found to a
/// pixel of the screen, and the digits can be between two.
const BETWEEN: [(f32, f32); 3] = [(0.5, 0.0), (0.0, 0.5), (0.5, 0.5)];

/// The number of the portrait at `(left, top, width, height)`.
#[must_use]
pub(crate) fn read_number(
    screen: &Picture,
    portrait: (f32, f32, f32, f32),
    place: &Place,
) -> Written {
    let ahead = if portrait.3 < SMALL {
        AHEAD_SMALL
    } else {
        AHEAD
    };
    let mut best = Written::Nothing;
    for (high, clear) in place.high.into_iter().zip(CLEAR) {
        let mut readings = readings(screen, portrait, place.middle, high);
        if let Some(number) = clear_one(&readings, clear, ahead) {
            return Written::Count(number);
        }
        if readings.first().is_none_or(|first| first.1 < THERE) {
            continue;
        }
        // All of them before an answer: another number can be clearer at the next place.
        let pixel = portrait.3 / high;
        for (across, down) in BETWEEN {
            let (left, top, width, height) = portrait;
            let shifted = (left + across * pixel, top + down * pixel, width, height);
            merge(
                &mut readings,
                self::readings(screen, shifted, place.middle, high),
            );
        }
        if let Some(number) = clear_one(&readings, clear, AHEAD_BETWEEN * ahead) {
            return Written::Count(number);
        }
        best = Written::Unclear;
        if readings[0].1 >= clear {
            break;
        }
    }
    best
}

/// The best number, when it is alike enough and far enough ahead of the next one.
fn clear_one(readings: &[(u32, f32)], clear: f32, ahead: f32) -> Option<u32> {
    let (number, alike) = readings.first().copied()?;
    let second = readings.get(1).map_or(0.0, |other| other.1);
    (alike >= clear && alike - second >= ahead && number > 0).then_some(number)
}

/// Adds what was read elsewhere: each number keeps its best alikeness, the best one first.
fn merge(readings: &mut Vec<(u32, f32)>, others: Vec<(u32, f32)>) {
    for (number, alike) in others {
        match readings.iter_mut().find(|one| one.0 == number) {
            Some(one) => one.1 = one.1.max(alike),
            None => readings.push((number, alike)),
        }
    }
    readings.sort_by(|a, b| b.1.total_cmp(&a.1));
}

/// The numbers that could be there and how alike they are, best first.
pub(crate) fn readings(
    screen: &Picture,
    (left, top, width, height): (f32, f32, f32, f32),
    middle: f32,
    high: f32,
) -> Vec<(u32, f32)> {
    let scale = height / high;
    let corner = (
        left + width / 2.0 - WIDE as f32 / 2.0 * scale,
        top + height * middle - TALL as f32 / 2.0 * scale,
    );
    let plane = Plane::of_part(screen, corner, scale, WIDE, TALL);
    // The portrait has colours, the number has none.
    let mut ink: Vec<f32> = plane
        .rgb
        .chunks_exact(3)
        .map(|p| p[0].min(p[1]).min(p[2]))
        .collect();
    let mut sorted = ink.clone();
    sorted.sort_by(f32::total_cmp);
    let ground = sorted[sorted.len() * 3 / 10];
    let white = sorted[sorted.len() * 98 / 100];
    if white - ground < FAINT {
        return Vec::new();
    }
    for value in &mut ink {
        *value = ((*value - ground) / (white - ground)).clamp(0.0, 1.2);
    }
    let shapes = Shapes::new(scale);
    let mut found: Vec<(u32, f32)> = Vec::new();
    for over in OVER {
        for draft in drafts(&ink, &shapes.search, over) {
            let alike = shapes.alike(&ink, &draft, over);
            let number = draft.value();
            match found.iter_mut().find(|one| one.0 == number) {
                Some(one) => one.1 = one.1.max(alike),
                None => found.push((number, alike)),
            }
        }
    }
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found
}

/// A digit, or a separator, as the screen shows it.
struct Shape {
    advance: usize,
    width: usize,
    rows: Vec<f32>,
}

impl Shape {
    /// `rows` as blurred as it is on the screen, with `room` more pixels all around.
    fn new(advance: usize, width: usize, rows: &[f32], room: usize, blur: f32) -> Self {
        let wide = width + 2 * room;
        let empty = vec![0.0; wide * room];
        let mut roomy = empty.clone();
        for line in rows.chunks_exact(width) {
            roomy.extend(std::iter::repeat_n(0.0, room));
            roomy.extend(line);
            roomy.extend(std::iter::repeat_n(0.0, room));
        }
        roomy.extend(empty);
        Self {
            advance,
            width: wide,
            rows: blurred(&roomy, wide, blur),
        }
    }
}

/// The ten digits at the size of a card.
struct Shapes {
    /// Nearly sharp, to tell where each digit ends.
    search: Vec<Shape>,
    /// As blurred as the screen, to compare whole numbers.
    seen: Vec<Shape>,
    /// A dot and a comma.
    separators: [Shape; 2],
}

impl Shapes {
    /// Pixels around the shapes that are compared: the blur goes that far.
    const ROOM: usize = 5;

    /// A pixel of the screen covers `1 / scale` of ours.
    fn new(scale: f32) -> Self {
        let blur = |much: f32| (much / scale.max(0.2)).max(0.35);
        let all = |blur: f32, room: usize| {
            digit_shapes()
                .iter()
                .map(|one| Shape::new(one.advance, one.width, &one.rows, room, blur))
                .collect()
        };
        let mark = |tall: usize| Shape::new(2, 2, &vec![0.9; 2 * tall], Self::ROOM, blur(0.45));
        Self {
            search: all(blur(0.2), 0),
            seen: all(blur(0.45), Self::ROOM),
            separators: [mark(2), mark(4)],
        }
    }

    /// How alike the window is to the number written whole, whatever its brightness.
    fn alike(&self, ink: &[f32], draft: &Draft, over: isize) -> f32 {
        let mut drawn = vec![0.0_f32; WIDE * TALL];
        for (digit, at) in draft.digits() {
            let left = at as isize - (SIDE + Self::ROOM) as isize;
            let top = -over - Self::ROOM as isize;
            put(&mut drawn, &self.seen[digit], (left, top));
        }
        let mut best = compare(ink, &drawn);
        if let Some(before) = draft.thousands {
            let ends = draft.end_of(before - 1, &self.search);
            let starts = usize::from(draft.starts[before]);
            let left = usize::midpoint(ends, starts) as isize - 1 - Self::ROOM as isize;
            let top = FOOT - over - Self::ROOM as isize;
            for mark in &self.separators {
                let mut marked = drawn.clone();
                put(&mut marked, mark, (left, top));
                best = best.max(compare(ink, &marked));
            }
        }
        let ends = draft.end_of(draft.count - 1, &self.search);
        let off = ((usize::from(draft.starts[0]) + ends) as f32 - WIDE as f32).abs() / 2.0;
        best - OFF_CENTRE * (off - 1.0).max(0.0)
    }
}

/// Adds `shape` to the window, its first pixel at `(left, top)`.
fn put(drawn: &mut [f32], shape: &Shape, (left, top): (isize, isize)) {
    for (row, line) in shape.rows.chunks_exact(shape.width).enumerate() {
        let Some(y) = usize::try_from(row as isize + top)
            .ok()
            .filter(|y| *y < TALL)
        else {
            continue;
        };
        for (column, value) in line.iter().enumerate() {
            if let Some(x) = usize::try_from(column as isize + left)
                .ok()
                .filter(|x| *x < WIDE)
            {
                drawn[y * WIDE + x] += value;
            }
        }
    }
}

fn compare(ink: &[f32], drawn: &[f32]) -> f32 {
    let (mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0_f32);
    for (x, y) in ink.iter().zip(drawn) {
        a += x;
        b += y;
        aa += x * x;
        bb += y * y;
        ab += x * y;
    }
    let n = ink.len() as f32;
    let spread = ((aa - a * a / n) * (bb - b * b / n)).max(1e-6).sqrt();
    (ab - a * b / n) / spread
}

fn blurred(rows: &[f32], width: usize, blur: f32) -> Vec<f32> {
    let height = rows.len() / width;
    let reach = (blur * 2.5).ceil() as usize;
    let weights: Vec<f32> = (0..=2 * reach)
        .map(|at| (-0.5 * ((at as f32 - reach as f32) / blur).powi(2)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    let pass = |from: &[f32], step: usize, along: &dyn Fn(usize) -> (usize, usize)| -> Vec<f32> {
        (0..from.len())
            .map(|index| {
                let (place, length) = along(index);
                let sum: f32 = weights
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| (reach..length + reach).contains(&(place + at)))
                    .map(|(at, weight)| weight * from[index + at * step - reach * step])
                    .sum();
                sum / total
            })
            .collect()
    };
    let across = pass(rows, 1, &|index| (index % width, width));
    pass(&across, width, &|index| (index / width, height))
}

/// A number being written, from left to right.
#[derive(Clone, Copy, Default)]
struct Draft {
    /// How much it differs from the window so far.
    cost: f32,
    count: usize,
    digits: [u8; LONGEST],
    /// Column each digit starts at.
    starts: [u8; LONGEST],
    /// Digits before the separator, once it is written.
    thousands: Option<usize>,
}

impl Draft {
    fn is_whole(&self) -> bool {
        match self.thousands {
            None => (1..=3).contains(&self.count),
            Some(before) => self.count == before + 3,
        }
    }

    fn digits(&self) -> impl Iterator<Item = (usize, usize)> {
        let starts = self.starts.iter().map(|at| usize::from(*at));
        let digits = self.digits.iter().map(|digit| usize::from(*digit));
        digits.zip(starts).take(self.count)
    }

    fn end_of(&self, place: usize, shapes: &[Shape]) -> usize {
        usize::from(self.starts[place]) + shapes[usize::from(self.digits[place])].advance
    }

    fn value(&self) -> u32 {
        self.digits()
            .fold(0, |sum, (digit, _)| sum * 10 + digit as u32)
    }

    /// The same with one more digit, for this cost in all.
    fn with(mut self, digit: usize, at: usize, cost: f32) -> Self {
        self.digits[self.count] = digit as u8;
        self.starts[self.count] = at as u8;
        self.count += 1;
        self.cost = cost;
        self
    }
}

/// The numbers being written, by the column after their last digit: the best few of those that can
/// go on the same way.
struct Open {
    seats: Vec<Vec<Draft>>,
}

impl Open {
    /// The widest digit can end after the window.
    const COLUMNS: usize = WIDE + 16;
    /// By number of digits, and of digits before the separator.
    const WAYS: usize = (LONGEST + 1) * (LONGEST - 1);

    fn new() -> Self {
        Self {
            seats: vec![Vec::new(); Self::COLUMNS * Self::WAYS],
        }
    }

    /// Adds `from` and one more digit, unless enough others differ less.
    fn keep(&mut self, from: &Draft, digit: usize, at: usize, cost: f32, end: usize) {
        let way = (from.count + 1) * (LONGEST - 1) + from.thousands.unwrap_or(0);
        let seat = &mut self.seats[end * Self::WAYS + way];
        let cost = from.cost + cost;
        if seat.len() == KEPT && seat[KEPT - 1].cost <= cost {
            return;
        }
        seat.truncate(KEPT - 1);
        let place = seat.partition_point(|other| other.cost <= cost);
        seat.insert(place, from.with(digit, at, cost));
    }

    fn take(&mut self, column: usize) -> Vec<Draft> {
        let seats = &mut self.seats[column * Self::WAYS..][..Self::WAYS];
        seats.iter_mut().flat_map(std::mem::take).collect()
    }
}

/// The numbers that differ the least from the window, for shapes that start `over` rows over it.
fn drafts(ink: &[f32], shapes: &[Shape], over: isize) -> Vec<Draft> {
    // What it costs to say that nothing is written in a column; under a separator, only over the
    // foot of the digits.
    let empty = |rows: usize| -> Vec<f32> {
        (0..WIDE)
            .map(|x| (0..rows).map(|y| ink[y * WIDE + x].powi(2)).sum())
            .collect()
    };
    let (blank, separator) = (empty(TALL), empty((FOOT - 2 - over) as usize));
    let between = |costs: &[f32], from: usize, to: usize| -> f32 {
        costs[from.min(WIDE)..to.min(WIDE)].iter().sum()
    };
    let costs: Vec<Vec<f32>> = shapes
        .iter()
        .map(|shape| (0..WIDE).map(|at| cost_of(ink, shape, at, over)).collect())
        .collect();
    let mut open = Open::new();
    let write = |open: &mut Open, from: &Draft, at: usize| {
        if at < WIDE {
            for (digit, shape) in shapes.iter().enumerate() {
                open.keep(from, digit, at, costs[digit][at], at + shape.advance);
            }
        }
    };
    for at in 0..WIDE * 2 / 3 {
        let start = Draft {
            cost: between(&blank, 0, at),
            ..Draft::default()
        };
        write(&mut open, &start, at);
    }
    let mut whole: Vec<Draft> = Vec::new();
    for at in 0..Open::COLUMNS {
        for draft in open.take(at) {
            let after = |gap: usize, costs: &[f32]| Draft {
                cost: draft.cost + between(costs, at, at + gap),
                ..draft
            };
            if draft.is_whole() {
                whole.push(after(WIDE, &blank));
            }
            if draft.count < draft.thousands.map_or(3, |before| before + 3) {
                for gap in GAPS {
                    write(&mut open, &after(gap, &blank), at + gap);
                }
            }
            if draft.thousands.is_none() && draft.count + 3 <= LONGEST {
                for gap in SEPARATED {
                    let next = Draft {
                        thousands: Some(draft.count),
                        ..after(gap, &separator)
                    };
                    write(&mut open, &next, at + gap);
                }
            }
        }
    }
    whole.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    whole.truncate(COMPARED);
    whole
}

/// How much the window differs from `shape` in the columns its digit takes from `at` on.
fn cost_of(ink: &[f32], shape: &Shape, at: usize, over: isize) -> f32 {
    let mut cost = 0.0;
    for y in 0..TALL {
        let row = usize::try_from(y as isize + over).ok();
        for x in at..(at + shape.advance).min(WIDE) {
            let drawn = row
                .and_then(|row| shape.rows.get(row * shape.width + SIDE + x - at))
                .copied()
                .unwrap_or(0.0);
            cost += (ink[y * WIDE + x] - drawn).powi(2);
        }
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_only_far_enough_ahead_of_the_next_one() {
        let ahead = |second: f32| clear_one(&[(247, 0.90), (241, second)], 0.80, 0.015);
        assert_eq!(ahead(0.88), Some(247));
        assert_eq!(ahead(0.89), None);
        assert_eq!(clear_one(&[(247, 0.79)], 0.80, 0.015), None);
        assert_eq!(clear_one(&[(0, 0.95)], 0.80, 0.015), None);
        assert_eq!(clear_one(&[], 0.80, 0.015), None);
    }

    #[test]
    fn a_number_keeps_its_best_place() {
        let mut readings = vec![(126, 0.86), (128, 0.85)];
        merge(&mut readings, vec![(128, 0.90), (126, 0.80), (120, 0.70)]);
        assert_eq!(readings, [(128, 0.90), (126, 0.86), (120, 0.70)]);
    }
}
