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
                });
            }
        }
        digits.iter_mut().for_each(Digit::prepare);
        digits
    })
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
    let best = (0..START.1)
        .filter_map(|row| white.number_at(row, START.0))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    written(best)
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

fn written(best: Option<(f32, Option<u32>)>) -> Written {
    match best {
        None => Written::Nothing,
        Some((_, None | Some(0))) => Written::Unclear,
        Some((_, Some(number))) => Written::Count(number),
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
