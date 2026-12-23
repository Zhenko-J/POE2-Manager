//! The campaign guide (ADR-0013): the areas and permanent bonuses of the six acts, the few
//! lines of the game's log that tell where a character is, and what is left to do.
//!
//! No disk, no network: the caller reads the log and keeps the [`Progress`].

mod campaign;
mod log;
mod progress;
mod view;

pub use campaign::{Area, Bonus, Campaign, Quest};
pub use log::{Entry, Event, read_line};
pub use progress::{Progress, Run};
pub use view::{ActView, AreaView, BonusView, GuideView, Reach, RunView};
