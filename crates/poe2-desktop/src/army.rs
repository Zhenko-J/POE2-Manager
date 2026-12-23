//! The army of Conquerors: the player's troops, the battle to come, and what the app estimates of
//! it (ADR-0016). A key press fills both from one picture of the game.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, TryLockError},
    thread,
};

use anyhow::Result;
use poe2_army::{Advice, Battle, Book, COLUMNS, Enemy, Group, Rank, advise};
use poe2_screen::{Cards, Picture, View, Written};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter as _, Manager as _, ipc::Response};

use crate::{
    kept::KeptFile,
    keys::{Action, Keys},
    pictures::SharedPictures,
    screen,
    settings::SettingsStore,
    win,
};

/// Troops and battle, in the app's data folder.
pub const ARMY_FILE: &str = "army.json";
/// Event the Army page reloads on.
const UPDATED: &str = "army-updated";
/// Places of the player: a siege weapon takes one.
const PLACES: usize = 2 * COLUMNS;
/// More than the game allows, less than what would slow the estimate.
const MOST_GROUPS: usize = 40;
const MOST_TROOPS: u32 = 99_999;

/// Some of the player's troops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owned {
    troop: String,
    #[serde(default)]
    rank: Rank,
    count: u32,
}

/// What is kept from one time to the next.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    own: Vec<Owned>,
    /// One of the battles of the campaign; `None`: the enemies are given one by one.
    battle: Option<String>,
    enemies: Vec<Enemy>,
}

impl Saved {
    /// Only troops the game has, at places it has.
    fn checked(mut self) -> Self {
        let book = Book::get();
        self.own.retain(|one| book.troop(&one.troop).is_some());
        self.own.truncate(MOST_GROUPS);
        for one in &mut self.own {
            one.count = one.count.min(MOST_TROOPS);
        }
        self.battle = self.battle.filter(|name| book.battle(name).is_some());
        if let Some(battle) = self.battle.as_deref().and_then(|name| book.battle(name)) {
            self.enemies.clone_from(&battle.enemies);
        }
        self.enemies
            .retain(|one| book.troop(&one.troop).is_some() && one.column < COLUMNS);
        self.enemies.truncate(PLACES);
        for one in &mut self.enemies {
            one.count = one.count.min(MOST_TROOPS);
        }
        self
    }
}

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
    advice: Option<Advice>,
}

fn answer(saved: &Saved) -> ArmyAnswer {
    let book = Book::get();
    let battle = saved.battle.as_deref().and_then(|name| book.battle(name));
    let siege = battle.is_some_and(|one| one.siege);
    let own: Vec<Group<'_>> = saved
        .own
        .iter()
        .filter_map(|one| {
            Some(Group {
                troop: book.troop(&one.troop)?,
                count: one.count,
                rank: one.rank,
            })
        })
        .collect();
    let places = PLACES - usize::from(siege);
    ArmyAnswer {
        own: saved.own.clone(),
        battle: saved.battle.clone(),
        enemies: saved.enemies.clone(),
        needed: battle.map_or(0, |one| one.needed),
        power: own.iter().map(Group::power).sum(),
        siege,
        // An enemy without a number: any estimate would be too good.
        advice: saved
            .enemies
            .iter()
            .all(|one| one.count > 0)
            .then(|| advise(book, &own, &[], &saved.enemies, places))
            .flatten(),
    }
}

/// The troops, the battle and the portraits.
pub struct ArmyStore {
    file: KeptFile,
    saved: Mutex<Saved>,
    cards: Mutex<Option<Arc<Cards>>>,
    /// Why the portraits are missing.
    failure: Mutex<Option<String>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ArmyStore {
    /// Opens the army at `path`; an unreadable file is set aside, and the second value says so.
    #[must_use]
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let (file, saved, warning): (_, Saved, _) = KeptFile::open(path, "The army");
        let store = Self {
            file,
            saved: Mutex::new(saved.checked()),
            cards: Mutex::default(),
            failure: Mutex::default(),
        };
        (store, warning)
    }

    fn change(&self, work: impl FnOnce(&mut Saved)) -> Result<ArmyAnswer> {
        let next = {
            let mut saved = locked(&self.saved);
            let mut next = saved.clone();
            work(&mut next);
            let next = next.checked();
            self.file.save(&next)?;
            saved.clone_from(&next);
            next
        };
        Ok(answer(&next))
    }

    fn answer(&self) -> ArmyAnswer {
        let saved = locked(&self.saved).clone();
        answer(&saved)
    }

    /// The portraits, unless they are still being downloaded.
    fn ready_cards(&self) -> Option<Arc<Cards>> {
        match self.cards.try_lock() {
            Ok(cards) => cards.clone(),
            Err(TryLockError::Poisoned(cards)) => cards.into_inner().clone(),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// The portraits, downloaded the first time.
    fn cards(&self, app: &AppHandle) -> Result<Arc<Cards>> {
        let mut cards = locked(&self.cards);
        if let Some(cards) = &*cards {
            return Ok(Arc::clone(cards));
        }
        let pictures = Arc::clone(&app.state::<SharedPictures>());
        let mut portraits = Vec::new();
        for (id, troop) in Book::get().troops.iter().enumerate() {
            let bytes = locked(&pictures).portrait(&troop.portrait)?;
            if let Some(picture) = bytes.and_then(|bytes| Picture::from_webp(&bytes).ok()) {
                portraits.push((id, picture));
            }
        }
        anyhow::ensure!(!portraits.is_empty(), "no portrait of any troop");
        Ok(Arc::clone(cards.insert(Arc::new(Cards::new(&portraits)))))
    }
}

/// Gets the portraits ready once a key is chosen, so that the first press is quick.
pub fn keys_changed(app: &AppHandle) {
    if app.state::<Arc<Keys>>().label(Action::Army).is_none() {
        return;
    }
    prepare(app);
}

fn prepare(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let store = app.state::<Arc<ArmyStore>>();
        let failure = store.cards(&app).err().map(|error| format!("{error:#}"));
        if let Some(reason) = &failure {
            eprintln!("portraits of the troops: {reason}");
        }
        *locked(&store.failure) = failure;
    });
}

/// Key press: reads the cards of the screen, then says what to expect.
pub fn on_press(app: &AppHandle) {
    let Some(frame) = win::game_drawing() else {
        return;
    };
    screen::present(app, frame, move |app| match read(app, frame) {
        Ok(view) => view,
        Err(error) => screen::ScreenView::note(format!("{error:#}")),
    });
}

fn read(app: &AppHandle, frame: win::Frame) -> Result<screen::ScreenView> {
    let store = Arc::clone(&app.state::<Arc<ArmyStore>>());
    let Some(cards) = store.ready_cards() else {
        // No picture now: once they are here, something else may be in front.
        let failure = locked(&store.failure).take();
        prepare(app);
        return Ok(screen::ScreenView::note(match failure {
            Some(reason) => format!("No portrait of the troops: {reason}"),
            None => "Getting ready: the portraits of the troops are being downloaded. Press the key again in a moment".to_owned(),
        }));
    };
    let picture = screen::picture_of(app, frame).map_err(anyhow::Error::msg)?;
    let (view, seen) = cards.find(&picture);
    let names = &Book::get().troops;
    let read: Vec<Seen> = seen
        .iter()
        .filter_map(|card| {
            Some(Seen {
                troop: names.get(card.id)?.name.clone(),
                count: match card.count {
                    Written::Count(count) => Some(count),
                    _ => None,
                },
                left: card.left / card.width,
                top: card.top / card.height,
            })
        })
        .collect();
    if read.is_empty() {
        return Ok(screen::ScreenView::note(
            "No troops here: open the page of a mission or the battlefield".to_owned(),
        ));
    }
    let mut unread = read.iter().filter(|one| one.count.is_none()).count();
    let answer = store.change(|saved| match view {
        View::Mission => read_enemies(saved, &read),
        View::Battlefield => read_own(saved, &read),
    })?;
    if matches!(view, View::Mission) && answer.battle.is_some() {
        unread = 0; // the tables of the game say them
    }
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, UPDATED, ()) {
        eprintln!("cannot notify the main window: {error}");
    }
    Ok(screen::ScreenView::army(answer, unread))
}

/// A card, its place in cards from the corner of the screen.
struct Seen {
    troop: String,
    count: Option<u32>,
    left: f32,
    top: f32,
}

/// The mission shows the back row above the front one, a column per card.
fn read_enemies(saved: &mut Saved, seen: &[Seen]) {
    if let Some(battle) = battle_of(seen) {
        saved.battle = Some(battle.name.clone());
        saved.enemies.clone_from(&battle.enemies);
        return;
    }
    let lowest = seen.iter().map(|one| one.top).fold(f32::MIN, f32::max);
    let first = seen.iter().map(|one| one.left).fold(f32::MAX, f32::min);
    saved.battle = None;
    saved.enemies = seen
        .iter()
        .map(|one| Enemy {
            troop: one.troop.clone(),
            count: one.count.unwrap_or(0), // for the player to write
            back: lowest - one.top > 0.5,
            // As many as the game has: the cast cannot be out of range.
            column: ((one.left - first).round() as usize).min(COLUMNS - 1),
        })
        .collect();
}

/// The battle of the campaign these cards are from. A number that could not be read can be any,
/// and one card may have been missed. `None`: none of them, or several.
fn battle_of(seen: &[Seen]) -> Option<&'static Battle> {
    let mut seen: Vec<&Seen> = seen.iter().collect();
    seen.sort_by_key(|one| one.count.is_none());
    let fits = |battle: &Battle, missed: usize| {
        let mut left: Vec<&Enemy> = battle.enemies.iter().collect();
        left.len() == seen.len() + missed
            && seen.iter().all(|card| {
                let same = left.iter().position(|one| {
                    one.troop == card.troop && card.count.is_none_or(|count| count == one.count)
                });
                same.map(|place| left.swap_remove(place)).is_some()
            })
    };
    [0, 1].into_iter().find_map(|missed| {
        let mut known = Book::get().battles.iter();
        let first = known.find(|battle| fits(battle, missed))?;
        known.all(|battle| !fits(battle, missed)).then_some(first)
    })
}

/// The battlefield lists the player's troops: their numbers, not their places.
fn read_own(saved: &mut Saved, seen: &[Seen]) {
    for one in seen {
        let known = saved.own.iter_mut().find(|own| own.troop == one.troop);
        match (known, one.count) {
            (Some(own), Some(count)) => own.count = count,
            // The number kept is better than a wrong one.
            (Some(_), None) => {}
            (None, count) => saved.own.push(Owned {
                troop: one.troop.clone(),
                rank: Rank::Regular,
                count: count.unwrap_or(1),
            }),
        }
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

/// Keeps the army and the battle; answers with the estimate.
#[tauri::command]
pub async fn set_army(army: Saved, store: Store<'_>) -> Result<ArmyAnswer, String> {
    let store = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || {
        store
            .change(|saved| *saved = army)
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("the estimate stopped: {error}"))?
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

    fn seen(troop: &str, count: Option<u32>, left: f32, top: f32) -> Seen {
        Seen {
            troop: troop.to_owned(),
            count,
            left,
            top,
        }
    }

    #[test]
    fn a_mission_read_on_the_screen_is_recognised() {
        let mut saved = Saved::default();
        let mission = [
            seen("Ezomyte Sharpshooter", Some(18), 3.9, 3.8),
            seen("Ezomyte Soldier", Some(12), 3.9, 4.9),
            seen("Iron Thaumaturgist", Some(3), 5.0, 3.8),
            seen("Ezomyte Cleaver", Some(15), 5.0, 4.9),
        ];
        read_enemies(&mut saved, &mission);
        assert_eq!(saved.battle.as_deref(), Some("Threatened Village"));
        // A card missed, or a number that could not be read: no other battle has the rest.
        read_enemies(&mut saved, &mission[..3]);
        assert_eq!(saved.battle.as_deref(), Some("Threatened Village"));
        assert_eq!(saved.enemies.len(), 4);
        let mut unclear = mission;
        unclear[1].count = None;
        read_enemies(&mut saved, &unclear);
        assert_eq!(saved.battle.as_deref(), Some("Threatened Village"));

        // Another battle is kept as it was seen, without an estimate while a number is missing.
        unclear[0].count = Some(17);
        read_enemies(&mut saved, &unclear);
        assert_eq!((&saved.battle, saved.enemies.len()), (&None, 4));
        let archers = &saved.enemies[0];
        assert!(archers.back && archers.column == 0);
        assert!(!saved.enemies[3].back && saved.enemies[3].column == 1);
        saved.own.push(Owned {
            troop: "Karui Warrior".to_owned(),
            rank: Rank::Regular,
            count: 50,
        });
        assert_eq!(answer(&saved).advice, None);
        saved.enemies[1].count = 12;
        assert!(answer(&saved).advice.is_some());
    }

    #[test]
    fn the_battlefield_updates_the_numbers_and_forgets_nobody() {
        let mut saved = Saved {
            own: vec![
                Owned {
                    troop: "Karui Warrior".to_owned(),
                    rank: Rank::Elite,
                    count: 5,
                },
                Owned {
                    troop: "Feral Kin".to_owned(),
                    rank: Rank::Regular,
                    count: 9,
                },
            ],
            ..Saved::default()
        };
        read_own(
            &mut saved,
            &[
                seen("Karui Warrior", Some(12), 0.0, 6.0),
                seen("Ezomyte Soldier", Some(152), 1.0, 6.0),
                seen("Feral Kin", None, 2.0, 6.0),
            ],
        );
        let counts: Vec<_> = saved.own.iter().map(|one| (one.rank, one.count)).collect();
        assert_eq!(
            counts,
            [(Rank::Elite, 12), (Rank::Regular, 9), (Rank::Regular, 152)]
        );
    }

    #[test]
    fn a_file_changed_by_hand_cannot_break_the_estimate() {
        let saved = Saved {
            own: vec![
                Owned {
                    troop: "Nobody".to_owned(),
                    rank: Rank::Regular,
                    count: 3,
                },
                Owned {
                    troop: "Karui Warrior".to_owned(),
                    rank: Rank::Regular,
                    count: u32::MAX,
                },
            ],
            battle: Some("Forest Outpost".to_owned()),
            enemies: Vec::new(),
        }
        .checked();
        assert_eq!((saved.own.len(), saved.own[0].count), (1, MOST_TROOPS));
        let answer = answer(&saved);
        assert_eq!((answer.needed, answer.enemies.len()), (42, 3));
        let advice = answer.advice.expect("both sides fight");
        assert!(!advice.placement[0].place.back);
    }
}
