//! What the stash mode sees in one picture of the game (ADR-0022): the open tab, its grid, and the
//! panel of the item under the mouse. Nothing is kept here.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use poe2_advisor::{parse_item_header, stack_size};
use poe2_screen::{Area, Cell, Picture, Place, StashGrid};

use crate::{
    engine::rarity_class,
    look::{part_of, size_of},
    read_text::{self, Panel, TextReader, is_latin},
    screen::Label,
    stash::{Source, StashItem},
    stash_tabs::Spot,
    stash_watch::Heading,
    tab_name::{self, OpenTab},
    win::Frame,
};

/// The widest panel, as a share of the window's height.
const WIDEST: f32 = 0.76;
/// Room most panels need above an item, in the same way.
const ROOM: f32 = 0.36;
/// Between the text of a panel and its side, in the same way: the longest line rarely fills it.
const EDGE: f32 = 0.05;
/// The rows of tab names, for a window 1080 pixels high, and the size of the parts they are cut into.
const HEADING: (usize, usize, usize) = (60, 172, 8);

/// The recognisers Windows has. The one of any language written with the Latin alphabet reads the
/// others.
pub struct Sight(Vec<(&'static str, TextReader)>);

impl Sight {
    /// Those of this computer.
    pub fn new() -> Self {
        let codes = ["en", "ru", "ja", "ko", "zh-Hans", "zh-Hant", "th"];
        let readers = codes.into_iter();
        Self(
            readers
                .filter_map(|code| Some((code, TextReader::new(code)?)))
                .collect(),
        )
    }

    /// The one for a language of the game.
    pub fn reader(&self, code: &str) -> Option<&TextReader> {
        let is_for = |other: &str| other == code || (is_latin(other) && is_latin(code));
        let mut all = self.0.iter();
        all.find(|(other, _)| is_for(other))
            .map(|(_, reader)| reader)
    }

    /// The open tab, and the language of the game when it is the stash of the player.
    pub fn tab(&self, picture: &Picture) -> Option<NamedTab> {
        let mut first = None;
        for (_, reader) in &self.0 {
            let tab = tab_name::open_tab(reader, picture)?;
            let code = poe2_lang::stash_language(&tab.title);
            if code.is_some() {
                return Some((tab, code));
            }
            // Without its title, nothing says whose stash it is: a panel stands over it.
            if !tab.title.is_empty() {
                first.get_or_insert((tab, None));
            }
        }
        first
    }
}

/// The open tab, and the language of the game when it is the stash of the player.
pub type NamedTab = (OpenTab, Option<&'static str>);

/// One picture of the stash.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Cells in a row; 0: a tab without a grid.
    pub side: usize,
    /// What each one holds, one row after the other.
    pub cells: Vec<Cell>,
    /// The item the mouse is on, and what it looks like.
    pub hovered: Option<(Spot, Option<Vec<u8>>)>,
    /// The grid in the window: left, top, and the side of a cell.
    grid: (f32, f32, f32),
    /// The names of the tabs.
    pub heading: Heading,
}

impl Look {
    /// `None`: no stash is open.
    pub fn of(picture: &Picture) -> Option<Self> {
        let heading = heading(picture);
        let Some(grid) = StashGrid::find(picture) else {
            return tab_name::is_there(picture).then(|| Self {
                side: 0,
                cells: Vec::new(),
                hovered: None,
                grid: (0.0, 0.0, 0.0),
                heading,
            });
        };
        let side = grid.side();
        let all = grid.area(Place {
            column: 0,
            row: 0,
            width: side,
            height: side,
        });
        Some(Self {
            side,
            cells: grid.cells().to_vec(),
            hovered: grid
                .hovered()
                .map(|place| (Spot::from(place), grid.look(place))),
            grid: (
                all.left as f32,
                all.top as f32,
                all.width as f32 / side as f32,
            ),
            heading,
        })
    }

    /// The same without the item the player holds, drawn where the mouse is: what is under it cannot be
    /// told. An item in its place is lit when the mouse is on it.
    pub fn without_held(mut self, cursor: Option<(f32, f32)>) -> Self {
        /// Half of the largest item, in cells of an ordinary tab, and what is around it.
        const REACH: (f32, f32) = (1.6, 2.6);
        let (Some((x, y)), true, None) = (cursor, self.side > 0, &self.hovered) else {
            return self;
        };
        let (left, top, cell) = self.grid;
        let at = |from: f32, to: f32| {
            let cells = (to - from) / cell;
            (cells >= 0.0 && cells < self.side as f32).then_some(cells as usize)
        };
        let (Some(column), Some(row)) = (at(left, x), at(top, y)) else {
            return self;
        };
        if self.cells.get(row * self.side + column) == Some(&Cell::Empty) {
            return self;
        }
        let ordinary = cell * self.side as f32 / 12.0;
        for (at, one) in self.cells.iter_mut().enumerate() {
            let middle = |from: f32, index: usize| from + (index as f32 + 0.5) * cell;
            let (across, down) = (
                (middle(left, at % self.side) - x).abs(),
                (middle(top, at / self.side) - y).abs(),
            );
            if across < REACH.0 * ordinary && down < REACH.1 * ordinary {
                *one = Cell::Unknown;
            }
        }
        self
    }

    /// Left, top, width and height of some cells in the window.
    pub fn area(&self, spot: Spot) -> [f32; 4] {
        let (left, top, cell) = self.grid;
        [
            left + spot.column as f32 * cell,
            top + spot.row as f32 * cell,
            spot.width as f32 * cell,
            spot.height as f32 * cell,
        ]
    }

    /// The cells whose middle is on an item of the picture.
    pub fn spot(&self, label: &Label) -> Option<Spot> {
        if self.side == 0 {
            return None;
        }
        let middle = |at: usize| {
            let (column, row) = (at % self.side, at / self.side);
            let [left, top, width, height] = self.area(Spot {
                column,
                row,
                width: 1,
                height: 1,
            });
            (left + width / 2.0, top + height / 2.0)
        };
        let on: Vec<(usize, usize)> = (0..self.cells.len())
            .filter(|at| label.holds(middle(*at)))
            .map(|at| (at % self.side, at / self.side))
            .collect();
        let columns = || on.iter().map(|(column, _)| *column);
        let rows = || on.iter().map(|(_, row)| *row);
        let (column, row) = (columns().min()?, rows().min()?);
        Some(Spot {
            column,
            row,
            width: columns().max()? + 1 - column,
            height: rows().max()? + 1 - row,
        })
    }

    /// Whether something of the game stands over a part of these cells.
    pub fn is_covered(&self, spot: Spot) -> bool {
        spot.cells().any(|(column, row)| {
            let cell = self.cells.get(row * self.side + column);
            cell.is_none_or(|cell| *cell == Cell::Unknown)
        })
    }

    /// Whether another tab is open now.
    pub fn heading_is_other(&self, now: &Self) -> bool {
        let contradicts = |a: &Cell, b: &Cell| {
            matches!(
                (a, b),
                (Cell::Empty, Cell::Item | Cell::Hovered)
                    | (Cell::Item | Cell::Hovered, Cell::Empty)
            )
        };
        let both = self.cells.iter().zip(&now.cells);
        self.side != now.side
            || self.heading.differs(&now.heading)
                && (self.side == 0 || both.filter(|(a, b)| contradicts(a, b)).count() > 1)
    }
}

/// The brightness of the rows of tab names, part by part.
fn heading(picture: &Picture) -> Heading {
    let unit = picture.height as f32 / 1080.0;
    let (from, to, part) = HEADING;
    let columns = (picture.width as f32 / unit) as usize / part;
    let rows = (to - from) / part;
    let pixel = |x: f32, y: f32| {
        let (x, y) = ((x * unit) as usize, (y * unit) as usize);
        let at = (y * picture.width + x) * 4;
        let color = picture.rgba.get(at..at + 3).unwrap_or(&[0, 0, 0]);
        color.iter().map(|c| u32::from(*c)).max().unwrap_or(0)
    };
    let parts = (0..rows * columns).map(|at| {
        let (x, y) = (at % columns, at / columns);
        let points = part * part / 4;
        let sum: u32 = (0..points)
            .map(|point| {
                let (right, down) = (point % (part / 2) * 2, point / (part / 2) * 2);
                pixel((x * part + right) as f32, (from + y * part + down) as f32)
            })
            .sum();
        (sum / points as u32) as u8
    });
    Heading(parts.collect())
}

/// Where the mouse rests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// An item of the grid.
    Item(Spot),
    /// Somewhere else in the window.
    Point(f32, f32),
}

/// What reading a panel gives.
pub enum PanelAnswer {
    /// The mouse went away, or the picture could not be taken.
    Gone,
    /// No panel, or not sure.
    Nothing,
    /// The panel, and what the item looks like in the grid.
    Found(Box<Panel>, Vec<u8>),
}

/// A part of a picture.
pub fn cut(picture: &Picture, part: Area) -> Option<Picture> {
    read_text::part(
        picture,
        (part.left as f32, part.top as f32),
        (part.width as f32, part.height as f32),
    )
}

/// The left part of the window, where the stash opens, from top to bottom.
pub fn stash_side((width, height): (usize, usize)) -> Area {
    Area {
        left: 0,
        top: 0,
        width: StashGrid::part(width, height).width,
        height,
    }
}

/// Reads the panel of what the mouse is on, in a picture taken now.
pub fn read_target(sight: &Sight, code: &str, frame: Frame, target: Target) -> PanelAnswer {
    let size = size_of(frame);
    let high = size.1 as f32;
    let Some(reader) = sight.reader(code) else {
        return PanelAnswer::Nothing;
    };
    // The item and its panel in one picture: the mouse can go to another item meanwhile.
    let (from, to) = match target {
        Target::Item(_) => (0.0, stash_side(size).width as f32 + WIDEST * high),
        Target::Point(x, _) => (x - WIDEST * high, x + WIDEST * high),
    };
    let left = from.max(0.0) as usize;
    let part = Area {
        left,
        top: 0,
        width: (to as usize).min(size.0).saturating_sub(left),
        height: size.1,
    };
    let Ok(picture) = part_of(frame, part) else {
        return PanelAnswer::Gone;
    };
    let (item, slack, drawing) = match target {
        // The largest items go this far from the mouse.
        Target::Point(x, y) => ([x, y, x, y], 0.1 * high, Vec::new()),
        Target::Item(spot) => {
            let look = cut(&picture, stash_side(size)).and_then(|left| Look::of(&left));
            let Some(look) = look else {
                return PanelAnswer::Gone;
            };
            let [left, top, width, height] = look.area(spot);
            match look.hovered {
                Some((on, drawing)) if on == spot => (
                    [left, top, left + width, top + height],
                    0.01 * high,
                    drawing.unwrap_or_default(),
                ),
                _ => return PanelAnswer::Gone,
            }
        }
    };
    match read_panel_of(reader, code, (&picture, left), item, slack, size.0) {
        Some(panel) => PanelAnswer::Found(Box::new(panel), drawing),
        None => PanelAnswer::Nothing,
    }
}

/// The panel of the item at `item` (left, top, right, bottom), give or take `slack` pixels, in a
/// window `window` pixels wide. The picture starts at the second value, in the window.
///
/// The game draws it right above the item, with the same middle; when there is no room there, right
/// beside the item, toward the middle of the window. Measured on 26 real screenshots.
fn read_panel_of(
    reader: &TextReader,
    code: &str,
    (picture, from): (&Picture, usize),
    item: [f32; 4],
    slack: f32,
    window: usize,
) -> Option<Panel> {
    let (from, wide, high) = (from as f32, window as f32, picture.height as f32);
    let [left, top, right, _] = item;
    let middle = left.midpoint(right);
    let half = WIDEST / 2.0 * high;
    // Near a side of the window, it stays inside.
    let inside = middle.clamp(half, (wide - half).max(half));
    let above = [inside - half, 0.0, inside + half, top + slack];
    let beside = if middle < wide / 2.0 {
        [right - slack, 0.0, right + WIDEST * high, high]
    } else {
        [left - WIDEST * high, 0.0, left + slack, high]
    };
    let places = if top < ROOM * high {
        [beside, above]
    } else {
        [above, beside]
    };
    places.into_iter().find_map(|place| {
        let corner = ((place[0] - from).max(0.0), place[1]);
        let reach = (place[2] - from - corner.0, place[3]);
        let near = read_text::part(picture, corner, reach)?;
        let found = read_text::find(reader, code, &near, picture.height);
        let mut panel = found
            .map_err(|error| eprintln!("Windows cannot read a panel: {error}"))
            .ok()??;
        panel.place[0] += from + corner.0;
        panel.place[2] += from + corner.0;
        let is_above = place == above;
        is_of(panel.place, item, is_above, slack + EDGE * high, wide).then_some(panel)
    })
}

/// Whether the text at `place` is in the panel of the item: another panel, as the one of what is
/// worn, stands further.
fn is_of(place: [f32; 4], item: [f32; 4], is_above: bool, near: f32, window: f32) -> bool {
    let [left, _, right, _] = place;
    if is_above {
        let (middle, half) = (left.midpoint(right), (right - left) / 2.0);
        let expected = item[0].midpoint(item[2]);
        let is_against_a_side = expected < half + near || expected > window - half - near;
        return (middle - expected).abs() < near || is_against_a_side;
    }
    // Between the text and the item, only the edge of the panel.
    let gap = if left > item[0] {
        left - item[2]
    } else {
        item[0] - right
    };
    gap < 3.0 * near
}

/// The item a panel is about.
pub fn item_from(panel: &Panel) -> Option<StashItem> {
    let text = &panel.item.text;
    let header = parse_item_header(text).ok()?;
    Some(StashItem {
        title: header.name,
        base: header.base_type,
        rarity: rarity_class(&header.rarity).to_owned(),
        kind: "info".to_owned(),
        count: stack_size(text).unwrap_or(1),
        unread: panel.item.unread.len(),
        text: text.clone(),
        source: Source::Hovered,
        ..StashItem::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_of_an_item_is_right_above_it_or_right_beside() {
        // Measured on real screenshots, in a window of 1920 x 1080: the text, the item.
        let item = [176.0, 541.0, 280.0, 749.0];
        assert!(is_of([45.0, 140.0, 410.0, 530.0], item, true, 54.0, 1920.0));
        let item = [298.0, 362.0, 383.0, 527.0];
        assert!(is_of(
            [400.0, 10.0, 800.0, 420.0],
            item,
            false,
            54.0,
            1920.0
        ));
        // What is worn, in a second panel.
        assert!(!is_of(
            [840.0, 10.0, 1200.0, 420.0],
            item,
            false,
            54.0,
            1920.0
        ));
        let item = [1329.0, 122.0, 1435.0, 336.0];
        assert!(is_of(
            [570.0, 10.0, 1310.0, 500.0],
            item,
            false,
            54.0,
            1920.0
        ));
        assert!(!is_of(
            [620.0, 140.0, 990.0, 530.0],
            item,
            true,
            54.0,
            1920.0
        ));
    }

    #[test]
    fn what_the_player_holds_hides_the_cells_around_the_mouse() {
        let look = |under: Cell, hovered| {
            let mut cells = vec![Cell::Empty; 144];
            cells[5 * 12 + 5] = under;
            Look {
                side: 12,
                cells,
                hovered,
                grid: (20.0, 130.0, 50.0),
                heading: Heading(Vec::new()),
            }
        };
        let mouse = Some((20.0 + 5.5 * 50.0, 130.0 + 5.5 * 50.0));
        let held = look(Cell::Item, None).without_held(mouse);
        let told = |look: &Look, column: usize, row: usize| look.cells[row * 12 + column];
        for (column, row) in [(5, 5), (4, 5), (6, 7), (5, 3)] {
            assert_eq!(told(&held, column, row), Cell::Unknown, "{column} {row}");
        }
        for (column, row) in [(8, 5), (5, 9), (0, 0)] {
            assert_eq!(told(&held, column, row), Cell::Empty, "{column} {row}");
        }
        // An empty cell under the mouse, an item in its place, or the mouse elsewhere.
        for (one, mouse) in [
            (look(Cell::Empty, None), mouse),
            (look(Cell::Hovered, Some((Spot::default(), None))), mouse),
            (look(Cell::Item, None), Some((900.0, 400.0))),
            (look(Cell::Item, None), None),
        ] {
            assert_eq!(one.clone().without_held(mouse), one);
        }
    }

    #[test]
    fn the_cells_of_an_item_come_from_its_place_in_the_window() {
        let look = Look {
            side: 12,
            cells: vec![Cell::Item; 144],
            hovered: None,
            grid: (20.0, 130.0, 50.0),
            heading: Heading(Vec::new()),
        };
        let spot = Spot {
            column: 3,
            row: 2,
            width: 2,
            height: 3,
        };
        let [left, top, width, height] = look.area(spot);
        // Found a few pixels aside, as a picture on the screen is.
        let label = Label::at(
            [left + 4.0, top - 3.0, width - 6.0, height],
            String::new(),
            "low",
        );
        assert_eq!(look.spot(&label), Some(spot));
        let bag = Label::at([1400.0, 700.0, 50.0, 50.0], String::new(), "low");
        assert_eq!(look.spot(&bag), None);
    }
}
