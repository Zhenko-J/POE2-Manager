//! The player's list of items ("Stash" tab), kept in a JSON file of the app's data folder.
//!
//! It holds what the player checked with a key while the list was on, and what the app saw in the
//! tabs of the stash while its mode was on (ADR-0022). The file stays on this computer.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, bail};
use poe2_advisor::stack_size;
use poe2_assistant::{
    MAX_ITEM_BYTES,
    market::{PriceLine, PriceState},
};
use serde::{Deserialize, Serialize};

use crate::{
    engine::{Message, VerdictView},
    kept::KeptFile,
    stash_tabs::{ItemPlace, LookAt, SeenTab, Spot, Stash, StashTab, is_same},
};

/// Name of the file inside the app's data folder.
pub const STASH_FILE: &str = "stash.json";
/// Most items kept: far above a player's tabs of gear, and the file is written at each change.
const MAX_ITEMS: usize = 5000;

/// How the app knows an item, the surest last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// From its picture: a currency, a unique.
    Seen,
    /// From its panel, read on the screen while the mouse was on it.
    Hovered,
    /// The game copied its text.
    #[default]
    Copied,
}

/// The drawing of an item in the game, reduced to a few bytes. Written as one short text.
mod look {
    use serde::{Deserialize as _, Deserializer, Serializer, de::Error as _};

    #[expect(clippy::ptr_arg, reason = "what serde calls")]
    pub fn serialize<S: Serializer>(look: &Vec<u8>, to: S) -> Result<S::Ok, S::Error> {
        let text: String = look.iter().map(|byte| format!("{byte:02x}")).collect();
        to.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(from)?;
        let digits: Option<Vec<u32>> = text.chars().map(|c| c.to_digit(16)).collect();
        let digits = digits.ok_or_else(|| D::Error::custom("not a drawing"))?;
        let byte = |pair: &[u32]| u8::try_from(pair[0] * 16 + pair[1]).unwrap_or(0);
        Ok(digits.chunks_exact(2).map(byte).collect())
    }
}

fn one() -> u32 {
    1
}

/// A saved item.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StashItem {
    /// Identifies the item in the list.
    pub id: String,
    /// Text copied from the game, or what could be read of it, in English.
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
    /// Last price found, for the whole stack.
    pub price: Option<SavedPrice>,
    /// Where it is in the stash of the game, when the app saw it there.
    #[serde(default)]
    pub place: Option<ItemPlace>,
    /// Number of the stack.
    #[serde(default = "one")]
    pub count: u32,
    /// Unix time it was last seen in the game, in seconds; 0: before the app wrote it down.
    #[serde(default)]
    pub seen: u64,
    /// How the app knows it.
    #[serde(default)]
    pub source: Source,
    /// Lines of its panel that could not be read: they are not in `text`.
    #[serde(default)]
    pub unread: usize,
    /// What it looks like, to know that another item took its place.
    #[serde(default, with = "look", skip_serializing_if = "Vec::is_empty")]
    pub look: Vec<u8>,
}

impl StashItem {
    /// Says that the app does not know all of it.
    pub fn warning(&self) -> Option<String> {
        let count = self.unread;
        (count > 0).then(|| format!("Lines that could not be read on the screen: {count}"))
    }
}

/// The item under the mouse when a key was pressed: its place in the stash.
#[derive(Debug, Clone, PartialEq)]
pub struct Under {
    /// Id of the tab.
    pub tab: String,
    /// Its cells.
    pub spot: Spot,
    /// What it looks like.
    pub look: Vec<u8>,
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
    stash: Stash,
    /// Item saved by each key press still waiting for its price, and its text.
    waiting: HashMap<u64, (String, String)>,
}

/// The list, with the file it lives in.
#[derive(Debug)]
pub struct StashStore {
    file: KeptFile,
    state: Mutex<State>,
    version: AtomicU64,
    /// Id of the item whose price is being searched by itself.
    searched: Mutex<Option<String>>,
}

impl StashStore {
    /// Opens the list at `path`; a missing file is an empty list. An unreadable one is set
    /// aside, and the second value says so.
    #[must_use]
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let (file, stash, warning) = KeptFile::open(path, "The stash list");
        let state = Mutex::new(State {
            stash,
            waiting: HashMap::new(),
        });
        let version = AtomicU64::new(1);
        (
            Self {
                file,
                state,
                version,
                searched: Mutex::default(),
            },
            warning,
        )
    }

    /// The items, the last added first.
    #[must_use]
    pub fn items(&self) -> Vec<StashItem> {
        self.lock().stash.items.iter().rev().cloned().collect()
    }

    /// The tabs seen in the game, the first seen first.
    #[must_use]
    pub fn tabs(&self) -> Vec<StashTab> {
        self.lock().stash.tabs.clone()
    }

    /// A number that changes with the list.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    /// Where a tab holds something the app does not know.
    #[must_use]
    pub fn unknown_of(&self, tab: &str) -> Vec<Spot> {
        let state = self.lock();
        let known = state.stash.tabs.iter().find(|one| one.id == tab);
        known.map(|tab| tab.unknown.clone()).unwrap_or_default()
    }

    /// The same item, wherever it is.
    #[must_use]
    pub fn same_as(&self, item: &StashItem) -> Option<StashItem> {
        let state = self.lock();
        let mut items = state.stash.items.iter();
        items.find(|one| is_same(one, item)).cloned()
    }

    /// The items of one tab.
    #[must_use]
    pub fn items_of(&self, tab: &str) -> Vec<StashItem> {
        let is_there = |item: &&StashItem| item.place.as_ref().is_some_and(|at| at.tab == tab);
        let state = self.lock();
        state.stash.items.iter().filter(is_there).cloned().collect()
    }

    /// Text of one item.
    #[must_use]
    pub fn text(&self, id: &str) -> Option<String> {
        self.lock()
            .stash
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.text.clone())
    }

    /// Adds the item of key press `press`, `under` the mouse in the stash when the app saw where, or
    /// updates it if it is already there. Returns the number of items; `None` when `message` is not
    /// about an item.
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
        under: Option<Under>,
    ) -> Result<Option<usize>> {
        if message.rarity.is_empty() {
            return Ok(None);
        }
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_ITEM_BYTES {
            bail!("the text is too long to be an item");
        }
        let (id, count) = self.update(|stash| {
            let mut item = StashItem {
                id: identity(text, message),
                text: text.to_owned(),
                title: message.title.clone(),
                base: message.base.clone(),
                rarity: message.rarity.to_owned(),
                count: stack_size(text).unwrap_or(1),
                ..StashItem::default()
            };
            compare(&mut item, message, build);
            if let Some(under) = under {
                item.look = under.look;
                let id = stash.put(&under.tab, under.spot, item, unix_now());
                return Ok((id, stash.items.len()));
            }
            let id = item.id.clone();
            let items = &mut stash.items;
            let known = items.iter().position(|item| item.id == id);
            // The price of a stack is the one of its size.
            item.price = known
                .map(|index| items.remove(index))
                .filter(|old| old.text.trim() == text.trim())
                .and_then(|old| old.price);
            if items.len() >= MAX_ITEMS {
                bail!("the list is full ({MAX_ITEMS} items): remove some first");
            }
            items.push(item);
            Ok((id, items.len()))
        })?;
        let waiting = (id, text.to_owned());
        self.lock().waiting.insert(press, waiting);
        Ok(Some(count))
    }

    /// Records the price found for key press `press`. Does nothing when that press saved
    /// no item. A failed lookup keeps the price known before.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn price_of_press(&self, press: u64, line: &PriceLine) -> Result<()> {
        let Some((id, text)) = self.lock().waiting.remove(&press) else {
            return Ok(());
        };
        self.set_price_of(&id, &text, line)
    }

    /// Records the price of the item with this text; another one may have taken its place meanwhile.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_price_of(&self, id: &str, text: &str, line: &PriceLine) -> Result<()> {
        if self.text(id).is_none_or(|now| now != text) {
            return Ok(());
        }
        self.set_price(id, line)
    }

    /// Says which item has its price being searched by itself; `None`: that search is over.
    pub fn set_searched(&self, id: Option<String>) {
        *self.searched.lock().unwrap_or_else(PoisonError::into_inner) = id;
    }

    /// The item whose price is being searched by itself.
    #[must_use]
    pub fn searched(&self) -> Option<String> {
        self.searched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Records what a tab of the stash looks like now. Answers its id.
    ///
    /// # Errors
    ///
    /// The list is full, or the file cannot be written.
    pub fn see(&self, tab: SeenTab, look: LookAt<'_>) -> Result<String> {
        self.update(|stash| {
            // To the minute: a tab that did not change is not written again at each click.
            let id = stash.see(tab, look, unix_now() / 60 * 60);
            has_room(stash)?;
            Ok(id)
        })
    }

    /// Records the item the mouse is on, whose panel was read. Answers it as it is known now.
    ///
    /// # Errors
    ///
    /// The list is full, or the file cannot be written.
    pub fn hover(&self, under: &Under, item: StashItem) -> Result<StashItem> {
        self.update(|stash| {
            let item = StashItem {
                look: under.look.clone(),
                ..item
            };
            let id = stash.put(&under.tab, under.spot, item, unix_now());
            has_room(stash)?;
            let known = stash.items.iter().find(|item| item.id == id);
            known.cloned().context("the item was not recorded")
        })
    }

    /// Records an item whose panel was read in a tab nothing says the places of. Answers it as it is known now.
    ///
    /// # Errors
    ///
    /// The list is full, or the file cannot be written.
    pub fn hover_anywhere(&self, tab: &str, item: StashItem) -> Result<StashItem> {
        self.update(|stash| {
            let id = stash.put_anywhere(tab, item, unix_now());
            has_room(stash)?;
            let known = stash.items.iter().find(|item| item.id == id);
            known.cloned().context("the item was not recorded")
        })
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
        self.change(id, |item| item.price = Some(SavedPrice::now(line)))
    }

    /// Records a new comparison for one item.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_verdict(&self, id: &str, message: &Message, build: &str) -> Result<()> {
        self.change(id, |item| compare(item, message, build))
    }

    /// Removes one item, or everything (`None`), the tabs too.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn remove(&self, id: Option<&str>) -> Result<()> {
        self.update(|stash| {
            match id {
                Some(id) => stash.items.retain(|item| item.id != id),
                None => *stash = Stash::default(),
            }
            Ok(())
        })
    }

    /// Forgets a tab and its items.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn remove_tab(&self, id: &str) -> Result<()> {
        self.update(|stash| {
            stash.remove_tab(id);
            Ok(())
        })
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut StashItem)) -> Result<()> {
        self.update(|stash| {
            // Removed meanwhile: nothing to record.
            if let Some(item) = stash.items.iter_mut().find(|item| item.id == id) {
                change(item);
            }
            Ok(())
        })
    }

    /// Applies `change` to a copy, writes it, and only then adopts it.
    fn update<R>(&self, change: impl FnOnce(&mut Stash) -> Result<R>) -> Result<R> {
        let mut state = self.lock();
        let mut updated = state.stash.clone();
        let result = change(&mut updated)?;
        if updated != state.stash {
            self.file.save(&updated)?;
            state.stash = updated;
            self.version.fetch_add(1, Ordering::SeqCst);
        }
        Ok(result)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn has_room(stash: &Stash) -> Result<()> {
    if stash.items.len() > MAX_ITEMS {
        bail!("the list is full ({MAX_ITEMS} items): remove some first");
    }
    Ok(())
}

impl SavedPrice {
    /// What was found just now.
    pub fn now(line: &PriceLine) -> Self {
        Self {
            headline: line.headline.clone(),
            detail: line.detail.clone(),
            exalted: line.exalted,
            divine: line.divine,
            checked: unix_now(),
        }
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

/// Now, in Unix seconds.
pub fn unix_now() -> u64 {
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

        let count = stash.add(1, "ring text", &card("Ring", "rare"), "b1", None);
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
            .add(1, "ring", &card("Ring", "rare"), "b1", None)
            .expect("add");
        stash.price_of_press(1, &price(5.0)).expect("price");

        let count = stash.add(2, "ring\n", &card("Ring", "rare"), "b2", None);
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
                .add(press, text, &card("Chaos Orb", "other"), "", None)
                .expect("add");
        }

        assert_eq!(stash.items().len(), 1);
        assert!(stash.items()[0].text.contains("3/20"));

        stash.price_of_press(2, &price(3.0)).expect("price");
        stash
            .add(3, "Stack Size: 9/20", &card("Chaos Orb", "other"), "", None)
            .expect("add");
        assert_eq!(stash.items()[0].price, None, "it was the price of three");

        // Gems have no stack: two of them are two items.
        for (press, text) in [(4, "Level: 20"), (5, "Level: 1")] {
            stash
                .add(press, text, &card("Spark", "other"), "", None)
                .expect("add");
        }
        assert_eq!(stash.items().len(), 3);
    }

    #[test]
    fn an_item_checked_in_the_stash_is_kept_at_its_place() {
        let file = TempFile::new("place");
        let (stash, _) = StashStore::open(file.0.clone());
        let tab = SeenTab {
            name: "Sale".to_owned(),
            columns: 12,
            rows: 12,
            ..SeenTab::default()
        };
        let id = stash.see(tab, &|_| None).expect("a tab");
        let under = Under {
            tab: id.clone(),
            spot: Spot {
                column: 3,
                row: 2,
                width: 1,
                height: 1,
            },
            look: vec![1, 254],
        };
        stash
            .add(1, "ring", &card("Ring", "rare"), "b", Some(under.clone()))
            .expect("add");
        stash.price_of_press(1, &price(5.0)).expect("price");

        let (again, warning) = StashStore::open(file.0.clone());
        assert!(warning.is_none(), "{warning:?}");
        let item = again.items_of(&id).remove(0);
        assert_eq!(item.look, [1, 254]);
        assert_eq!(
            item.place.as_ref().map(|place| place.spot),
            Some(under.spot)
        );
        assert!(item.price.is_some());

        // Another item is there when the price arrives.
        stash
            .add(2, "belt", &card("Belt", "rare"), "b", Some(under.clone()))
            .expect("add");
        stash
            .add(3, "boots", &card("Boots", "rare"), "b", Some(under))
            .expect("add");
        stash.price_of_press(2, &price(9.0)).expect("dropped");
        assert_eq!(stash.items_of(&id).remove(0).price, None);

        stash.remove(None).expect("all");
        assert!(stash.tabs().is_empty() && stash.items().is_empty());
    }

    #[test]
    fn what_is_not_an_item_is_not_saved() {
        let file = TempFile::new("other");
        let (stash, _) = StashStore::open(file.0.clone());
        let error = Message::sentence("No item under the cursor");

        assert_eq!(
            stash.add(1, "text", &error, "", None).expect("ignored"),
            None
        );
        assert!(!file.0.exists(), "nothing to write");
    }

    #[test]
    fn items_are_removed_one_by_one_or_all() {
        let file = TempFile::new("remove");
        let (stash, _) = StashStore::open(file.0.clone());
        for (press, text) in [(1, "a"), (2, "b"), (3, "c")] {
            stash
                .add(press, text, &card(text, "rare"), "", None)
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
