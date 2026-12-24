//! What the stash mode sees in one picture of the game (ADR-0022): the open tab, its grid, and the
//! panel of the item under the mouse. Nothing is kept here.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use poe2_advisor::{parse_item_header, stack_size};
use poe2_screen::{Area, Cell, Picture, Place, Slots, StashGrid, square_below};

use crate::{
    engine::rarity_class,
    look::{part_of, size_of},
    read_text::{self, Panel, TextReader, is_latin},
    screen::Label,
    stash::{Source, StashItem},
    stash_tabs::Spot,
    stash_watch::Heading,
    tab_layouts::{Form, Known, Layout, Share, recognise},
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

/// The places of the open tab in a picture.
pub enum Places<'a> {
    /// The cells of a grid.
    Grid(StashGrid<'a>),
    /// The slots of a known tab without a grid.
    Slots(&'static Layout, Slots<'a>),
}

impl<'a> Places<'a> {
    /// `known`: the tab without a grid of the picture before.
    pub fn of(picture: &'a Picture, known: Option<Known>) -> Option<Self> {
        let grid = StashGrid::find(picture).map(Self::Grid);
        grid.or_else(|| recognise(picture, known).map(|(tab, slots)| Self::Slots(tab, slots)))
    }

    /// What is drawn at a place, `None` when it is not in plain sight.
    pub fn look(&self, spot: Spot) -> Option<Vec<u8>> {
        match self {
            Self::Grid(grid) => grid.look(spot.into()),
            Self::Slots(_, slots) => slots.look(spot.column),
        }
    }

    /// The places that hold something.
    pub fn taken(&self) -> Vec<Spot> {
        match self {
            Self::Grid(grid) => grid.places().into_iter().map(Spot::from).collect(),
            Self::Slots(_, slots) => {
                let taken = slots.cells().iter().enumerate();
                taken
                    .filter(|(_, cell)| matches!(cell, Cell::Item | Cell::Hovered))
                    .map(|(slot, _)| slot_at(slot))
                    .collect()
            }
        }
    }
}

/// A slot of a tab without a grid, as cells.
fn slot_at(column: usize) -> Spot {
    Spot {
        column,
        row: 0,
        width: 1,
        height: 1,
    }
}

/// One picture of the stash.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// How the places are laid out.
    pub form: Form,
    /// The known tab without a grid it is, even when its slots do not say which part of it is open.
    pub known: Option<Known>,
    /// What each cell holds, one row after the other.
    pub cells: Vec<Cell>,
    /// The item the mouse is on, and what it looks like.
    pub hovered: Option<(Spot, Option<Vec<u8>>)>,
    /// The square the tab is drawn in: left, top and side, in pixels of the window. Zeros: not seen.
    square: [f32; 3],
    /// The names of the tabs.
    pub heading: Heading,
}

impl Look {
    /// `None`: no stash is open. `before`: the picture before, when one was: the panel of an item can hide what
    /// tells where the tab is.
    pub fn of(picture: &Picture, before: Option<&Self>) -> Option<Self> {
        let mut look = Self {
            form: Form::Free,
            known: None,
            cells: Vec::new(),
            hovered: None,
            square: [0.0; 3],
            heading: heading(picture),
        };
        match Places::of(picture, before.and_then(|before| before.known)) {
            Some(Places::Grid(grid)) => {
                let side = grid.side();
                let all = grid.area(Place {
                    column: 0,
                    row: 0,
                    width: side,
                    height: side,
                });
                look.form = Form::Grid(side);
                look.cells = grid.cells().to_vec();
                look.hovered = grid
                    .hovered()
                    .map(|place| (Spot::from(place), grid.look(place)));
                look.square = [all.left as f32, all.top as f32, all.width as f32];
            }
            // Below, something that only looks like one of these tabs is not a stash.
            _ if !tab_name::is_there(picture) => return None,
            Some(Places::Slots(tab, slots)) => {
                look.known = Some((tab, slots.top()));
                look.square = square_below(picture.height, slots.top());
                // Otherwise its slots are not the same ones from one part to the other.
                if tab.pages.is_empty() {
                    look.form = Form::Slots(tab);
                    look.cells = slots.cells().to_vec();
                    let hovered = look.cells.iter().position(|cell| *cell == Cell::Hovered);
                    look.hovered = hovered.map(|slot| (slot_at(slot), slots.look(slot)));
                }
            }
            None => {
                let top = tab_name::square_top(picture);
                look.square = top
                    .map(|top| square_below(picture.height, top))
                    .or_else(|| before.map(|before| before.square))
                    .unwrap_or_default();
            }
        }
        Some(look)
    }

    /// The same without the item the player holds, drawn where the mouse is: what is under it cannot be
    /// told. An item in its place is lit when the mouse is on it.
    pub fn without_held(mut self, cursor: Option<(f32, f32)>) -> Self {
        /// Half of the largest item, in cells of an ordinary tab, and what is around it.
        const REACH: (f32, f32) = (1.6, 2.6);
        let (Some(cursor), None) = (cursor, &self.hovered) else {
            return self;
        };
        let Some(under) = self.cell_at(cursor) else {
            return self;
        };
        if self.cells.get(under) == Some(&Cell::Empty) {
            return self;
        }
        let ordinary = self.square[2] / 12.0;
        for at in 0..self.cells.len() {
            let (x, y) = self.middle(at);
            if (x - cursor.0).abs() < REACH.0 * ordinary
                && (y - cursor.1).abs() < REACH.1 * ordinary
            {
                self.cells[at] = Cell::Unknown;
            }
        }
        self
    }

    /// A point of the window, as shares of the square; `None`: outside of it, or it was not seen.
    fn share_at(&self, (x, y): (f32, f32)) -> Option<(f32, f32)> {
        let [left, top, side] = self.square;
        let at = ((x - left) / side, (y - top) / side);
        let is_inside = side > 0.0 && (0.0..1.0).contains(&at.0) && (0.0..1.0).contains(&at.1);
        is_inside.then_some(at)
    }

    /// Whether a point of the window is in the square of the tab.
    pub fn holds(&self, point: (f32, f32)) -> bool {
        self.share_at(point).is_some()
    }

    /// Where an item is in the drawing of the tab.
    pub fn share(&self, label: &Label) -> Option<Share> {
        self.share_at(label.middle())?;
        let [left, top, width, height] = label.place();
        let side = self.square[2];
        let from = |at: f32, start: f32| ((at - start) / side).max(0.0);
        let to = |at: f32, size: f32, start: f32| ((at + size - start) / side).min(1.0);
        let (x, y) = (from(left, self.square[0]), from(top, self.square[1]));
        Some(Share {
            x,
            y,
            w: to(left, width, self.square[0]) - x,
            h: to(top, height, self.square[1]) - y,
        })
    }

    /// Number of the cell a point of the window is in.
    fn cell_at(&self, point: (f32, f32)) -> Option<usize> {
        let (x, y) = self.share_at(point)?;
        match self.form {
            Form::Free => None,
            Form::Grid(side) => {
                Some((y * side as f32) as usize * side + (x * side as f32) as usize)
            }
            Form::Slots(tab) => tab.slot_at((x, y)),
        }
    }

    /// The middle of a cell in the window.
    fn middle(&self, at: usize) -> (f32, f32) {
        let columns = self.form.columns().max(1);
        let [left, top, width, height] = self.area(Spot {
            column: at % columns,
            row: at / columns,
            width: 1,
            height: 1,
        });
        (left + width / 2.0, top + height / 2.0)
    }

    /// Left, top, width and height of some cells in the window.
    pub fn area(&self, spot: Spot) -> [f32; 4] {
        let [left, top, side] = self.square;
        let place = match self.form {
            Form::Free => Share::default(),
            Form::Grid(columns) => {
                let share = |cells: usize| cells as f32 / columns as f32;
                Share {
                    x: share(spot.column),
                    y: share(spot.row),
                    w: share(spot.width),
                    h: share(spot.height),
                }
            }
            Form::Slots(tab) => tab
                .slots
                .get(spot.column)
                .map_or_else(Share::default, |slot| slot.place),
        };
        [
            left + place.x * side,
            top + place.y * side,
            place.w * side,
            place.h * side,
        ]
    }

    /// The cells an item of the picture is on: those whose middle it covers. In a tab without a grid, its slot,
    /// when that one holds something: the game draws in an empty one what goes there.
    pub fn spot(&self, label: &Label) -> Option<Spot> {
        let side = match self.form {
            Form::Free => return None,
            Form::Grid(side) => side,
            Form::Slots(_) => {
                let slot = self.cell_at(label.middle())?;
                return (self.cells.get(slot) != Some(&Cell::Empty)).then(|| slot_at(slot));
            }
        };
        let on: Vec<(usize, usize)> = (0..self.cells.len())
            .filter(|at| label.holds(self.middle(*at)))
            .map(|at| (at % side, at / side))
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

    /// Whether an item with this name can be at a place: most slots of a tab without a grid are for one item
    /// alone, and a picture can be taken for another.
    pub fn takes(&self, spot: Spot, name: Option<&str>) -> bool {
        let Form::Slots(tab) = self.form else {
            return true;
        };
        let wanted = tab
            .slots
            .get(spot.column)
            .and_then(|slot| slot.item.as_deref());
        wanted.is_none() || name.is_none() || wanted == name
    }

    /// The places that hold the only item they are for, and its name.
    pub fn told_by_place(&self) -> Vec<(Spot, &'static str)> {
        let Form::Slots(tab) = self.form else {
            return Vec::new();
        };
        let slots = tab.slots.iter().zip(&self.cells).enumerate();
        let taken = slots.filter(|(_, (_, cell))| matches!(cell, Cell::Item | Cell::Hovered));
        taken
            .filter_map(|(at, (slot, _))| Some((slot_at(at), slot.item.as_deref()?)))
            .collect()
    }

    /// Whether something of the game stands over a part of these cells.
    pub fn is_covered(&self, spot: Spot) -> bool {
        spot.cells().any(|(column, row)| {
            let cell = self.cells.get(row * self.form.columns() + column);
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
        self.form != now.form
            || self.heading.differs(&now.heading)
                && (self.form.is_free() || both.filter(|(a, b)| contradicts(a, b)).count() > 1)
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
    /// An item at a place of the tab.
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
    /// The panel, and what the item looks like at its place.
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

/// Reads the panel of what the mouse is on, in a picture taken now. `before`: see [`Look::of`].
pub fn read_target(
    sight: &Sight,
    code: &str,
    frame: Frame,
    target: Target,
    before: Option<&Look>,
) -> PanelAnswer {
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
            let look = cut(&picture, stash_side(size)).and_then(|left| Look::of(&left, before));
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

    /// A tab whose places all hold something, in a square of 600 pixels.
    fn seen(form: Form) -> Look {
        Look {
            form,
            known: None,
            cells: vec![Cell::Item; form.cells()],
            hovered: None,
            square: [20.0, 130.0, 600.0],
            heading: Heading(Vec::new()),
        }
    }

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
                cells,
                hovered,
                ..seen(Form::Grid(12))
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
        let look = seen(Form::Grid(12));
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
    #[test]
    fn an_item_of_a_tab_without_a_grid_has_its_slot_or_its_place() {
        let tab = crate::tab_layouts::layout("currency").expect("the tab");
        let slot = |name: &str| {
            let is_it = |slot: &crate::tab_layouts::Slot| slot.item.as_deref() == Some(name);
            slot_at(tab.slots.iter().position(is_it).expect(name))
        };
        let mut look = seen(Form::Slots(tab));
        let divine = slot("Divine Orb");
        let label = |[left, top, width, height]: [f32; 4]| {
            // The picture of an item is a little smaller than its slot.
            let place = [left + 5.0, top + 2.0, width - 8.0, height - 6.0];
            Label::at(place, String::new(), "low")
        };
        let found = label(look.area(divine));
        assert_eq!(look.spot(&found), Some(divine));
        assert!(look.takes(divine, Some("Divine Orb")) && look.takes(divine, None));
        assert!(
            !look.takes(divine, Some("Chaos Orb")),
            "a picture taken for another"
        );
        look.cells = vec![Cell::Unknown; tab.slots.len()];
        assert!(look.told_by_place().is_empty());
        look.cells[divine.column] = Cell::Item;
        assert_eq!(look.told_by_place(), [(divine, "Divine Orb")]);
        // What the game draws in an empty slot is not an item.
        look.cells[divine.column] = Cell::Empty;
        assert_eq!(look.spot(&found), None);
        assert!(look.told_by_place().is_empty());

        // Nobody knows this tab: only where the item is.
        let free = seen(Form::Free);
        assert_eq!(free.spot(&found), None);
        let share = free.share(&Label::at([170.0, 430.0, 48.0, 48.0], String::new(), "low"));
        let share = share.expect("in the square");
        assert!((share.x - 0.25).abs() < 0.001 && (share.y - 0.5).abs() < 0.001);
        assert!((share.w - 0.08).abs() < 0.001 && (share.h - 0.08).abs() < 0.001);
        let bag = Label::at([1400.0, 700.0, 50.0, 50.0], String::new(), "low");
        assert_eq!(free.share(&bag), None);
        let unseen = Look {
            square: [0.0; 3],
            ..free
        };
        assert_eq!(unseen.share(&found), None);
    }
}
