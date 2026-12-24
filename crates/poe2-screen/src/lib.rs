//! Known item pictures, and the number written on them, in one picture of the game (ADR-0015).
//!
//! No disk, no network, no capture: the caller gives the pixels and the pictures to look for.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels: sizes are far below 2^24, and sides are kept positive"
)]

mod card_number;
mod cards;
mod field;
mod find;
mod number;
mod picture;
mod slots;
mod stash_grid;

pub use cards::{Card, Cards, Part, Side};
pub use field::{FieldPlace, battle_bar, is_battlefield, place_on_field};
pub use find::{Finder, Found, Known};
pub use number::{Written, read_count, read_version};
pub use picture::{Picture, ScreenError};
pub use slots::{Slots, is_on_grey, square_below};
pub use stash_grid::{Area, Cell, LOOK, Place, StashGrid, same_look};
