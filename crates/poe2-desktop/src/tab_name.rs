//! Which tab of the stash is open: its name and its colour, from a picture of the game.
//!
//! The open tab is found by its drawing, not by its text: it is the only one that runs into the
//! frame of the square, in the same colour. Its name is then read alone, several times.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use crate::read_text::{TextLine, TextReader, part};
use poe2_screen::Picture;

/// Sizes below are in pixels of a window this high: the game draws the panel in proportion.
const SCREEN: f32 = 1080.0;
/// Middle of the left side of the frame, from the left of the window.
const FRAME: f32 = 15.5;
/// Middle of its right side.
const RIGHT: f32 = 649.5;
/// Rows where the colour of the frame is looked at: below the names, above its bottom.
const SIDE: (f32, f32) = (185.0, 750.0);
/// Between two rows looked at.
const STEP: f32 = 2.0;
/// Where the top of the frame can be: under one row of names (seen at 118 and 124.5), and under
/// two (seen at 160 and 166.5).
const TOPS: [(f32, f32); 2] = [(114.0, 128.5), (156.5, 170.5)];
/// The top of the frame, from left to right, without its corners.
const ACROSS: (f32, f32) = (24.0, 641.0);
/// How far a colour can be from the one of the frame: this much, and a share of its brightness.
const NEAR: (f32, f32) = (10.0, 0.25);
/// Part of the top of the frame that must be seen for there to be a stash.
const SEEN: f32 = 0.3;
/// Narrowest tab: one letter makes it 48 wide.
const NARROW: f32 = 40.0;
/// The square a tab is drawn in, below the middle of the top of its frame.
const BELOW: f32 = 1.5;
/// Top border of a tab, above the frame: seen at 26.5.
const BORDER: (f32, f32) = (24.5, 29.0);
/// The text of a tab: its top and its bottom, above the frame.
const TEXT: (f32, f32) = (24.0, 3.0);

/// What the heading of the stash says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTab {
    /// Title of the panel, as read: `Stash`, `Réserve`... A merchant and a guild have another one.
    /// Empty: not read.
    pub title: String,
    /// Name of the open tab. Empty: the tab is in plain sight, but its name could not be read for
    /// sure.
    pub name: String,
    /// Colour the player gave it (from the frame of the tab), coarse enough to be the same from one
    /// picture to the next.
    pub color: [u8; 3],
}

/// The picture, looked at in pixels of a window [`SCREEN`] high.
struct View<'a> {
    picture: &'a Picture,
    unit: f32,
}

impl<'a> View<'a> {
    /// `picture` is the left part of the window, as high as it.
    fn of(picture: &'a Picture) -> Self {
        Self {
            picture,
            unit: picture.height as f32 / SCREEN,
        }
    }

    /// Black outside of the picture.
    fn pixel(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = ((x * self.unit) as usize, (y * self.unit) as usize);
        if x >= self.picture.width || y >= self.picture.height {
            return [0.0; 3];
        }
        let at = (y * self.picture.width + x) * 4;
        [0, 1, 2].map(|channel| f32::from(self.picture.rgba[at + channel]))
    }

    /// From `from` to `to`, one pixel of the picture after the other.
    fn along(&self, from: f32, to: f32) -> impl Iterator<Item = f32> + use<> {
        let unit = self.unit;
        let count = ((to - from) * unit).max(0.0) as usize;
        (0..=count).map(move |at| from + at as f32 / unit)
    }
}

fn brightness(color: [f32; 3]) -> f32 {
    color[0].max(color[1]).max(color[2])
}

fn is_near(color: [f32; 3], frame: [f32; 3]) -> bool {
    let limit = NEAR.0 + brightness(frame) * NEAR.1;
    color.iter().zip(frame).all(|(a, b)| (a - b).abs() < limit)
}

/// The colour of the left side of the frame. A panel over a part of it makes that part darker: the
/// brightest colour seen often enough is the right one.
fn frame_color(view: &View) -> Option<[f32; 3]> {
    side_color(view, FRAME)
}

/// The colour of the side of the frame whose middle is there.
fn side_color(view: &View, middle: f32) -> Option<[f32; 3]> {
    /// Part of the side that must be in plain sight.
    const ENOUGH: f32 = 0.07;
    let mut seen: Vec<[f32; 3]> = Vec::new();
    let mut y = SIDE.0;
    while y < SIDE.1 && ((y * view.unit) as usize) < view.picture.height {
        let brightest = view
            .along(middle - 1.5, middle + 1.5)
            .map(|x| view.pixel(x, y))
            .max_by(|a, b| brightness(*a).total_cmp(&brightness(*b)))?;
        seen.push(brightest);
        y += STEP;
    }
    seen.sort_by(|a, b| brightness(*b).total_cmp(&brightness(*a)));
    let enough = ((seen.len() as f32 * ENOUGH) as usize).max(8);
    let same = |color: &[f32; 3]| -> Vec<[f32; 3]> {
        let near = |other: &&[f32; 3]| color.iter().zip(*other).all(|(a, b)| (a - b).abs() < 9.0);
        seen.iter().filter(near).copied().collect()
    };
    let group = seen.iter().map(same).find(|group| group.len() >= enough)?;
    // The middle of each channel: a few rows that differ do not move it.
    Some([0, 1, 2].map(|channel| {
        let mut values: Vec<f32> = group.iter().map(|color| color[channel]).collect();
        values.sort_by(f32::total_cmp);
        values[values.len() / 2]
    }))
}

/// The middle of the top of the frame, below the lowest row of names.
fn frame_top(view: &View, frame: [f32; 3]) -> Option<f32> {
    let share = |y: f32| {
        let is_line =
            |x: &f32| is_near(view.pixel(*x, y), frame) && !is_near(view.pixel(*x, y + 4.0), frame);
        let count = view.along(ACROSS.0, ACROSS.1).count().max(1);
        view.along(ACROSS.0, ACROSS.1).filter(is_line).count() as f32 / count as f32
    };
    TOPS.iter().rev().find_map(|(from, to)| {
        let rows: Vec<(f32, f32)> = view.along(*from, *to).map(|y| (y, share(y))).collect();
        let best = rows.iter().map(|row| row.1).fold(SEEN, f32::max);
        let line = || rows.iter().filter(|row| row.1 >= best * 0.8);
        let (first, last) = (line().next()?, line().next_back()?);
        Some(f32::midpoint(first.0, last.0))
    })
}

/// Columns of the colour of the frame in a row, without the gaps of the noise: their first and last.
fn runs(view: &View, frame: [f32; 3], y: f32) -> Vec<(f32, f32)> {
    /// Longest gap in a run.
    const GAP: f32 = 2.5;
    let mut runs: Vec<(f32, f32)> = Vec::new();
    for x in view.along(ACROSS.0, ACROSS.1) {
        if !is_near(view.pixel(x, y), frame) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if x - run.1 <= GAP => run.1 = x,
            _ => runs.push((x, x)),
        }
    }
    runs
}

/// The open tab: its left and right sides, and the top of the frame below it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TabBox {
    left: f32,
    right: f32,
    top: f32,
}

/// The open tab, when all of it is seen: the only one that goes down to the frame in its colour.
fn open_box(view: &View, frame: [f32; 3]) -> Option<TabBox> {
    /// Just above the frame, where the closed tabs are dark.
    const FOOT: f32 = 2.5;
    let top = frame_top(view, frame)?;
    let whole = |run: &(f32, f32)| {
        let tab = TabBox {
            left: run.0,
            right: run.1,
            top,
        };
        (run.1 - run.0 >= NARROW && is_whole(view, frame, tab)).then_some(tab)
    };
    let mut tabs = runs(view, frame, top - FOOT)
        .iter()
        .filter_map(whole)
        .collect::<Vec<_>>();
    if tabs.len() == 1 { tabs.pop() } else { None }
}

/// Whether nothing covers a part of this tab, and the arrows beside the names do not cut it.
fn is_whole(view: &View, frame: [f32; 3], tab: TabBox) -> bool {
    /// How much wider the foot of a tab is than the tab, on each side: seen from 1.5 to 4. A tab
    /// cut by the arrows beside the names has straight sides.
    const FLARE: std::ops::Range<f32> = 0.7..7.0;
    let share = |from: f32, to: f32, y: f32, is_it: &dyn Fn([f32; 3]) -> bool| {
        let (from, to) = (from.max(ACROSS.0), to.min(ACROSS.1));
        let count = view.along(from, to).count().max(1);
        let right = view.along(from, to).filter(|x| is_it(view.pixel(*x, y)));
        right.count() as f32 / count as f32
    };
    let of_frame = |color: [f32; 3]| is_near(color, frame);
    // The frame goes on at both sides, and there is nothing right beside the tab.
    let goes_on = |from: f32, to: f32| {
        [-0.7, 0.0, 0.7]
            .iter()
            .any(|down| share(from, to, tab.top + down, &of_frame) > 0.5)
    };
    let is_alone = |from: f32, to: f32| share(from, to, tab.top - 4.0, &of_frame) < 0.35;
    let is_beside = goes_on(tab.left - 12.0, tab.left - 5.0)
        && goes_on(tab.right + 5.0, tab.right + 12.0)
        && is_alone(tab.left - 7.0, tab.left - 4.0)
        && is_alone(tab.right + 4.0, tab.right + 7.0);
    // Its top is seen: of the same colour, or whitish when the tab sells its items.
    let is_border = |color: [f32; 3]| {
        let bright = brightness(color);
        let grey = color.iter().copied().fold(f32::MAX, f32::min) > 0.75 * bright;
        bright > 0.75 * brightness(frame) && (grey || of_frame(color))
    };
    let has_border = view
        .along(tab.top - BORDER.1, tab.top - BORDER.0)
        .any(|y| share(tab.left + 10.0, tab.right - 8.0, y, &is_border) > 0.85);
    // Its sides are drawn: it is wider where it meets the frame.
    let reach = |y: f32| {
        let runs = runs(view, frame, y);
        let mut runs = runs
            .iter()
            .filter(|run| run.1 > tab.left && run.0 < tab.right);
        let first = runs.next()?;
        Some((first.0, runs.next_back().unwrap_or(first).1))
    };
    // The letters hide the end of a cut tab at some heights, never at all of them.
    let body = view
        .along(tab.top - 20.0, tab.top - 5.0)
        .filter_map(reach)
        .fold((tab.right, tab.left), |body, run| {
            (
                body.0.min(run.0.max(tab.left)),
                body.1.max(run.1.min(tab.right)),
            )
        });
    let is_drawn = view
        .along(tab.top - 3.0, tab.top)
        .filter_map(reach)
        .any(|foot| FLARE.contains(&(body.0 - foot.0)) && FLARE.contains(&(foot.1 - body.1)));
    is_beside && has_border && is_drawn
}

/// The text of a tab alone, black on white, whatever the colours of the text and of the tab.
fn name_ink(view: &View, tab: TabBox) -> Option<Picture> {
    /// Beside the text: the end of a tab, where nothing is ever drawn.
    const EMPTY: (f32, f32) = (11.0, 6.0);
    /// Difference with the tab from which a pixel is text, as a share of the one of the text.
    const FROM: f32 = 0.25;
    let from = |x: f32| (x * view.unit).round();
    let corner = (from(tab.left + 10.0), from(tab.top - TEXT.0));
    let end = (from(tab.right - 5.0), from(tab.top - TEXT.1));
    let mut text = part(view.picture, corner, (end.0 - corner.0, end.1 - corner.1))?;
    let width = text.width;
    let light = |pixel: &[u8]| light([0, 1, 2].map(|channel| f32::from(pixel[channel])));
    // A tab is lighter at its foot: each row is compared with its own end.
    let empty = (from(tab.right - EMPTY.0) - corner.0) as usize
        ..((from(tab.right - EMPTY.1) - corner.0) as usize).min(width);
    let mut apart: Vec<f32> = Vec::with_capacity(width * text.height);
    for row in text.rgba.chunks_exact(width * 4) {
        let own: f32 = empty.clone().map(|x| light(&row[x * 4..])).sum();
        let own = own / empty.len().max(1) as f32;
        apart.extend(row.chunks_exact(4).map(|pixel| light(pixel) - own));
    }
    let until = icon(view, tab).map_or(width, |icon| (from(icon) - corner.0).max(0.0) as usize);
    let known = |at: usize| at % width < until;
    // Text is lighter than its tab, or darker: whichever is seen more.
    let side = |sign: f32| -> f32 {
        let one =
            |(at, value): (usize, &f32)| (known(at) && value * sign > 25.0).then_some(value * sign);
        apart.iter().enumerate().filter_map(one).sum()
    };
    let sign = if side(1.0) > side(-1.0) { 1.0 } else { -1.0 };
    let mut most: Vec<f32> = apart
        .iter()
        .enumerate()
        .filter(|(at, _)| known(*at))
        .map(|(_, value)| value * sign)
        .collect();
    most.sort_by(|a, b| b.total_cmp(a));
    let full = most.get(most.len() / 40).copied()?.max(30.0);
    for (at, pixel) in text.rgba.chunks_exact_mut(4).enumerate() {
        let share = if known(at) {
            (apart[at] * sign / full - FROM) / (0.9 - FROM)
        } else {
            0.0
        };
        let grey = 255 - (share.clamp(0.0, 1.0) * 255.0) as u8;
        pixel.copy_from_slice(&[grey, grey, grey, 255]);
    }
    Some(text)
}

/// How much light a colour has.
fn light(color: [f32; 3]) -> f32 {
    0.3 * color[0] + 0.59 * color[1] + 0.11 * color[2]
}

/// The left side of the hourglass the game draws at the end of a tab made for one kind of item: a
/// light drawing on a brown disc.
fn icon(view: &View, tab: TabBox) -> Option<f32> {
    /// How much lighter than its disc the drawing is: seen from 97 to 194, and at most at 44 in a
    /// tab that ends with letters.
    const LIGHTER: f32 = 72.0;
    /// How far the colour of the disc is from the one of the tab.
    const APART: f32 = 25.0;
    /// Its middle, from the right of the tab and above the frame.
    const PLACE: (f32, f32) = (22.5, 14.0);
    /// Narrowest tab with one: 56 wide with one letter.
    const NARROW: f32 = 52.0;
    /// Points of the drawing, and points of the disc around it, from its middle.
    const DRAWN: [(f32, f32); 6] = [
        (-3.0, -4.2),
        (0.0, -4.2),
        (3.0, -4.2),
        (-3.0, 4.2),
        (0.0, 4.2),
        (3.0, 4.2),
    ];
    const DISC: [(f32, f32); 6] = [
        (-5.3, 0.0),
        (5.3, 0.0),
        (0.0, -6.0),
        (0.0, 6.0),
        (-4.3, 0.0),
        (4.3, 0.0),
    ];
    if tab.right - tab.left < NARROW {
        return None;
    }
    let mut best = 0.0_f32;
    for right in -4..=4_i16 {
        for down in -4..=4_i16 {
            let middle = (
                tab.right - PLACE.0 + f32::from(right) / 2.0,
                tab.top - PLACE.1 + f32::from(down) / 2.0,
            );
            let at = |(x, y): &(f32, f32)| view.pixel(middle.0 + x, middle.1 + y);
            let drawn: f32 = DRAWN.iter().map(|point| light(at(point))).sum::<f32>() / 6.0;
            let disc: f32 = DISC.iter().map(|point| light(at(point))).sum::<f32>() / 6.0;
            // Brown, and not the colour of a red tab between two letters.
            let is_disc = |point: &&(f32, f32)| {
                let color = at(point);
                let own = view.pixel(tab.right - 8.0, middle.1 + point.1);
                let apart = color.iter().zip(own).map(|(a, b)| (a - b).abs());
                color[1] < 0.68 * color[0]
                    && color[2] < 0.5 * color[0]
                    && apart.fold(0.0, f32::max) > APART
            };
            if DISC.iter().filter(is_disc).count() >= 5 {
                best = best.max(drawn - disc);
            }
        }
    }
    (best > LIGHTER).then_some(tab.right - 32.0)
}

/// How a name is read: how many times side by side, with how much space between, and at which size.
/// Windows does not see a letter alone, but sees the same one three times.
const WAYS: [(usize, f32, f32); 10] = [
    (3, 2.5, 2.0),
    (1, 0.0, 2.0),
    (3, 8.0, 2.5),
    (1, 0.0, 1.5),
    (3, 8.0, 1.5),
    (1, 0.0, 2.7),
    (3, 2.5, 3.0),
    (4, 5.0, 2.0),
    (3, 2.5, 1.5),
    (5, 2.5, 2.0),
];
/// How many of them are enough for a long name, which costs more and is read better.
const FEW: usize = 6;
/// A long name.
const LONG: f32 = 60.0;
/// How many readings must say the same thing, when no other says anything else, and when one does.
const AGREED: (usize, usize) = (3, 5);

/// The name in `ink`, the text of a tab. Empty when the readings do not agree.
fn name_of(reader: &TextReader, ink: &Picture, unit: f32) -> windows::core::Result<String> {
    let Some((ink, height)) = trimmed(ink) else {
        return Ok(String::new());
    };
    let ways = if ink.width as f32 / unit > LONG {
        FEW
    } else {
        WAYS.len()
    };
    let mut readings: Vec<String> = Vec::new();
    for (times, space, size) in &WAYS[..ways] {
        let row = repeated(
            &ink,
            *times,
            (space * unit) as usize,
            (12.0 * unit) as usize,
        );
        let words = reader.read(&row, size / unit)?;
        let Some(reading) = reading(words, *times) else {
            return Ok(String::new());
        };
        readings.push(reading);
    }
    Ok(agreed(&readings, height as f32 / unit))
}

/// What a row with a name repeated `times` times says: the name once. Empty: nothing was seen.
/// `None`: it is not the same everywhere.
fn reading(mut words: Vec<TextLine>, times: usize) -> Option<String> {
    words.sort_by(|a, b| a.left.total_cmp(&b.left));
    // Most symbols that stand apart are seen as another one each time, or not at all.
    let words: Vec<&str> = words
        .iter()
        .map(|word| word.text.as_str())
        .filter(|word| *word == "&" || word.chars().any(char::is_alphanumeric))
        .collect();
    if words.len().is_multiple_of(times) {
        let mut parts = words.chunks((words.len() / times).max(1));
        let first = parts.next().unwrap_or_default();
        if parts.all(|part| part == first) {
            return Some(first.join(" "));
        }
    }
    // Too close for the spaces to mean something.
    let all: Vec<char> = words.concat().chars().collect();
    if !all.len().is_multiple_of(times) {
        return None;
    }
    let mut parts = all.chunks(all.len() / times);
    let first = parts.next()?;
    parts
        .all(|part| part == first)
        .then(|| first.iter().collect())
}

/// The name all `readings` give, for a text `height` high.
fn agreed(readings: &[String], height: f32) -> String {
    let key = |text: &str| text.replace(' ', "").to_lowercase();
    let seen: Vec<&String> = readings.iter().filter(|text| !text.is_empty()).collect();
    let same = |text: &str| seen.iter().filter(|other| key(other) == key(text)).count();
    let Some(first) = seen.iter().max_by_key(|text| same(text)) else {
        return String::new();
    };
    let enough = match seen.len() - same(first) {
        0 => AGREED.0,
        1 => AGREED.1,
        _ => return String::new(),
    };
    if same(first) < enough {
        return String::new();
    }
    let mut letters = first.chars();
    if let (Some(letter), None) = (letters.next(), letters.next()) {
        return alone(letter, height).map(String::from).unwrap_or_default();
    }
    // Capitals and spaces: as most readings have them.
    let count = |text: &String| seen.iter().filter(|other| **other == text).count();
    let mut best = *first;
    for text in &seen {
        if (count(text), text.len()) > (count(best), best.len()) {
            best = text;
        }
    }
    best.clone()
}

/// A letter with nothing beside it to compare its size with: `height` tells `C` from `c`.
fn alone(letter: char, height: f32) -> Option<char> {
    /// Between a small letter (8 to 9.5 high) and a capital (12.5 to 13.5).
    const CAPITAL: f32 = 11.5;
    /// Between a 1 (11 to 12) and a capital I or a small L.
    const ONE: f32 = 12.3;
    /// Letters drawn the same way, large or small.
    const ALIKE: &str = "cosuvwxz";
    let is_capital = height >= CAPITAL;
    match letter {
        '0' | 'o' | 'O' => is_capital.then_some('O'),
        '1' => (height < ONE).then_some('1'),
        'l' | 'I' | 'i' | '|' => None,
        _ if ALIKE.contains(letter.to_ascii_lowercase()) => Some(if is_capital {
            letter.to_ascii_uppercase()
        } else {
            letter.to_ascii_lowercase()
        }),
        _ => Some(letter),
    }
}

/// `ink` without the white at its left and right, and how high what it says is.
fn trimmed(ink: &Picture) -> Option<(Picture, usize)> {
    let is_ink = |x: usize, y: usize| ink.rgba[(y * ink.width + x) * 4] < 128;
    let mut columns = (0..ink.width).filter(|x| (0..ink.height).any(|y| is_ink(*x, y)));
    let mut rows = (0..ink.height).filter(|y| (0..ink.width).any(|x| is_ink(x, *y)));
    let (left, top) = (columns.next()?, rows.next()?);
    let (right, bottom) = (
        columns.next_back().unwrap_or(left),
        rows.next_back().unwrap_or(top),
    );
    let all = part(
        ink,
        (left as f32, 0.0),
        ((right - left + 1) as f32, ink.height as f32),
    )?;
    Some((all, bottom - top + 1))
}

/// `ink` side by side `times` times, with white around.
fn repeated(ink: &Picture, times: usize, space: usize, around: usize) -> Picture {
    let width = (ink.width + space) * times + 2 * around;
    let height = ink.height + 2 * around;
    let mut rgba = vec![255; width * height * 4];
    for (y, row) in ink.rgba.chunks_exact(ink.width * 4).enumerate() {
        for time in 0..times {
            let at = ((y + around) * width + around + time * (ink.width + space)) * 4;
            rgba[at..at + row.len()].copy_from_slice(row);
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}

/// The title of the panel, black on a golden band. Empty when it is covered.
fn title(reader: &TextReader, view: &View) -> windows::core::Result<String> {
    /// The band without its ornaments: left, top, width, height.
    const BAND: (f32, f32, f32, f32) = (228.0, 58.0, 210.0, 25.0);
    /// Light of what is surely text, and of what surely is not.
    const RANGE: (f32, f32) = (35.0, 105.0);
    let corner = (BAND.0 * view.unit, BAND.1 * view.unit);
    let reach = (BAND.2 * view.unit, BAND.3 * view.unit);
    let Some(gold) = part(view.picture, corner, reach) else {
        return Ok(String::new());
    };
    let mut band = gold.clone();
    let mut bright = 0;
    for pixel in band.rgba.chunks_exact_mut(4) {
        let share =
            (light([0, 1, 2].map(|at| f32::from(pixel[at]))) - RANGE.0) / (RANGE.1 - RANGE.0);
        bright += usize::from(share >= 1.0);
        let grey = (share.clamp(0.0, 1.0) * 255.0) as u8;
        pixel.copy_from_slice(&[grey, grey, grey, 255]);
    }
    if bright * 2 < band.width * band.height {
        return Ok(String::new());
    }
    let band = repeated(&band, 1, 0, (12.0 * view.unit) as usize);
    let mut readings: Vec<String> = Vec::new();
    for (seen, size) in [
        (&gold, 2.0),
        (&band, 1.5),
        (&gold, 2.6),
        (&band, 2.0),
        (&gold, 3.2),
    ] {
        let read = reading(reader.read(seen, size / view.unit)?, 1).unwrap_or_default();
        let read = read.trim_matches(|c: char| !c.is_alphanumeric());
        // Two that agree are enough.
        if !read.is_empty() && readings.iter().any(|other| other == read) {
            return Ok(read.to_owned());
        }
        readings.push(read.to_owned());
    }
    Ok(String::new())
}

/// The open tab. `None`: its heading cannot be seen whole, or there is no stash.
pub fn open_tab(reader: &TextReader, picture: &Picture) -> Option<OpenTab> {
    let view = View::of(picture);
    let frame = frame_color(&view)?;
    let tab = open_box(&view, frame)?;
    let ink = name_ink(&view, tab)?;
    Some(OpenTab {
        title: title(reader, &view).ok()?,
        name: name_of(reader, &ink, view.unit).ok()?,
        color: frame.map(coarse),
    })
}

/// A share of red, green or blue, to the nearest of a few steps. The start of the steps is where the
/// 26 colours seen are the furthest from the limit between two of them.
fn coarse(share: f32) -> u8 {
    const STEP: f32 = 22.0;
    const START: f32 = 9.0;
    (((share - START) / STEP).floor() * STEP + START + STEP / 2.0) as u8
}

/// How low the square of the tab is, for a window 1080 pixels high, when the top of its frame is in sight.
pub fn square_top(picture: &Picture) -> Option<f32> {
    let view = View::of(picture);
    Some(frame_top(&view, frame_color(&view)?)? + BELOW)
}

/// Whether the panel of a stash is open, even partly covered by the panel of an item. Reads no text.
pub fn is_there(picture: &Picture) -> bool {
    let view = View::of(picture);
    // Seen on 0.97 of one side or more when a stash is open, on 0.13 at most when none is.
    let (left, right) = (side_seen(&view, FRAME), side_seen(&view, RIGHT));
    // The frame of a black tab is hardly seen: it takes the tab itself.
    left.max(right) > SEEN || frame_color(&view).is_some_and(|c| open_box(&view, c).is_some())
}

/// Part of a side of the frame where a line of one colour is seen, darker on both of its sides.
fn side_seen(view: &View, middle: f32) -> f32 {
    let Some(color) = side_color(view, middle) else {
        return 0.0;
    };
    let is_line = |y: f32| {
        let at = |x: f32| view.pixel(middle + x, y);
        let on = view.along(middle - 1.5, middle + 1.5).any(|x| {
            let pixel = view.pixel(x, y);
            pixel.iter().zip(color).all(|(a, b)| (a - b).abs() < 9.0)
        });
        on && [-4.5, 4.5]
            .iter()
            .all(|x| brightness(at(*x)) < 0.7 * brightness(color))
    };
    let rows = || {
        (0..)
            .map(|at| SIDE.0 + f32::from(at as u16) * STEP)
            .take_while(|y| *y < SIDE.1)
    };
    rows().filter(|y| is_line(*y)).count() as f32 / rows().count() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: [u8; 3] = [86, 105, 23];
    const BROWN: [u8; 3] = [95, 81, 58];

    /// A window 1080 pixels high, with nothing in it.
    fn window() -> Picture {
        Picture::new(655, 1080, [10, 10, 10, 255].repeat(655 * 1080)).expect("right size")
    }

    fn fill(
        picture: &mut Picture,
        (left, top, right, bottom): (usize, usize, usize, usize),
        color: [u8; 3],
    ) {
        for y in top..bottom {
            for x in left..right {
                let at = (y * picture.width + x) * 4;
                picture.rgba[at..at + 3].copy_from_slice(&color);
            }
        }
    }

    /// The frame of the square, from `top` down.
    fn frame(picture: &mut Picture, top: usize, color: [u8; 3]) {
        fill(picture, (14, top, 652, top + 2), color);
        fill(picture, (14, top, 17, 770), color);
        fill(picture, (648, top, 651, 770), color);
    }

    /// A tab above the frame at `top`: the open one is wider at its foot and touches the frame.
    fn tab(
        picture: &mut Picture,
        (left, right): (usize, usize),
        top: usize,
        color: [u8; 3],
        is_open: bool,
    ) {
        let foot = if is_open { 0 } else { 6 };
        fill(picture, (left, top - 28, right, top - foot), color);
        if is_open {
            fill(picture, (left - 2, top - 2, right + 2, top), color);
        }
    }

    fn found(picture: &Picture) -> Option<TabBox> {
        let view = View::of(picture);
        open_box(&view, frame_color(&view)?)
    }

    /// An open folder in the upper row, and two tabs of the same colour in the lower one.
    fn two_rows() -> Picture {
        let mut picture = window();
        frame(&mut picture, 125, BROWN);
        tab(&mut picture, (300, 380), 125, BROWN, true);
        frame(&mut picture, 160, GREEN);
        tab(&mut picture, (100, 160), 160, GREEN, false);
        tab(&mut picture, (200, 290), 160, GREEN, true);
        picture
    }

    #[test]
    fn the_lower_row_wins() {
        let picture = two_rows();
        let tab = found(&picture).expect("a tab");
        assert!((tab.left - 200.0).abs() < 3.0 && (tab.right - 290.0).abs() < 3.0);
        assert!((tab.top - 160.5).abs() < 1.5);
        assert!(is_there(&picture));
    }

    #[test]
    fn a_covered_row_gives_no_tab_not_the_folder() {
        let mut picture = two_rows();
        fill(&mut picture, (180, 130, 655, 700), [8, 8, 8]);
        assert_eq!(found(&picture), None);
        assert!(
            is_there(&picture),
            "the left side of the frame is still seen"
        );
        assert!(!is_there(&window()));
    }

    #[test]
    fn a_tab_cut_or_half_covered_is_not_read() {
        let mut picture = window();
        frame(&mut picture, 118, GREEN);
        tab(&mut picture, (500, 600), 118, GREEN, true);
        assert!(found(&picture).is_some());
        let mut cut = picture.clone();
        fill(&mut cut, (560, 80, 655, 118), [10, 10, 10]);
        assert_eq!(found(&cut), None);
        // The panel of an item that ends in the middle of the names.
        fill(&mut picture, (400, 0, 655, 105), [8, 8, 8]);
        assert_eq!(found(&picture), None);
    }

    fn words(texts: &[&str]) -> Vec<TextLine> {
        let word = |(at, text): (usize, &&str)| TextLine {
            text: (*text).to_owned(),
            left: at as f32 * 50.0,
            top: 0.0,
            right: at as f32 * 50.0 + 40.0,
            bottom: 12.0,
        };
        texts.iter().enumerate().map(word).collect()
    }

    #[test]
    fn a_repeated_name_must_be_the_same_each_time() {
        let read = |texts: &[&str], times| reading(words(texts), times);
        assert_eq!(
            read(&["My", "Tab", "My", "Tab"], 2).as_deref(),
            Some("My Tab")
        );
        assert_eq!(read(&["cc", "c"], 3).as_deref(), Some("c"));
        assert_eq!(read(&["Selli", "selli", "seill"], 3), None);
        assert_eq!(
            read(&["*", "Rings", "&", "Belts"], 1).as_deref(),
            Some("Rings & Belts")
        );
        assert_eq!(read(&[], 3).as_deref(), Some(""));
    }

    #[test]
    fn only_a_name_all_readings_give_is_kept() {
        let agreed = |texts: &[&str], height| {
            let texts: Vec<String> = texts.iter().map(|text| (*text).to_owned()).collect();
            agreed(&texts, height)
        };
        assert_eq!(agreed(&["Dump", "Dump", "", "Dump"], 17.0), "Dump");
        assert_eq!(agreed(&["Dump", "Dump"], 17.0), "");
        assert_eq!(agreed(&["Se113", "Se113", "Se113", "Selb"], 16.0), "");
        assert_eq!(
            agreed(&["jewel", "jewel", "jewel", "jewel", "jewel", "seNe"], 19.0),
            "jewel"
        );
        // A letter alone: its height tells which one it is.
        assert_eq!(agreed(&["c", "c", "c"], 13.0), "C");
        assert_eq!(agreed(&["c", "c", "c"], 9.0), "c");
        assert_eq!(agreed(&["0", "0", "0"], 13.0), "O");
        assert_eq!(agreed(&["1", "1", "1"], 11.0), "1");
        assert_eq!(agreed(&["1", "1", "1"], 13.0), "");
    }
}
