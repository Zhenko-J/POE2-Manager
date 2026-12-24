//! The tab in front while the stash mode is on: what each cell holds for sure, and the prices read
//! there. Nothing here looks at the screen.
//!
//! A panel of the game often covers a part of the tab: a cell counts once two looks in a row agree,
//! and one that is covered keeps what was known of it.

use std::collections::HashSet;

use poe2_screen::Cell;

use crate::{screen::Priced, stash_tabs::Spot, tab_layouts::Form};

/// Readings of the prices for one tab, until the player does something: a cell that keeps changing
/// must not have the whole screen read without end.
const READINGS: u8 = 4;
/// How far the brightness of a part of the heading moves from one picture to the next, out of 255.
const STILL: u8 = 26;
/// Parts that must have changed for it to be another heading.
const CHANGED: usize = 4;

/// The row of tab names, reduced to a few hundred parts: enough to know that it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading(pub Vec<u8>);

impl Heading {
    /// Whether another tab may be open.
    pub fn differs(&self, other: &Self) -> bool {
        let both = self.0.iter().zip(&other.0);
        self.0.len() != other.0.len()
            || both.filter(|(a, b)| a.abs_diff(**b) > STILL).count() >= CHANGED
    }
}

/// An item whose price was read, and its cells. `None`: nothing says where the places of the tab are.
pub type Read = (Option<Spot>, Priced);

/// The tab in front.
#[derive(Debug, Default)]
pub struct TabWatch {
    form: Form,
    /// The last look.
    before: Vec<Cell>,
    /// Whether each cell holds something; `None`: never seen twice in a row.
    sure: Vec<Option<bool>>,
    /// Cells that were in plain sight when the prices were read.
    read: Vec<bool>,
    /// What has a price.
    pub items: Vec<Read>,
    readings: u8,
    /// No reading yet, or something was done since.
    stale: bool,
    /// Nothing was done since the last reading.
    is_fresh: bool,
    /// The last prices read were not taken: nothing said that they were those of this tab.
    is_refused: bool,
    /// Cells that changed since the start.
    pub changes: usize,
}

fn holds(cell: Cell) -> Option<bool> {
    match cell {
        Cell::Empty => Some(false),
        Cell::Item | Cell::Hovered => Some(true),
        Cell::Unknown => None,
    }
}

impl TabWatch {
    /// A tab nothing is known of.
    pub fn new(form: Form) -> Self {
        let cells = form.cells();
        Self {
            form,
            before: vec![Cell::Unknown; cells],
            sure: vec![None; cells],
            read: vec![false; cells],
            readings: READINGS,
            stale: true,
            ..Self::default()
        }
    }

    /// How its places are laid out.
    pub fn form(&self) -> Form {
        self.form
    }

    /// Looks at the cells once more; `true`: something left its place.
    pub fn look(&mut self, cells: &[Cell]) -> bool {
        let mut has_left = false;
        for (at, cell) in cells.iter().enumerate().take(self.sure.len()) {
            let now = holds(*cell);
            let agrees = now.is_some() && now == holds(self.before[at]);
            if !agrees || self.sure[at] == now {
                continue;
            }
            self.changes += usize::from(self.sure[at].is_some());
            has_left |= self.sure[at] == Some(true);
            self.sure[at] = now;
            if now == Some(false) {
                self.read[at] = false;
            }
        }
        self.before = cells.to_vec();
        if has_left {
            let (side, sure) = (self.form.columns(), &self.sure);
            let is_empty = |(column, row): (usize, usize)| sure[row * side + column] == Some(false);
            self.items
                .retain(|(spot, _)| spot.is_none_or(|spot| !spot.cells().any(is_empty)));
        }
        has_left
    }

    /// Whether what `cells` show is not what was known: another tab may be open.
    pub fn contradicts(&self, cells: &[Cell]) -> bool {
        const FEW: usize = 2;
        let known = self.sure.iter().zip(cells);
        let other = known.filter(|(sure, cell)| {
            let now = holds(**cell);
            sure.is_some() && now.is_some() && **sure != now
        });
        other.count() >= FEW
    }

    /// The player clicked or pressed a key: something may have moved.
    pub fn touched(&mut self) {
        self.stale = true;
        self.is_fresh = false;
        self.readings = READINGS;
    }

    /// Whether there is nothing more to read before the tab is recorded.
    pub fn is_ready(&self) -> bool {
        if self.form.is_free() {
            self.is_fresh
        } else {
            self.is_known() && !self.wants_prices()
        }
    }

    /// Whether nothing covered the tab: what is not in `items` is not there.
    pub fn is_whole(&self) -> bool {
        !self.form.is_free() || !self.stale
    }

    /// Whether the prices have to be read.
    pub fn wants_prices(&self) -> bool {
        if self.readings == 0 {
            return false;
        }
        if self.form.is_free() {
            return self.stale;
        }
        let new = self.sure.iter().zip(&self.read);
        // Once after a click: another item can stand where one was, or a stack have another number.
        self.stale
            || new
                .into_iter()
                .any(|(sure, read)| *sure == Some(true) && !read)
    }

    /// The prices read are not those of this tab, or nothing says so.
    pub fn refuse(&mut self) {
        self.readings = self.readings.saturating_sub(1);
        self.is_refused = true;
    }

    /// Whether the last prices read were not taken.
    pub fn is_refused(&self) -> bool {
        self.is_refused
    }

    /// Its name was just read: what was refused before does not count.
    pub fn named(&mut self) {
        if self.is_refused {
            self.readings = READINGS;
        }
    }

    /// The prices read on a picture where the cells were like this. `whole`: nothing stood over the
    /// tab, what is not in `items` is not there any more.
    pub fn priced(&mut self, cells: &[Cell], items: Vec<Read>, whole: bool) {
        self.readings = self.readings.saturating_sub(1);
        self.is_refused = false;
        self.stale = !whole && self.form.is_free();
        self.is_fresh = true;
        // What left meanwhile is not there any more.
        let there = self.read.iter_mut().zip(cells).zip(&self.sure);
        for ((read, cell), sure) in there {
            *read |= holds(*cell) == Some(true) && *sure != Some(false);
        }
        let (side, sure) = (self.form.columns(), &self.sure);
        let is_gone = |spot: Spot| {
            let mut cells = spot.cells();
            cells.any(|(column, row)| sure.get(row * side + column) == Some(&Some(false)))
        };
        let mut items = items;
        items.retain(|(spot, _)| spot.is_none_or(|spot| !is_gone(spot)));
        if whole && self.form.is_free() {
            self.items = items;
            return;
        }
        // In plain sight, and not found any more: something else is there now.
        self.items.retain(|(spot, _)| {
            spot.is_none_or(|spot| {
                let mut on = spot.cells();
                on.any(|(column, row)| cells.get(row * side + column) != Some(&Cell::Item))
            })
        });
        for (spot, item) in items {
            self.items.retain(|(old, known)| match (spot, old) {
                (Some(spot), Some(old)) => !spot.meets(*old),
                _ => !item.label.holds(known.label.middle()),
            });
            self.items.push((spot, item));
        }
    }

    /// The cells that hold nothing, for sure.
    pub fn empty(&self) -> HashSet<(usize, usize)> {
        let side = self.form.columns();
        let all = self.sure.iter().enumerate();
        all.filter(|(_, sure)| **sure == Some(false))
            .map(|(at, _)| (at % side, at / side))
            .collect()
    }

    /// Whether most cells are known: the first record of a tab waits for it.
    fn is_known(&self) -> bool {
        self.sure.iter().filter(|sure| sure.is_some()).count() * 2 >= self.sure.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Label;

    const EMPTY: Cell = Cell::Empty;
    const ITEM: Cell = Cell::Item;
    const COVERED: Cell = Cell::Unknown;

    fn spot(column: usize, row: usize) -> Spot {
        Spot {
            column,
            row,
            width: 1,
            height: 1,
        }
    }

    fn priced(name: &str, spot: Option<Spot>) -> Read {
        let at = spot.unwrap_or_default();
        #[expect(clippy::cast_precision_loss, reason = "small")]
        let place = [at.column as f32 * 10.0, at.row as f32 * 10.0, 10.0, 10.0];
        let item = Priced {
            label: Label::at(place, "1 ex".to_owned(), "some"),
            name: Some(name.to_owned()),
            count: Some(1),
            value: 1.0,
            at_least: false,
            about: false,
            price: None,
        };
        (spot, item)
    }

    #[test]
    fn a_cell_counts_once_two_looks_agree() {
        let mut tab = TabWatch::new(Form::Grid(2));
        tab.look(&[ITEM, EMPTY, EMPTY, EMPTY]);
        assert!(tab.empty().is_empty());
        tab.look(&[ITEM, EMPTY, EMPTY, COVERED]);
        assert_eq!(tab.empty(), HashSet::from([(1, 0), (0, 1)]));
        assert!(tab.wants_prices());
    }

    #[test]
    fn a_panel_over_the_tab_takes_no_price_away() {
        let mut tab = TabWatch::new(Form::Grid(2));
        let cells = [ITEM, ITEM, EMPTY, EMPTY];
        tab.look(&cells);
        tab.look(&cells);
        tab.priced(&cells, vec![priced("Chaos Orb", Some(spot(0, 0)))], true);
        assert!(!tab.wants_prices(), "both items were in plain sight");

        for _ in 0..3 {
            assert!(!tab.look(&[COVERED; 4]));
        }
        assert_eq!(tab.items.len(), 1);
        assert!(!tab.wants_prices());

        // The item is taken.
        let taken = [EMPTY, ITEM, EMPTY, EMPTY];
        assert!(!tab.look(&taken), "one look is not enough");
        assert!(tab.look(&taken));
        assert!(tab.items.is_empty());

        // Another one comes to its place.
        tab.look(&cells);
        tab.look(&cells);
        assert!(tab.wants_prices());
    }

    #[test]
    fn an_item_that_was_covered_is_read_once_it_shows() {
        let mut tab = TabWatch::new(Form::Grid(2));
        let cells = [ITEM, COVERED, EMPTY, EMPTY];
        tab.look(&cells);
        tab.look(&cells);
        tab.priced(&cells, vec![priced("Chaos Orb", Some(spot(0, 0)))], false);
        assert!(!tab.wants_prices());

        let all = [ITEM, ITEM, EMPTY, EMPTY];
        tab.look(&all);
        tab.look(&all);
        assert!(tab.wants_prices());
        // The mouse went over the first one meanwhile: it is not found then.
        let lit = [Cell::Hovered, ITEM, EMPTY, EMPTY];
        tab.priced(&lit, vec![priced("Divine Orb", Some(spot(1, 0)))], true);
        assert_eq!(tab.items.len(), 2, "the first one is still there");
    }

    #[test]
    fn the_screen_is_not_read_without_end() {
        let mut tab = TabWatch::new(Form::Grid(2));
        let read = [COVERED; 4];
        let all = [ITEM; 4];
        tab.look(&all);
        tab.look(&all);
        let mut readings = 0;
        while tab.wants_prices() {
            tab.priced(&read, Vec::new(), false); // covered at the wrong moment, each time
            readings += 1;
        }
        assert_eq!(readings, READINGS);
        tab.touched();
        assert!(tab.wants_prices());
    }

    #[test]
    fn after_a_click_the_tab_is_read_once_more() {
        let mut tab = TabWatch::new(Form::Grid(2));
        let cells = [ITEM, ITEM, ITEM, EMPTY];
        tab.look(&cells);
        tab.look(&cells);
        let (first, second, third) = (spot(0, 0), spot(1, 0), spot(0, 1));
        let orbs = [first, second, third].map(|at| priced("Chaos Orb", Some(at)));
        tab.priced(&cells, orbs.to_vec(), true);
        assert!(!tab.wants_prices());

        // The first was swapped with a ring, the second is another orb, the mouse is on the third.
        tab.touched();
        assert!(tab.wants_prices());
        let lit = [ITEM, ITEM, Cell::Hovered, EMPTY];
        tab.priced(&lit, vec![priced("Divine Orb", Some(second))], false);
        assert!(!tab.wants_prices());
        let names: Vec<_> = tab.items.iter().map(|(_, one)| one.name.clone()).collect();
        assert_eq!(names, [Some("Chaos Orb".into()), Some("Divine Orb".into())]);
        assert_eq!(tab.items[0].0, Some(third));

        // A reading of the tab before does not count as one of this tab.
        tab.touched();
        tab.refuse();
        assert!(tab.wants_prices());

        // Nor those made while nothing said which tab it was.
        for _ in 0..READINGS {
            tab.refuse();
        }
        assert!(tab.is_refused() && !tab.wants_prices());
        tab.named();
        assert!(tab.wants_prices());
    }

    #[test]
    fn a_tab_without_a_grid_is_read_again_after_a_click() {
        let mut tab = TabWatch::new(Form::Free);
        assert!(tab.wants_prices());
        tab.priced(&[], vec![priced("Chaos Orb", None)], true);
        assert!(!tab.wants_prices());
        tab.touched();
        assert!(tab.wants_prices());
        tab.priced(&[], Vec::new(), true);
        assert!(tab.items.is_empty());
    }

    #[test]
    fn another_tab_is_seen_at_once_and_a_panel_is_not_one() {
        let mut tab = TabWatch::new(Form::Grid(2));
        let cells = [ITEM, ITEM, EMPTY, EMPTY];
        tab.look(&cells);
        tab.look(&cells);
        assert!(!tab.contradicts(&[COVERED, COVERED, COVERED, EMPTY]));
        assert!(tab.contradicts(&[EMPTY, EMPTY, ITEM, ITEM]));

        let heading = Heading(vec![100; 60]);
        let mut other = heading.clone();
        other.0[7] = 180;
        assert!(!heading.differs(&other), "the light of a button");
        other.0[8..12].fill(20);
        assert!(heading.differs(&other));
    }
}
