//! Commands of the text to paste in the search box of the game's stash.

use poe2_lang::{STASH_SEARCH_MAX, SearchedMod};

/// Mods one text may hold: more would never fit in the search box.
const MAX_MODS: usize = 40;
/// Longest text taken from the page.
const MAX_TEXT: usize = 400;
/// Lines offered while the player types.
const FOUND: usize = 12;

/// A mod chosen on the page.
#[derive(serde::Deserialize)]
pub struct Chosen {
    text: String,
    min: Option<u32>,
}

/// The text, and how much of the search box it takes.
#[derive(Debug, serde::Serialize)]
pub struct Written {
    text: String,
    length: usize,
    max: usize,
    /// Each chosen mod as the game writes it, wanted ones first; `None`: not in the text.
    lines: Vec<Option<String>>,
}

/// A mod line of the game.
#[derive(serde::Serialize)]
pub struct Found {
    shown: String,
    english: String,
}

fn searched(mods: Vec<Chosen>) -> Result<Vec<SearchedMod>, String> {
    if mods.len() > MAX_MODS || mods.iter().any(|one| one.text.len() > MAX_TEXT) {
        return Err("Too many mods for one search".to_owned());
    }
    Ok(mods
        .into_iter()
        .map(|Chosen { text, min }| SearchedMod { text, min })
        .collect())
}

/// The text that finds the items with these mods in a stash of the game in `language`.
#[tauri::command]
pub async fn write_stash_search(
    language: String,
    want: Vec<Chosen>,
    avoid: Vec<Chosen>,
    all: bool,
) -> Result<Written, String> {
    let found = poe2_lang::stash_search(&language, &searched(want)?, &searched(avoid)?, all)
        .ok_or_else(|| "The game is not made in this language".to_owned())?;
    Ok(Written {
        length: found.text.chars().count(),
        text: found.text,
        max: STASH_SEARCH_MAX,
        lines: found.lines,
    })
}

/// Mod lines of the game that contain these words.
#[tauri::command]
pub async fn find_game_mods(language: String, words: String) -> Result<Vec<Found>, String> {
    if words.len() > MAX_TEXT {
        return Err("Too many words".to_owned());
    }
    Ok(poe2_lang::find_mods(&language, &words, FOUND)
        .into_iter()
        .map(|one| Found {
            shown: one.shown,
            english: one.english,
        })
        .collect())
}
