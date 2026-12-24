//! Which key starts what: chosen in the settings, changed while the app runs (ADR-0014). Windows
//! gives a key to one program only, so the app takes its keys while the game is in front and gives
//! them back when it is not.

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter as _, Manager as _};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Modifiers, Shortcut};

use crate::{
    engine::Message,
    hotkey::{self, Usual, label, parse_free_hotkey, parse_hotkey, usual_hotkey},
    overlay,
    settings::SettingsStore,
    win,
};

/// Event telling the main window which keys are in use.
const READY: &str = "keys-updated";
/// Pause between two looks at the program in front.
const LOOK: Duration = Duration::from_millis(150);
/// Pause between two looks at a key that is held.
const RELEASE_LOOK: Duration = Duration::from_millis(15);

/// How long a warning stays, whatever the player does: they come back to the game by a click.
const WARNING: Duration = Duration::from_secs(6);
/// The copy is over and its card is shown long before.
const CARD_SHOWN: Duration = Duration::from_secs(2);

/// What a key starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Checks the item under the cursor.
    Check,
    /// Shows the prices of what is on the screen.
    Prices,
    /// Reads the battle on the screen.
    Army,
    /// Goes to the hideout.
    Hideout,
}

impl Action {
    const ALL: [Self; 4] = [Self::Check, Self::Prices, Self::Army, Self::Hideout];

    /// The key it has until the player chooses another one (ADR-0020).
    fn usual(self) -> String {
        usual_hotkey(match self {
            Self::Check => Usual::Item,
            Self::Prices => Usual::Screen,
            Self::Army => Usual::Battle,
            Self::Hideout => Usual::Hideout,
        })
    }
}

/// What the settings keep when the player wants no key at all.
const NO_KEY: &str = "";

/// The keys the player changed, as the settings file keeps them: nothing for the usual one,
/// [`NO_KEY`] for a key taken away.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeySettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prices: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    army: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hideout: Option<String>,
}

impl KeySettings {
    /// Whether every key is the default.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The key of `action` in use, usual or not; `None`: the player wants none.
    fn wanted(&self, action: Action) -> Option<String> {
        let key = self
            .get(action)
            .map_or_else(|| action.usual(), str::to_owned);
        (key != NO_KEY).then_some(key)
    }

    /// What the player chose for `action`.
    #[must_use]
    pub fn get(&self, action: Action) -> Option<&str> {
        match action {
            Action::Check => &self.check,
            Action::Prices => &self.prices,
            Action::Army => &self.army,
            Action::Hideout => &self.hideout,
        }
        .as_deref()
    }

    fn set(&mut self, action: Action, key: Option<String>) {
        *match action {
            Action::Check => &mut self.check,
            Action::Prices => &mut self.prices,
            Action::Army => &mut self.army,
            Action::Hideout => &mut self.hideout,
        } = key;
    }
}

fn parse(action: Action, text: &str) -> Result<Shortcut, String> {
    match action {
        Action::Check => parse_hotkey(text),
        _ => parse_free_hotkey(text),
    }
}

/// A key in use, or why it is not.
#[derive(Debug, Clone)]
struct Bound {
    action: Action,
    shortcut: Shortcut,
    /// The app does not accept this key, with the reason: it is only shown.
    refused: bool,
    problem: Option<String>,
}

/// The keys in use now.
#[derive(Default)]
pub struct Keys {
    bound: Mutex<Vec<Bound>>,
    /// Whether Windows gives them to the app. Held while that changes, never by the thread of the
    /// windows: Windows registers a key on it.
    taken: Mutex<bool>,
    /// The key that checks an item, without its Shift. Never held while Windows registers a key:
    /// the thread of the windows reads it.
    again: Mutex<Option<Again>>,
}

/// The copy releases Shift, which may still be under the player's finger. Until the card leaves,
/// the same key alone is the app's too: the game would open a panel with it, and another press has
/// to work without letting Shift go.
#[derive(Debug, Clone, Copy)]
struct Again {
    shortcut: Shortcut,
    since: Instant,
    /// The key was released since: before that, Windows only repeats the first press.
    released: bool,
}

/// A key as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyView {
    action: Action,
    /// `Shift + ²`; `None`: no key.
    label: Option<String>,
    /// Whether it is the one the app starts with.
    usual: bool,
    /// Why the key does not work.
    problem: Option<String>,
}

impl Keys {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Bound>> {
        self.bound.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `pressed` starts.
    #[must_use]
    pub fn action(&self, pressed: &Shortcut) -> Option<Action> {
        let again = *self.again();
        if let Some(again) = again.filter(|again| again.shortcut.id() == pressed.id()) {
            return again.released.then_some(Action::Check);
        }
        self.lock()
            .iter()
            .find(|one| !one.refused && one.shortcut.id() == pressed.id())
            .map(|one| one.action)
    }

    fn again(&self) -> std::sync::MutexGuard<'_, Option<Again>> {
        self.again.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_bound(&self, shortcut: &Shortcut) -> bool {
        self.lock()
            .iter()
            .any(|one| !one.refused && one.shortcut.id() == shortcut.id())
    }

    /// Before the copy: takes `pressed` without its Shift ([`Again`]). Never called by the thread of
    /// the windows, like the two functions below.
    pub fn expect_again(&self, app: &AppHandle, pressed: &Shortcut) {
        let Some(shortcut) = without_shift(pressed) else {
            return;
        };
        let taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let known = self.again().is_some();
        if *taken && (known || self.is_bound(&shortcut) || listen(app, shortcut).is_ok()) {
            *self.again() = Some(Again {
                shortcut,
                since: Instant::now(),
                released: false,
            });
        }
    }

    /// Waits until the player lets the key go: the next press is a new one.
    pub fn wait_for_release(&self, pressed: &Shortcut) {
        if self.again().is_none() {
            return;
        }
        while hotkey::number(pressed.key).is_some_and(win::is_key_down) {
            thread::sleep(RELEASE_LOOK);
        }
        if let Some(again) = self.again().as_mut() {
            again.released = true;
        }
    }

    /// The card left: that key goes back to the game.
    fn forget_again(&self, app: &AppHandle, in_front: bool) {
        let _taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let again = self
            .again()
            .take_if(|again| !in_front || again.released && again.since.elapsed() > CARD_SHOWN);
        if let Some(again) = again.filter(|again| !self.is_bound(&again.shortcut)) {
            forget(app, again.shortcut);
        }
    }

    /// `Shift + ²`, for the key of `action`.
    #[must_use]
    pub fn label(&self, action: Action) -> Option<String> {
        self.lock()
            .iter()
            .find(|one| !one.refused && one.action == action)
            .map(|one| label(&one.shortcut))
    }

    /// Reads the chosen keys, then takes them each time the game comes in front. `check` comes
    /// from the command line and wins for this run. A key that cannot be used is reported in the
    /// settings page, not fatal.
    pub fn start(self: &Arc<Self>, app: &AppHandle, settings: &KeySettings, check: Option<&str>) {
        // A key the player chose comes before one the app gives.
        let mut actions = Action::ALL;
        actions.sort_by_key(|action| settings.get(*action).is_none());
        for action in actions {
            let asked = check.filter(|_| action == Action::Check);
            let chosen = asked.map(str::to_owned).or_else(|| settings.wanted(action));
            let Some(text) = chosen else { continue };
            let result = parse(action, &text).and_then(|shortcut| {
                self.refuse_twice(action, &shortcut)?;
                Ok(shortcut)
            });
            let bound = match result {
                Ok(shortcut) => Bound {
                    action,
                    shortcut,
                    refused: false,
                    problem: try_out(app, shortcut).err(),
                },
                // A key chosen on another keyboard, or a settings file changed by hand.
                Err(error) => {
                    eprintln!("{error}");
                    let usual = (action == Action::Check).then(|| action.usual());
                    let read = |text: String| hotkey::parse(&text).ok();
                    let Some(shortcut) = usual.or(Some(text)).and_then(read) else {
                        continue;
                    };
                    Bound {
                        action,
                        shortcut,
                        refused: action != Action::Check,
                        problem: Some(if error == TWICE {
                            error
                        } else {
                            "The key you chose cannot be used with this keyboard: choose another one"
                                .to_owned()
                        }),
                    }
                }
            };
            self.lock().push(bound);
        }
        // The page may have asked before the keys were in use.
        self.tell(app, settings);
        let (keys, app) = (Arc::clone(self), app.clone());
        thread::spawn(move || {
            let (mut before, mut warned) = (false, false);
            loop {
                let in_front = win::game_in_front().is_some();
                if !in_front || !app.state::<Arc<overlay::Card>>().is_shown() {
                    keys.forget_again(&app, in_front);
                }
                if keys.take(&app, in_front) {
                    keys.tell(&app, &app.state::<Arc<SettingsStore>>().keys());
                }
                if in_front && !before {
                    crate::screen::game_came(&app);
                    // A key that does nothing would say nothing: tell it once, where it is used.
                    if let Some(name) = keys.lost().filter(|_| !warned) {
                        warned = true;
                        let text = format!(
                            "Another program uses {name}: choose another key in the settings"
                        );
                        overlay::show_at_least(&app, &Message::sentence(&text), WARNING);
                    }
                }
                before = in_front;
                thread::sleep(LOOK);
            }
        });
    }

    /// Shows the keys again in the settings page.
    fn tell(&self, app: &AppHandle, settings: &KeySettings) {
        if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, READY, self.view(settings)) {
            eprintln!("cannot notify the main window: {error}");
        }
    }

    /// Takes the keys (`wanted`) or gives them back to the other programs. Returns whether a
    /// key began or ceased to have a problem.
    fn take(&self, app: &AppHandle, wanted: bool) -> bool {
        let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        if *taken == wanted {
            return false;
        }
        *taken = wanted;
        let bound = self.lock().clone();
        let mut news = false;
        for one in bound.iter().filter(|one| !one.refused) {
            if wanted {
                // Another program may have left the key since, or taken it.
                let problem = listen(app, one.shortcut).err();
                let known = one.problem.as_deref() == Some(TAKEN);
                if problem.is_some() != known {
                    news = true;
                    self.report(one.action, problem);
                }
            } else if app.global_shortcut().is_registered(one.shortcut) {
                forget(app, one.shortcut);
            }
        }
        news
    }

    /// A key another program holds.
    fn lost(&self) -> Option<String> {
        let bound = self.lock();
        let lost = |one: &&Bound| one.problem.as_deref() == Some(TAKEN);
        bound.iter().find(lost).map(|one| label(&one.shortcut))
    }

    fn report(&self, action: Action, problem: Option<String>) {
        if let Some(one) = self.lock().iter_mut().find(|one| one.action == action) {
            one.problem = problem;
        }
    }

    fn refuse_twice(&self, action: Action, shortcut: &Shortcut) -> Result<(), String> {
        let taken = self
            .lock()
            .iter()
            .any(|one| one.action != action && one.shortcut.id() == shortcut.id());
        if taken { Err(TWICE.to_owned()) } else { Ok(()) }
    }

    /// Changes the key of `action`: `None` goes back to the usual one, [`NO_KEY`] takes it away.
    /// The former key stays when the new one cannot be used.
    fn change(
        &self,
        app: &AppHandle,
        store: &SettingsStore,
        action: Action,
        key: Option<String>,
    ) -> Result<(), String> {
        let wanted = Some(key.clone().unwrap_or_else(|| action.usual()))
            .filter(|text| text != NO_KEY)
            .map(|text| parse(action, &text))
            .transpose()?;
        if let Some(shortcut) = &wanted {
            self.refuse_twice(action, shortcut)?;
        }
        let taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let before = {
            let mut bound = self.lock();
            let place = bound.iter().position(|one| one.action == action);
            place.map(|place| bound.remove(place))
        };
        if let Some(before) = &before
            && app.global_shortcut().is_registered(before.shortcut)
        {
            forget(app, before.shortcut);
        }
        if let Some(shortcut) = wanted {
            let used = |key| {
                if *taken {
                    listen(app, key)
                } else {
                    try_out(app, key)
                }
            };
            if let Err(error) = used(shortcut) {
                if let Some(mut before) = before {
                    if !before.refused {
                        before.problem = used(before.shortcut).err();
                    }
                    self.lock().push(before);
                }
                return Err(error);
            }
            self.lock().push(Bound {
                action,
                shortcut,
                refused: false,
                problem: None,
            });
        }
        let mut settings = store.keys();
        settings.set(action, key);
        store
            .set_keys(settings)
            .map_err(|error| format!("The key works, but is not saved: {error:#}"))
    }

    fn view(&self, settings: &KeySettings) -> Vec<KeyView> {
        let bound = self.lock();
        Action::ALL
            .into_iter()
            .map(|action| {
                let one = bound.iter().find(|one| one.action == action);
                KeyView {
                    action,
                    label: one
                        .filter(|one| !one.refused)
                        .map(|one| label(&one.shortcut)),
                    usual: settings.get(action).is_none(),
                    problem: one.and_then(|one| one.problem.clone()),
                }
            })
            .collect()
    }
}

/// The same key alone, when only Shift is held with it.
fn without_shift(shortcut: &Shortcut) -> Option<Shortcut> {
    (shortcut.mods == Modifiers::SHIFT).then(|| Shortcut::new(None, shortcut.key))
}

/// Why the app refuses a key.
const TWICE: &str = "This key already does something else in the app";
/// Why Windows refuses a key.
const TAKEN: &str = "Another program already uses this key: choose another one";

fn listen(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut().register(shortcut).map_err(|error| {
        eprintln!("cannot use the key {}: {error}", label(&shortcut));
        TAKEN.to_owned()
    })
}

/// Whether Windows would give this key to the app, which does not keep it yet.
fn try_out(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    listen(app, shortcut)?;
    forget(app, shortcut);
    Ok(())
}

fn forget(app: &AppHandle, shortcut: Shortcut) {
    if let Err(error) = app.global_shortcut().unregister(shortcut) {
        eprintln!("cannot stop using the key {}: {error}", label(&shortcut));
    }
}

/// The keys and what they start.
#[tauri::command]
pub fn get_keys(
    keys: tauri::State<'_, Arc<Keys>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Vec<KeyView> {
    keys.view(&store.keys())
}

/// Chooses the key of `action`; `None`: the usual one, an empty text: none.
#[tauri::command]
pub async fn set_key(
    app: AppHandle,
    action: Action,
    key: Option<String>,
    keys: tauri::State<'_, Arc<Keys>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Vec<KeyView>, String> {
    let (keys, store) = (Arc::clone(&keys), Arc::clone(&store));
    tauri::async_runtime::spawn_blocking(move || {
        keys.change(&app, &store, action, key)?;
        crate::screen::keys_changed(&app);
        // Whoever chooses this key wants it: its pictures are ready for the first press.
        if action == Action::Army && store.keys().get(action).is_some() {
            crate::army::keys_changed(&app);
        }
        Ok(keys.view(&store.keys()))
    })
    .await
    .map_err(|error| format!("the keys stopped: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound(action: Action, text: &str) -> Bound {
        Bound {
            action,
            shortcut: parse(action, text).expect("key"),
            refused: false,
            problem: None,
        }
    }

    #[test]
    fn each_key_starts_its_own_action() {
        let keys = Keys::default();
        keys.lock().push(bound(Action::Check, "ctrl+d"));
        keys.lock().push(bound(Action::Hideout, "f6"));

        let pressed = parse_free_hotkey("f6").expect("key");
        assert_eq!(keys.action(&pressed), Some(Action::Hideout));
        assert!(keys.refuse_twice(Action::Prices, &pressed).is_err());
        assert!(keys.refuse_twice(Action::Hideout, &pressed).is_ok());
        let other = parse_free_hotkey("f7").expect("key");
        assert_eq!(keys.action(&other), None);

        keys.lock().push(Bound {
            refused: true,
            ..bound(Action::Prices, "f7")
        });
        assert_eq!(keys.action(&other), None, "shown, never used");
        assert_eq!(keys.label(Action::Prices), None);
    }

    #[test]
    fn the_settings_keep_only_what_was_chosen() {
        let mut settings = KeySettings::default();
        assert_eq!(serde_json::to_string(&settings).expect("json"), "{}");

        settings.set(Action::Prices, Some("ctrl+shift+KeyP".to_owned()));
        let text = serde_json::to_string(&settings).expect("json");
        let read: KeySettings = serde_json::from_str(&text).expect("read");

        assert_eq!(read, settings);
        assert_eq!(read.get(Action::Prices), Some("ctrl+shift+KeyP"));
        assert_eq!(read.get(Action::Check), None);
    }

    #[test]
    fn the_key_without_its_shift_checks_an_item_while_a_card_is_shown() {
        let keys = Keys::default();
        keys.lock().push(bound(Action::Check, "shift+F5"));
        keys.lock().push(bound(Action::Hideout, "F5"));
        let alone = without_shift(&hotkey::parse("shift+F5").expect("key")).expect("Shift alone");
        assert_eq!(keys.action(&alone), Some(Action::Hideout));

        let again = |released| Again {
            shortcut: alone,
            since: Instant::now(),
            released,
        };
        *keys.again() = Some(again(false));
        assert_eq!(keys.action(&alone), None, "the first press, still held");
        *keys.again() = Some(again(true));
        assert_eq!(keys.action(&alone), Some(Action::Check));
        assert!(without_shift(&hotkey::parse("ctrl+shift+F5").expect("key")).is_none());
        assert!(without_shift(&alone).is_none());
    }

    #[test]
    fn every_action_has_its_own_key_from_the_start_and_can_lose_it() {
        let mut settings = KeySettings::default();
        let keys = Keys::default();
        for action in Action::ALL {
            let text = settings.wanted(action).expect("a usual key");
            let one = bound(action, &text);
            assert!(keys.refuse_twice(action, &one.shortcut).is_ok(), "{text}");
            keys.lock().push(one);
        }

        settings.set(Action::Hideout, Some(NO_KEY.to_owned()));
        let text = serde_json::to_string(&settings).expect("json");
        let read: KeySettings = serde_json::from_str(&text).expect("read");
        assert_eq!(read.wanted(Action::Hideout), None);
        settings.set(Action::Hideout, None);
        assert_eq!(
            settings.wanted(Action::Hideout),
            Some(Action::Hideout.usual())
        );
    }
}
