//! The battlefield: the troops stand on the map under small round signs, and only the sheet of the
//! one that is hovered says what they are. Here is how to know that the game shows it, and which
//! place of which side the cursor is on.
//!
//! Lengths are for a window 720 pixels high, measured on public screenshots; the page follows the
//! height of the window, around its middle.

use crate::{cards::Side, picture::Picture};

const HIGH: f32 = 720.0;
/// The bar that compares the two armies, over the button that starts the battle: from the middle
/// of the window, then from its top.
const BAR: (f32, f32) = (-93.0, 98.0);
const BAR_ROWS: (f32, f32) = (633.0, 651.0);

/// The part of the window to give to [`is_battlefield`]: left, top, width and height.
#[must_use]
pub fn battle_bar((width, height): (usize, usize)) -> (usize, usize, usize, usize) {
    let scale = height as f32 / HIGH;
    let middle = width as f32 / 2.0;
    let left = (middle + BAR.0 * scale).max(0.0);
    let right = (middle + BAR.1 * scale).min(width as f32);
    let (top, bottom) = (BAR_ROWS.0 * scale, BAR_ROWS.1 * scale);
    (
        left as usize,
        top as usize,
        ((right - left) as usize).max(1),
        ((bottom - top) as usize).max(1),
    )
}

/// Whether this part of the window is the bar: gold, then red, all the way, with something dark
/// above and below.
#[must_use]
pub fn is_battlefield(bar: &Picture) -> bool {
    /// Share of the bar that has its colours: the cursor or a sheet can hide some of it.
    const THERE: f32 = 0.60;
    const DARK: f32 = 0.15;
    let share = |from: f32, to: f32| {
        let row = |at: f32| ((at * bar.height as f32) as usize).min(bar.height);
        bar.rgba
            .chunks_exact(bar.width * 4)
            .take(row(to))
            .skip(row(from))
            .map(|line| {
                let coloured = line.chunks_exact(4).filter(|p| is_bar(p)).count();
                coloured as f32 / bar.width as f32
            })
            .fold(None, |most: Option<f32>, one| {
                Some(most.map_or(one, |m| m.max(one)))
            })
    };
    let (above, inside, below) = (share(0.0, 0.2), share(0.45, 0.8), share(0.9, 1.0));
    inside.is_some_and(|share| share >= THERE)
        && above.is_none_or(|share| share <= DARK)
        && below.is_none_or(|share| share <= DARK)
}

/// The red or the gold of the bar.
fn is_bar(pixel: &[u8]) -> bool {
    let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
    let red = r > 70.0 && r > 2.0 * g && r > 2.0 * b;
    let gold = r > 90.0 && r > g + 10.0 && g > 1.4 * b && r < 2.0 * g + 30.0;
    red || gold
}

/// A place of the battlefield.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldPlace {
    pub side: Side,
    /// 0 to 3 from the left, about: the cursor can be anywhere on the troops.
    pub column: f32,
    /// How far from the player's own troops, in columns.
    pub depth: f32,
}

/// Which troops of the battlefield are under the cursor. `None`: between the two armies.
#[must_use]
pub fn place_on_field((width, height): (usize, usize), (x, y): (f32, f32)) -> Option<FieldPlace> {
    /// From a column to the next one.
    const STEP: (f32, f32) = (166.0, 126.0);
    /// The first column of the enemy, along the lines.
    const FIRST: f32 = 410.0;
    /// Across the lines: the player's first row is under 70, the enemy's over 190.
    const OWN: f32 = 118.0;
    const ENEMY: f32 = 142.0;
    /// Under it there is the bar of the player's troops, and no enemy.
    const LOWEST: f32 = 590.0;
    let scale = HIGH / height as f32;
    let (x, y) = ((x - width as f32 / 2.0) * scale + 640.0, y * scale);
    let step = STEP.0.hypot(STEP.1);
    let along = (x * STEP.0 + y * STEP.1) / step;
    let across = (x * STEP.1 - y * STEP.0) / step;
    let side = match across {
        far if far <= OWN => Side::Own,
        far if far >= ENEMY && y < LOWEST => Side::Enemy,
        _ => return None,
    };
    Some(FieldPlace {
        side,
        column: ((along - FIRST) / step).clamp(0.0, 3.0),
        depth: across / step,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: [u8; 4] = [24, 20, 18, 255];
    const GOLD: [u8; 4] = [170, 128, 52, 255];
    const RED: [u8; 4] = [150, 24, 22, 255];

    /// The bar of a window of this size, gold for `own` of its width.
    fn bar(window: (usize, usize), own: f32) -> Picture {
        let (_, _, width, height) = battle_bar(window);
        let rows = 7 * height / 18..14 * height / 18;
        let rgba = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| match () {
                () if !rows.contains(&y) => DARK,
                () if (x as f32) < own * width as f32 => GOLD,
                () => RED,
            })
            .collect();
        Picture::new(width, height, rgba).expect("a bar")
    }

    #[test]
    fn the_bar_of_the_two_armies_tells_the_battlefield() {
        for window in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
            for own in [0.0, 0.4, 1.0] {
                assert!(is_battlefield(&bar(window, own)), "{window:?} {own}");
            }
        }
        // Something hides a quarter of it.
        let mut hidden = bar((1920, 1080), 0.5);
        let width = hidden.width;
        for (at, pixel) in hidden.rgba.chunks_exact_mut(4).enumerate() {
            if at % width < width / 4 {
                pixel.copy_from_slice(&DARK);
            }
        }
        assert!(is_battlefield(&hidden));
    }

    #[test]
    fn sand_or_a_dark_page_is_not_the_battlefield() {
        for colour in [DARK, GOLD, RED] {
            let mut same = bar((1920, 1080), 0.5);
            for pixel in same.rgba.chunks_exact_mut(4) {
                pixel.copy_from_slice(&colour);
            }
            assert!(!is_battlefield(&same));
        }
    }

    #[test]
    fn the_signs_of_the_map_are_on_the_right_side_and_column() {
        // Where they are on public screenshots, for a window 720 pixels high.
        let enemies = [
            ((437.0, 88.0), 0),
            ((603.0, 218.0), 1),
            ((769.0, 342.0), 2),
            ((935.0, 455.0), 3),
            ((513.0, 40.0), 0),
            ((680.0, 160.0), 1),
            ((846.0, 285.0), 2),
        ];
        for (at, column) in enemies {
            let place = place_on_field((1280, 720), at).expect("on the field");
            assert_eq!(
                (place.side, place.column.round() as i32),
                (Side::Enemy, column),
                "{at:?}"
            );
            // The same on an ultra-wide screen.
            let wide = (1720.0 + (at.0 - 640.0) * 2.0, at.1 * 2.0);
            assert_eq!(place_on_field((3440, 1440), wide), Some(place));
        }
        for at in [
            (337.0, 172.0),
            (498.0, 300.0),
            (378.0, 222.0),
            (562.0, 355.0),
        ] {
            let place = place_on_field((1280, 720), at).expect("on the field");
            assert_eq!(place.side, Side::Own, "{at:?}");
        }
        // The empty ground between the two armies.
        assert_eq!(place_on_field((1280, 720), (470.0, 200.0)), None);
    }
}
