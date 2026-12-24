//! Where the card of an item goes: beside the panel the item is in, or beside the cursor, and
//! never over the item it is about. Pixels of the screen everywhere.

/// Width of the panels of the game (inventory on the right, stash on the left), for a window
/// 1080 pixels high.
pub const PANEL: f64 = 660.0;
/// Height the sizes of the game are given for.
pub const USUAL_HEIGHT: f64 = 1080.0;
/// Space between the card and what it stands beside, for a window 1080 pixels high.
const GAP: f64 = 24.0;
/// A card is drawn at most this much larger than Windows' own scale asks.
const LARGEST: f64 = 2.5;
/// Width of the card in pixels of its page, as in `tauri.conf.json`.
const WIDTH: f64 = 400.0;
/// Height kept free under the start of the card, in the same pixels: it grows when the price
/// arrives, and what is being read must not move.
const ROOM: f64 = 330.0;

/// A rectangle of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    fn right(&self) -> f64 {
        self.left + self.width
    }
}

/// How much larger than Windows' `scale` a window over the game is drawn, so that it keeps its
/// share of a game `height` pixels high: on a large screen left at 100 %, it would be tiny.
#[must_use]
pub fn zoom(height: f64, scale: f64) -> f64 {
    (height / USUAL_HEIGHT / scale.max(0.1)).clamp(1.0, LARGEST)
}

/// How much larger than Windows' `scale` a card is drawn, and its place, for a page `height` high
/// in its own pixels.
#[must_use]
pub fn card_area(
    cursor: (f64, f64),
    height: f64,
    game: Area,
    screen: Area,
    scale: f64,
) -> (f64, Area) {
    let larger = zoom(game.height, scale);
    let pixels = scale * larger;
    // A list longer than the game is high is cut, never drawn out of it.
    let height = height.min(game.height / pixels);
    let (width, room) = (WIDTH * pixels, height.max(ROOM) * pixels);
    let (left, top) = beside(cursor, (width, room), game);
    let height = height * pixels;
    // A game in a window can go out of the screen: its card does not.
    let card = Area {
        left: kept_inside(left, width, screen.left, screen.width),
        top: kept_inside(top, height, screen.top, screen.height),
        width,
        height,
    };
    (larger, card)
}

/// Where a card of this size starts, for an item under `cursor`.
#[must_use]
fn beside(cursor: (f64, f64), (width, height): (f64, f64), game: Area) -> (f64, f64) {
    let unit = game.height / USUAL_HEIGHT;
    let (panel, gap) = (PANEL * unit, GAP * unit);
    let fits = |left: &f64| *left >= game.left && left + width <= game.right();
    let (inventory, stash) = (game.right() - panel, game.left + panel);
    let beside_inventory = inventory - gap - width;
    let beside_stash = stash + gap;
    let after = cursor.0 + gap;
    let before = cursor.0 - gap - width;
    let places = if cursor.0 >= inventory {
        [beside_inventory, before, after]
    } else if cursor.0 <= stash {
        [beside_stash, after, before]
    } else {
        [after, before, after]
    };
    // A window too narrow for all of them: as far to the side as it goes.
    let left = places.into_iter().find(fits).unwrap_or_else(|| {
        if cursor.0 - game.left > game.width / 2.0 {
            game.left
        } else {
            game.right() - width
        }
    });
    (
        kept_inside(left, width, game.left, game.width),
        kept_inside(cursor.1 - gap, height, game.top, game.height),
    )
}

/// Where something `length` long starts, moved back so that it ends before the end of a
/// place that starts at `from` and is `available` long.
#[must_use]
pub fn kept_inside(start: f64, length: f64, from: f64, available: f64) -> f64 {
    start.min(from + available - length).max(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: (f64, f64) = (460.0, 300.0);

    fn game(left: f64, top: f64, width: f64, height: f64) -> Area {
        Area {
            left,
            top,
            width,
            height,
        }
    }

    /// The games people play on: 1080p, 1440p, 4K, ultra-wide, a second screen on the left, 16:10.
    fn games() -> [Area; 6] {
        [
            game(0.0, 0.0, 1920.0, 1080.0),
            game(0.0, 0.0, 2560.0, 1440.0),
            game(0.0, 0.0, 3840.0, 2160.0),
            game(0.0, 0.0, 3440.0, 1440.0),
            game(-1920.0, 200.0, 1920.0, 1080.0),
            game(300.0, 150.0, 1280.0, 800.0),
        ]
    }

    #[test]
    fn the_card_stays_in_the_game_and_never_covers_the_cursor() {
        for game in games() {
            for across in 0..=20 {
                for down in 0..=20 {
                    let cursor = (
                        game.left + game.width * f64::from(across) / 20.0,
                        game.top + game.height * f64::from(down) / 20.0,
                    );
                    let unit = game.height / USUAL_HEIGHT;
                    let card = (CARD.0 * unit, CARD.1 * unit);
                    let (left, top) = beside(cursor, card, game);

                    assert!(left >= game.left && left + card.0 <= game.right() + 1e-6);
                    assert!(top >= game.top && top + card.1 <= game.top + game.height + 1e-6);
                    let covered = cursor.0 > left
                        && cursor.0 < left + card.0
                        && cursor.1 > top
                        && cursor.1 < top + card.1;
                    assert!(!covered, "{cursor:?} under ({left}, {top}) in {game:?}");
                }
            }
        }
    }

    #[test]
    fn at_every_scale_of_windows_the_card_is_whole_beside_the_cursor_and_as_large_to_the_eye() {
        for game in games() {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for (across, down) in [(0.02, 0.02), (0.3, 0.5), (0.5, 0.98), (0.98, 0.6)] {
                    let cursor = (
                        game.left + game.width * across,
                        game.top + game.height * down,
                    );
                    let (larger, card) = card_area(cursor, 180.0, game, game, scale);
                    let what = format!("{cursor:?} at {scale} in {game:?}: {card:?}");

                    assert!(
                        card.left >= game.left && card.right() <= game.right() + 1e-6,
                        "{what}"
                    );
                    let bottom = card.top + card.height;
                    assert!(
                        card.top >= game.top && bottom <= game.top + game.height + 1e-6,
                        "{what}"
                    );
                    // Windows can ask for text so large that a card has no room beside the cursor.
                    if card.width < game.width * 0.4 {
                        let beside = cursor.0 <= card.left || cursor.0 >= card.right();
                        assert!(beside, "{what}");
                    }
                    // At least the share of the game it has at 1080p and 100 %.
                    let share = card.width / game.height;
                    assert!(
                        share >= WIDTH / USUAL_HEIGHT - 1e-6 && larger >= 1.0,
                        "{what}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_item_of_the_inventory_or_of_the_stash_has_its_card_beside_the_panel() {
        let game = game(0.0, 0.0, 1920.0, 1080.0);

        let (left, top) = beside((1700.0, 700.0), CARD, game);
        assert!((left - (1920.0 - 660.0 - 24.0 - 460.0)).abs() < 1e-9);
        assert!((top - 676.0).abs() < 1e-9);

        let (left, _) = beside((300.0, 500.0), CARD, game);
        assert!((left - 684.0).abs() < 1e-9);
    }

    #[test]
    fn a_card_too_large_for_its_game_starts_in_it() {
        let game = game(100.0, 50.0, 400.0, 200.0);
        assert_eq!(beside((300.0, 150.0), CARD, game), (100.0, 50.0));
    }

    #[test]
    fn a_large_screen_left_at_the_usual_scale_gets_a_larger_card() {
        assert!((zoom(1080.0, 1.0) - 1.0).abs() < 1e-9);
        assert!((zoom(1200.0, 1.25) - 1.0).abs() < 1e-9, "never smaller");
        assert!((zoom(1440.0, 1.0) - 4.0 / 3.0).abs() < 1e-9);
        assert!((zoom(2160.0, 2.0) - 1.0).abs() < 1e-9);
        assert!((zoom(2160.0, 1.0) - 2.0).abs() < 1e-9);
    }
}
