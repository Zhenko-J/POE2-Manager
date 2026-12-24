//! The tabs of the stash with a drawing of their own, as the one of the currency (ADR-0022).
//!
//! Each one is a file of `data/tabs`: where its slots are, measured on public screenshots, and what goes in
//! each. No tab has code of its own: a new one is a new file, and a line in [`FILES`]. The open tab is told by
//! its slots, never by its name, which the player chooses.

use std::sync::LazyLock;

use poe2_screen::{Picture, Slots};
use serde::{Deserialize, Serialize};

const FILES: [(&str, &str); 3] = [
    ("currency", include_str!("../data/tabs/currency.json")),
    ("ritual", include_str!("../data/tabs/ritual.json")),
    ("map", include_str!("../data/tabs/map.json")),
];

/// A rectangle of the square a tab is drawn in, as shares of its side.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Share {
    /// Left side.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Share {
    /// Whether a point is in it.
    pub fn holds(self, (x, y): (f32, f32)) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// A place made for an item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    #[serde(flatten)]
    pub place: Share,
    /// English name of the only item that goes there. `None`: any item, or not known.
    pub item: Option<String>,
}

/// A part of a tab the game shows one at a time.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Page {
    pub id: String,
    pub name: String,
    /// What the name of each of its items has in it.
    pub holds: String,
}

/// One of these tabs.
#[derive(Debug, Deserialize)]
pub struct Layout {
    #[serde(skip)]
    pub id: &'static str,
    /// Width of the drawing for a height of 1.
    pub ratio: f32,
    pub slots: Vec<Slot>,
    /// Not empty: its slots show one part, and a picture does not say which.
    #[serde(default)]
    pub pages: Vec<Page>,
    /// The places alone.
    #[serde(skip)]
    places: Vec<[f32; 4]>,
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

static LAYOUTS: LazyLock<Vec<Layout>> = LazyLock::new(|| {
    let read = |(id, text): (&'static str, &str)| {
        let layout: Layout =
            serde_json::from_str(text).expect("invariant: a test reads every file");
        let place = |slot: &Slot| [slot.place.x, slot.place.y, slot.place.w, slot.place.h];
        Layout {
            id,
            places: layout.slots.iter().map(place).collect(),
            ..layout
        }
    };
    FILES.into_iter().map(read).collect()
});

/// The tab with this id.
pub fn layout(id: &str) -> Option<&'static Layout> {
    LAYOUTS.iter().find(|layout| layout.id == id)
}

impl Layout {
    /// The slot a point is in, in shares of the square.
    pub fn slot_at(&self, point: (f32, f32)) -> Option<usize> {
        let mut slots = self.slots.iter();
        slots.position(|slot| slot.place.holds(point))
    }

    /// Id of the part an item with one of these names is in.
    pub fn page_of(&self, names: &[&str]) -> Option<&str> {
        let is_there = |page: &&Page| names.iter().any(|name| name.contains(&page.holds));
        self.pages.iter().find(is_there).map(|page| &*page.id)
    }
}

/// A tab with a drawing of its own, and how low its square is in the window.
pub type Known = (&'static Layout, f32);

/// The slots of the open tab, when it is one of those above. `known`: what the picture before had.
pub fn recognise(picture: &Picture, known: Option<Known>) -> Option<(&'static Layout, Slots<'_>)> {
    let again = known.and_then(|(layout, top)| {
        let slots = Slots::find_again(picture, &layout.places, top)?;
        Some((layout, slots))
    });
    if again.as_ref().is_some_and(|(_, slots)| slots.is_plain()) {
        return again;
    }
    let mut all = LAYOUTS.iter();
    // Hidden in part by a panel, unless another one is plainly there.
    all.find_map(|layout| Some((layout, Slots::find(picture, &layout.places)?)))
        .or(again)
}

/// How the places of a tab are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Form {
    /// Nobody knows: its items are where they are seen.
    #[default]
    Free,
    /// As many cells a side.
    Grid(usize),
    /// The slots of a known tab: one row of cells, in the order of its file.
    Slots(&'static Layout),
}

impl Form {
    /// Cells in a row; 0: no cells.
    pub fn columns(self) -> usize {
        match self {
            Self::Free => 0,
            Self::Grid(side) => side,
            Self::Slots(layout) => layout.slots.len(),
        }
    }

    /// Cells in all.
    pub fn cells(self) -> usize {
        match self {
            Self::Grid(side) => side * side,
            _ => self.columns(),
        }
    }

    /// Whether nothing says where its places are.
    pub fn is_free(self) -> bool {
        self == Self::Free
    }

    /// Cells in a row of the tab whose items are drawn at the same size.
    pub fn sized_as(self) -> Option<usize> {
        match self {
            Self::Free => None,
            Self::Grid(side) => Some(side),
            Self::Slots(_) => Some(12),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slots and named slots of each file: a change of one of them is meant.
    const COUNTS: [(&str, usize, usize); 3] =
        [("currency", 52, 37), ("ritual", 33, 29), ("map", 96, 0)];

    #[test]
    fn every_tab_has_its_slots_inside_the_square_and_apart() {
        for (id, slots, named) in COUNTS {
            let layout = layout(id).expect(id);
            let names = layout.slots.iter().filter_map(|slot| slot.item.as_ref());
            assert_eq!(
                (layout.slots.len(), names.clone().count()),
                (slots, named),
                "{id}"
            );
            let mut once: Vec<&String> = names.collect();
            once.sort_unstable();
            once.dedup();
            assert_eq!(once.len(), named, "{id}: an item has two slots");
            assert!(layout.ratio > 0.0);
            for (at, slot) in layout.slots.iter().enumerate() {
                let Share { x, y, w, h } = slot.place;
                let is_inside = x >= 0.0 && y >= 0.0 && x + w <= 1.0 && y + h <= 1.0;
                assert!(is_inside && w > 0.04 && h > 0.04, "{id} {at}");
                let middle = (x + w / 2.0, y + h / 2.0);
                assert_eq!(
                    layout.slot_at(middle),
                    Some(at),
                    "{id}: two slots at one place"
                );
            }
        }
        assert_eq!(COUNTS.len(), FILES.len());
    }

    #[test]
    fn a_waystone_says_which_part_of_its_tab_it_is_in() {
        let map = layout("map").expect("the tab");
        assert_eq!(map.pages.len(), 16);
        let page = |names: &[&str]| map.page_of(names);
        assert_eq!(page(&["Dread Route", "Waystone (Tier 15)"]), Some("15"));
        assert_eq!(page(&["Waystone (Tier 1)"]), Some("1"));
        assert_eq!(page(&["Chaos Orb"]), None);
        assert_eq!(
            layout("currency").and_then(|one| one.page_of(&["(Tier 1)"])),
            None
        );
    }
}
