//! The number the game writes on a stack, and the strokes (II, III) it writes on the better
//! versions of an orb, which have the same picture.

use std::sync::OnceLock;

use crate::picture::{Picture, Plane};

/// Shapes of the ten digits: `<digit> <width>` then rows, from nothing (space) to white (`@`).
const DIGITS: &str = include_str!("../data/digits.txt");
const SHADES: &[u8] = b" .:-=+*#%@";
/// Pixels a case has while reading: the size the shapes were drawn at.
const FINE: f32 = 64.0;
/// Where the number starts, in fine pixels: columns, then rows.
const START: (usize, usize) = (16, 11);
/// Room read around, so that a shape can start a little before the item.
const BEFORE: f32 = 4.0;
/// Alikeness from which a shape is a digit.
const DIGIT: f32 = 0.70;
/// Alikeness from which there may be one more digit: the number is then not said at all.
const DOUBT: f32 = 0.45;
/// Alikeness from which a shape written in the ink of the game is a digit.
const POOR_DIGIT: f32 = 0.58;
/// The ink of a digit, while no other digit of the number is known.
const INK: Ink = Ink {
    white: 210.0,
    apart: 150.0,
};
/// Share of the usual ink from which a shape is written in it. How much its strokes are apart from
/// the dark line varies more: the art shows through that line.
const AS_WHITE: f32 = 0.82;
const APART: f32 = 0.75;
/// Share of these from which it may be.
const MAYBE: f32 = 0.75;
/// Share of the whitest pixel of a digit from which a pixel is in one of its strokes.
const STROKE: f32 = 0.6;
/// Rows less alike than the best one by this much are not looked at.
const AS_ALIKE: f32 = 0.2;
/// Alikeness from which a shape too dim to be read may still be a digit.
const DIM: f32 = 0.65;
/// The game writes no longer number on a stack.
const LONGEST: usize = 5;
/// Share of the brightest pixel from which a pixel belongs to a stroke.
const BRIGHT: f32 = 0.62;

struct Digit {
    value: u32,
    /// Without the margins.
    advance: usize,
    width: usize,
    height: usize,
    /// Average 0, length 1, over the pixels that count.
    shape: Vec<f32>,
    /// 1 for the digit and the dark line the game draws around it, 0 for the art beyond.
    counts: Vec<f32>,
    /// Places of the pixels of its strokes, then of the dark line.
    strokes: Vec<usize>,
    line: Vec<usize>,
}

impl Digit {
    fn prepare(&mut self) {
        const LINE: usize = 2;
        let inked = |x: usize, y: usize| self.shape[y * self.width + x] >= 3.0;
        self.counts = (0..self.shape.len())
            .map(|index| {
                let (x, y) = (index % self.width, index / self.width);
                let near = (y.saturating_sub(LINE)..(y + LINE + 1).min(self.height)).any(|row| {
                    (x.saturating_sub(LINE)..(x + LINE + 1).min(self.width))
                        .any(|column| inked(column, row))
                });
                f32::from(u8::from(near))
            })
            .collect();
        let pixels = self.counts.iter().sum::<f32>().max(1.0);
        let average = self.shape.iter().sum::<f32>() / pixels;
        for (value, count) in self.shape.iter_mut().zip(&self.counts) {
            *value = (*value - average) * count;
        }
        let length = self.shape.iter().map(|v| v * v).sum::<f32>().sqrt();
        self.shape
            .iter_mut()
            .for_each(|value| *value /= length.max(f32::EPSILON));
        let most = self.shape.iter().copied().fold(0.0_f32, f32::max);
        let places = |wanted: &dyn Fn(f32, f32) -> bool| -> Vec<usize> {
            let pixels = self.shape.iter().zip(&self.counts).enumerate();
            pixels
                .filter(|(_, (shape, counts))| wanted(**shape, **counts))
                .map(|(place, _)| place)
                .collect()
        };
        (self.strokes, self.line) = (
            places(&|shape, _| shape > most * STROKE),
            places(&|shape, counts| counts > 0.0 && shape < 0.0),
        );
    }
}

fn digits() -> &'static [Digit] {
    static READY: OnceLock<Vec<Digit>> = OnceLock::new();
    READY.get_or_init(|| {
        let mut digits = Vec::new();
        for line in DIGITS.lines() {
            if let Some(row) = line.strip_prefix('|') {
                let row = row.trim_end_matches('|').bytes();
                let digit: &mut Digit = match digits.last_mut() {
                    Some(digit) => digit,
                    None => continue,
                };
                digit.width = row.len();
                digit.height += 1;
                digit.shape.extend(
                    row.map(|shade| {
                        SHADES.iter().position(|one| *one == shade).unwrap_or(0) as f32
                    }),
                );
            } else if let Some((value, advance)) = line.split_once(' ')
                && let (Ok(value), Ok(advance)) = (value.parse(), advance.parse())
            {
                digits.push(Digit {
                    value,
                    advance,
                    width: 0,
                    height: 0,
                    shape: Vec::new(),
                    counts: Vec::new(),
                    strokes: Vec::new(),
                    line: Vec::new(),
                });
            }
        }
        digits.iter_mut().for_each(Digit::prepare);
        digits
    })
}

/// A shape of the screen, and the digit most like it.
#[derive(Clone, Copy)]
struct Seen {
    alike: f32,
    x: usize,
    row: usize,
    digit: &'static Digit,
}

/// Whether a shape is a digit. `Maybe`: the number is not said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sure {
    Digit,
    Maybe,
    No,
}

/// How white the strokes of a digit are, and how much more than the dark line around them.
#[derive(Clone, Copy)]
struct Ink {
    white: f32,
    apart: f32,
}

/// The number read on one row.
struct Reading {
    /// Of its digits, on average.
    alike: f32,
    digits: usize,
    /// `None`: something may be missing.
    number: Option<u32>,
}

/// How white each pixel is: the art under the number has colours, the number has none.
struct White {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl White {
    fn of(screen: &Picture, corner: (f32, f32), scale: f32, width: usize, height: usize) -> Self {
        let plane = Plane::of_part(screen, corner, scale, width, height);
        Self {
            width,
            height,
            values: plane
                .rgb
                .chunks_exact(3)
                .map(|p| p[0].min(p[1]).min(p[2]))
                .collect(),
        }
    }

    fn compare(&self, digit: &Digit, x: usize, y: usize) -> f32 {
        if x + digit.width > self.width || y + digit.height > self.height {
            return 0.0;
        }
        let (mut product, mut sum, mut square) = (0.0_f32, 0.0_f32, 0.0_f32);
        let mut pixels = 0.0_f32;
        let rows = digit.shape.chunks_exact(digit.width);
        for (line, (shape, counts)) in rows.zip(digit.counts.chunks_exact(digit.width)).enumerate()
        {
            let here = &self.values[(y + line) * self.width + x..][..digit.width];
            for ((value, shape), count) in here.iter().zip(shape).zip(counts) {
                product += value * shape;
                sum += value * count;
                square += value * value * count;
                pixels += count;
            }
        }
        let spread = square - sum * sum / pixels;
        let alike = product / spread.max(1.0).sqrt();
        // The number is written in white, or in grey when the item is out of reach.
        if spread < 40_000.0 {
            // Too dim to be read, too much like a digit to say there is none.
            return if alike >= DIM { DOUBT } else { 0.0 };
        }
        alike
    }

    /// The best digit that starts at one of these columns.
    fn digit_at(
        &self,
        columns: impl Iterator<Item = usize>,
        row: usize,
    ) -> Option<(f32, usize, &'static Digit)> {
        columns
            .flat_map(|x| {
                digits()
                    .iter()
                    .map(move |digit| (self.compare(digit, x, row), x, digit))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// How sure the number of this row is, and the number unless something may be missing.
    fn number_at(&self, row: usize, columns: usize) -> Option<(f32, Option<u32>)> {
        let (mut alike, mut x, mut digit) = self.digit_at(0..columns, row)?;
        if alike < DIGIT {
            return None;
        }
        let before = self.digit_at(0..(x + 1).saturating_sub(4), row);
        let mut doubt =
            before.is_some_and(|(alike, at, digit)| alike >= DOUBT && at + digit.advance <= x + 1);
        let (mut number, mut count) = (digit.value, 1_usize);
        while count < LONGEST {
            let next = x + digit.advance;
            let Some((more, at, following)) = self.digit_at(next.saturating_sub(1)..next + 7, row)
            else {
                break;
            };
            if more < DIGIT {
                doubt |= more >= DOUBT;
                break;
            }
            (x, digit) = (at, following);
            number = number * 10 + digit.value;
            alike += more;
            count += 1;
        }
        // A longer number read as well is the right one: the shorter is a part of it.
        Some((
            alike / count as f32 + 0.02 * count as f32,
            (!doubt).then_some(number),
        ))
    }

    fn ink(&self, seen: Seen) -> Ink {
        let average = |places: &[usize]| {
            let values = places.iter().filter_map(|place| {
                let (x, y) = (place % seen.digit.width, place / seen.digit.width);
                let row = (seen.row + y) * self.width;
                self.values.get(row + seen.x + x)
            });
            values.sum::<f32>() / places.len().max(1) as f32
        };
        let white = average(&seen.digit.strokes);
        Ink {
            white,
            apart: white - average(&seen.digit.line),
        }
    }

    fn seen_at(&self, columns: impl Iterator<Item = usize>, row: usize) -> Option<Seen> {
        let (alike, x, digit) = self.digit_at(columns, row)?;
        Some(Seen {
            alike,
            x,
            row,
            digit,
        })
    }

    /// Judges a shape by its ink too: the art under a number can have the shape of a digit, but it
    /// is neither as white as the digits of the number nor as well apart from what is around it.
    fn judge(&self, seen: Seen, known: Option<Seen>) -> Sure {
        if seen.alike < DOUBT {
            return Sure::No;
        }
        let ink = self.ink(seen);
        let usual = known.map_or(INK, |known| self.ink(known));
        let share = (ink.white / usual.white).min(ink.apart / usual.apart / APART);
        // In grey, on an item out of reach.
        let grey = known.is_none() && seen.alike >= DIGIT;
        // The art is full of upright strokes: a 1 has to be clear.
        let is_stroke = seen.digit.value == 1;
        let enough = if is_stroke { DIGIT } else { POOR_DIGIT };
        if grey || (share >= AS_WHITE && seen.alike >= enough) {
            Sure::Digit
        } else if share >= AS_WHITE * MAYBE {
            Sure::Maybe
        } else {
            Sure::No
        }
    }

    /// The number of a stack on this row.
    fn stack_at(&self, row: usize) -> Option<Reading> {
        let sure = self.seen_at(0..START.0, row)?;
        if self.judge(sure, None) != Sure::Digit {
            return None;
        }
        let mut read = vec![sure];
        let mut doubt = false;
        // The most alike digit is not always the first one.
        while let Some(before) = self.seen_at(0..(read[0].x + 1).saturating_sub(4), row)
            && before.x + before.digit.advance <= read[0].x + 1
        {
            match self.judge(before, Some(sure)) {
                Sure::Digit => read.insert(0, before),
                other => {
                    doubt |= other == Sure::Maybe;
                    break;
                }
            }
        }
        while read.len() < LONGEST
            && let Some(last) = read.last()
            && let next = last.x + last.digit.advance
            && let Some(following) = self.seen_at(next.saturating_sub(1)..next + 7, row)
        {
            match self.judge(following, Some(sure)) {
                Sure::Digit => read.push(following),
                other => {
                    doubt |= other == Sure::Maybe;
                    break;
                }
            }
        }
        Some(Reading {
            alike: read.iter().map(|one| one.alike).sum::<f32>() / read.len() as f32,
            digits: read.len(),
            number: (!doubt).then(|| read.iter().fold(0, |sum, one| sum * 10 + one.digit.value)),
        })
    }

    /// The number of a stack, wherever its row is. A longer number read about as well is the right
    /// one: the shorter is a part of it.
    fn stack(&self) -> Option<Reading> {
        let mut rows: Vec<Reading> = (0..START.1).filter_map(|row| self.stack_at(row)).collect();
        let best = rows.iter().map(|one| one.alike).max_by(f32::total_cmp)?;
        rows.retain(|one| one.alike >= best - AS_ALIKE);
        rows.into_iter().max_by(|a, b| {
            let longer = a.digits.cmp(&b.digits);
            longer.then(a.alike.total_cmp(&b.alike))
        })
    }
}

/// What is written at the top left of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// No number: a single item, or no item at all.
    Nothing,
    /// A number, but one of its digits is not clear: a wrong total would be worse than none.
    Unclear,
    /// This many.
    Count(u32),
}

/// The number written on the item at `(left, top)` with cases of `case` pixels.
#[must_use]
pub fn read_count(screen: &Picture, (left, top): (f32, f32), case: f32) -> Written {
    let scale = case / FINE;
    let height = digits().first().map_or(0, |digit| digit.height) + START.1;
    let corner = (left - BEFORE * scale, top - BEFORE * scale);
    let white = White::of(screen, corner, scale, 66, height);
    match white.stack() {
        None => Written::Nothing,
        Some(Reading {
            number: None | Some(0),
            ..
        }) => Written::Unclear,
        Some(Reading {
            number: Some(number),
            ..
        }) => Written::Count(number),
    }
}

/// The number written in the middle of the lower part of a troop's card.
#[must_use]
pub(crate) fn read_card_count(screen: &Picture, card: (f32, f32, f32, f32)) -> Written {
    /// Fine pixels a card is high, about: the same digits as on an item, in another place.
    const HIGH: [f32; 3] = [92.0, 98.0, 105.0];
    /// Middle of the number, from the top of the card.
    const MIDDLE: f32 = 0.827;
    /// Fine pixels read on the left of the middle and above it, and columns a number starts in.
    const ROOM: (f32, f32) = (26.0, 15.0);
    const COLUMNS: usize = 26;
    /// Readings this close to the best one have to say the same number.
    const NEAR: f32 = 0.06;
    let (left, top, width, height) = card;
    let readings: Vec<(f32, Option<u32>)> = HIGH
        .iter()
        .flat_map(|high| {
            let scale = height / high;
            let corner = (
                left + width / 2.0 - ROOM.0 * scale,
                top + height * MIDDLE - ROOM.1 * scale,
            );
            let white = White::of(screen, corner, scale, 62, 34);
            (0..START.1)
                .filter_map(|row| white.number_at(row, COLUMNS))
                .collect::<Vec<_>>()
        })
        .collect();
    let Some(best) = readings.iter().map(|one| one.0).max_by(f32::total_cmp) else {
        return Written::Nothing;
    };
    let mut numbers = readings
        .iter()
        .filter(|(alike, _)| *alike >= best - NEAR)
        .filter_map(|(_, number)| *number);
    match numbers.next() {
        Some(number) if number > 0 && numbers.all(|other| other == number) => {
            Written::Count(number)
        }
        _ => Written::Unclear,
    }
}

/// Which version of an orb it is: 1, or 2 and 3 when the game wrote II or III on it.
#[must_use]
pub fn read_version(screen: &Picture, (left, top): (f32, f32), case: f32) -> u8 {
    const PART: (f32, f32) = (0.52, 0.60);
    /// Rows a stroke has, at least.
    const LONG: usize = 9;
    let scale = case / FINE;
    let corner = (left + PART.0 * case, top + PART.1 * case);
    let white = White::of(screen, corner, scale, 32, 22);
    let brightest = white.values.iter().copied().fold(0.0_f32, f32::max);
    if brightest < 120.0 {
        return 1;
    }
    let bright = |x: usize, y: usize| white.values[y * white.width + x] > brightest * BRIGHT;
    // Longest run of bright pixels in each column, and the row it starts at.
    let runs: Vec<(usize, usize)> = (0..white.width)
        .map(|x| {
            let (mut best, mut start) = ((0, 0), 0);
            for y in 0..=white.height {
                if y < white.height && bright(x, y) {
                    continue;
                }
                if y - start > best.0 {
                    best = (y - start, start);
                }
                start = y + 1;
            }
            best
        })
        .collect();
    let mut strokes: Vec<(usize, usize)> = Vec::new();
    let mut before = false;
    for run in &runs {
        let stroke = run.0 >= LONG && run.0 < LONG + 8;
        if stroke && !before {
            strokes.push(*run);
        }
        before = stroke;
    }
    let level = strokes.iter().all(|(_, start)| {
        strokes
            .first()
            .is_some_and(|first| first.1.abs_diff(*start) <= 2)
    });
    match strokes.len() {
        2 | 3 if level => strokes.len() as u8,
        _ => 1,
    }
}

/// Writes `text` on `screen` as the game does, with cases of [`FINE`] pixels.
#[cfg(test)]
pub(crate) fn write(screen: &mut Picture, (mut left, top): (usize, usize), text: &str) {
    for wanted in text.chars() {
        let rows = DIGITS
            .lines()
            .skip_while(|line| !line.starts_with(wanted))
            .skip(1)
            .take_while(|line| line.starts_with('|'));
        let mut width = 0;
        for (y, row) in rows.enumerate() {
            let row = row.trim_matches('|').as_bytes();
            width = row.len();
            for (x, shade) in row.iter().enumerate() {
                let value = SHADES.iter().position(|one| one == shade).unwrap_or(0);
                if value > 1 {
                    let at = ((top + y) * screen.width + left + x) * 4;
                    screen.rgba[at..at + 3].fill((value * 27) as u8);
                }
            }
        }
        left += width - 3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASE: f32 = 64.0;

    /// A dark item with `text` written on it as the game does, and strokes at the bottom right.
    fn item(text: &str, strokes: usize) -> Picture {
        let mut screen = Picture {
            width: 200,
            height: 100,
            rgba: [12, 14, 40, 255].repeat(200 * 100),
        };
        write(&mut screen, (5, 4), text);
        for stroke in 0..strokes {
            for y in 45..57 {
                for x in [44, 45] {
                    let at = (y * screen.width + x + stroke * 5) * 4;
                    screen.rgba[at..at + 3].fill(240);
                }
            }
        }
        screen
    }

    #[test]
    fn read_count_reads_every_digit() {
        for number in [1, 7, 20, 35, 469, 1287, 5000] {
            let screen = item(&number.to_string(), 0);

            assert_eq!(
                read_count(&screen, (0.0, 0.0), CASE),
                Written::Count(number),
                "{number}"
            );
        }
    }

    #[test]
    fn art_with_the_shape_of_a_digit_does_not_hide_the_number() {
        let mut screen = item("20", 0);
        let mut art = item("", 0);
        write(&mut art, (29, 4), "7");
        // Less white than the ink of the game, as the gold of an orb is.
        for (pixel, art) in screen.rgba.iter_mut().zip(&art.rgba) {
            *pixel = (*pixel).max((f32::from(*art) * 0.6) as u8);
        }

        assert_eq!(read_count(&screen, (0.0, 0.0), CASE), Written::Count(20));
    }

    #[test]
    fn an_upright_stroke_of_the_art_is_not_a_one() {
        let mut screen = item("5", 0);
        let is_white = |x: &usize| (0..30).any(|y| screen.rgba[(y * 200 + x) * 4] > 100);
        let end = (0..60).rev().find(is_white).expect("the digit");
        for y in 5..19 {
            for x in end + 5..end + 8 {
                let at = (y * screen.width + x) * 4;
                screen.rgba[at..at + 3].fill(230);
            }
        }

        assert_eq!(read_count(&screen, (0.0, 0.0), CASE), Written::Unclear);
    }

    #[test]
    fn read_count_says_nothing_without_a_number() {
        assert_eq!(read_count(&item("", 0), (0.0, 0.0), CASE), Written::Nothing);
    }

    #[test]
    fn read_count_accepts_an_item_at_the_edge_of_the_screen() {
        assert_eq!(
            read_count(&item("", 0), (190.0, 90.0), CASE),
            Written::Nothing
        );
    }

    #[test]
    fn read_version_counts_the_strokes() {
        for (strokes, version) in [(0, 1), (1, 1), (2, 2), (3, 3)] {
            assert_eq!(
                read_version(&item("12", strokes), (0.0, 0.0), CASE),
                version,
                "{strokes} strokes"
            );
        }
    }
}
