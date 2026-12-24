//! A tab of the stash with a drawing of its own, as the one of the currency: the caller says where its
//! slots are, this says whether that tab is open, and what each slot holds.
//!
//! The game draws a light outline around each slot, the item or not: a tab is known by those outlines
//! alone, whatever the player called it. The ground of a taken slot is dark blue, or green under the mouse, as
//! in a grid; an empty one is grey, often with a faint drawing of what goes there.

use crate::{
    picture::Picture,
    stash_grid::{Area, Cell, LEFT, SCREEN, SIDE, TOPS, View, lightness},
};

/// Points looked at along a side of a slot, without its corners.
const ALONG: [f32; 9] = [0.2, 0.275, 0.35, 0.425, 0.5, 0.575, 0.65, 0.725, 0.8];
/// How much lighter than both of its sides an outline is, out of 255.
const LIGHTER: i32 = 5;
/// Share of the points of an outline that must be seen for its slot to be in plain sight.
const OPEN: f32 = 0.5;
/// Share of the slots that must be in plain sight for the tab to be the one looked for: seen from
/// 0.83 on 40 pictures of three such tabs, 0.31 at most on 60 of other tabs and of the scenery, but for one
/// of gravel.
const KNOWN: f32 = 0.78;
/// Share of the outline seen on the slot in the middle, in the same way: from 0.81 to 1 against 0.61.
const CLEAR: f32 = 0.72;
/// The same share of the slots when the tab was already known: the panel of an item hides many.
const STILL: f32 = 0.45;
/// Share of the ground of a slot that has the colour of a taken one: up to the first when empty, from the second
/// when taken. Seen under 0.1 and from 0.3 on 1800 slots.
const COLORED: (f32, f32) = (0.12, 0.27);
/// How bright an outline is, against the brightest ones of the tab: a panel lets some of it through. Seen from
/// 0.54 in plain sight, and up to 0.41 behind a panel.
const PLAIN: f32 = 0.48;
/// How bright the ground of an empty slot is at least, out of 255: seen from 6, and up to 5 behind a panel.
const GREY: i32 = 5;
/// Share of red from which it is not the warm light of the outline: seen at 0.3, and at 0.89.
const RED: f32 = 0.5;

/// The outline of a slot.
#[derive(Debug, Clone, Copy, Default)]
struct Outline {
    /// Share of it that is seen: a light line, darker on both sides.
    seen: f32,
    /// How bright it is.
    light: i32,
}

/// The slots of the open tab, in one picture.
#[derive(Debug, Clone)]
pub struct Slots<'a> {
    view: View<'a>,
    /// Shares of the square: left, top, width and height.
    places: &'a [[f32; 4]],
    top: f32,
    outlines: Vec<Outline>,
    cells: Vec<Cell>,
}

/// The square a tab is drawn in, for a window this high: its left side, its top and its side in pixels. `top` is
/// for a window 1080 pixels high.
#[must_use]
pub fn square_below(height: usize, top: f32) -> [f32; 3] {
    let unit = height as f32 / SCREEN;
    [LEFT * unit, top * unit, SIDE * unit]
}

fn view_of(window: &Picture) -> View<'_> {
    View {
        picture: window,
        corner: (0, 0),
        unit: window.height as f32 / SCREEN,
    }
}

/// Where a slot is, in pixels: left, top, width and height.
fn in_pixels(place: [f32; 4], unit: f32, top: f32) -> [f32; 4] {
    let [x, y, width, height] = place.map(|share| share * SIDE * unit);
    [LEFT * unit + x, top * unit + y, width, height]
}

fn outline(view: &View, [left, top, width, height]: [f32; 4]) -> Outline {
    /// Where the line can be, from its place: the drawings of the game are not to the pixel.
    const ON: [f32; 6] = [-1.0, -0.5, 0.0, 0.5, 1.0, 1.5];
    const INSIDE: f32 = 4.2;
    const OUTSIDE: f32 = -3.2;
    let light = |x: f32, y: f32| lightness(view.pixel(x.round() as i32, y.round() as i32));
    let mut lights = [0; 4 * ALONG.len()];
    let mut seen = 0;
    for (share, sides) in ALONG.into_iter().zip(lights.chunks_exact_mut(4)) {
        let (x, y) = (left + width * share, top + height * share);
        let points = [
            ((x, top), (0.0, 1.0)),
            ((x, top + height), (0.0, -1.0)),
            ((left, y), (1.0, 0.0)),
            ((left + width, y), (-1.0, 0.0)),
        ];
        for ((point, inward), line) in points.into_iter().zip(sides) {
            let at = |far: f32| {
                let far = far * view.unit;
                light(point.0 + inward.0 * far, point.1 + inward.1 * far)
            };
            *line = ON.into_iter().map(at).max().unwrap_or(0);
            let limit = *line - LIGHTER;
            seen += usize::from(limit > at(INSIDE) && limit > at(OUTSIDE));
        }
    }
    let count = lights.len();
    lights.sort_unstable();
    Outline {
        seen: seen as f32 / count as f32,
        light: lights[count / 2],
    }
}

/// The ground around the item of a slot: shares of it that have a colour, and how bright it is.
#[derive(Debug, Clone, Copy)]
struct Ground {
    green: f32,
    blue: f32,
    red: f32,
    light: i32,
}

impl Ground {
    fn of(view: &View, [left, top, width, height]: [f32; 4]) -> Self {
        /// Where the ground shows around the item, from the sides of the slot.
        const EDGES: [f32; 2] = [0.07, 0.1];
        const POINTS: usize = 17;
        /// How much more of its colour the ground has than of the others.
        const MORE: i32 = 8;
        // Not along the top: the number of a stack is there.
        let points = EDGES.into_iter().flat_map(|edge| {
            (0..POINTS).flat_map(move |at| {
                let share = 0.1 + 0.8 * at as f32 / (POINTS - 1) as f32;
                [(edge, share), (1.0 - edge, share), (share, 1.0 - edge)]
            })
        });
        let ground: Vec<[i32; 3]> = points
            .map(|(across, down)| {
                let (x, y) = (left + width * across, top + height * down);
                view.pixel(x as i32, y as i32)
            })
            .collect();
        let share = |is_so: &dyn Fn(&[i32; 3]) -> bool| {
            ground.iter().filter(|pixel| is_so(pixel)).count() as f32 / ground.len() as f32
        };
        let mut lights: Vec<i32> = ground.iter().map(|pixel| lightness(*pixel)).collect();
        lights.sort_unstable();
        Self {
            green: share(&|[red, green, blue]| green - red.max(blue) > MORE),
            blue: share(&|[red, green, blue]| blue - red.max(green) > MORE),
            red: share(&|[red, green, blue]| green.max(blue) * 2 < *red && *red >= 10),
            light: lights[lights.len() / 2],
        }
    }

    /// Whether nothing is there: an item has a coloured ground.
    fn is_grey(self) -> bool {
        self.blue.max(self.green) <= COLORED.0 && self.red < RED
    }
}

/// Whether what is drawn at this place of the window (left, top, width and height, in pixels) stands on the
/// grey ground of an empty slot: the game draws there, faintly, what goes in it.
#[must_use]
pub fn is_on_grey(window: &Picture, place: [f32; 4]) -> bool {
    Ground::of(&view_of(window), place).is_grey()
}

/// The one in the middle once sorted.
fn middle(mut shares: Vec<f32>) -> f32 {
    shares.sort_unstable_by(f32::total_cmp);
    shares.get(shares.len() / 2).copied().unwrap_or(0.0)
}

impl<'a> Slots<'a> {
    /// The slots at `places`, shares of the square (left, top, width, height), when this is the tab open in
    /// `window`: a picture as high as the window, whole or its left side only.
    #[must_use]
    pub fn find(window: &'a Picture, places: &'a [[f32; 4]]) -> Option<Self> {
        /// One slot out of this many is enough to find the top.
        const FEW: usize = 5;
        let view = view_of(window);
        let score = |top: f32| {
            let few = places.iter().step_by(FEW);
            few.map(|place| outline(&view, in_pixels(*place, view.unit, top)))
                .map(|outline| outline.seen)
                .sum::<f32>()
        };
        let rows = (TOPS.1 - TOPS.0) as usize;
        let top = (0..=rows)
            .map(|row| TOPS.0 + row as f32)
            .map(|top| (score(top), top))
            .max_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        let slots = Self::at(view, places, top);
        slots.is_plain().then_some(slots)
    }

    /// The same when the picture before had this tab open, its square as low as `top`: the panel of an item can hide
    /// half of it. Another tab can look like it then: [`Slots::is_plain`] says that it cannot.
    #[must_use]
    pub fn find_again(window: &'a Picture, places: &'a [[f32; 4]], top: f32) -> Option<Self> {
        let slots = Self::at(view_of(window), places, top);
        (slots.open() >= STILL).then_some(slots)
    }

    fn at(view: View<'a>, places: &'a [[f32; 4]], top: f32) -> Self {
        let outlines = places
            .iter()
            .map(|place| outline(&view, in_pixels(*place, view.unit, top)))
            .collect();
        let mut slots = Self {
            view,
            places,
            top,
            outlines,
            cells: Vec::new(),
        };
        let mut lights: Vec<i32> = slots.outlines.iter().map(|one| one.light).collect();
        lights.sort_unstable();
        let bright = lights.get(lights.len() * 3 / 4).copied().unwrap_or(0) as f32;
        slots.cells = (0..places.len())
            .map(|slot| slots.read(slot, PLAIN * bright))
            .collect();
        slots
    }

    /// Share of the slots in plain sight.
    fn open(&self) -> f32 {
        let open = self.outlines.iter().filter(|one| one.seen > OPEN).count();
        open as f32 / self.outlines.len().max(1) as f32
    }

    /// Whether enough is seen for it to be no other tab.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        let seen = self.outlines.iter().map(|outline| outline.seen);
        self.open() >= KNOWN && middle(seen.collect()) >= CLEAR
    }

    /// Top of the square, for a window 1080 pixels high.
    #[must_use]
    pub fn top(&self) -> f32 {
        self.top
    }

    /// What each slot holds. [`Cell::Unknown`]: something stands over it.
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// `plain`: how bright the outline of a slot in plain sight is at least.
    fn read(&self, slot: usize, plain: f32) -> Cell {
        let outline = self.outlines[slot];
        if outline.seen <= OPEN || (outline.light as f32) < plain {
            return Cell::Unknown;
        }
        let ground = Ground::of(
            &self.view,
            in_pixels(self.places[slot], self.view.unit, self.top),
        );
        if ground.green >= COLORED.1 {
            Cell::Hovered
        } else if ground.blue >= COLORED.1 || ground.red >= RED {
            Cell::Item
        } else if ground.is_grey() && ground.light >= GREY {
            Cell::Empty
        } else {
            Cell::Unknown
        }
    }

    /// Where a slot is in the window.
    #[must_use]
    pub fn area(&self, slot: usize) -> Option<Area> {
        let place = in_pixels(*self.places.get(slot)?, self.view.unit, self.top);
        let [left, top, width, height] = place.map(|size| size.round() as usize);
        Some(Area {
            left,
            top,
            width,
            height,
        })
    }

    /// What is drawn in a slot, to compare with [`crate::same_look`]. `None`: not in plain sight.
    #[must_use]
    pub fn look(&self, slot: usize) -> Option<Vec<u8>> {
        /// The outline, on each side.
        const EDGE: f32 = 3.0;
        if *self.cells.get(slot)? == Cell::Unknown {
            return None;
        }
        let edge = EDGE * self.view.unit;
        let [left, top, width, height] = in_pixels(self.places[slot], self.view.unit, self.top);
        let inside = [
            left + edge,
            top + edge,
            width - 2.0 * edge,
            height - 2.0 * edge,
        ];
        Some(self.view.drawing(inside, (1, 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows, and one apart.
    const PLACES: [[f32; 4]; 8] = [
        [0.05, 0.05, 0.09, 0.09],
        [0.15, 0.05, 0.09, 0.09],
        [0.25, 0.05, 0.09, 0.09],
        [0.05, 0.2, 0.09, 0.09],
        [0.17, 0.2, 0.09, 0.09],
        [0.29, 0.2, 0.09, 0.09],
        [0.6, 0.5, 0.14, 0.26],
        [0.45, 0.8, 0.09, 0.09],
    ];

    const BLUE: [u8; 3] = [9, 9, 34];
    const GREEN: [u8; 3] = [6, 32, 6];
    const RED: [u8; 3] = [44, 6, 6];

    struct Drawn(Picture);

    impl Drawn {
        fn new(height: usize) -> Self {
            let width = height * 7 / 10;
            let stone = (0..width * height).flat_map(|at| {
                let light = 38 + (at * 7919 % 13) as u8;
                [light + 6, light, light - 4, 255]
            });
            Self(Picture::new(width, height, stone.collect()).expect("a picture"))
        }

        fn fill(&mut self, [left, top, width, height]: [f32; 4], color: [u8; 3]) {
            for y in top.round() as usize..(top + height).round() as usize {
                for x in left.round() as usize..(left + width).round() as usize {
                    let at = (y * self.0.width + x) * 4;
                    self.0.rgba[at..at + 3].copy_from_slice(&color);
                }
            }
        }

        /// `art`: the ground, and the item on it.
        fn slot(&mut self, place: [f32; 4], top: f32, art: Option<([u8; 3], [u8; 3])>) {
            let unit = self.0.height as f32 / SCREEN;
            let [left, top, width, height] = in_pixels(place, unit, top);
            let mut inset = |by: f32, color| {
                let by = by * unit;
                self.fill(
                    [left + by, top + by, width - 2.0 * by, height - 2.0 * by],
                    color,
                );
            };
            inset(-0.7, [120, 112, 96]);
            inset(1.0, art.map_or([14, 14, 14], |(ground, _)| ground));
            if let Some((_, art)) = art {
                inset(12.0, art);
            }
        }

        /// The tab, `top` pixels down in a window 1080 high, with these slots taken.
        fn tab(height: usize, top: f32, taken: &[usize]) -> Self {
            let mut drawn = Self::new(height);
            for (at, place) in PLACES.into_iter().enumerate() {
                let color = [200, 60 + 20 * at as u8, 90];
                drawn.slot(place, top, taken.contains(&at).then_some((BLUE, color)));
            }
            drawn
        }
    }

    #[test]
    fn a_tab_is_known_by_its_slots_at_any_size_and_height() {
        for (height, top) in [(900, 124.0), (1080, 160.0), (1440, 126.0), (2160, 161.0)] {
            let window = Drawn::tab(height, top, &[1, 6]).0;
            let slots = Slots::find(&window, &PLACES).expect("the tab");
            assert!(
                (slots.top() - top).abs() <= 1.0,
                "{height}: {}",
                slots.top()
            );
            let taken: Vec<usize> = (0..PLACES.len())
                .filter(|slot| slots.cells()[*slot] == Cell::Item)
                .collect();
            assert_eq!(taken, [1, 6], "{height}");
            let empty = slots.cells().iter().filter(|cell| **cell == Cell::Empty);
            assert_eq!(empty.count(), 6, "{height}");
        }
    }

    #[test]
    fn another_tab_is_not_taken_for_it() {
        let window = Drawn::tab(1080, 124.0, &[]).0;
        let other = PLACES
            .map(|[x, y, width, height]| [0.95 - x - width, 0.97 - y - height, width, height]);
        assert!(Slots::find(&window, &other).is_none());
        assert!(Slots::find(&Drawn::new(1080).0, &PLACES).is_none());
        assert!(Slots::find(&Drawn::new(4).0, &PLACES).is_none());
    }

    #[test]
    fn a_panel_hides_slots_and_the_tab_stays_known() {
        let hidden = |width: f32| {
            let mut drawn = Drawn::tab(1080, 124.0, &[0, 7]);
            drawn.fill([40.0, 130.0, width, 170.0], [6, 5, 5]);
            drawn.0
        };
        assert!(Slots::find(&hidden(230.0), &PLACES).is_none());
        let few = hidden(140.0);
        let slots = Slots::find_again(&few, &PLACES, 124.0).expect("known before");
        assert!(!slots.is_plain());
        let cells = slots.cells();
        assert_eq!((cells[0], cells[7]), (Cell::Unknown, Cell::Item));
        assert!(slots.look(0).is_none() && slots.look(7).is_some());
    }

    #[test]
    fn the_ground_of_a_slot_says_what_it_holds() {
        let mut drawn = Drawn::tab(1080, 124.0, &[0]);
        drawn.slot(PLACES[1], 124.0, Some((GREEN, [180, 170, 160])));
        drawn.slot(PLACES[2], 124.0, Some((RED, [180, 170, 160])));
        // Behind a panel that lets a part of the light through.
        let [left, top, width, height] = in_pixels(PLACES[4], 1.0, 124.0);
        for y in top as usize - 6..(top + height) as usize + 6 {
            for x in left as usize - 6..(left + width) as usize + 6 {
                let at = (y * drawn.0.width + x) * 4;
                for color in &mut drawn.0.rgba[at..at + 3] {
                    *color /= 4;
                }
            }
        }
        let slots = Slots::find(&drawn.0, &PLACES).expect("the tab");
        let seen = [
            Cell::Item,
            Cell::Hovered,
            Cell::Item,
            Cell::Empty,
            Cell::Unknown,
        ];
        assert_eq!(&slots.cells()[..5], &seen);
    }

    #[test]
    fn two_drawings_in_a_slot_are_told_apart() {
        let look = |ground, color| {
            let mut drawn = Drawn::tab(1080, 124.0, &[0, 1, 2]);
            drawn.slot(PLACES[3], 124.0, Some((ground, color)));
            let slots = Slots::find(&drawn.0, &PLACES).expect("the tab");
            slots.look(3).expect("in plain sight")
        };
        let red = look(BLUE, [200, 40, 40]);
        assert!(crate::same_look(&red, &look(GREEN, [204, 42, 38])));
        assert!(!crate::same_look(&red, &look(BLUE, [40, 60, 210])));
    }

    #[test]
    fn the_drawing_of_an_empty_slot_stands_on_grey() {
        const ART: [u8; 3] = [150, 140, 120];
        for height in [1080, 1440] {
            let mut drawn = Drawn::new(height);
            let unit = height as f32 / SCREEN;
            for (place, ground) in PLACES.into_iter().zip([BLUE, GREEN, RED, [14, 14, 14]]) {
                drawn.slot(place, 125.0, Some((ground, ART)));
            }
            let grey = PLACES[..4]
                .iter()
                .map(|place| is_on_grey(&drawn.0, in_pixels(*place, unit, 125.0)));
            assert!(grey.eq([false, false, false, true]), "{height}");
        }
    }
}
