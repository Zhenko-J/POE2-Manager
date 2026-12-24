//! The army of Conquerors: the player's troops, the battle to come, and what the app estimates of
//! it (ADR-0016). `army_overlay` fills both while the mouse moves over the troops (ADR-0019).

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

use anyhow::Result;
use poe2_army::{Advice, Army, Book, COLUMNS, Enemy, Group, Owned, Rank, Side, advise};
use poe2_market::RANK_MARKS;
use poe2_screen::{Cards, Picture};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, ipc::Response};

use crate::{
    army_overlay,
    kept::KeptFile,
    pictures::{RETRY_AFTER, SharedPictures},
    settings::SettingsStore,
};

/// Troops and battle, in the app's data folder.
pub const ARMY_FILE: &str = "army.json";
/// Event the Army page reloads on.
const UPDATED: &str = "army-updated";
/// Places of the player: a siege weapon takes one.
const PLACES: usize = 2 * COLUMNS;
/// What [`Cards`] calls the siege weapon; a troop has its row in the book.
pub const SIEGE: usize = usize::MAX;
const SIEGE_PORTRAIT: &str =
    "Art/2DArt/UIImages/InGame/Conquerors/Portraits/Neutral/MediumPortraitCatapult";

/// What the page and the window over the game show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ArmyAnswer {
    own: Vec<Owned>,
    battle: Option<String>,
    enemies: Vec<Enemy>,
    /// Power under which the battle does not start; 0 when it is not known.
    needed: u32,
    /// Power of the player's troops.
    power: f64,
    siege: bool,
    /// Other enemies may be missing from the estimate.
    partial: bool,
    advice: Option<Advice>,
}

fn answer(army: &Army) -> ArmyAnswer {
    let book = Book::get();
    let own: Vec<Group<'_>> = army
        .own
        .iter()
        .filter_map(|one| {
            Some(Group {
                troop: book.troop(&one.troop)?,
                // Still a row: the advice names the troops by theirs.
                count: if one.away { 0 } else { one.count },
                rank: one.rank,
            })
        })
        .collect();
    let siege = army.has_siege();
    let places = PLACES - usize::from(siege);
    ArmyAnswer {
        own: army.own.clone(),
        battle: army.battle.clone(),
        enemies: army.enemies.clone(),
        needed: army.needed(),
        power: own.iter().map(Group::power).sum(),
        siege,
        partial: army.is_partial(),
        // An enemy without a number: any estimate would be too good.
        advice: army
            .enemies
            .iter()
            .all(|one| one.count > 0)
            .then(|| advise(book, &own, &[], &army.enemies, places))
            .flatten(),
    }
}

/// The troops, the battle and the portraits.
pub struct ArmyStore {
    file: KeptFile,
    army: Mutex<Army>,
    /// The estimate of the army as it is, once asked for.
    answer: Mutex<Option<ArmyAnswer>>,
    cards: Mutex<Option<Arc<Cards>>>,
    preparing: AtomicBool,
    /// Why the portraits are missing, and since when.
    failure: Mutex<Option<(String, Instant)>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ArmyStore {
    /// Opens the army at `path`; an unreadable file is set aside, and the second value says so.
    #[must_use]
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let (file, army, warning): (_, Army, _) = KeptFile::open(path, "The army");
        let store = Self {
            file,
            army: Mutex::new(army.checked()),
            answer: Mutex::default(),
            cards: Mutex::default(),
            preparing: AtomicBool::new(false),
            failure: Mutex::default(),
        };
        (store, warning)
    }

    /// Changes the army; `work` answers whether it did, and anything else.
    pub fn change<T>(&self, work: impl FnOnce(&mut Army) -> (bool, T)) -> (bool, T) {
        let mut army = locked(&self.army);
        let (changed, answer) = work(&mut army);
        if changed {
            // Shown even when the disk is full: the next change writes it all again.
            if let Err(error) = self.file.save(&*army) {
                eprintln!("cannot keep the army: {error:#}");
            }
            drop(army);
            *locked(&self.answer) = None;
        }
        (changed, answer)
    }

    /// The army with its estimate, made once per change.
    pub fn answer(&self) -> ArmyAnswer {
        let mut made = locked(&self.answer);
        made.get_or_insert_with(|| {
            let army = locked(&self.army).clone();
            answer(&army)
        })
        .clone()
    }

    /// The portraits, unless they are still being downloaded.
    pub fn ready_cards(&self) -> Option<Arc<Cards>> {
        match self.cards.try_lock() {
            Ok(cards) => cards.clone(),
            Err(TryLockError::Poisoned(cards)) => cards.into_inner().clone(),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Why the portraits could not be downloaded the last time.
    pub fn failure(&self) -> Option<String> {
        locked(&self.failure)
            .as_ref()
            .map(|(reason, _)| reason.clone())
    }

    /// Reads the portraits, each downloaded the first time.
    fn make_cards(&self, app: &AppHandle) -> Result<()> {
        let mut cards = locked(&self.cards);
        if cards.is_some() {
            return Ok(());
        }
        let pictures = Arc::clone(&app.state::<SharedPictures>());
        // Locked for one picture only: the pages ask for theirs meanwhile.
        let read = |path: &str| locked(&pictures).portrait(path);
        let (mut portraits, mut sheets) = (Vec::new(), Vec::new());
        for (id, troop) in Book::get().troops.iter().enumerate() {
            portraits.push((id, read(&troop.portrait)?));
            // The same one, larger, on the sheet of the troop.
            let large = troop.portrait.replace("/MediumPortrait", "/LargePortrait");
            sheets.push((id, read(&large)?));
        }
        portraits.push((SIEGE, read(SIEGE_PORTRAIT)?));
        let [veteran, elite] = RANK_MARKS.map(read);
        let marks = [(0, veteran?), (1, elite?)];
        let (portraits, sheets, marks) = thread::scope(|scope| {
            let sheets = scope.spawn(|| decode(&sheets));
            let (first, last) = portraits.split_at(portraits.len() / 2);
            let last = scope.spawn(|| decode(last));
            let mut portraits = decode(first);
            portraits.extend(last.join().unwrap_or_default());
            (portraits, sheets.join().unwrap_or_default(), decode(&marks))
        });
        anyhow::ensure!(!portraits.is_empty(), "no portrait of any troop");
        let mut ready = Cards::new(&portraits).with_sheets(&sheets);
        if let Ok([(_, veteran), (_, elite)]) = <[_; 2]>::try_from(marks) {
            ready = ready.with_ranks(&portraits, &[veteran, elite]);
        }
        *cards = Some(Arc::new(ready));
        Ok(())
    }
}

/// The pictures that could be read, each with its number.
fn decode(files: &[(usize, Option<Vec<u8>>)]) -> Vec<(usize, Picture)> {
    let picture = |(id, bytes): &(usize, Option<Vec<u8>>)| {
        let picture = Picture::from_webp(bytes.as_ref()?).ok()?;
        Some((*id, picture))
    };
    files.iter().filter_map(picture).collect()
}

/// Gets the portraits ready in the background, once at a time.
pub fn prepare(app: &AppHandle) {
    let store = Arc::clone(&app.state::<Arc<ArmyStore>>());
    // Sooner, nothing would be downloaded, and the reason would be lost.
    let is_soon = |(_, at): &(String, Instant)| at.elapsed() <= RETRY_AFTER;
    if locked(&store.failure).as_ref().is_some_and(is_soon) {
        return;
    }
    if store.preparing.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        let failure = store.make_cards(&app).err();
        if let Some(reason) = &failure {
            eprintln!("portraits of the troops: {reason:#}");
        }
        *locked(&store.failure) = failure.map(|reason| (format!("{reason:#}"), Instant::now()));
        store.preparing.store(false, Ordering::SeqCst);
    });
}

/// Has the Army page read the army again.
pub fn tell(app: &AppHandle) {
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, UPDATED, ()) {
        eprintln!("cannot notify the main window: {error}");
    }
}

type Store<'a> = tauri::State<'a, Arc<ArmyStore>>;

/// The troops, traits and battles of the game.
#[tauri::command]
pub fn get_army_book() -> &'static Book {
    Book::get()
}

/// The player's army and the battle, with the estimate.
#[tauri::command]
pub async fn get_army(store: Store<'_>) -> Result<ArmyAnswer, String> {
    let store = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || store.answer())
        .await
        .map_err(|error| format!("the estimate stopped: {error}"))
}

/// Changes the army for its page, then has the window over the game follow.
async fn change(
    app: AppHandle,
    store: Store<'_>,
    work: impl FnOnce(&mut Army) -> bool + Send + 'static,
) -> Result<ArmyAnswer, String> {
    let store = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || {
        // `false`: the game was read since the page was drawn. It shows what is there now.
        let (changed, ()) = store.change(|army| (work(army), ()));
        if changed {
            army_overlay::tell(&app);
        }
        store.answer()
    })
    .await
    .map_err(|error| format!("the estimate stopped: {error}"))
}

/// Corrects the number or the rank of the troop of a row.
#[tauri::command]
pub async fn set_troop(
    app: AppHandle,
    store: Store<'_>,
    side: Side,
    row: usize,
    troop: String,
    count: u32,
    rank: Rank,
) -> Result<ArmyAnswer, String> {
    let work = move |army: &mut Army| army.correct(side, row, &troop, count, rank);
    change(app, store, work).await
}

/// Takes the troop of a row out.
#[tauri::command]
pub async fn remove_troop(
    app: AppHandle,
    store: Store<'_>,
    side: Side,
    row: usize,
    troop: String,
) -> Result<ArmyAnswer, String> {
    change(app, store, move |army| army.remove(side, row, &troop)).await
}

/// Takes all the troops of the player out.
#[tauri::command]
pub async fn remove_troops(app: AppHandle, store: Store<'_>) -> Result<ArmyAnswer, String> {
    change(app, store, Army::remove_own).await
}

/// Portrait of a troop. Empty: none, or pictures are turned off.
#[tauri::command]
pub async fn get_troop_picture(
    troop: String,
    pictures: tauri::State<'_, SharedPictures>,
    settings: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Response, String> {
    let Some(troop) = Book::get()
        .troop(&troop)
        .filter(|_| settings.item_pictures())
    else {
        return Ok(Response::new(Vec::new()));
    };
    let pictures = Arc::clone(&pictures);
    tauri::async_runtime::spawn_blocking(move || {
        locked(&pictures)
            .portrait(&troop.portrait)
            .map(|picture| Response::new(picture.unwrap_or_default()))
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("picture request failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_troop_that_is_away_or_not_read_keeps_its_row_but_does_not_fight() {
        let mut army = Army::default();
        army.own
            .push(Owned::new("Ezomyte Soldier", Rank::Regular, 300));
        army.own.push(Owned::new("Feral Kin", Rank::Regular, 0));
        army.own.push(Owned::new("Karui Warrior", Rank::Elite, 50));
        army.own[0].away = true;
        army.enemies.push(Enemy {
            troop: "Ezomyte Soldier".to_owned(),
            count: 12,
            back: false,
            column: 0,
        });

        let seen = answer(&army);

        let advice = seen.advice.expect("both sides fight");
        let groups: Vec<_> = advice.placement.iter().map(|one| one.group).collect();
        assert_eq!(groups, [2]);
        let warrior = Book::get().troop("Karui Warrior").expect("a troop");
        let power = f64::from(warrior.power) * 50.0 * Rank::Elite.worth();
        assert!((seen.power - power).abs() < 1e-6);

        army.enemies[0].count = 0;
        assert_eq!(answer(&army).advice, None, "a number is missing");
    }

    #[test]
    fn the_army_of_the_first_version_is_still_read() {
        let folder = std::env::temp_dir().join(format!("poe2-army-tests-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join(ARMY_FILE);
        let text = r#"{"own":[{"troop":"Karui Warrior","rank":"elite","count":4294967295},{"troop":"Nobody","rank":"regular","count":3}],"battle":"Forest Outpost","enemies":[]}"#;
        std::fs::write(&path, text).expect("written");

        let (store, warning) = ArmyStore::open(path.clone());

        assert_eq!(warning, None);
        let seen = store.answer();
        assert_eq!((seen.own.len(), seen.own[0].count), (1, 99_999));
        assert_eq!((seen.needed, seen.own[0].rank), (42, Rank::Elite));

        // What changes is kept, and the estimate follows.
        store.change(|army| {
            (
                army.correct(Side::Own, 0, "Karui Warrior", 7, Rank::Regular),
                (),
            )
        });
        assert_eq!(store.answer().own[0].count, 7);
        assert_eq!(ArmyStore::open(path).0.answer().own[0].count, 7);
        std::fs::remove_dir_all(&folder).expect("removed");
    }
}
