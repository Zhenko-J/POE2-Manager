//! Where the known pictures are: compared at three sizes, from a few pixels a case to enough to
//! tell two runes apart.
//!
//! The game draws an item at a size that only depends on the height of its window, wherever the
//! item is: inventory, stash, currency tab, Favours. Nothing else about the screens is assumed.

use std::{num::NonZero, thread};

use crate::picture::{Picture, Plane};

/// Side of a case of the inventory, for a window this high.
const CASE: (f32, f32) = (52.67, 1080.0);
/// A picture of one case has this many pixels a case, and this many around.
const DRAWN: (f32, f32) = (104.0, 4.0);
/// Pixels a case has at each step of the search.
const STEPS: [usize; 4] = [3, 6, 12, 24];
/// Alikeness from which a place is looked at more closely, at each step.
const PROMISING: [f32; 3] = [0.55, 0.62, 0.0];
/// Pictures still in the race after the first and the second step. The first tells little of a thin item:
/// a few pixels a case, and up to half a pixel off, put a hundred others before it.
const KEPT: [usize; 2] = [300, 8];
/// Pictures placed to a part of a pixel, after the last step.
const FINALISTS: usize = 3;
/// Alikeness from which a picture is said to be there.
const SURE: f32 = 0.70;
/// Two pictures closer than this cannot be told apart.
const CLOSE: f32 = 0.03;
/// How much the part of a picture the number is written on counts.
const UNDER_NUMBER: f32 = 0.05;
/// How much what is around the item counts: the game puts it on something dark.
const AROUND: f32 = 0.15;
/// What the game draws under an item, about.
const GROUND: [f32; 3] = [10.0, 10.0, 30.0];
/// Under this spread of colours, there is no item at all, at each step. A thin dark item nearly fades away in the
/// few pixels of the first.
const FLAT: [f32; 3] = [10.0, 12.0, 12.0];

/// A picture to look for.
#[derive(Debug, Clone)]
pub struct Known {
    /// Given back when it is found.
    pub id: usize,
    /// Columns and rows it takes in the inventory.
    pub cases: (u8, u8),
    /// The picture, as the game's files have it.
    pub picture: Picture,
}

/// A picture found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// The one of [`Known::id`].
    pub id: usize,
    /// Left side, in pixels of the screen.
    pub left: f32,
    /// Top side.
    pub top: f32,
    /// Width of the item.
    pub width: f32,
    /// Height of the item.
    pub height: f32,
    /// How alike they are: 1 is the same.
    pub alike: f32,
    /// How much better than the next picture.
    pub ahead: f32,
    /// The next picture, when it is about as alike.
    pub rival: Option<usize>,
}

/// A picture at one size, ready to be compared.
struct Template {
    width: usize,
    height: usize,
    /// Colours without their average, times how much each counts; the whole has length 1.
    shape: Vec<f32>,
    weights: Vec<f32>,
    total: f32,
    flat: f32,
}

struct Pattern {
    id: usize,
    cases: (usize, usize),
    /// First step of [`STEPS`] it is looked for at.
    first: usize,
    templates: Vec<Template>,
}

/// The known pictures, ready for any screen.
pub struct Finder {
    patterns: Vec<Pattern>,
}

/// The screen at one size.
struct Level {
    plane: Plane,
    squares: Vec<f32>,
}

#[derive(Clone, Copy)]
struct Spot {
    pattern: usize,
    x: usize,
    y: usize,
    alike: f32,
}

impl Finder {
    /// Prepares the pictures: about a millisecond each.
    #[must_use]
    pub fn new(known: &[Known]) -> Self {
        Self::with_hidden(known, |across, down| down < 0.3 && across < 0.75)
    }

    /// Same as [`Finder::new`] for pictures the game writes on elsewhere: `hidden` says where, in
    /// cases from the left and from the top.
    pub(crate) fn with_hidden(known: &[Known], hidden: impl Fn(f32, f32) -> bool) -> Self {
        let patterns = known
            .iter()
            .filter(|one| one.cases.0 > 0 && one.cases.1 > 0)
            .map(|one| {
                let cases = (usize::from(one.cases.0), usize::from(one.cases.1));
                // A large picture says as much with fewer pixels a case.
                let first = usize::from(cases.0 * cases.1 < 4);
                Pattern {
                    id: one.id,
                    cases,
                    first,
                    templates: STEPS[first..first + 3]
                        .iter()
                        .zip(FLAT)
                        .map(|(step, flat)| {
                            Template::new(&one.picture, cases, *step, flat, &hidden)
                        })
                        .collect(),
                }
            })
            .collect();
        Self { patterns }
    }

    /// Side of a case of the inventory on a screen this high.
    #[must_use]
    pub fn case(height: usize) -> f32 {
        height as f32 * CASE.0 / CASE.1
    }

    /// Every known picture on `screen`, the most alike first, with items drawn at `size` times
    /// their usual size (1 but for the largest stash tabs: 0.5).
    #[must_use]
    pub fn find(&self, screen: &Picture, size: f32) -> Vec<Found> {
        let case = Self::case(screen.height) * size;
        let levels: Vec<Level> = STEPS
            .iter()
            .map(|step| Level::new(screen, case / *step as f32))
            .collect();
        let mut found = Vec::new();
        for first in [0, 1] {
            found.extend(self.find_from(first, screen, &levels, case));
        }
        found.sort_by(|a: &Found, b| b.alike.total_cmp(&a.alike));
        let mut kept: Vec<Found> = Vec::new();
        for one in found {
            if !kept.iter().any(|other| overlap(&one, other)) {
                kept.push(one);
            }
        }
        kept
    }

    /// Those looked for from step `first` on.
    fn find_from(&self, first: usize, screen: &Picture, levels: &[Level], case: f32) -> Vec<Found> {
        let patterns: Vec<usize> = (0..self.patterns.len())
            .filter(|index| self.patterns[*index].first == first)
            .collect();
        if patterns.is_empty() {
            return Vec::new();
        }
        let level = &levels[first];
        let best = self.best_everywhere(&patterns, level);
        let places = peaks(&best, level.plane.width, PROMISING[0]);
        let grown = STEPS[first + 1] / STEPS[first];
        let next = &levels[first + 1];
        let last = &levels[first + 2];
        let places = &places;
        in_parallel(places.len(), |index| {
            let (x, y) = places[index];
            let mut race: Vec<Spot> = patterns
                .iter()
                .filter_map(|pattern| self.around(*pattern, 0, level, (x, y), 2))
                .collect();
            keep_best(&mut race, KEPT[0]);
            let mut race: Vec<Spot> = race
                .iter()
                .filter_map(|spot| {
                    self.around(spot.pattern, 1, next, (spot.x * grown, spot.y * grown), 2)
                })
                .collect();
            keep_best(&mut race, KEPT[1]);
            if race.first().is_none_or(|spot| spot.alike < PROMISING[1]) {
                return None;
            }
            let mut race: Vec<Spot> = race
                .iter()
                .filter_map(|spot| self.around(spot.pattern, 2, last, (spot.x * 2, spot.y * 2), 2))
                .collect();
            keep_best(&mut race, FINALISTS);
            let pixel = case / STEPS[first + 2] as f32;
            for spot in &mut race {
                spot.alike = self.between_pixels(spot, screen, pixel);
            }
            keep_best(&mut race, 2);
            let winner = race.first().filter(|spot| spot.alike >= SURE)?;
            let pattern = &self.patterns[winner.pattern];
            let next = race.get(1);
            let ahead = winner.alike - next.map_or(0.0, |second| second.alike);
            Some(Found {
                id: pattern.id,
                left: winner.x as f32 * pixel,
                top: winner.y as f32 * pixel,
                width: pattern.cases.0 as f32 * case,
                height: pattern.cases.1 as f32 * case,
                alike: winner.alike,
                ahead,
                rival: next
                    .filter(|_| ahead < CLOSE)
                    .map(|second| self.patterns[second.pattern].id),
            })
        })
        .into_iter()
        .flatten()
        .collect()
    }

    /// How alike a picture is where it stands exactly: up to half a pixel from the place found,
    /// which is enough to make a small drawing look like another one.
    fn between_pixels(&self, spot: &Spot, screen: &Picture, pixel: f32) -> f32 {
        let template = &self.patterns[spot.pattern].templates[2];
        let place = |at: usize, part: f32| (at as f32 + part) * pixel;
        let parts = || [-0.4, 0.0, 0.4].into_iter();
        parts()
            .flat_map(|down| parts().map(move |across| (across, down)))
            .filter(|parts| *parts != (0.0, 0.0))
            .filter_map(|(across, down)| {
                let corner = (place(spot.x, across), place(spot.y, down));
                let (width, height) = (template.width, template.height);
                let plane = Plane::of_part(screen, corner, pixel, width, height);
                template.compare(&Level::of(plane), 0, 0)
            })
            .fold(spot.alike, f32::max)
    }

    /// The best alikeness at each place of `level`, whatever the picture.
    fn best_everywhere(&self, patterns: &[usize], level: &Level) -> Vec<f32> {
        let width = level.plane.width;
        in_parallel(level.plane.height, |y| {
            (0..width)
                .map(|x| {
                    if level.is_flat(x, y) {
                        return 0.0;
                    }
                    patterns
                        .iter()
                        .filter_map(|index| self.patterns[*index].templates[0].compare(level, x, y))
                        .fold(0.0_f32, f32::max)
                })
                .collect::<Vec<f32>>()
        })
        .concat()
    }

    /// The best place for one picture, at most `reach` pixels from `(x, y)`.
    fn around(
        &self,
        pattern: usize,
        step: usize,
        level: &Level,
        (x, y): (usize, usize),
        reach: usize,
    ) -> Option<Spot> {
        let template = &self.patterns[pattern].templates[step];
        let mut best: Option<Spot> = None;
        for y in y.saturating_sub(reach)..=y + reach {
            for x in x.saturating_sub(reach)..=x + reach {
                let Some(alike) = template.compare(level, x, y) else {
                    continue;
                };
                if best.is_none_or(|spot| alike > spot.alike) {
                    best = Some(Spot {
                        pattern,
                        x,
                        y,
                        alike,
                    });
                }
            }
        }
        best
    }
}

impl Template {
    fn new(
        picture: &Picture,
        cases: (usize, usize),
        step: usize,
        flat: f32,
        hidden: &impl Fn(f32, f32) -> bool,
    ) -> Self {
        let (width, height) = (cases.0 * step, cases.1 * step);
        // The picture may be larger or smaller than usual: its own width says how much.
        let pixels = picture.width as f32 / (cases.0 as f32 * DRAWN.0 + DRAWN.1);
        let (scale, margin) = (DRAWN.0 * pixels / step as f32, DRAWN.1 * pixels / 2.0);
        let opacity = Picture {
            width: picture.width,
            height: picture.height,
            rgba: picture
                .rgba
                .chunks_exact(4)
                .flat_map(|p| [p[3], p[3], p[3], 255])
                .collect(),
        };
        let coloured = Picture {
            width: picture.width,
            height: picture.height,
            rgba: picture
                .rgba
                .chunks_exact(4)
                .flat_map(|p| {
                    let part = f32::from(p[3]) / 255.0;
                    let mix = |value: u8, ground: f32| {
                        (f32::from(value) * part + ground * (1.0 - part)) as u8
                    };
                    [
                        mix(p[0], GROUND[0]),
                        mix(p[1], GROUND[1]),
                        mix(p[2], GROUND[2]),
                        255,
                    ]
                })
                .collect(),
        };
        let at = |source: &Picture| Plane::of(source, (margin, margin), scale, width, height).rgb;
        let (colours, opacity) = (at(&coloured), at(&opacity));
        let mut weights = vec![0.0_f32; colours.len()];
        for (index, weight) in weights.iter_mut().enumerate() {
            let (x, y) = (index / 3 % width, index / 3 / width);
            let (across, down) = (x as f32 / step as f32, y as f32 / step as f32);
            *weight = AROUND + (1.0 - AROUND) * opacity[index] / 255.0;
            if hidden(across, down) {
                *weight *= UNDER_NUMBER;
            }
        }
        let total: f32 = weights.iter().sum();
        let average = colours
            .iter()
            .zip(&weights)
            .map(|(c, w)| c * w)
            .sum::<f32>()
            / total;
        let length = colours
            .iter()
            .zip(&weights)
            .map(|(c, w)| w * (c - average).powi(2))
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        let shape = colours
            .iter()
            .zip(&weights)
            .map(|(c, w)| w * (c - average) / length)
            .collect();
        Self {
            width,
            height,
            shape,
            weights,
            total,
            flat,
        }
    }

    /// How alike this picture and the screen at `(x, y)` are; brightness and contrast do not
    /// count. `None`: it would go out of the screen.
    fn compare(&self, level: &Level, x: usize, y: usize) -> Option<f32> {
        let plane = &level.plane;
        if x + self.width > plane.width || y + self.height > plane.height {
            return None;
        }
        let row = self.width * 3;
        let (mut product, mut sum, mut square) = (0.0_f32, 0.0_f32, 0.0_f32);
        for line in 0..self.height {
            let start = ((y + line) * plane.width + x) * 3;
            let (here, squares) = (
                &plane.rgb[start..start + row],
                &level.squares[start..start + row],
            );
            let shape = &self.shape[line * row..(line + 1) * row];
            let weights = &self.weights[line * row..(line + 1) * row];
            product += dot(shape, here);
            sum += dot(weights, here);
            square += dot(weights, squares);
        }
        let spread = square - sum * sum / self.total;
        // Nearly one colour: anything would look alike.
        if spread < self.total * self.flat * self.flat {
            return Some(0.0);
        }
        Some(product / spread.sqrt())
    }
}

/// Sum of the products, eight at a time: written so that the compiler uses wide registers.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0_f32; 8];
    let (a_parts, b_parts) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = a_parts
        .remainder()
        .iter()
        .zip(b_parts.remainder())
        .map(|(a, b)| a * b)
        .sum();
    for (a, b) in a_parts.zip(b_parts) {
        for ((sum, a), b) in sums.iter_mut().zip(a).zip(b) {
            *sum += a * b;
        }
    }
    sums.iter().sum::<f32>() + rest
}

impl Level {
    fn new(screen: &Picture, scale: f32) -> Self {
        let size = |pixels: usize| ((pixels as f32 / scale) as usize).max(1);
        let plane = Plane::of(
            screen,
            (0.0, 0.0),
            scale,
            size(screen.width),
            size(screen.height),
        );
        Self::of(plane)
    }

    fn of(plane: Plane) -> Self {
        let squares = plane.rgb.iter().map(|value| value * value).collect();
        Self { plane, squares }
    }

    /// Whether the few pixels from `(x, y)` on are all dark: no item starts there.
    fn is_flat(&self, x: usize, y: usize) -> bool {
        let plane = &self.plane;
        (0..3).all(|down| {
            (0..3).all(|across| {
                let (x, y) = (x + 1 + across, y + 1 + down);
                x >= plane.width
                    || y >= plane.height
                    || plane.rgb[(y * plane.width + x) * 3..][..3]
                        .iter()
                        .all(|value| *value < 26.0)
            })
        })
    }
}

/// Places better than those next to them. Only those: a drawing of the game half a case away must
/// not hide an item.
fn peaks(best: &[f32], width: usize, from: f32) -> Vec<(usize, usize)> {
    const REACH: usize = 1;
    let height = best.len() / width;
    let mut places = Vec::new();
    for (index, alike) in best.iter().enumerate() {
        if *alike < from {
            continue;
        }
        let (x, y) = (index % width, index / width);
        let beaten = (y.saturating_sub(REACH)..=(y + REACH).min(height - 1)).any(|other_y| {
            (x.saturating_sub(REACH)..=(x + REACH).min(width - 1)).any(|other_x| {
                let other = other_y * width + other_x;
                best[other] > *alike || (best[other] == *alike && other < index)
            })
        });
        if !beaten {
            places.push((x, y));
        }
    }
    places
}

fn keep_best(spots: &mut Vec<Spot>, count: usize) {
    spots.sort_by(|a, b| b.alike.total_cmp(&a.alike));
    spots.truncate(count);
}

/// Whether two finds are about the same item: they share more than a third of the smaller one.
fn overlap(a: &Found, b: &Found) -> bool {
    let shared = |from_a: f32, long_a: f32, from_b: f32, long_b: f32| {
        ((from_a + long_a).min(from_b + long_b) - from_a.max(from_b)).max(0.0)
    };
    let common =
        shared(a.left, a.width, b.left, b.width) * shared(a.top, a.height, b.top, b.height);
    common > (a.width * a.height).min(b.width * b.height) / 3.0
}

/// `work` for each number under `count`, in order, on half of the processor: the game needs
/// the other half.
fn in_parallel<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .div_ceil(2)
        .min(count.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, T)> = thread::scope(|scope| {
        let hands: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if index >= count {
                            return mine;
                        }
                        mine.push((index, work(index)));
                    }
                })
            })
            .collect();
        hands
            .into_iter()
            .flat_map(|hand| match hand.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, value)| value).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A round picture of its own, different for each `seed`.
    fn drawn(seed: usize, cases: (u8, u8)) -> Picture {
        let size = |cases: u8| usize::from(cases) * 104 + 4;
        let (width, height) = (size(cases.0), size(cases.1));
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let across = x as f32 / width as f32 - 0.5;
                let down = y as f32 / height as f32 - 0.5;
                let wave = |step: usize| {
                    let turn = (seed * 7 + step * 3) as f32;
                    ((across * (9.0 + turn % 5.0) + down * (4.0 + turn % 11.0) + turn).sin() * 90.0
                        + 130.0) as u8
                };
                let inside = across * across + down * down < 0.24;
                rgba.extend([wave(1), wave(2), wave(3), if inside { 255 } else { 0 }]);
            }
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    fn known(count: usize) -> Vec<Known> {
        (0..count)
            .map(|id| Known {
                id,
                cases: (1, 1),
                picture: drawn(id, (1, 1)),
            })
            .collect()
    }

    /// `picture` drawn on `screen` with cases of `case` pixels.
    fn put(screen: &mut Picture, picture: &Picture, (left, top): (usize, usize), case: f32) {
        let scale = 104.0 / case;
        let side = |pixels: usize| ((pixels as f32 - 4.0) / scale) as usize;
        for y in 0..side(picture.height) {
            for x in 0..side(picture.width) {
                let from = |at: usize| (at as f32 * scale) as usize + 2;
                let pixel = &picture.rgba[(from(y) * picture.width + from(x)) * 4..][..4];
                if pixel[3] > 0 {
                    let at = ((top + y) * screen.width + left + x) * 4;
                    screen.rgba[at..at + 3].copy_from_slice(&pixel[..3]);
                }
            }
        }
    }

    fn dark(width: usize, height: usize) -> Picture {
        Picture {
            width,
            height,
            rgba: [10, 10, 30, 255].repeat(width * height),
        }
    }

    #[test]
    fn find_gives_each_item_and_its_place() {
        let known = known(12);
        let mut screen = dark(960, 540);
        let case = Finder::case(540);
        for (id, place) in [(3, (100, 80)), (7, (400, 301)), (11, (700, 450))] {
            put(&mut screen, &known[id].picture, place, case);
        }

        let mut found = Finder::new(&known).find(&screen, 1.0);
        found.sort_by_key(|one| one.id);

        let places: Vec<_> = found
            .iter()
            .map(|one| (one.id, (one.left / 4.0).round(), (one.top / 4.0).round()))
            .collect();
        assert_eq!(
            places,
            [(3, 25.0, 20.0), (7, 100.0, 75.0), (11, 175.0, 113.0)]
        );
    }

    #[test]
    fn find_recognises_an_item_between_two_pixels_as_well() {
        let known = known(12);
        let finder = Finder::new(&known);
        let case = Finder::case(1080);
        for step in 0..6 {
            let mut screen = dark(400, 1080);
            let place = (100 + step, 400 + step);
            put(&mut screen, &known[5].picture, place, case);

            let found = finder.find(&screen, 1.0);

            let alike = found.iter().find(|one| one.id == 5).map(|one| one.alike);
            assert!(alike.is_some_and(|alike| alike > 0.97), "{step}: {alike:?}");
        }
    }

    #[test]
    fn find_sees_an_item_of_several_cases_once() {
        let tall = Known {
            id: 40,
            cases: (2, 3),
            picture: drawn(40, (2, 3)),
        };
        let mut screen = dark(960, 540);
        put(&mut screen, &tall.picture, (300, 200), Finder::case(540));

        let found = Finder::new(&[tall]).find(&screen, 1.0);

        assert_eq!(found.iter().map(|one| one.id).collect::<Vec<_>>(), [40]);
    }

    /// Two thin dark strokes that cross: next to nothing in the few pixels of the first step.
    fn thin(id: usize) -> Known {
        let mut picture = drawn(id, (1, 1));
        for y in 0..picture.height {
            for x in 0..picture.width {
                let near = |a: usize, b: usize| a.abs_diff(b) < 6;
                let stroke = (20..88).contains(&x) && (near(x, y) || near(x + y, 108));
                let pixel = if stroke { [70, 62, 58, 255] } else { [0; 4] };
                picture.rgba[(y * picture.width + x) * 4..][..4].copy_from_slice(&pixel);
            }
        }
        Known {
            id,
            cases: (1, 1),
            picture,
        }
    }

    #[test]
    fn find_does_not_lose_a_thin_dark_item_among_many() {
        let mut known = known(200);
        known.push(thin(200));
        let finder = Finder::new(&known);
        let case = Finder::case(1080);
        for step in 0..6 {
            let mut screen = dark(400, 1080);
            put(
                &mut screen,
                &known[200].picture,
                (100 + step * 3, 400 + step * 5),
                case,
            );

            let found = finder.find(&screen, 1.0);

            assert_eq!(
                found.iter().map(|one| one.id).collect::<Vec<_>>(),
                [200],
                "{step}"
            );
        }
    }

    #[test]
    fn find_gives_nothing_on_an_empty_screen() {
        assert_eq!(Finder::new(&known(3)).find(&dark(640, 360), 1.0), []);
    }

    #[test]
    fn find_accepts_a_screen_smaller_than_an_item() {
        assert_eq!(Finder::new(&known(3)).find(&dark(4, 4), 1.0), []);
    }
}
