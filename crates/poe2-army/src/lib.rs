//! The battles of Conquerors (ADR-0016): the troops and the enemies of the campaign, from the
//! game's own tables, and an estimate of how a battle goes, how to place the troops and which
//! enemy to kill first.
//!
//! Troops, life, damage and traits are facts of the tables. The way a battle goes is a model of
//! ours: the game's own is not known. No disk, no network.

mod advice;
mod battle;
mod book;

pub use advice::{Advice, Loss, Outlook, Swap, advise};
pub use battle::{COLUMNS, Group, Place, Rank};
pub use book::{Battle, Book, Enemy, Trait, Troop};
