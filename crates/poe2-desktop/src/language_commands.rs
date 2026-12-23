//! Commands of the interface language, shared by the main window and the overlay.

use std::sync::Arc;

use tauri::Emitter as _;

use crate::{SETUP_WAIT, Shared, slot::Slot};

/// Texts one request may ask: a screen shows far fewer.
const MAX_TEXTS: usize = 2_000;
/// Event the windows reload on.
const CHANGED: &str = "language-changed";

fn shared(slot: &Slot<Arc<Shared>>) -> Result<Arc<Shared>, String> {
    slot.wait(SETUP_WAIT)
        .ok_or_else(|| "The app is still starting: try again in a few seconds".to_owned())
}

/// The language the player chose; `None`: the one of Windows.
#[tauri::command]
pub async fn get_language(
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<Option<String>, String> {
    Ok(shared(slot.inner())?.settings.language())
}

/// Remembers the language and tells every window.
#[tauri::command]
pub async fn set_language(
    app: tauri::AppHandle,
    language: Option<String>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<(), String> {
    let known =
        |code: &str| code.len() <= 7 && code.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    if language.as_deref().is_some_and(|code| !known(code)) {
        return Err("unknown language".to_owned());
    }
    shared(slot.inner())?
        .settings
        .set_language(language)
        .map_err(|error| format!("{error:#}"))?;
    app.emit(CHANGED, ()).map_err(|error| error.to_string())
}

/// Texts of the game (mods, items, passives) in `language`; `None` where it has no words.
#[tauri::command]
pub async fn translate_game_texts(
    language: String,
    texts: Vec<String>,
) -> Result<Vec<Option<String>>, String> {
    if texts.len() > MAX_TEXTS {
        return Err("Too many texts".to_owned());
    }
    Ok(poe2_lang::from_english(&language, &texts))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    /// The places of a text: `{0}` and `{0#}` are the same one.
    fn places(text: &str) -> BTreeSet<char> {
        text.match_indices('{')
            .filter_map(|(at, _)| text[at + 1..].chars().next())
            .collect()
    }

    #[test]
    fn every_language_has_every_text_of_the_interface() {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let read = |path: &str| fs::read_to_string(ui.join(path)).expect("interface file");
        let list = read("languages/texts.txt");
        let texts: BTreeSet<&str> = list.lines().filter(|line| !line.is_empty()).collect();

        // The languages offered in Settings, one array per line.
        let module = read("main/language.js");
        let codes: Vec<&str> = module
            .lines()
            .filter_map(|line| line.strip_prefix("  [\"")?.split('"').next())
            .filter(|code| *code != "en")
            .collect();
        assert_eq!(codes.len(), 12, "{codes:?}");

        for code in codes {
            let file = read(&format!("languages/{code}.js"));
            let json = file
                .trim()
                .strip_prefix("export default ")
                .and_then(|rest| rest.strip_suffix(';'))
                .expect("one JSON object");
            let said: BTreeMap<String, String> = serde_json::from_str(json).expect("valid JSON");
            let known: BTreeSet<&str> = said.keys().map(String::as_str).collect();
            assert_eq!(known, texts, "{code}");
            for (english, text) in &said {
                assert!(!text.trim().is_empty(), "{code}: {english}");
                assert_eq!(places(english), places(text), "{code}: {english}");
            }
        }
    }
}
