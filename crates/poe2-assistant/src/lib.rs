//! Orchestration of the assistant, without interface or argument parsing.
//!
//! This crate assembles the PoB2 computation (`poe2-pob`), the judgement
//! (`poe2-advisor`), the prices (`poe2-market`) and the reading of builds
//! (`poe2-build-io`) into complete operations: this is what the `poe2` CLI
//! and the overlay share, so that both binaries stay thin.
//!
//! - [`ItemEvaluator`]: a PoB2 engine + a build; evaluates the text of a copied item.
//! - [`sheet`]: serialisable snapshot of the character for the main window.
//! - [`compare`] : live character against the followed build (gear, skills, stats).
//! - [`tree_diff`] : passive tree of the live character against the target's.
//! - [`build_from_game_file`]: the game's `.build` file as a live build source.
//! - [`target`] : the followed build (pasted code or pobb.in link).
//! - [`market`] : poe.ninja price of an item and league choice.
//! - [`loot`] : a loot filter from the prices, in front of the player's own.
//! - [`price_check`] : criteria to tick on an item, and the listings measured against them.
//! - [`trade`] : trade site search for items similar to a copied one (ADR-0005).
//! - [`workbench`] : changing an item step by step on a copy, and how it was made.
//! - [`upgrade`] : what would improve each gear slot, and the weighted search to find it.

pub mod briefing;
pub mod chances;
pub mod compare;
pub mod craft;
mod endgame_item;
mod game_build;
mod item;
mod local_path;
pub mod loot;
pub mod market;
mod placement;
pub mod price_check;
pub mod screen_prices;
pub mod sheet;
pub mod target;
pub mod trade;
pub mod tree_diff;
pub mod upgrade;
pub mod workbench;

pub use game_build::{
    GameImport, build_from_game_file, build_from_game_file_with, read_game_build,
};
pub use item::{ItemEvaluator, ItemReport, MAX_ITEM_BYTES, possible_uniques, price_summary};
pub use local_path::reject_network_path;
pub use placement::{Placement, best_placement};
pub use poe2_pob::find_pob;
