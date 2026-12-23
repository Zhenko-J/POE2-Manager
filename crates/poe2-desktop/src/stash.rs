//! The player's list of items ("Stash" tab), kept in a JSON file of the app's data folder.
//!
//! It holds what the player checked with the overlay while the list was on: one item per
//! key press, never a scan of the game (ADR-0002). The file stays on this computer.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, bail};
use poe2_advisor::stack_size;
use poe2_assistant::{
    MAX_ITEM_BYTES,
    market::{PriceLine, PriceState},
};
use serde::{Deserialize, Serialize};

use crate::{
    engine::{Message, VerdictView},
    kept::KeptFile,
};

/// Name of the file inside the app's data folder.
pub const STASH_FILE: &str = "stash.json";
/// Most items kept: far above a player's tabs of gear, and the file is written at each change.
const MAX_ITEMS: usize = 2000;

/// A saved item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashItem {
    /// Identifies the item in the list.
    pub id: String,
    /// Text copied from the game.
    pub text: String,
    /// Name.
    pub title: String,
    /// Base type, when it is not the name.
    pub base: Option<String>,
    /// `normal`, `magic`, `rare`, `unique` or `other`.
    pub rarity: String,
    /// Comparison with the character, if the item can be worn.
    pub verdict: Option<VerdictView>,
    /// `upgrade`, `equivalent`, `downgrade`; `info` when not compared.
    pub kind: String,
    /// Consequences of wearing it, as the overlay says them.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Character it was compared with.
    pub build: String,
    /// Last price found.
    pub price: Option<SavedPrice>,
}

/// A price and when it was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPrice {
    /// The price, in words.
    pub headline: String,
    /// Source and conditions.
    pub detail: String,
    /// In exalted orbs, when it could be converted.
    pub exalted: Option<f64>,
    /// The same in divine orbs.
    pub divine: Option<f64>,
    /// Unix time, in seconds.
    pub checked: u64,
}

#[derive(Debug, Default)]
struct State {
    items: Vec<StashItem>,
    /// Item saved by each key press still waiting for its price.
    waiting: HashMap<u64, String>,
}

/// The list, with the file it lives in.
#[derive(Debug)]
pub struct StashStore {
    file: KeptFile,
    state: Mutex<State>,
}

impl StashStore {
    /// Opens the list at `path`; a missing file is an empty list. An unreadable one is set
    /// aside, and the second value says so.
    #[must_use]
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let (file, items, warning) = KeptFile::open(path, "The stash list");
        let state = Mutex::new(State {
            items,
            waiting: HashMap::new(),
        });
        (Self { file, state }, warning)
    }

    /// The items, the last added first.
    #[must_use]
    pub fn items(&self) -> Vec<StashItem> {
        self.lock().items.iter().rev().cloned().collect()
    }

    /// Text of one item.
    #[must_use]
    pub fn text(&self, id: &str) -> Option<String> {
        self.lock()
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.text.clone())
    }

    /// Adds the item of key press `press`, or updates it if it is already there. Returns
    /// the number of items; `None` when `message` is not about an item.
    ///
    /// # Errors
    ///
    /// The list is full, the text is too long, or the file cannot be written.
    pub fn add(
        &self,
        press: u64,
        text: &str,
        message: &Message,
        build: &str,
    ) -> Result<Option<usize>> {
        if message.kind == "error" || message.rarity.is_empty() {
            return Ok(None);
        }
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_ITEM_BYTES {
            bail!("the text is too long to be an item");
        }
        let id = identity(text, message);
        let count = self.update(|items| {
            let known = items.iter().position(|item| item.id == id);
            // The price of a stack is the one of its size.
            let price = known
                .map(|index| items.remove(index))
                .filter(|old| old.text.trim() == text.trim())
                .and_then(|old| old.price);
            if items.len() >= MAX_ITEMS {
                bail!("the list is full ({MAX_ITEMS} items): remove some first");
            }
            let mut item = StashItem {
                id: id.clone(),
                text: text.to_owned(),
                title: message.title.clone(),
                base: message.base.clone(),
                rarity: message.rarity.to_owned(),
                verdict: None,
                kind: String::new(),
                notes: Vec::new(),
                build: String::new(),
                price,
            };
            compare(&mut item, message, build);
            items.push(item);
            Ok(items.len())
        })?;
        self.lock().waiting.insert(press, id);
        Ok(Some(count))
    }

    /// Records the price found for key press `press`. Does nothing when that press saved
    /// no item. A failed lookup keeps the price known before.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn price_of_press(&self, press: u64, line: &PriceLine) -> Result<()> {
        let Some(id) = self.lock().waiting.remove(&press) else {
            return Ok(());
        };
        self.set_price(&id, line)
    }

    /// Records a price for one item. A failed lookup keeps the price known before.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_price(&self, id: &str, line: &PriceLine) -> Result<()> {
        if line.state != PriceState::Known {
            return Ok(());
        }
        self.change(id, |item| {
            item.price = Some(SavedPrice {
                headline: line.headline.clone(),
                detail: line.detail.clone(),
                exalted: line.exalted,
                divine: line.divine,
                checked: unix_now(),
            });
        })
    }

    /// Records a new comparison for one item.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_verdict(&self, id: &str, message: &Message, build: &str) -> Result<()> {
        self.change(id, |item| compare(item, message, build))
    }

    /// Removes one item, or all of them (`None`).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn remove(&self, id: Option<&str>) -> Result<()> {
        self.update(|items| {
            match id {
                Some(id) => items.retain(|item| item.id != id),
                None => items.clear(),
            }
            Ok(())
        })
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut StashItem)) -> Result<()> {
        self.update(|items| {
            // Removed meanwhile: nothing to record.
            if let Some(item) = items.iter_mut().find(|item| item.id == id) {
                change(item);
            }
            Ok(())
        })
    }

    /// Applies `change` to a copy, writes it, and only then adopts it.
    fn update<R>(&self, change: impl FnOnce(&mut Vec<StashItem>) -> Result<R>) -> Result<R> {
        let mut state = self.lock();
        let mut updated = state.items.clone();
        let result = change(&mut updated)?;
        if updated != state.items {
            self.file.save(&updated)?;
            state.items = updated;
        }
        Ok(result)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn compare(item: &mut StashItem, message: &Message, build: &str) {
    item.verdict.clone_from(&message.verdict);
    message.kind.clone_into(&mut item.kind);
    item.notes = message.notes.iter().map(|note| note.text.clone()).collect();
    build.clone_into(&mut item.build);
}

/// Two identical texts are the same item. Stackable items go by name: checking the stack
/// again after a sale must update it, not add a second one.
fn identity(text: &str, message: &Message) -> String {
    if message.rarity == "other" && stack_size(text).is_some() {
        return format!("stack:{}", message.title);
    }
    let mut hasher = std::hash::DefaultHasher::new();
    text.trim().hash(&mut hasher);
    format!("item:{:016x}", hasher.finish())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A path of its own under the system temp dir, removed on drop.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("poe2-stash-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder.join(STASH_FILE))
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            if let Some(folder) = self.0.parent() {
                let _ = fs::remove_dir_all(folder);
            }
        }
    }

    fn card(title: &str, rarity: &'static str) -> Message {
        Message {
            kind: "info",
            title: title.to_owned(),
            rarity,
            ..Message::default()
        }
    }

    fn price(exalted: f64) -> PriceLine {
        PriceLine {
            exalted: Some(exalted),
            ..PriceLine::known("some", "")
        }
    }

    #[test]
    fn an_item_is_kept_with_its_price_after_a_restart() {
        let file = TempFile::new("restart");
        let (stash, warning) = StashStore::open(file.0.clone());
        assert!(warning.is_none() && stash.items().is_empty());

        let count = stash.add(1, "ring text", &card("Ring", "rare"), "b1");
        assert_eq!(count.expect("saved"), Some(1));
        stash.price_of_press(1, &price(5.0)).expect("price");

        let (again, _) = StashStore::open(file.0.clone());
        let items = again.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].build, "b1");
        assert_eq!(items[0].price.as_ref().and_then(|p| p.exalted), Some(5.0));
    }

    #[test]
    fn the_same_item_is_updated_and_a_failed_lookup_keeps_its_price() {
        let file = TempFile::new("same");
        let (stash, _) = StashStore::open(file.0.clone());
        stash
            .add(1, "ring", &card("Ring", "rare"), "b1")
            .expect("add");
        stash.price_of_press(1, &price(5.0)).expect("price");

        let count = stash.add(2, "ring\n", &card("Ring", "rare"), "b2");
        stash
            .price_of_press(2, &PriceLine::unknown("No price", ""))
            .expect("no price");

        assert_eq!(count.expect("saved"), Some(1));
        let item = &stash.items()[0];
        assert_eq!(item.build, "b2");
        assert!(item.price.is_some());
    }

    #[test]
    fn a_stack_goes_by_name() {
        let file = TempFile::new("stack");
        let (stash, _) = StashStore::open(file.0.clone());

        for (press, text) in [(1, "Stack Size: 15/20"), (2, "Stack Size: 3/20")] {
            stash
                .add(press, text, &card("Chaos Orb", "other"), "")
                .expect("add");
        }

        assert_eq!(stash.items().len(), 1);
        assert!(stash.items()[0].text.contains("3/20"));

        stash.price_of_press(2, &price(3.0)).expect("price");
        stash
            .add(3, "Stack Size: 9/20", &card("Chaos Orb", "other"), "")
            .expect("add");
        assert_eq!(stash.items()[0].price, None, "it was the price of three");

        // Gems have no stack: two of them are two items.
        for (press, text) in [(4, "Level: 20"), (5, "Level: 1")] {
            stash
                .add(press, text, &card("Spark", "other"), "")
                .expect("add");
        }
        assert_eq!(stash.items().len(), 3);
    }

    #[test]
    fn what_is_not_an_item_is_not_saved() {
        let file = TempFile::new("other");
        let (stash, _) = StashStore::open(file.0.clone());
        let error = Message::error(&anyhow::anyhow!("nothing copied"));

        assert_eq!(stash.add(1, "text", &error, "").expect("ignored"), None);
        assert!(!file.0.exists(), "nothing to write");
    }

    #[test]
    fn items_are_removed_one_by_one_or_all() {
        let file = TempFile::new("remove");
        let (stash, _) = StashStore::open(file.0.clone());
        for (press, text) in [(1, "a"), (2, "b"), (3, "c")] {
            stash
                .add(press, text, &card(text, "rare"), "")
                .expect("add");
        }
        assert_eq!(stash.items()[0].title, "c", "the last added comes first");

        let id = stash.items()[1].id.clone();
        stash.remove(Some(&id)).expect("one");
        assert_eq!(stash.items().len(), 2);
        assert!(stash.text(&id).is_none());

        stash.remove(None).expect("all");
        assert!(StashStore::open(file.0.clone()).0.items().is_empty());
    }
}
