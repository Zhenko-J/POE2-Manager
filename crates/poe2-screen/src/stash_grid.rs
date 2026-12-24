//! The grid of the stash: which cells hold an item, which item the mouse is on, and whether an
//! item seen before is still there.
//!
//! The game draws the panel in proportion to the height of the window, against its left side: only
//! how low the square is changes, with the rows of tab names above it.

use crate::picture::Picture;

/// Sizes below are in pixels of a window this high.
pub(crate) const SCREEN: f32 = 1080.0;
/// First upright line of the grid, from the left of the window.
pub(crate) const LEFT: f32 = 16.8;
/// From the first line to the last one.
pub(crate) const SIDE: f32 = 630.2;
/// How low the first level line can be: seen at 119, 126, 161 and 170.
pub(crate) const TOPS: (f32, f32) = (112.0, 212.0);
/// The frame, outside of the first line.
const FRAME: f32 = 2.0;
/// A row of tab names, above the frame.
const TABS: f32 = 30.0;
/// How far from its usual place a line is looked for.
const ASIDE: f32 = 3.0;
/// Smallest window whose cells can be told apart.
const LOWEST: usize = 600;

/// Cells a side of a normal tab, and of a large one.
const NORMAL: usize = 12;
const LARGE: usize = 24;
/// How much lighter than both of its sides a line is, out of 255.
const LINE: i32 = 5;
/// Share of the usual contrast of the lines from which one is seen well, and its limits: under a
/// panel, a tenth of it is left.
const PLAIN_LINE: f32 = 0.45;
const PLAIN_LINES: (i32, i32) = (4, 10);
/// Share of the lines that must be seen for the tab to have a grid.
const GRID: f32 = 0.42;
/// How much better than the same square one cell lower or higher it must be.
const AHEAD: f32 = 0.3;
/// Lines between those of a normal tab are seen as often as them in a large tab, and much less in a
/// normal one.
const HALVES: (f32, f32) = (0.55, 0.78);

/// Places looked at along a cell of a large tab.
const ALONG: [f32; 7] = [0.14, 0.26, 0.38, 0.5, 0.62, 0.74, 0.86];

/// A rectangle of the window, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// Left side.
    pub left: usize,
    /// Top side.
    pub top: usize,
    /// Pixels in a row.
    pub width: usize,
    /// Rows.
    pub height: usize,
}

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    /// No item.
    Empty,
    /// An item, or a part of one.
    Item,
    /// The item the mouse is on.
    Hovered,
    /// Covered by something else, or not clear.
    Unknown,
}

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    /// First column, from 0.
    pub column: usize,
    /// First row, from 0.
    pub row: usize,
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
}

/// What the game lays behind an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tint {
    Blue,
    Red,
    Green,
}

/// A side of a cell.
#[derive(Debug, Clone, Copy, Default)]
struct Edge {
    /// Share of it where the line of the grid is seen.
    line: f32,
    /// Share of it where one drawing covers the line and both sides.
    crossed: f32,
}

/// How much of a drawing is in each part of a cell, from left to right and from top to bottom.
#[derive(Debug, Clone, Copy, Default)]
struct Spread {
    across: [f32; PARTS],
    down: [f32; PARTS],
}

/// Parts of a cell in a [`Spread`].
const PARTS: usize = 8;

/// The pixels, and the size of things in them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct View<'a> {
    pub picture: &'a Picture,
    /// Where the picture starts in the window.
    pub corner: (usize, usize),
    /// Pixels here for one of a window [`SCREEN`] high.
    pub unit: f32,
}

/// The square, in pixels of the picture.
#[derive(Debug, Clone, Copy)]
struct Square {
    left: f32,
    top: f32,
    side: f32,
}

/// The grid of the open tab, in one picture.
#[derive(Debug, Clone)]
pub struct StashGrid<'a> {
    view: View<'a>,
    square: Square,
    count: usize,
    cells: Vec<Cell>,
    tints: Vec<Option<Tint>>,
    /// Cells whose tint is the one of the cell beside.
    lent: Vec<bool>,
    /// Share of each cell the drawing covers.
    art: Vec<f32>,
    spread: Vec<Spread>,
    /// `count + 1` lines for each row, then for each column.
    upright: Vec<Edge>,
    level: Vec<Edge>,
}

/// Sizes items have: gear, flasks, belts, and the relics of the Sanctum.
const SHAPES: [(usize, usize); 10] = [
    (1, 1),
    (1, 2),
    (1, 3),
    (1, 4),
    (2, 1),
    (2, 2),
    (2, 3),
    (2, 4),
    (3, 1),
    (4, 1),
];
/// How much better than one item a cell a place must be to be looked at.
const UNLIKELY: f32 = 0.0;
/// How much better than any other way one must be.
const SURE: f32 = 2.0;

/// How much more likely the side of a cell is inside an item than between two, from how much of it
/// the drawing covers (rows) and how much of the drawing is right beside it (columns). Logarithms,
/// measured on 1800 sides inside items and 3700 between items.
const GOES_ON: [[f32; 5]; 5] = [
    [-0.3, -1.1, -1.6, -3.2, -3.7],
    [3.0, 3.5, 2.1, 0.6, 0.3],
    [3.5, 4.0, 3.8, 2.6, 2.0],
    [4.0, 4.0, 4.0, 4.0, 4.0],
    [5.0, 5.0, 5.0, 6.0, 7.0],
];
const CROSSED: [f32; 4] = [0.03, 0.1, 0.2, 0.35];
const BESIDE: [f32; 4] = [0.04, 0.12, 0.25, 0.45];

fn goes_on(crossed: f32, beside: f32) -> f32 {
    let step =
        |limits: [f32; 4], value: f32| limits.iter().filter(|limit| value >= **limit).count();
    GOES_ON[step(CROSSED, crossed)][step(BESIDE, beside)]
}

/// How far from the middle a drawing is, in cells, from how much of it is in each part. `None`: there
/// is no drawing.
fn aside(parts: &[f32]) -> Option<f32> {
    const SOME: f32 = 0.06;
    let first = parts.iter().position(|part| *part > SOME)?;
    let last = parts.iter().rposition(|part| *part > SOME)?;
    Some(first.abs_diff(parts.len() - 1 - last) as f32 / PARTS as f32)
}

/// Bytes in a look: the size of the place, how much is drawn, which block of each pair is lighter,
/// which pairs are plainly different, and the colours of each quarter.
pub const LOOK: usize = 42;
const LIGHTER: usize = 2;
const PLAIN: usize = LIGHTER + PAIRS / 8;
const HUES: usize = PLAIN + PAIRS / 8;
/// Blocks a side a place is cut in, whatever its size.
const BLOCKS: usize = 8;
const PAIRS: usize = 128;

/// The blocks compared with one another: always the same, in no order.
fn pairs() -> impl Iterator<Item = (usize, usize)> {
    let mut seed = 0x2545_u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345) & 0x7fff_ffff;
        (seed >> 12) as usize % (BLOCKS * BLOCKS)
    };
    std::iter::repeat_with(move || (next(), next()))
        .filter(|(a, b)| a != b)
        .take(PAIRS)
}

/// Whether two looks from [`StashGrid::look`] are the same drawing in a place of the same size.
///
/// Made for two pictures of the same window: at another size or brightness, one drawing in five is
/// not known again. The game has drawings that differ by a detail, and those are the same here: the
/// runes, which differ by a sign, two currencies of one shape and nearly one colour, and at times an
/// item with or without something in its sockets.
#[must_use]
pub fn same_look(a: &[u8], b: &[u8]) -> bool {
    const SAME: f32 = 0.06;
    look_distance(a, b).is_some_and(|distance| distance <= SAME)
}

fn look_distance(a: &[u8], b: &[u8]) -> Option<f32> {
    if a.len() != LOOK || b.len() != LOOK || a[0] != b[0] {
        return None;
    }
    let count =
        |look: &[u8]| -> u32 { look[PLAIN..HUES].iter().map(|byte| byte.count_ones()).sum() };
    let most = count(a).max(count(b));
    if most == 0 || count(a).min(count(b)) == 0 {
        // No drawing in one of them.
        return (most == 0).then_some(0.0);
    }
    let (mut plain, mut against) = (0, 0);
    for at in 0..PAIRS / 8 {
        let both = a[PLAIN + at] & b[PLAIN + at];
        plain += both.count_ones();
        against += (both & (a[LIGHTER + at] ^ b[LIGHTER + at])).count_ones();
    }
    let hues = a[HUES..].iter().zip(&b[HUES..]);
    let hue = hues
        .map(|(a, b)| a.cast_signed().abs_diff(b.cast_signed()))
        .max()
        .unwrap_or(0);
    let share = |count: u32| count as f32 / most as f32;
    Some(share(against) + share(most - plain) * 0.25 + f32::from(hue) / 200.0)
}

impl Place {
    /// The smallest place these cells are in.
    fn around(cells: impl Iterator<Item = (usize, usize)>) -> Option<Self> {
        cells.fold(None, |place: Option<Self>, (column, row)| {
            let Some(place) = place else {
                return Some(Self {
                    column,
                    row,
                    width: 1,
                    height: 1,
                });
            };
            let (left, top) = (place.column.min(column), place.row.min(row));
            Some(Self {
                column: left,
                row: top,
                width: (place.column + place.width).max(column + 1) - left,
                height: (place.row + place.height).max(row + 1) - top,
            })
        })
    }

    /// Its cells, as column and row.
    fn cells(self) -> impl Iterator<Item = (usize, usize)> {
        (self.row..self.row + self.height).flat_map(move |row| {
            (self.column..self.column + self.width).map(move |column| (column, row))
        })
    }

    fn has(self, column: usize, row: usize) -> bool {
        (self.column..self.column + self.width).contains(&column)
            && (self.row..self.row + self.height).contains(&row)
    }

    /// Whether they share a cell.
    fn meets(self, other: Self) -> bool {
        self.column < other.column + other.width
            && other.column < self.column + self.width
            && self.row < other.row + other.height
            && other.row < self.row + self.height
    }

    /// Whether the game has items of this size.
    fn is_item(self) -> bool {
        (self.width <= 2 && self.height <= 4) || (self.width <= 4 && self.height == 1)
    }
}

type Pixel = [i32; 3];

pub(crate) fn lightness([red, green, blue]: Pixel) -> i32 {
    (red * 77 + green * 151 + blue * 28) >> 8
}

fn strongest(pixel: Pixel) -> i32 {
    pixel[0].max(pixel[1]).max(pixel[2])
}

/// What an empty cell is made of: black, and a grey ornament.
fn is_dark(pixel: Pixel) -> bool {
    let strongest = strongest(pixel);
    let weakest = pixel[0].min(pixel[1]).min(pixel[2]);
    strongest <= 26 || (strongest <= 45 && strongest - weakest <= 10)
}

impl Tint {
    /// The tint a pixel has: one colour alone, and dark.
    fn of(pixel: Pixel) -> Option<Self> {
        let [red, green, blue] = pixel;
        let strongest = strongest(pixel);
        if !(10..75).contains(&strongest) {
            return None;
        }
        let most = strongest * 9 / 20 + 1;
        if red.max(green) <= most {
            Some(Self::Blue)
        } else if green.max(blue) <= most {
            Some(Self::Red)
        } else if red.max(blue) <= most {
            Some(Self::Green)
        } else {
            None
        }
    }
}

impl View<'_> {
    /// Black outside of the picture.
    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let (width, height) = (self.picture.width as i32, self.picture.height as i32);
        if x < 0 || y < 0 || x >= width || y >= height {
            return [0; 3];
        }
        let at = (y as usize * self.picture.width + x as usize) * 4;
        let pixel = &self.picture.rgba[at..at + 3];
        [pixel[0], pixel[1], pixel[2]].map(i32::from)
    }

    /// The pixel at `offset` pixels from a line, across it.
    fn beside(&self, line: i32, along: i32, offset: i32, upright: bool) -> Pixel {
        if upright {
            self.pixel(line + offset, along)
        } else {
            self.pixel(along, line + offset)
        }
    }

    fn pixels(&self, size: f32) -> i32 {
        (size * self.unit).round() as i32
    }

    /// How much lighter a line is than both of its sides.
    fn contrast(&self, line: f32, along: f32, upright: bool) -> i32 {
        let (line, along) = (line.round() as i32, along.round() as i32);
        let read = |offset: i32| lightness(self.beside(line, along, offset, upright));
        let near = self.pixels(1.0).max(1);
        let (from, to) = (self.pixels(2.5), self.pixels(3.5));
        let peak = (-near..=near).map(read).max().unwrap_or(0);
        let before = (from..=to).map(|offset| read(-offset)).sum::<i32>();
        let after = (from..=to).map(read).sum::<i32>();
        peak - before.max(after) / (to - from + 1)
    }
}

impl Square {
    /// Places along a side where no line crosses.
    fn along(self) -> impl Iterator<Item = f32> {
        let cell = self.side / LARGE as f32;
        (0..LARGE).flat_map(move |index| ALONG.map(|part| (index as f32 + part) * cell))
    }

    /// Where the line `index` of `count` is.
    fn line(self, index: usize, count: usize, upright: bool) -> f32 {
        let start = if upright { self.left } else { self.top };
        start + index as f32 * self.side / count as f32
    }

    /// Share of these lines that is seen.
    fn seen(self, view: &View, lines: impl Iterator<Item = usize>, count: usize) -> f32 {
        let (mut seen, mut all) = (0_usize, 0_usize);
        for index in lines {
            for upright in [true, false] {
                let line = self.line(index, count, upright);
                let start = if upright { self.top } else { self.left };
                for along in self.along().step_by(2) {
                    seen += usize::from(view.contrast(line, start + along, upright) >= LINE);
                    all += 1;
                }
            }
        }
        seen as f32 / all.max(1) as f32
    }

    /// Contrast from which a line of this picture is seen well.
    fn plain_line(self, view: &View) -> i32 {
        let mut contrasts: Vec<i32> = (1..NORMAL)
            .flat_map(|index| [(index, true), (index, false)])
            .flat_map(|(index, upright)| {
                let line = self.line(index, NORMAL, upright);
                let start = if upright { self.top } else { self.left };
                self.along()
                    .step_by(5)
                    .map(move |along| view.contrast(line, start + along, upright))
            })
            .filter(|contrast| *contrast >= LINE)
            .collect();
        contrasts.sort_unstable();
        let usual = contrasts.get(contrasts.len() / 2).copied().unwrap_or(LINE);
        ((usual as f32 * PLAIN_LINE) as i32).clamp(PLAIN_LINES.0, PLAIN_LINES.1)
    }

    /// Whether the upright lines stop at the top and at the bottom: 2 when they all do, 0 when they
    /// go on.
    fn ends(self, view: &View) -> f32 {
        let cell = self.side / LARGE as f32;
        let row = |top: f32| {
            let seen = (1..NORMAL)
                .flat_map(|index| ALONG.map(|part| (index, part)))
                .filter(|(index, part)| {
                    let line = self.line(*index, NORMAL, true);
                    view.contrast(line, top + part * cell, true) >= LINE
                })
                .count();
            seen as f32 / ((NORMAL - 1) * ALONG.len()) as f32
        };
        let bottom = self.top + self.side;
        row(self.top) - row(self.top - cell) + row(bottom - cell) - row(bottom)
    }

    /// The square moved to where its lines are, to a part of a pixel.
    fn settled(self, view: &View) -> Self {
        let reach = view.pixels(ASIDE);
        let moved = |upright: bool| {
            let start = if upright { self.top } else { self.left };
            // Average light at each distance from the lines; art counts little.
            let mut lights = vec![0_i32; (reach * 2 + 1) as usize];
            let mut lost = 0.0;
            for index in 1..NORMAL {
                let line = self.line(index, NORMAL, upright);
                lost += line - line.round();
                for along in self.along().step_by(3) {
                    let along = (start + along).round() as i32;
                    for (offset, light) in (-reach..=reach).zip(&mut lights) {
                        let pixel = view.beside(line.round() as i32, along, offset, upright);
                        *light += lightness(pixel).min(60);
                    }
                }
            }
            let base = lights.iter().copied().min().unwrap_or(0);
            let best = (0..lights.len()).max_by_key(|at| lights[*at]).unwrap_or(0) as i32;
            let (mut all, mut sum) = (0, 0);
            for at in (best - 1).max(0)..=(best + 1).min(reach * 2) {
                let light = lights[at as usize] - base;
                all += light;
                sum += light * (at - reach);
            }
            sum as f32 / all.max(1) as f32 - lost / (NORMAL - 1) as f32
        };
        let (aside, down) = (moved(true), moved(false));
        Self {
            left: self.left + aside,
            top: self.top + down,
            ..self
        }
    }
}

impl View<'_> {
    fn square_at(&self, top: f32) -> Square {
        Square {
            left: LEFT * self.unit - self.corner.0 as f32,
            top: top * self.unit - self.corner.1 as f32,
            side: SIDE * self.unit,
        }
    }

    /// The likeliest places for the top of the square, by how much the rows of pixels look like
    /// lines at the right distance from one another.
    fn tops(&self) -> Vec<f32> {
        const STEP: f32 = 0.5;
        const KEPT: usize = 5;
        let first = self.square_at(TOPS.0);
        let start = first.top.floor() as i32;
        let columns: Vec<i32> = first
            .along()
            .step_by(2)
            .map(|along| (first.left + along).round() as i32)
            .collect();
        let reach = self.pixels(3.0);
        let count = ((TOPS.1 - TOPS.0 + SIDE) * self.unit) as i32 + 2;
        let lights: Vec<i32> = (start - reach..start + count + reach)
            .flat_map(|y| columns.iter().map(move |x| (*x, y)))
            .map(|(x, y)| lightness(self.pixel(x, y)))
            .collect();
        let across = columns.len();
        let row = |at: usize| &lights[at * across..(at + 1) * across];
        let reach = reach as usize;
        let rows: Vec<i32> = (0..count as usize)
            .map(|at| {
                let sides = row(at).iter().zip(row(at + reach * 2));
                sides
                    .zip(row(at + reach))
                    .map(|((before, after), here)| (here - before.max(after)).clamp(0, 24))
                    .sum()
            })
            .collect();
        let steps = ((TOPS.1 - TOPS.0) / STEP) as usize;
        let scores: Vec<i32> = (0..=steps)
            .map(|step| {
                let square = self.square_at(TOPS.0 + step as f32 * STEP);
                (1..NORMAL)
                    .map(|index| square.line(index, NORMAL, false).round() as i32 - start)
                    .filter_map(|at| rows.get(usize::try_from(at).ok()?))
                    .sum()
            })
            .collect();
        let mut order: Vec<usize> = (0..scores.len()).collect();
        order.sort_by_key(|step| std::cmp::Reverse(scores[*step]));
        let mut tops: Vec<usize> = Vec::new();
        for step in order {
            if tops.len() < KEPT && tops.iter().all(|top| top.abs_diff(step) > 6) {
                tops.push(step);
            }
        }
        tops.into_iter()
            .map(|step| TOPS.0 + step as f32 * STEP)
            .collect()
    }

    /// The square, and how many cells a side it has.
    fn square(&self) -> Option<(Square, usize)> {
        // Cells repeat: a cell lower or higher, nearly as many lines are at their place.
        let mut found: Vec<(f32, Square, f32)> = self
            .tops()
            .into_iter()
            .filter_map(|top| {
                let square = self.square_at(top).settled(self);
                let lines = square.seen(self, 1..NORMAL, NORMAL);
                (lines >= GRID).then(|| (lines + square.ends(self), square, lines))
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let &(score, square, lines) = found.first()?;
        // Two starts can settle on the same lines.
        found.retain(|(_, other, _)| (other.top - square.top).abs() > ASIDE * 2.5 * self.unit);
        let halves = square.seen(self, (1..LARGE).step_by(2), LARGE) / lines;
        if found.first().is_some_and(|next| score - next.0 < AHEAD) {
            return None;
        }
        if halves <= HALVES.0 {
            Some((square, NORMAL))
        } else if halves >= HALVES.1 {
            Some((square, LARGE))
        } else {
            None
        }
    }
}

impl<'a> StashGrid<'a> {
    /// The only part of a window of this size that is looked at, for a caller that would rather not
    /// copy the rest.
    #[must_use]
    pub fn part(width: usize, height: usize) -> Area {
        let unit = height as f32 / SCREEN;
        let top = ((TOPS.0 - TABS - 2.0) * unit) as usize;
        Area {
            left: 0,
            top,
            width: (((LEFT + SIDE + ASIDE + 5.0) * unit) as usize).min(width),
            height: (((TOPS.1 + SIDE + 30.0) * unit) as usize - top).min(height - top),
        }
    }

    /// The grid in a picture of the window, whole or only its left side, but as high as the window.
    /// `None`: no stash, a tab without a grid, or not clear.
    #[must_use]
    pub fn find(window: &'a Picture) -> Option<Self> {
        Self::look_for(window, (0, 0), window.height)
    }

    /// Same as [`StashGrid::find`] in a picture of [`StashGrid::part`] alone, for a window `height`
    /// pixels high. Places are still given in pixels of the window.
    #[must_use]
    pub fn find_in_part(part: &'a Picture, height: usize) -> Option<Self> {
        let area = Self::part(usize::MAX, height);
        Self::look_for(part, (area.left, area.top), height)
    }

    fn look_for(picture: &'a Picture, corner: (usize, usize), height: usize) -> Option<Self> {
        if height < LOWEST {
            return None;
        }
        let view = View {
            picture,
            corner,
            unit: height as f32 / SCREEN,
        };
        let (square, count) = view.square()?;
        let plain = square.plain_line(&view);
        let mut grid = Self {
            view,
            square,
            count,
            cells: Vec::with_capacity(count * count),
            tints: Vec::with_capacity(count * count),
            lent: vec![false; count * count],
            art: Vec::with_capacity(count * count),
            spread: Vec::with_capacity(count * count),
            upright: grid_edges(&view, square, count, true, plain),
            level: grid_edges(&view, square, count, false, plain),
        };
        for row in 0..count {
            for column in 0..count {
                grid.read_cell(column, row);
            }
        }
        grid.spread_tints();
        grid.hide_panel_edges();
        Some(grid)
    }

    /// Cells a side: 12, or 24 in a large tab.
    #[must_use]
    pub fn side(&self) -> usize {
        self.count
    }

    /// What each cell holds, one row after the other. [`Cell::Unknown`]: something stands over it, or
    /// it is around a panel.
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
}

/// What a panel can reach in one direction: one cell more on each side, but not over the item it is
/// against. `is_against`: they are on the same rows, or the same columns.
fn around(
    (panel, long): (usize, usize),
    (item, item_long): (usize, usize),
    is_against: bool,
) -> std::ops::Range<usize> {
    let (from, to) = (panel.saturating_sub(1), panel + long + 1);
    if is_against && panel + long <= item {
        return from..to.min(item);
    }
    if is_against && item + item_long <= panel {
        return from.max(item + item_long)..to;
    }
    from..to
}

/// The sides of all cells that are lines in one direction.
fn grid_edges(view: &View, square: Square, count: usize, upright: bool, plain: i32) -> Vec<Edge> {
    let cell = square.side / count as f32;
    let start = if upright { square.top } else { square.left };
    let samples = (cell / view.unit / 1.5) as usize;
    (0..count)
        .flat_map(|along| (0..=count).map(move |line| (along, line)))
        .map(|(along, line)| {
            let line = square.line(line, count, upright);
            let (mut seen, mut crossed) = (0, 0);
            for sample in 0..samples {
                let part = 0.08 + 0.84 * (sample as f32 + 0.5) / samples as f32;
                let along = start + (along as f32 + part) * cell;
                seen += usize::from(view.contrast(line, along, upright) >= plain);
                crossed += usize::from(view.is_crossed(line, along, upright));
            }
            Edge {
                line: seen as f32 / samples as f32,
                crossed: crossed as f32 / samples as f32,
            }
        })
        .collect()
}

impl View<'_> {
    /// Whether one drawing covers a line and what is on both of its sides.
    fn is_crossed(&self, line: f32, along: f32, upright: bool) -> bool {
        const DARK: i32 = 12;
        let (line, along) = (line.round() as i32, along.round() as i32);
        let reach = self.pixels(2.5).max(2);
        let near = self.pixels(1.0).max(1);
        let mut parts = [(0, 0); 3];
        for offset in -reach..=reach {
            let pixel = self.beside(line, along, offset, upright);
            if Tint::of(pixel).is_some() {
                return false;
            }
            let part = usize::from(offset >= -near / 2) + usize::from(offset > near);
            parts[part].0 += lightness(pixel);
            parts[part].1 += 1;
        }
        let [before, middle, after] = parts.map(|(sum, count)| sum / count.max(1));
        let sides = (before + after) / 2;
        before.min(after) > DARK && (middle - sides).abs() < (sides * 7 / 20).max(8)
    }
}

impl View<'_> {
    /// What is drawn there (left, top, width, height), in [`LOOK`] bytes. `cells`: how many it takes.
    pub fn drawing(
        &self,
        [left, top, width, height]: [f32; 4],
        (wide, high): (usize, usize),
    ) -> Vec<u8> {
        let mut lights = [0.0_f32; BLOCKS * BLOCKS];
        let mut hues = [0_i32; 8];
        let (mut sum, mut drawn, mut all) = (0_i32, 0_usize, 0_usize);
        let step = (self.unit.floor() as usize).max(1);
        for y in (0..height as usize).step_by(step) {
            for x in (0..width as usize).step_by(step) {
                let (across, down) = ((x as f32 + 0.5) / width, (y as f32 + 0.5) / height);
                // The number of a stack.
                if wide * high == 1 && across < 0.75 && down < 0.32 {
                    continue;
                }
                all += 1;
                let pixel = self.pixel(
                    (left + x as f32).round() as i32,
                    (top + y as f32).round() as i32,
                );
                let light = lightness(pixel) - 24;
                if light <= 0 || Tint::of(pixel).is_some() {
                    continue;
                }
                drawn += 1;
                sum += light;
                let quarter = usize::from(across >= 0.5) + 2 * usize::from(down >= 0.5);
                let [red, green, blue] = pixel;
                // Colour as a part of the light, so that it does not depend on it.
                hues[quarter * 2] += (red - green) * light / strongest(pixel);
                hues[quarter * 2 + 1] += (green - blue) * light / strongest(pixel);
                let (across, down) = (
                    (across * BLOCKS as f32 - 0.5).max(0.0),
                    (down * BLOCKS as f32 - 0.5).max(0.0),
                );
                let (column, row) = (across as usize, down as usize);
                let (right, below) = (across.fract(), down.fract());
                let next = |at: usize| (at + 1).min(BLOCKS - 1);
                let light = light as f32;
                lights[row * BLOCKS + column] += light * (1.0 - right) * (1.0 - below);
                lights[row * BLOCKS + next(column)] += light * right * (1.0 - below);
                lights[next(row) * BLOCKS + column] += light * (1.0 - right) * below;
                lights[next(row) * BLOCKS + next(column)] += light * right * below;
            }
        }
        let mut look = vec![0_u8; LOOK];
        look[0] = (wide * 16 + high) as u8;
        look[1] = (drawn * 255 / all.max(1)) as u8;
        if drawn * 50 < all {
            return look;
        }
        let usual = lights.iter().sum::<f32>() / lights.len() as f32;
        for (pair, (a, b)) in pairs().enumerate() {
            let more = lights[a] - lights[b];
            let bit = 1 << (pair % 8);
            if more > 0.0 {
                look[LIGHTER + pair / 8] |= bit;
            }
            if more.abs() > usual * 0.4 {
                look[PLAIN + pair / 8] |= bit;
            }
        }
        for (byte, hue) in look[HUES..].iter_mut().zip(hues) {
            *byte = (hue * 254 / sum.max(1)).clamp(-127, 127).to_le_bytes()[0];
        }
        look
    }
}

impl StashGrid<'_> {
    fn read_cell(&mut self, column: usize, row: usize) {
        let unit = self.view.unit;
        let step = self.view.pixels(1.0).max(1) as usize;
        let range = |index: usize, upright: bool| {
            let line = |index| self.square.line(index, self.count, upright);
            let from = (line(index) + 3.0 * unit).round() as i32;
            let to = (line(index + 1) - 2.0 * unit).round() as i32;
            (from, to)
        };
        let ((left, right), (top, bottom)) = (range(column, true), range(row, false));
        let rim = self
            .view
            .pixels(if self.count == LARGE { 3.0 } else { 5.0 });
        let (mut tints, mut rims) = ([0_usize; 3], [0_usize; 3]);
        let (mut dark, mut bright, mut all) = (0_usize, 0_usize, 0_usize);
        let mut spread = Spread::default();
        // The tint is flat; the edge of a letter, or a rune in its socket, is not.
        let flat = |(tint, light): (Option<Tint>, i32), here: (Option<Tint>, i32)| {
            tint == here.0 && (light - here.1).abs() <= 3 + here.1 / 8
        };
        let mut above = vec![(None, 0); (right - left).max(0) as usize];
        for y in (top..bottom).step_by(step) {
            let mut before = (None, 0);
            for (above, x) in above.iter_mut().zip((left..right).step_by(step)) {
                let pixel = self.view.pixel(x, y);
                let tint = Tint::of(pixel);
                let here = (tint, strongest(pixel));
                all += 1;
                if let Some(seen) = tint {
                    if flat(before, here) && flat(*above, here) {
                        tints[seen as usize] += 1;
                        let on_rim = x < left + rim
                            || x >= right - rim
                            || y < top + rim
                            || y >= bottom - rim;
                        rims[seen as usize] += usize::from(on_rim);
                    }
                } else {
                    let dim = is_dark(pixel);
                    dark += usize::from(dim);
                    bright += usize::from(!dim && strongest(pixel) >= 50);
                    let part = |at: i32, from: i32, to: i32| {
                        (at - from) as usize * PARTS / (to - from) as usize
                    };
                    spread.across[part(x, left, right)] += 1.0;
                    spread.down[part(y, top, bottom)] += 1.0;
                }
                (before, *above) = (here, here);
            }
        }
        let share = |count: usize| count as f32 / all.max(1) as f32;
        let tinted = tints.iter().sum::<usize>();
        let art = 1.0 - share(tinted) - share(dark);
        // A drawing that fills a cell leaves little of the tint.
        let tint = (share(tinted) >= 0.04 || (share(tinted) >= 0.015 && art >= 0.65))
            .then(|| {
                let counts = if share(rims.iter().sum()) >= 0.01 {
                    rims
                } else {
                    tints
                };
                [Tint::Blue, Tint::Red, Tint::Green]
                    .into_iter()
                    .max_by_key(|tint| counts[*tint as usize])
            })
            .flatten();
        let sides = self.sides(column, row);
        // The frame is not one of the lines.
        let inner = [
            column > 0,
            column + 1 < self.count,
            row > 0,
            row + 1 < self.count,
        ];
        let lines = || {
            sides
                .iter()
                .zip(inner)
                .filter(|(_, inner)| *inner)
                .map(|(edge, _)| edge.line)
        };
        let usual = lines().sum::<f32>() / lines().count() as f32;
        let cell = match tint {
            Some(Tint::Green) => Cell::Hovered,
            Some(_) => Cell::Item,
            None if share(dark) >= 0.88 && usual >= 0.65 => Cell::Empty,
            None if share(bright) >= 0.6 && usual >= 0.7 => Cell::Item,
            None => Cell::Unknown,
        };
        self.cells.push(cell);
        self.tints.push(tint);
        self.art.push(art);
        for part in spread.across.iter_mut().chain(&mut spread.down) {
            *part *= PARTS as f32 / all.max(1) as f32;
        }
        self.spread.push(spread);
    }

    /// A drawing can fill a cell and leave no tint in it: it goes on in a cell that has one.
    fn spread_tints(&mut self) {
        const GOES_ON: f32 = 0.3;
        const ACROSS: usize = 3;
        /// Less art than that is a part of a panel.
        const SOME: f32 = 0.3;
        for _ in 0..ACROSS {
            let mut found = Vec::new();
            for at in 0..self.cells.len() {
                let (column, row) = (at % self.count, at / self.count);
                if self.tints[at].is_some() || self.cells[at] == Cell::Empty || self.art[at] < SOME
                {
                    continue;
                }
                let sides = self.sides(column, row).map(|side| side.crossed);
                let next = [
                    (column > 0).then(|| at - 1),
                    (column + 1 < self.count).then(|| at + 1),
                    (row > 0).then(|| at - self.count),
                    (row + 1 < self.count).then(|| at + self.count),
                ];
                let best = (0..4)
                    .filter_map(|side| Some((sides[side], next[side]?)))
                    .filter(|(crossed, next)| *crossed >= GOES_ON && self.tints[*next].is_some())
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let green = |next: usize| self.cells[next] == Cell::Hovered;
                if let Some((_, next)) =
                    best.filter(|(_, next)| !green(*next) || self.art[at] >= 0.5)
                {
                    found.push((at, next));
                }
            }
            for (at, next) in found {
                self.tints[at] = self.tints[next];
                self.lent[at] = true;
                self.cells[at] = self.cells[next];
            }
        }
    }

    /// The edges of a panel fall anywhere in a cell: what is left of it to see can be taken for an
    /// item, or for nothing. Around a panel, no cell is told, but on the side of the item the mouse
    /// is on: its panel stops there.
    fn hide_panel_edges(&mut self) {
        let nowhere = Place {
            column: self.count * 2,
            row: self.count * 2,
            width: 0,
            height: 0,
        };
        let item = self.hovered().unwrap_or(nowhere);
        let side = self.count;
        let mut left: Vec<bool> = self.cells.iter().map(|c| *c == Cell::Unknown).collect();
        while let Some(first) = left.iter().position(|is_left| *is_left) {
            // The cells that are hidden together.
            left[first] = false;
            let mut hidden = vec![first];
            let mut next = 0;
            while let Some(at) = hidden.get(next).copied() {
                next += 1;
                let (column, row) = (at % side, at / side);
                let beside = [
                    (column > 0).then(|| at - 1),
                    (column + 1 < side).then_some(at + 1),
                    (row > 0).then(|| at - side),
                    (row + 1 < side).then_some(at + side),
                ];
                for at in beside.into_iter().flatten() {
                    if std::mem::take(&mut left[at]) {
                        hidden.push(at);
                    }
                }
            }
            // A few cells are the words the game writes near the mouse.
            if hidden.len() < side * side / 36 {
                continue;
            }
            let hidden = hidden.into_iter().map(|at| (at % side, at / side));
            let Some(panel) = Place::around(hidden) else {
                continue;
            };
            let (columns, rows) = (
                around(
                    (panel.column, panel.width),
                    (item.column, item.width),
                    panel.row < item.row + item.height && item.row < panel.row + panel.height,
                ),
                around(
                    (panel.row, panel.height),
                    (item.row, item.height),
                    panel.column < item.column + item.width
                        && item.column < panel.column + panel.width,
                ),
            );
            for row in rows.start..rows.end.min(side) {
                for column in columns.start..columns.end.min(side) {
                    if !item.has(column, row) {
                        self.cells[row * side + column] = Cell::Unknown;
                    }
                }
            }
        }
    }

    /// The mouse is on this item. `None`: on none, or a part of it is covered. The only sure size of an
    /// item: the game colours all of its cells.
    #[must_use]
    pub fn hovered(&self) -> Option<Place> {
        let green =
            |column: usize, row: usize| self.cells[row * self.count + column] == Cell::Hovered;
        let all = (0..self.count * self.count).map(|at| (at % self.count, at / self.count));
        let place = Place::around(all.filter(|(column, row)| green(*column, *row)))?;
        let whole = place.cells().all(|(column, row)| green(column, row));
        (whole && place.is_item()).then_some(place)
    }

    /// Whether something covers the line that would end a place.
    fn may_go_on(&self, place: Place) -> bool {
        let unknown = |column: Option<usize>, row: Option<usize>| match (column, row) {
            (Some(column), Some(row)) if column < self.count && row < self.count => {
                self.cells[row * self.count + column] == Cell::Unknown
            }
            _ => false,
        };
        place.cells().any(|(column, row)| {
            let beyond = [
                (column.checked_sub(1), Some(row)),
                (Some(column + 1), Some(row)),
                (Some(column), row.checked_sub(1)),
                (Some(column), Some(row + 1)),
            ];
            self.sides(column, row)
                .iter()
                .zip(beyond)
                .any(|(side, (column, row))| unknown(column, row) && side.line < 0.35)
        })
    }

    /// The occupied cells, by item. When two ways of grouping them are close, each cell is given
    /// alone.
    ///
    /// Measured on public screenshots, at several sizes and brightnesses. Tabs of 12 cells: 277 large
    /// items right, 59 given cell by cell, none wrong; items of one cell always right. One large tab
    /// full of gear: 438 right, 384 cell by cell, 10 wrong. Large tabs of small items: 40 items in
    /// 5790 wrongly joined to the one beside. The item the mouse is on is always given as one place.
    ///
    /// Up to 60 ms for a large tab full of gear: once a tab, not at each look.
    #[must_use]
    pub fn places(&self) -> Vec<Place> {
        let mut places = Vec::new();
        let mut free: Vec<bool> = self
            .cells
            .iter()
            .map(|cell| matches!(cell, Cell::Item | Cell::Hovered))
            .collect();
        if let Some(place) = self.hovered() {
            for (column, row) in place.cells() {
                free[row * self.count + column] = false;
            }
            places.push(place);
        }
        let alone: Vec<f32> = (0..free.len())
            .map(|at| self.score(self.cell_place(at), &free).unwrap_or(0.0))
            .collect();
        // Every place an item may be at, by its first cell.
        let mut group: Vec<usize> = (0..free.len()).collect();
        let likely: Vec<Vec<(Place, f32)>> = (0..free.len())
            .map(|at| {
                let mut likely = Vec::new();
                if !free[at] {
                    return likely;
                }
                for (width, height) in SHAPES {
                    let place = Place {
                        column: at % self.count,
                        row: at / self.count,
                        width,
                        height,
                    };
                    let Some(score) = self.score(place, &free) else {
                        continue;
                    };
                    let apart: f32 = place
                        .cells()
                        .map(|(column, row)| alone[row * self.count + column])
                        .sum();
                    if width * height > 1 && score - apart < UNLIKELY {
                        continue;
                    }
                    likely.push((place, score));
                    for (column, row) in place.cells() {
                        let (a, b) = (group[at], group[row * self.count + column]);
                        if a != b {
                            group
                                .iter_mut()
                                .filter(|one| **one == a)
                                .for_each(|one| *one = b);
                        }
                    }
                }
                likely
            })
            .collect();
        for first in 0..free.len() {
            let cells: Vec<usize> = (0..free.len())
                .filter(|at| free[*at] && group[*at] == first)
                .collect();
            let best = self.cover(&cells, &likely);
            for (place, _) in &best {
                let place = *place;
                let sure = || self.lead(place, &best, &cells, &likely) >= SURE;
                if place.width * place.height > 1 && (self.may_go_on(place) || !sure()) {
                    places.extend(
                        place
                            .cells()
                            .map(|(column, row)| self.cell_place(row * self.count + column)),
                    );
                } else {
                    places.push(place);
                }
            }
        }
        places.sort_by_key(|place| (place.row, place.column));
        places
    }

    fn cell_place(&self, at: usize) -> Place {
        Place {
            column: at % self.count,
            row: at / self.count,
            width: 1,
            height: 1,
        }
    }

    /// How much better the best way is than the best one without this place, all else around it being
    /// free to change.
    fn lead(
        &self,
        place: Place,
        best: &[(Place, f32)],
        cells: &[usize],
        likely: &[Vec<(Place, f32)>],
    ) -> f32 {
        // What shares a cell with a place that could be there instead.
        let rivals: Vec<Place> = cells
            .iter()
            .flat_map(|at| &likely[*at])
            .map(|(rival, _)| *rival)
            .filter(|rival| rival.meets(place))
            .collect();
        let near: Vec<&(Place, f32)> = best
            .iter()
            .filter(|(other, _)| rivals.iter().any(|rival| rival.meets(*other)))
            .collect();
        let mut around: Vec<usize> = near
            .iter()
            .flat_map(|(other, _)| other.cells())
            .map(|(column, row)| row * self.count + column)
            .collect();
        around.sort_unstable();
        let mut left = vec![Vec::new(); likely.len()];
        for at in &around {
            let all = likely[*at].iter().filter(|(other, _)| {
                let mut cells = other.cells().map(|(column, row)| row * self.count + column);
                *other != place && cells.all(|cell| around.binary_search(&cell).is_ok())
            });
            left[*at] = all.copied().collect();
        }
        let other = self.cover(&around, &left);
        near.iter().map(|(_, score)| score).sum::<f32>()
            - other.iter().map(|(_, score)| score).sum::<f32>()
    }

    /// The best way to cover `cells`, which only share places with one another.
    fn cover(&self, cells: &[usize], likely: &[Vec<(Place, f32)>]) -> Vec<(Place, f32)> {
        /// Ways followed at once.
        const WAYS: usize = 64;
        #[derive(Clone)]
        struct Way {
            score: f32,
            /// Of the cells looked at: a place gives each of its cells an equal part of its score.
            so_far: f32,
            places: Vec<(Place, f32)>,
            /// Cells covered, from the one looked at on.
            covered: u128,
        }
        let part = |(place, score): &(Place, f32)| score / (place.width * place.height) as f32;
        let mut ways = vec![Way {
            score: 0.0,
            so_far: 0.0,
            places: Vec::new(),
            covered: 0,
        }];
        let mut before = cells.first().copied().unwrap_or(0);
        for at in cells {
            let moved = (at - before) as u32;
            before = *at;
            let mut next: Vec<Way> = Vec::with_capacity(ways.len() * 2);
            for mut way in ways {
                way.covered = way.covered.checked_shr(moved).unwrap_or(0);
                if way.covered & 1 == 1 {
                    let here = way
                        .places
                        .iter()
                        .rev()
                        .find(|(place, _)| place.has(at % self.count, at / self.count));
                    way.so_far += here.map_or(0.0, part);
                    next.push(way);
                    continue;
                }
                for one in &likely[*at] {
                    let mask = one.0.cells().fold(0_u128, |mask, (column, row)| {
                        mask | 1 << (row * self.count + column - at)
                    });
                    if way.covered & mask == 0 {
                        let mut way = way.clone();
                        way.score += one.1;
                        way.so_far += part(one);
                        way.covered |= mask;
                        way.places.push(*one);
                        next.push(way);
                    }
                }
            }
            // Of the ways that leave the same cells, only the best can win.
            next.sort_by(|a, b| b.score.total_cmp(&a.score));
            ways = Vec::with_capacity(next.len());
            for way in next {
                if ways.iter().all(|kept: &Way| kept.covered != way.covered) {
                    ways.push(way);
                }
            }
            ways.sort_by(|a, b| b.so_far.total_cmp(&a.so_far));
            ways.truncate(WAYS);
        }
        ways.into_iter()
            .next()
            .map_or_else(Vec::new, |way| way.places)
    }

    /// How much more likely one item is at this place than something else. `None`: impossible.
    fn score(&self, place: Place, free: &[bool]) -> Option<f32> {
        /// Each item more is one more thing to explain.
        const ITEM: f32 = 1.0;
        /// Part of a cell a drawing may be aside, and how much more counts.
        const CENTRED: (f32, f32) = (0.15, 6.0);
        /// No drawing over a line from one side to the other.
        const CUT: f32 = 1.0;
        /// No drawing in a part of it.
        const BARE: f32 = 8.0;
        let at = |column: usize, row: usize| row * self.count + column;
        if place.column + place.width > self.count || place.row + place.height > self.count {
            return None;
        }
        let mut tint = None;
        for (column, row) in place.cells() {
            let here = self.tints[at(column, row)];
            if !free[at(column, row)] || (tint.is_some() && here.is_some() && tint != here) {
                return None;
            }
            tint = tint.or(here);
        }
        let columns = place.column..place.column + place.width;
        let rows = place.row..place.row + place.height;
        let mut score = -ITEM;
        for column in columns.clone().skip(1) {
            let mut most = 0.0_f32;
            for row in rows.clone() {
                let crossed = self.sides(column, row)[0].crossed;
                let (before, after) = (at(column - 1, row), at(column, row));
                let beside =
                    self.spread[before].across[PARTS - 1].min(self.spread[after].across[0]);
                score += goes_on(crossed, beside);
                most = most.max(crossed);
            }
            score -= if most < CROSSED[0] { CUT } else { 0.0 };
        }
        for row in rows.clone().skip(1) {
            let mut most = 0.0_f32;
            for column in columns.clone() {
                let crossed = self.sides(column, row)[2].crossed;
                let (before, after) = (at(column, row - 1), at(column, row));
                let beside = self.spread[before].down[PARTS - 1].min(self.spread[after].down[0]);
                score += goes_on(crossed, beside);
                most = most.max(crossed);
            }
            score -= if most < CROSSED[0] { CUT } else { 0.0 };
        }
        let across: Vec<f32> = columns
            .clone()
            .flat_map(|column| {
                let rows = rows.clone();
                (0..PARTS).map(move |part| {
                    rows.clone()
                        .map(|row| self.spread[at(column, row)].across[part])
                        .sum::<f32>()
                        / place.height as f32
                })
            })
            .collect();
        let down: Vec<f32> = rows
            .flat_map(|row| {
                let columns = columns.clone();
                (0..PARTS).map(move |part| {
                    columns
                        .clone()
                        .map(|column| self.spread[at(column, row)].down[part])
                        .sum::<f32>()
                        / place.width as f32
                })
            })
            .collect();
        for parts in [across, down] {
            score -= match aside(&parts) {
                Some(aside) => (aside - CENTRED.0).max(0.0) * CENTRED.1,
                None => BARE,
            };
        }
        Some(score)
    }

    /// Where a place is in the window, in pixels.
    #[must_use]
    pub fn area(&self, place: Place) -> Area {
        let line = |index: usize, upright: bool| self.square.line(index, self.count, upright);
        let (left, top) = (line(place.column, true), line(place.row, false));
        let right = line(place.column + place.width, true);
        let bottom = line(place.row + place.height, false);
        self.in_window(left, top, right, bottom)
    }

    /// The row of tab names right above the grid. The name of the open tab is on the same colour as
    /// [`StashGrid::color`]. In a folder, it is the row of the tabs of that folder.
    #[must_use]
    pub fn names(&self) -> Area {
        let unit = self.view.unit;
        let (left, top) = (self.square.left, self.square.top);
        let right = left + self.square.side;
        self.in_window(left, top - TABS * unit, right, top - (FRAME + 1.0) * unit)
    }

    fn in_window(&self, left: f32, top: f32, right: f32, bottom: f32) -> Area {
        let [left, right] = [left, right].map(|x| x.round().max(0.0) as usize + self.view.corner.0);
        let [top, bottom] = [top, bottom].map(|y| y.round().max(0.0) as usize + self.view.corner.1);
        Area {
            left,
            top,
            width: right - left,
            height: bottom - top,
        }
    }

    /// The colour of the open tab: red, green and blue of the frame around the grid.
    #[must_use]
    pub fn color(&self) -> [u8; 3] {
        let out = FRAME * self.view.unit;
        let sides = [
            self.square.left - out,
            self.square.left + self.square.side + out,
        ];
        let mut pixels: Vec<Pixel> = sides
            .into_iter()
            .flat_map(|x| self.square.along().map(move |along| (x, along)))
            .map(|(x, along)| {
                let y = self.square.top + along;
                self.view.pixel(x.round() as i32, y.round() as i32)
            })
            .collect();
        // A panel can cover a part of a side.
        pixels.sort_unstable_by_key(|pixel| lightness(*pixel));
        let seen = &pixels[pixels.len() / 2..pixels.len() * 9 / 10];
        [0, 1, 2].map(|part| {
            let sum: i32 = seen.iter().map(|pixel| pixel[part]).sum();
            (sum / seen.len().max(1) as i32) as u8
        })
    }

    /// Whether all of a place is seen.
    fn is_open(&self, place: Place) -> bool {
        const SEEN: i32 = 10;
        let cell = |column: usize, row: usize| self.cells[row * self.count + column];
        if place.width * place.height == 0
            || place.column + place.width > self.count
            || place.row + place.height > self.count
            || place
                .cells()
                .any(|(column, row)| cell(column, row) == Cell::Unknown)
        {
            return false;
        }
        let size = self.square.side / self.count as f32;
        let within = 4.0 * self.view.unit;
        // Beside a covered cell, the panel can hide the edge of this one.
        place.cells().all(|(column, row)| {
            let (left, top) = (
                self.square.line(column, self.count, true),
                self.square.line(row, self.count, false),
            );
            let covered = |column: Option<usize>, row: Option<usize>| match (column, row) {
                (Some(column), Some(row)) if column < self.count && row < self.count => {
                    cell(column, row) == Cell::Unknown
                }
                _ => false,
            };
            let beside = [
                covered(column.checked_sub(1), Some(row)),
                covered(Some(column + 1), Some(row)),
                covered(Some(column), row.checked_sub(1)),
                covered(Some(column), Some(row + 1)),
            ];
            // The title of a panel is as bright as a drawing. No panel covers the item it is about.
            if self.lent[row * self.count + column]
                && cell(column, row) != Cell::Hovered
                && beside.contains(&true)
            {
                return false;
            }
            let empty = cell(column, row) == Cell::Empty;
            let seen = |line: f32, start: f32, upright: bool| {
                let light = (1..16)
                    .map(|part| start + part as f32 * size / 16.0)
                    .filter(|along| {
                        let (line, along) = (line.round() as i32, along.round() as i32);
                        strongest(self.view.beside(line, along, 0, upright)) >= SEEN
                    })
                    .count();
                empty || light >= 6
            };
            (!beside[0] || seen(left + within, top, true))
                && (!beside[1] || seen(left + size - within, top, true))
                && (!beside[2] || seen(top + within, left, false))
                && (!beside[3] || seen(top + size - within, left, false))
        })
    }

    /// A fingerprint of the drawing in a place, of [`LOOK`] bytes, for [`same_look`]. The tint behind
    /// it and the number of a stack are left out. It holds which parts are lighter than which, not
    /// how light they are: the drawing cannot be seen in it.
    ///
    /// `None` when a part of the place is covered or not clear. A place without an item has a look
    /// too, which is the look of no item.
    #[must_use]
    pub fn look(&self, place: Place) -> Option<Vec<u8>> {
        if !self.is_open(place) {
            return None;
        }
        let unit = self.view.unit;
        let line = |index: usize, upright: bool| self.square.line(index, self.count, upright);
        let (left, top) = (
            line(place.column, true) + 3.0 * unit,
            line(place.row, false) + 3.0 * unit,
        );
        let width = line(place.column + place.width, true) - 2.0 * unit - left;
        let height = line(place.row + place.height, false) - 2.0 * unit - top;
        Some(
            self.view
                .drawing([left, top, width, height], (place.width, place.height)),
        )
    }

    /// The left, right, top and bottom of a cell.
    fn sides(&self, column: usize, row: usize) -> [Edge; 4] {
        let across = self.count + 1;
        [
            self.upright[row * across + column],
            self.upright[row * across + column + 1],
            self.level[column * across + row],
            self.level[column * across + row + 1],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: [u8; 3] = [3, 3, 34];
    const RED: [u8; 3] = [44, 4, 4];
    const GREEN: [u8; 3] = [5, 26, 3];
    const FRAME_COLOR: [u8; 3] = [90, 110, 30];

    /// A window of the game, drawn: `top` is in pixels of a window [`SCREEN`] high.
    struct Drawn {
        picture: Picture,
        top: f32,
        count: usize,
    }

    impl Drawn {
        fn new(width: usize, height: usize, top: f32, count: usize) -> Self {
            let rgba = [8, 8, 8, 255].repeat(width * height);
            let mut drawn = Self {
                picture: Picture::new(width, height, rgba).expect("a picture"),
                top,
                count,
            };
            let unit = height as f32 / SCREEN;
            let (left, top) = (LEFT * unit, top * unit);
            let side = SIDE * unit;
            drawn.fill(
                left - 3.0 * unit,
                top - 3.0 * unit,
                side + 6.0 * unit,
                side + 6.0 * unit,
                FRAME_COLOR,
            );
            drawn.fill(
                left - unit,
                top - unit,
                side + 2.0 * unit,
                side + 2.0 * unit,
                [8, 8, 8],
            );
            for index in 0..=count {
                let along = index as f32 * side / count as f32;
                drawn.fill(
                    left + along - unit * 0.7,
                    top,
                    unit * 1.4,
                    side,
                    [64, 54, 38],
                );
                drawn.fill(
                    left,
                    top + along - unit * 0.7,
                    side,
                    unit * 1.4,
                    [64, 54, 38],
                );
            }
            drawn
        }

        fn fill(&mut self, left: f32, top: f32, width: f32, height: f32, color: [u8; 3]) {
            let columns =
                left.round() as usize..(left + width).round().max(left.round() + 1.0) as usize;
            for y in top.round() as usize..(top + height).round().max(top.round() + 1.0) as usize {
                for x in columns.clone() {
                    let at = (y * self.picture.width + x) * 4;
                    self.picture.rgba[at..at + 3].copy_from_slice(&color);
                }
            }
        }

        /// Left, top and side of a cell.
        fn cell(&self, column: usize, row: usize) -> (f32, f32, f32) {
            let unit = self.picture.height as f32 / SCREEN;
            let cell = SIDE * unit / self.count as f32;
            let (left, top) = (LEFT * unit, self.top * unit);
            (left + column as f32 * cell, top + row as f32 * cell, cell)
        }

        /// An item: the tint, and a drawing over the lines where `art` gives a light, from the place
        /// in the item, between 0 and 1.
        fn item(&mut self, place: Place, tint: [u8; 3], art: impl Fn(f32, f32) -> Option<u8>) {
            let unit = self.picture.height as f32 / SCREEN;
            for (column, row) in place.cells() {
                let (left, top, cell) = self.cell(column, row);
                let within = 1.5 * unit;
                self.fill(
                    left + within,
                    top + within,
                    cell - 2.0 * within,
                    cell - 2.0 * within,
                    tint,
                );
            }
            let (left, top, cell) = self.cell(place.column, place.row);
            let (width, height) = (cell * place.width as f32, cell * place.height as f32);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    if let Some(light) = art(x as f32 / width, y as f32 / height) {
                        self.fill(
                            left + x as f32,
                            top + y as f32,
                            1.0,
                            1.0,
                            [light, light, light - 10],
                        );
                    }
                }
            }
        }

        fn grid(&self) -> StashGrid<'_> {
            StashGrid::find(&self.picture).expect("a grid")
        }
    }

    fn place(column: usize, row: usize, width: usize, height: usize) -> Place {
        Place {
            column,
            row,
            width,
            height,
        }
    }

    /// Armour: wide, lighter at the top.
    fn armour(x: f32, y: f32) -> Option<u8> {
        ((0.12..0.88).contains(&x) && (0.06..0.94).contains(&y)).then(|| 170 - (y * 90.0) as u8)
    }

    /// A ring: round, with a hole.
    fn ring(x: f32, y: f32) -> Option<u8> {
        let far = (x - 0.5).hypot(y - 0.5);
        (0.2..0.38).contains(&far).then(|| 90 + (x * 100.0) as u8)
    }

    #[test]
    fn reads_an_empty_tab() {
        for (height, top, count) in [(1080, 126.0, 12), (1440, 161.3, 24), (720, 119.3, 12)] {
            let drawn = Drawn::new(height * 16 / 9, height, top, count);
            let grid = drawn.grid();
            assert_eq!(grid.side(), count);
            assert!(grid.cells().iter().all(|cell| *cell == Cell::Empty));
            assert_eq!(grid.hovered(), None);
            assert_eq!(grid.places(), []);
            assert_eq!(grid.color(), FRAME_COLOR);
            let names = grid.names();
            let line = grid.area(place(0, 0, 1, 1)).top;
            assert!(names.top + names.height < line && line - names.top < 40 * height / 1080);
        }
    }

    #[test]
    fn gives_no_grid_without_one() {
        let blank =
            Picture::new(1920, 1080, [8, 8, 8, 255].repeat(1920 * 1080)).expect("a picture");
        assert!(StashGrid::find(&blank).is_none());
        // Slots at no regular distance, as in the tab of the currencies.
        let mut slots = Drawn {
            picture: blank,
            top: 126.0,
            count: 12,
        };
        for index in 0..40_u16 {
            let (x, y) = (f32::from(index % 8), f32::from(index / 8));
            slots.fill(40.0 + x * 71.0, 150.0 + y * 97.0, 50.0, 50.0, [70, 60, 40]);
            slots.fill(42.0 + x * 71.0, 152.0 + y * 97.0, 46.0, 46.0, BLUE);
        }
        assert!(StashGrid::find(&slots.picture).is_none());
        let small = Drawn::new(640, 360, 126.0, 12);
        assert!(StashGrid::find(&small.picture).is_none());
    }

    #[test]
    fn groups_the_cells_of_an_item_and_leaves_neighbours_apart() {
        let mut drawn = Drawn::new(1920, 1080, 126.0, 12);
        let items = [
            place(0, 0, 2, 3),
            place(2, 0, 2, 3),
            place(5, 5, 1, 1),
            place(6, 5, 1, 1),
        ];
        drawn.item(items[0], BLUE, armour);
        drawn.item(items[1], RED, armour);
        drawn.item(items[2], BLUE, ring);
        drawn.item(items[3], BLUE, ring);
        let grid = drawn.grid();
        assert_eq!(grid.places(), items);
        let taken = grid
            .cells()
            .iter()
            .filter(|cell| **cell == Cell::Item)
            .count();
        assert_eq!(taken, 14);
    }

    #[test]
    fn a_panel_hides_cells_and_not_the_item_it_is_about() {
        let mut drawn = Drawn::new(1920, 1080, 126.0, 12);
        let hovered = place(3, 8, 2, 3);
        drawn.item(hovered, GREEN, armour);
        drawn.item(place(1, 2, 1, 1), BLUE, ring);
        drawn.item(place(10, 2, 1, 1), BLUE, ring);
        // From the first column to the eighth, right above the item.
        let ((left, top, cell), (_, below, _)) = (drawn.cell(0, 1), drawn.cell(0, 8));
        drawn.fill(left, top, cell * 8.0, below - top, [1, 1, 1]);
        for line in 0..8_u8 {
            let y = top + 20.0 + f32::from(line) * 40.0;
            for letter in 0..20_u8 {
                drawn.fill(
                    left + 40.0 + f32::from(letter) * 15.0,
                    y,
                    7.0,
                    14.0,
                    [136, 136, 255],
                );
            }
        }
        let grid = drawn.grid();
        assert_eq!(grid.hovered(), Some(hovered));
        assert!(grid.places().contains(&hovered));
        for row in 1..8 {
            for column in 0..8 {
                assert_eq!(
                    grid.cells()[row * 12 + column],
                    Cell::Unknown,
                    "{column} {row}"
                );
            }
        }
        assert_eq!(grid.look(place(1, 2, 1, 1)), None);
        assert!(grid.look(hovered).is_some());
        assert!(grid.look(place(10, 2, 1, 1)).is_some());
        assert_eq!(grid.look(place(11, 11, 2, 1)), None);
    }

    #[test]
    fn a_cell_the_edge_of_a_panel_crosses_is_not_told() {
        let mut drawn = Drawn::new(1920, 1080, 126.0, 12);
        let hovered = place(3, 8, 2, 3);
        drawn.item(hovered, GREEN, armour);
        // From the middle of a row, and of a column, to the item: its title is golden.
        let ((left, top, cell), (_, below, _)) = (drawn.cell(1, 1), drawn.cell(0, 8));
        let (left, top) = (left + cell * 0.6, top + cell * 0.3);
        drawn.fill(left, top, cell * 6.0, below - top, [1, 1, 1]);
        drawn.fill(left, top, cell * 6.0, cell * 0.8, [92, 74, 30]);
        let grid = drawn.grid();
        assert_eq!(grid.hovered(), Some(hovered));
        for (at, cell) in grid.cells().iter().enumerate() {
            let (column, row) = (at % 12, at / 12);
            let expected = if hovered.has(column, row) {
                Cell::Hovered
            } else if (1..8).contains(&column) && (1..8).contains(&row) {
                Cell::Unknown
            } else {
                continue;
            };
            assert_eq!(*cell, expected, "{column} {row}");
        }
        // What the panel does not reach, and the row of the item, are read as before.
        for (column, row) in [(11, 0), (10, 5), (0, 8), (9, 8), (1, 11)] {
            assert_eq!(
                grid.cells()[row * 12 + column],
                Cell::Empty,
                "{column} {row}"
            );
        }
        assert_eq!(grid.places(), [hovered]);
    }

    #[test]
    fn a_look_follows_the_drawing_and_not_the_tint() {
        let at = place(4, 4, 2, 3);
        let look = |tint: [u8; 3], dim: f32, art: fn(f32, f32) -> Option<u8>| {
            let mut drawn = Drawn::new(1920, 1080, 126.0, 12);
            drawn.item(at, tint, |x, y| {
                art(x, y).map(|light| (f32::from(light) * dim) as u8)
            });
            let look = drawn.grid().look(at).expect("a look");
            assert_eq!(look.len(), LOOK);
            look
        };
        let first = look(BLUE, 1.0, armour);
        assert!(same_look(&first, &look(GREEN, 1.0, armour)));
        assert!(same_look(&first, &look(RED, 0.9, armour)));
        assert!(!same_look(&first, &look(BLUE, 1.0, ring)));
        assert!(!same_look(
            &first,
            &look(BLUE, 1.0, |x, y| armour(x, 1.0 - y))
        ));
        let drawn = Drawn::new(1920, 1080, 126.0, 12);
        let nothing = drawn.grid().look(at).expect("a look");
        assert!(!same_look(&first, &nothing) && !same_look(&nothing, &first));
        assert!(same_look(&nothing, &nothing));
        assert!(!same_look(&first, &[]) && !same_look(&[], &[]));
    }

    #[test]
    fn a_part_of_the_window_is_enough() {
        let mut drawn = Drawn::new(1920, 1080, 161.3, 12);
        drawn.item(place(7, 3, 1, 1), GREEN, ring);
        let area = StashGrid::part(1920, 1080);
        let rows = area.top..area.top + area.height;
        let rgba = rows
            .flat_map(|y| {
                let start = (y * 1920 + area.left) * 4;
                drawn.picture.rgba[start..start + area.width * 4].to_vec()
            })
            .collect();
        let part = Picture::new(area.width, area.height, rgba).expect("a picture");
        let (whole, part) = (
            drawn.grid(),
            StashGrid::find_in_part(&part, 1080).expect("a grid"),
        );
        assert_eq!(whole.cells(), part.cells());
        assert_eq!(part.hovered(), Some(place(7, 3, 1, 1)));
        let item = place(7, 3, 1, 1);
        assert_eq!(whole.area(item), part.area(item));
        assert_eq!(whole.look(item), part.look(item));
        assert_eq!((whole.names(), whole.color()), (part.names(), part.color()));
    }
}
