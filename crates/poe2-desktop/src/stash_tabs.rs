//! What the player has in the tabs of the game's stash, as the app saw them (ADR-0022).
//!
//! A tab seen again replaces what was known of it, place by place: an item leaves only when its place
//! is clearly empty, or clearly holds another drawing.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::stash::{Source, StashItem};

/// Items that left their place, kept while the app runs: seen again elsewhere, they have their price.
const GONE: usize = 300;
/// How far a colour can be from itself, from one picture to the next: it is given in steps of 22.
const SAME_COLOR: u8 = 24;
/// Drawings that must be the same to know a tab whose name was not read.
const KNOWN_BY: usize = 3;
/// Share of the taken cells that must be the same for a tab to be known by them alone.
const SHARED: f32 = 0.5;

/// Cells of a tab, counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Spot {
    /// First column.
    pub column: usize,
    /// First row.
    pub row: usize,
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
}

impl From<poe2_screen::Place> for Spot {
    fn from(place: poe2_screen::Place) -> Self {
        Self {
            column: place.column,
            row: place.row,
            width: place.width,
            height: place.height,
        }
    }
}

impl From<Spot> for poe2_screen::Place {
    fn from(spot: Spot) -> Self {
        Self {
            column: spot.column,
            row: spot.row,
            width: spot.width,
            height: spot.height,
        }
    }
}

impl Spot {
    /// Its cells, as column and row.
    pub fn cells(self) -> impl Iterator<Item = (usize, usize)> {
        let columns = self.column..self.column + self.width;
        (self.row..self.row + self.height)
            .flat_map(move |row| columns.clone().map(move |column| (column, row)))
    }

    /// Whether both have a cell in common.
    pub fn meets(self, other: Self) -> bool {
        self.column < other.column + other.width
            && other.column < self.column + self.width
            && self.row < other.row + other.height
            && other.row < self.row + self.height
    }
}

/// Where an item is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPlace {
    /// Id of its tab.
    pub tab: String,
    /// Its cells; four zeros in a tab without a grid.
    #[serde(flatten)]
    pub spot: Spot,
}

/// A tab of the stash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StashTab {
    /// Identifies it.
    pub id: String,
    /// Its name in the game; empty: not read.
    pub name: String,
    /// The colour the player gave it.
    #[serde(default)]
    pub color: [u8; 3],
    /// Cells in a row; 0: a tab without a grid, as the one of the currency.
    pub columns: usize,
    /// Rows.
    pub rows: usize,
    /// Unix time it was last seen, in seconds.
    pub read: u64,
    /// Height of the window then, in pixels: the drawings are compared in windows of the same size.
    #[serde(default)]
    pub height: usize,
    /// Places that hold something the app does not know.
    #[serde(default)]
    pub unknown: Vec<Spot>,
}

/// What a tab looks like now.
#[derive(Debug, Clone, Default)]
pub struct SeenTab {
    /// The one it was the last time, when it stayed in front since.
    pub id: Option<String>,
    /// See [`StashTab`].
    pub name: String,
    /// See [`StashTab`].
    pub color: [u8; 3],
    /// See [`StashTab`].
    pub columns: usize,
    /// See [`StashTab`].
    pub rows: usize,
    /// See [`StashTab`].
    pub height: usize,
    /// Cells that are clearly empty.
    pub empty: HashSet<(usize, usize)>,
    /// What the others hold.
    pub places: Vec<SeenPlace>,
    /// Nothing covers a part of the tab: in one without a grid, what is not seen is gone.
    pub whole: bool,
}

/// An item of the tab.
#[derive(Debug, Clone)]
pub struct SeenPlace {
    /// Its cells.
    pub spot: Spot,
    /// The item, when its picture says which one it is.
    pub item: Option<StashItem>,
}

/// The items and the tabs, as the file keeps them.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Stash {
    /// Every item, the last added last.
    pub items: Vec<StashItem>,
    /// The tabs seen, the first seen first.
    pub tabs: Vec<StashTab>,
    /// What left its place since the app started.
    #[serde(skip)]
    gone: Vec<StashItem>,
}

/// The file was a list of items before the tabs.
impl<'de> Deserialize<'de> for Stash {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Kept {
            Items(Vec<StashItem>),
            Stash {
                items: Vec<StashItem>,
                #[serde(default)]
                tabs: Vec<StashTab>,
            },
        }
        let (items, tabs) = match Kept::deserialize(from)? {
            Kept::Items(items) => (items, Vec::new()),
            Kept::Stash { items, tabs } => (items, tabs),
        };
        Ok(Self {
            items,
            tabs,
            gone: Vec::new(),
        })
    }
}

/// The drawing at a place now, `None` when it is covered.
pub type LookAt<'a> = &'a dyn Fn(Spot) -> Option<Vec<u8>>;

/// How what was known of a place compares with what is there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Same,
    Other,
    Covered,
}

/// Id of an item from its place: two stacks of the same orb are two items.
fn id_at(tab: &str, spot: Spot) -> String {
    format!("{tab}/{}-{}", spot.column, spot.row)
}

impl Stash {
    /// Records what a tab looks like. Answers its id.
    pub fn see(&mut self, seen: SeenTab, look: LookAt<'_>, now: u64) -> String {
        self.forget_looks_of_another_size(&seen);
        let id = self.tab_of(&seen, look).unwrap_or_else(|| {
            let number = |tab: &StashTab| tab.id.trim_start_matches('t').parse::<usize>().ok();
            let last = self.tabs.iter().filter_map(number).max().unwrap_or(0);
            format!("t{}", last + 1)
        });
        let mut tab = StashTab {
            id: id.clone(),
            name: seen.name,
            color: seen.color,
            columns: seen.columns,
            rows: seen.rows,
            read: now,
            height: seen.height,
            unknown: Vec::new(),
        };
        if seen.columns == 0 {
            self.see_without_grid(&id, seen.places, seen.whole, now);
        } else {
            tab.unknown = self.see_grid(&id, &seen.empty, seen.places, look, now);
        }
        match self.tabs.iter_mut().find(|one| one.id == id) {
            Some(known) => {
                if tab.name.is_empty() {
                    tab.name = std::mem::take(&mut known.name);
                }
                // What is covered now is still to be looked at.
                for spot in std::mem::take(&mut known.unknown) {
                    let is_empty = spot.cells().any(|cell| seen.empty.contains(&cell));
                    let is_known = |item: &StashItem| {
                        let place = item.place.as_ref().filter(|place| place.tab == id);
                        place.is_some_and(|place| place.spot.meets(spot))
                    };
                    if !is_empty
                        && !tab.unknown.iter().any(|one| one.meets(spot))
                        && !self.items.iter().any(is_known)
                    {
                        tab.unknown.push(spot);
                    }
                }
                *known = tab;
            }
            None => self.tabs.push(tab),
        }
        id
    }

    /// The same item has another look in a window of another size: only that something is still at
    /// its place counts then.
    fn forget_looks_of_another_size(&mut self, seen: &SeenTab) {
        let is_other = |tab: &&StashTab| {
            tab.columns == seen.columns && tab.height != seen.height && is_same_name(tab, seen)
        };
        let others: Vec<String> = self
            .tabs
            .iter()
            .filter(is_other)
            .map(|tab| tab.id.clone())
            .collect();
        for item in &mut self.items {
            if item
                .place
                .as_ref()
                .is_some_and(|place| others.contains(&place.tab))
            {
                item.look.clear();
            }
        }
    }

    /// Answers the places that hold something unknown.
    fn see_grid(
        &mut self,
        tab: &str,
        empty: &HashSet<(usize, usize)>,
        places: Vec<SeenPlace>,
        look: LookAt<'_>,
        now: u64,
    ) -> Vec<Spot> {
        let states: Vec<Option<(Spot, Now)>> = self
            .items
            .iter()
            .map(|item| {
                let place = item.place.as_ref().filter(|place| place.tab == tab)?;
                Some((place.spot, compare(item, place.spot, empty, look)))
            })
            .collect();
        let mut held: Vec<Spot> = Vec::new();
        let mut at = 0;
        let mut left = Vec::new();
        self.items.retain_mut(|item| {
            let state = states[at];
            at += 1;
            match state {
                Some((_, Now::Other)) => {
                    left.push(item.clone());
                    return false;
                }
                Some((spot, Now::Same)) => {
                    item.seen = now;
                    if item.look.is_empty() {
                        item.look = look(spot).unwrap_or_default();
                    }
                    held.push(spot);
                }
                Some((spot, Now::Covered)) => held.push(spot),
                None => {}
            }
            true
        });
        self.remember(left);
        let mut unknown = Vec::new();
        for place in places {
            // An item whose cells were seen under the mouse is known better than from its drawing.
            let over = held.iter().any(|spot| spot.meets(place.spot));
            match place.item {
                Some(item) if over => self.count_again(tab, place.spot, &item, now),
                Some(item) => {
                    let look = look(place.spot).unwrap_or_default();
                    self.put(tab, place.spot, StashItem { look, ..item }, now);
                }
                None if over => {}
                None => unknown.push(place.spot),
            }
        }
        unknown
    }

    /// The same drawing with another number, or another price.
    fn count_again(&mut self, tab: &str, spot: Spot, seen: &StashItem, now: u64) {
        let known = self.items.iter_mut().find(|item| {
            let is_there = |place: &ItemPlace| place.tab == tab && place.spot == spot;
            item.place.as_ref().is_some_and(is_there)
        });
        if let Some(known) = known
            && known.title == seen.title
        {
            known.seen = now;
            if known.count != seen.count {
                known.count = seen.count;
                known.text.clone_from(&seen.text);
            }
            if seen.price.is_some() {
                known.price.clone_from(&seen.price);
            }
        }
    }

    /// Such a tab has no cells: its items go by their name.
    fn see_without_grid(&mut self, tab: &str, places: Vec<SeenPlace>, whole: bool, now: u64) {
        let is_there = |item: &StashItem| item.place.as_ref().is_some_and(|at| at.tab == tab);
        let mut known: Vec<StashItem> = Vec::new();
        self.items.retain(|item| {
            if is_there(item) {
                known.push(item.clone());
            }
            !is_there(item)
        });
        let mut seen: Vec<StashItem> = Vec::new();
        for mut item in places.into_iter().filter_map(|place| place.item) {
            let twins = seen.iter().filter(|one| one.title == item.title).count();
            item.id = format!("{tab}/{}/{twins}", item.title);
            item.seen = now;
            item.place = Some(ItemPlace {
                tab: tab.to_owned(),
                spot: Spot::default(),
            });
            seen.push(item);
        }
        known.retain(|item| {
            // Something the player checked with a key stays: the picture says less of it.
            let is_seen = seen.iter().any(|one| one.id == item.id);
            !is_seen && (!whole || item.source != Source::Seen)
        });
        self.items.extend(known);
        self.items.extend(seen);
    }

    /// Puts `item` at a place of a tab, instead of what was there. What is known of the same item,
    /// wherever it was, stays with it.
    pub fn put(&mut self, tab: &str, spot: Spot, mut item: StashItem, now: u64) -> String {
        let id = id_at(tab, spot);
        let mut before = Vec::new();
        self.items.retain(|one| {
            let here = |place: &ItemPlace| place.tab == tab && place.spot.meets(spot);
            // Checked with a key before the app knew where it was.
            let nowhere = one.place.is_none() && is_same(one, &item);
            let is_replaced = one.place.as_ref().is_some_and(here) || nowhere;
            if is_replaced {
                before.push(one.clone());
            }
            !is_replaced
        });
        let known = before
            .iter()
            .position(|one| is_same(one, &item))
            .map(|at| before.remove(at))
            .or_else(|| {
                let at = self.gone.iter().rposition(|one| is_same(one, &item))?;
                Some(self.gone.remove(at))
            });
        if let Some(known) = known {
            item = known.with(item);
        }
        self.remember(before);
        item.id.clone_from(&id);
        item.seen = now;
        item.place = Some(ItemPlace {
            tab: tab.to_owned(),
            spot,
        });
        self.items.push(item);
        if let Some(tab) = self.tabs.iter_mut().find(|one| one.id == tab) {
            tab.unknown.retain(|one| !one.meets(spot));
        }
        id
    }

    /// Forgets a tab and its items.
    pub fn remove_tab(&mut self, id: &str) {
        self.tabs.retain(|tab| tab.id != id);
        self.items
            .retain(|item| item.place.as_ref().is_none_or(|place| place.tab != id));
    }

    fn remember(&mut self, items: Vec<StashItem>) {
        self.gone.extend(items);
        let extra = self.gone.len().saturating_sub(GONE);
        self.gone.drain(..extra);
    }

    /// The tab this is, among those known.
    fn tab_of(&self, seen: &SeenTab, look: LookAt<'_>) -> Option<String> {
        let near = |a: [u8; 3], b: [u8; 3]| {
            let mut both = a.into_iter().zip(b);
            both.all(|(a, b)| a.abs_diff(b) <= SAME_COLOR)
        };
        let alike: Vec<(&StashTab, usize, usize)> = self
            .tabs
            .iter()
            .filter(|tab| (tab.columns, tab.rows) == (seen.columns, seen.rows))
            .filter(|tab| is_same_name(tab, seen) || tab.name.is_empty() || seen.name.is_empty())
            .filter(|tab| near(tab.color, seen.color))
            .map(|tab| {
                let (same, other) = self.agreement(&tab.id, seen, look);
                (tab, same, other)
            })
            .collect();
        // All that was known is gone and other things are there: another tab with the same name.
        let is_another = |same: usize, other: usize| {
            same == 0 && other >= KNOWN_BY && seen.places.len() >= KNOWN_BY
        };
        let mut all = alike.iter();
        let stayed = all.find(|(tab, ..)| Some(&tab.id) == seen.id.as_ref());
        // The player can also have taken away, one after the other, all that was known.
        if let Some((tab, same, other)) = stayed
            && !(is_another(*same, *other) && self.is_replaced(&tab.id, seen, look))
        {
            return Some(tab.id.clone());
        }
        // The drawings tell apart the tabs with the same name.
        let best = alike.iter().max_by_key(|(_, same, _)| *same)?;
        if best.1 >= KNOWN_BY && best.1 >= best.2 {
            return Some(best.0.id.clone());
        }
        let named: Vec<&StashTab> = alike
            .iter()
            .filter(|(tab, same, other)| is_same_name(tab, seen) && !is_another(*same, *other))
            .map(|(tab, ..)| *tab)
            .collect();
        if let [only] = named.as_slice() {
            return Some(only.id.clone());
        }
        // Then which places are taken.
        let shares = named.into_iter().map(|tab| (self.shared(tab, seen), tab));
        let (share, tab) = shares.max_by(|(a, _), (b, _)| a.total_cmp(b))?;
        (share >= SHARED).then(|| tab.id.clone())
    }

    /// Whether other items stand where those of the tab were, and not nothing.
    fn is_replaced(&self, tab: &str, seen: &SeenTab, look: LookAt<'_>) -> bool {
        let places = self.items.iter().filter_map(|item| {
            let place = item.place.as_ref().filter(|place| place.tab == tab)?;
            Some((item, place.spot))
        });
        let is_other = |(item, spot): &(&StashItem, Spot)| {
            let is_empty = spot.cells().any(|cell| seen.empty.contains(&cell));
            !is_empty && compare(item, *spot, &seen.empty, look) == Now::Other
        };
        seen.columns == 0 || places.filter(is_other).count() >= KNOWN_BY
    }

    /// Of the cells taken before or now, the share of those taken both times.
    fn shared(&self, tab: &StashTab, seen: &SeenTab) -> f32 {
        let there = |item: &StashItem| {
            let place = item.place.as_ref().filter(|place| place.tab == tab.id);
            place.map(|place| place.spot)
        };
        let known = self
            .items
            .iter()
            .filter_map(there)
            .chain(tab.unknown.iter().copied());
        let known: HashSet<(usize, usize)> = known.flat_map(Spot::cells).collect();
        let now = seen.places.iter().flat_map(|place| place.spot.cells());
        let now: HashSet<(usize, usize)> = now.collect();
        if known.is_empty() && now.is_empty() {
            return 1.0;
        }
        let count = |cells: usize| f32::from(u16::try_from(cells).unwrap_or(u16::MAX));
        count(known.intersection(&now).count()) / count(known.union(&now).count()).max(1.0)
    }

    /// How many items of a tab are still at their place, and how many are not.
    fn agreement(&self, tab: &str, seen: &SeenTab, look: LookAt<'_>) -> (usize, usize) {
        let there = |item: &&StashItem| item.place.as_ref().is_some_and(|at| at.tab == tab);
        let known = self.items.iter().filter(there);
        if seen.columns == 0 {
            let is_seen = |item: &StashItem| {
                let mut names = seen.places.iter().filter_map(|place| place.item.as_ref());
                names.any(|one| one.title == item.title)
            };
            let (same, other): (Vec<_>, Vec<_>) = known.partition(|item| is_seen(item));
            return (same.len(), other.len());
        }
        let (mut same, mut other) = (0, 0);
        for item in known {
            let Some(place) = &item.place else { continue };
            match compare(item, place.spot, &seen.empty, look) {
                Now::Same => same += 1,
                Now::Other => other += 1,
                Now::Covered => {}
            }
        }
        (same, other)
    }
}

/// A recogniser can take a small letter for a capital.
fn is_same_name(tab: &StashTab, seen: &SeenTab) -> bool {
    tab.name.to_lowercase() == seen.name.to_lowercase()
}

fn compare(item: &StashItem, spot: Spot, empty: &HashSet<(usize, usize)>, look: LookAt<'_>) -> Now {
    if spot.cells().all(|cell| empty.contains(&cell)) {
        return Now::Other;
    }
    match look(spot) {
        Some(_) if item.look.is_empty() => Now::Same,
        Some(now) if poe2_screen::same_look(&item.look, &now) => Now::Same,
        Some(_) => Now::Other,
        None => Now::Covered,
    }
}

/// Whether both are surely the same item: a rare has a name of its own, the others go by their text.
pub fn is_same(a: &StashItem, b: &StashItem) -> bool {
    // The panel writes the name in capitals: the app gives it back its small letters as it can.
    if a.title.to_lowercase() != b.title.to_lowercase()
        || (&a.base, &a.rarity) != (&b.base, &b.rarity)
    {
        return false;
    }
    match a.rarity.as_str() {
        "rare" => a.title != b.base.as_deref().unwrap_or_default(),
        "other" => true,
        "unique" => a.look.is_empty() || b.look.is_empty() || a.look == b.look,
        _ => a.text.trim() == b.text.trim(),
    }
}

impl StashItem {
    /// The same item seen `again`: the text the game copied is better than the one read on a picture,
    /// and what was found out before is kept.
    fn with(self, again: Self) -> Self {
        let keeps_text = self.source > again.source;
        let has_verdict = again.verdict.is_none() && self.verdict.is_some();
        let is_same_stack = self.count == again.count;
        Self {
            text: if keeps_text && is_same_stack {
                self.text
            } else {
                again.text
            },
            unread: if keeps_text && is_same_stack {
                self.unread
            } else {
                again.unread
            },
            source: self.source.max(again.source),
            notes: if keeps_text || has_verdict {
                self.notes
            } else {
                again.notes
            },
            verdict: if has_verdict {
                self.verdict
            } else {
                again.verdict
            },
            kind: if has_verdict { self.kind } else { again.kind },
            build: if has_verdict { self.build } else { again.build },
            price: again.price.or(self.price.filter(|_| is_same_stack)),
            look: if again.look.is_empty() {
                self.look
            } else {
                again.look
            },
            ..again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stash::SavedPrice;
    use poe2_screen::LOOK;

    fn spot(column: usize, row: usize) -> Spot {
        Spot {
            column,
            row,
            width: 1,
            height: 1,
        }
    }

    fn rare(title: &str) -> StashItem {
        StashItem {
            title: title.to_owned(),
            base: Some("Ruby Ring".to_owned()),
            rarity: "rare".to_owned(),
            text: format!("{title} text"),
            source: Source::Hovered,
            look: vec![title.len() as u8; LOOK],
            ..StashItem::default()
        }
    }

    fn orb(name: &str, count: u32) -> StashItem {
        StashItem {
            title: name.to_owned(),
            rarity: "other".to_owned(),
            text: format!("{name} x{count}"),
            count,
            source: Source::Seen,
            ..StashItem::default()
        }
    }

    fn price(headline: &str) -> SavedPrice {
        SavedPrice {
            headline: headline.to_owned(),
            detail: String::new(),
            exalted: Some(1.0),
            divine: None,
            checked: 1,
        }
    }

    /// A normal tab with these items, everything else empty.
    fn tab(name: &str, places: Vec<(Spot, Option<StashItem>)>) -> SeenTab {
        let mut empty: HashSet<_> = (0..12).flat_map(|c| (0..12).map(move |r| (c, r))).collect();
        for (spot, _) in &places {
            for cell in spot.cells() {
                empty.remove(&cell);
            }
        }
        SeenTab {
            name: name.to_owned(),
            columns: 12,
            rows: 12,
            empty,
            places: places
                .into_iter()
                .map(|(spot, item)| SeenPlace { spot, item })
                .collect(),
            whole: true,
            ..SeenTab::default()
        }
    }

    const NOTHING: LookAt<'static> = &|_| None;

    fn titles(stash: &Stash) -> Vec<&str> {
        stash.items.iter().map(|item| item.title.as_str()).collect()
    }

    #[test]
    fn a_tab_seen_again_replaces_what_was_known_of_it() {
        let mut stash = Stash::default();
        let first = tab(
            "Sale",
            vec![
                (spot(0, 0), Some(orb("Chaos Orb", 3))),
                (spot(1, 0), Some(orb("Divine Orb", 1))),
                (spot(2, 0), None),
            ],
        );
        let here = |_: Spot| Some(vec![7; LOOK]);
        let id = stash.see(first, &here, 10);
        assert_eq!(stash.tabs[0].unknown, [spot(2, 0)]);

        let again = tab("Sale", vec![(spot(0, 0), Some(orb("Chaos Orb", 9)))]);
        assert_eq!(stash.see(again, &here, 20), id);

        assert_eq!(titles(&stash), ["Chaos Orb"]);
        let chaos = &stash.items[0];
        assert_eq!((chaos.count, chaos.seen), (9, 20));
        assert!(stash.tabs[0].unknown.is_empty());
    }

    #[test]
    fn tabs_with_the_same_name_and_nothing_known_do_not_multiply() {
        let mut stash = Stash::default();
        let taken = |spots: &[Spot]| tab("Dump", spots.iter().map(|at| (*at, None)).collect());
        let left: Vec<Spot> = (0..8).map(|row| spot(0, row)).collect();
        let right: Vec<Spot> = (0..8).map(|row| spot(9, row)).collect();
        let first = stash.see(taken(&left), NOTHING, 1);
        // The player listed something else under the same name: told apart by an item known there.
        for at in &left[..3] {
            let known = StashItem {
                look: vec![1; LOOK],
                ..rare(&format!("Viper {}", at.row))
            };
            stash.put(&first, *at, known, 1);
        }
        let other = |_: Spot| Some(vec![200; LOOK]);
        let second = stash.see(taken(&right), &other, 2);
        assert_ne!(first, second);

        let third = [right.as_slice(), &[spot(5, 5)]].concat();
        assert_eq!(stash.see(taken(&third), NOTHING, 3), second);
        assert_eq!(stash.see(taken(&left[..6]), NOTHING, 4), first);
        assert_eq!(stash.tabs.len(), 2);
    }

    #[test]
    fn a_tab_whose_known_items_were_taken_away_is_the_same() {
        let mut stash = Stash::default();
        let all: Vec<Spot> = (0..6).map(|row| spot(0, row)).collect();
        let taken = |spots: &[Spot]| tab("Dump", spots.iter().map(|at| (*at, None)).collect());
        let first = stash.see(taken(&all), NOTHING, 1);
        for at in &all[..3] {
            let known = StashItem {
                look: vec![1; LOOK],
                ..rare(&format!("Viper {}", at.row))
            };
            stash.put(&first, *at, known, 1);
        }
        let left = SeenTab {
            id: Some(first.clone()),
            ..taken(&all[3..])
        };
        assert!(all[0].cells().all(|cell| left.empty.contains(&cell)));
        assert_eq!(stash.see(left, NOTHING, 2), first);
        assert_eq!((stash.tabs.len(), stash.items.len()), (1, 0));
    }

    #[test]
    fn empty_tabs_with_the_same_name_do_not_multiply() {
        let mut stash = Stash::default();
        let empty = || tab("Dump", Vec::new());
        let first = stash.see(empty(), NOTHING, 1);
        stash.tabs.push(StashTab {
            id: "t9".to_owned(),
            ..stash.tabs[0].clone()
        });
        for now in 2..5 {
            let id = stash.see(empty(), NOTHING, now);
            assert!(id == first || id == "t9");
        }
        assert_eq!(stash.tabs.len(), 2);
    }

    #[test]
    fn a_tab_that_stayed_in_front_keeps_its_id() {
        let mut stash = Stash::default();
        let first = stash.see(tab("Dump", vec![(spot(0, 0), None)]), NOTHING, 1);
        stash.tabs.push(StashTab {
            id: "t9".to_owned(),
            ..stash.tabs[0].clone()
        });
        for (id, expected) in [(Some("t9"), "t9"), (Some(first.as_str()), first.as_str())] {
            let seen = SeenTab {
                id: id.map(str::to_owned),
                ..tab("Dump", vec![(spot(7, 7), None)])
            };
            assert_eq!(stash.see(seen, NOTHING, 2), expected);
        }
    }

    #[test]
    fn a_place_that_is_covered_is_still_to_be_looked_at() {
        let mut stash = Stash::default();
        stash.see(tab("1", vec![(spot(4, 4), None)]), NOTHING, 1);
        let mut covered = tab("1", Vec::new());
        covered.empty.remove(&(4, 4));
        stash.see(covered, NOTHING, 2);
        assert_eq!(stash.tabs[0].unknown, [spot(4, 4)]);

        stash.see(tab("1", Vec::new()), NOTHING, 3);
        assert!(stash.tabs[0].unknown.is_empty(), "it is empty now");
    }

    #[test]
    fn a_place_that_is_covered_keeps_its_item() {
        let mut stash = Stash::default();
        let id = stash.see(tab("1", vec![(spot(4, 4), None)]), NOTHING, 1);
        stash.put(&id, spot(4, 4), rare("Viper Loop"), 1);
        assert!(stash.tabs[0].unknown.is_empty(), "it is known now");

        let mut covered = tab("1", Vec::new());
        covered.empty.remove(&(4, 4));
        stash.see(covered, NOTHING, 2);

        assert_eq!(titles(&stash), ["Viper Loop"]);
    }

    #[test]
    fn an_item_that_moved_keeps_its_price() {
        let mut stash = Stash::default();
        let id = stash.see(tab("1", vec![(spot(4, 4), None)]), NOTHING, 1);
        let ring = StashItem {
            price: Some(price("8 exalted")),
            ..rare("Viper Loop")
        };
        stash.put(&id, spot(4, 4), ring, 1);
        // Another ring is there now, and the first one in another tab.
        let other = |_: Spot| Some(vec![200; LOOK]);
        stash.see(tab("1", vec![(spot(4, 4), None)]), &other, 2);
        assert!(stash.items.is_empty());
        let second = stash.see(tab("2", vec![(spot(0, 0), None)]), &other, 3);
        stash.put(&second, spot(0, 0), rare("Viper Loop"), 3);

        assert_eq!(stash.items.len(), 1);
        assert!(stash.items[0].price.is_some());
        assert_eq!(stash.items[0].id, "t2/0-0");
    }

    #[test]
    fn a_text_the_game_copied_is_not_lost_when_the_mouse_comes_back() {
        let mut stash = Stash::default();
        let id = stash.see(tab("1", vec![(spot(4, 4), None)]), NOTHING, 1);
        let copied = StashItem {
            source: Source::Copied,
            text: "all of it".to_owned(),
            ..rare("Viper Loop")
        };
        stash.items.push(copied); // checked with a key before the app knew the place
        stash.put(&id, spot(4, 4), rare("Viper Loop"), 2);

        assert_eq!(stash.items.len(), 1);
        assert_eq!(stash.items[0].text, "all of it");
        assert_eq!(stash.items[0].source, Source::Copied);
    }

    #[test]
    fn two_tabs_with_the_same_name_are_told_apart_by_what_they_hold() {
        let mut stash = Stash::default();
        let full = |names: [&str; 3]| {
            let places = names.iter().enumerate();
            tab(
                "Uniques",
                places
                    .map(|(at, name)| (spot(at, 0), Some(orb(name, 1))))
                    .collect(),
            )
        };
        let one = |spot: Spot| Some(vec![spot.column as u8 * 50; LOOK]);
        let two = |spot: Spot| Some(vec![255 - spot.column as u8 * 50; LOOK]);

        let first = stash.see(full(["A", "B", "C"]), &one, 1);
        let second = stash.see(full(["D", "E", "F"]), &two, 2);
        assert_ne!(first, second);

        assert_eq!(stash.see(full(["A", "B", "C"]), &one, 3), first);
        assert_eq!(stash.see(full(["D", "E", "F"]), &two, 4), second);
        assert_eq!((stash.tabs.len(), stash.items.len()), (2, 6));

        // Emptied, a tab is still itself when no other one has its name.
        let alone = stash.see(tab("Dump", vec![(spot(0, 0), Some(orb("A", 1)))]), &one, 5);
        assert_eq!(stash.see(tab("Dump", Vec::new()), &one, 6), alone);
    }

    #[test]
    fn a_window_of_another_size_takes_nothing_away() {
        let mut stash = Stash::default();
        let seen = |height| SeenTab {
            height,
            ..tab("Rings", (0..4).map(|at| (spot(at, 0), None)).collect())
        };
        let small = |spot: Spot| Some(vec![spot.column as u8; LOOK]);
        let large = |spot: Spot| Some(vec![200 - spot.column as u8; LOOK]);
        let id = stash.see(seen(1080), &small, 1);
        for at in 0..4 {
            let item = StashItem {
                look: vec![at as u8; LOOK],
                ..rare(&format!("Ring {at}"))
            };
            stash.put(&id, spot(at, 0), item, 1);
        }

        assert_eq!(stash.see(seen(1440), &large, 2), id);
        assert_eq!(stash.items.len(), 4);
        assert_eq!(stash.items[3].look, [197; LOOK], "as it is now");
        // In the same window, another drawing is another item.
        stash.see(seen(1440), &small, 3);
        assert!(stash.items.len() < 4 || stash.tabs.len() == 2);
    }

    #[test]
    fn a_tab_without_a_grid_keeps_what_a_panel_hides() {
        let mut stash = Stash::default();
        let currency = |items: Vec<StashItem>, whole| SeenTab {
            name: "Currency".to_owned(),
            places: items
                .into_iter()
                .map(|item| SeenPlace {
                    spot: Spot::default(),
                    item: Some(item),
                })
                .collect(),
            whole,
            ..SeenTab::default()
        };
        let both = vec![orb("Chaos Orb", 3), orb("Divine Orb", 2)];
        stash.see(currency(both, true), NOTHING, 1);
        assert_eq!(stash.items.len(), 2);

        stash.see(currency(vec![orb("Chaos Orb", 5)], false), NOTHING, 2);
        assert_eq!(stash.items.len(), 2, "one of them is only hidden");
        assert_eq!(stash.tabs.len(), 1);

        stash.see(currency(vec![orb("Chaos Orb", 5)], true), NOTHING, 3);
        assert_eq!((stash.items.len(), stash.items[0].count), (1, 5));
    }

    #[test]
    fn the_list_of_the_former_versions_still_opens() {
        let old = r#"[{"id":"item:1","text":"t","title":"Ring","base":null,"rarity":"rare",
            "verdict":null,"kind":"info","build":"b","price":null}]"#;
        let stash: Stash = serde_json::from_str(old).expect("the old list");

        assert_eq!(stash.items[0].count, 1);
        assert_eq!(stash.items[0].source, Source::Copied);
        assert!(stash.items[0].place.is_none() && stash.tabs.is_empty());

        let text = serde_json::to_string(&stash).expect("written");
        assert_eq!(serde_json::from_str::<Stash>(&text).expect("read"), stash);
    }
}
