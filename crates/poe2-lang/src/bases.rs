//! Base types of the game: their class, and a search by name while the player types.

use std::{collections::HashMap, sync::OnceLock};

use crate::{
    dictionary::{CLIENTS, Dictionary},
    display::from_english,
};

/// A base type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameBase {
    /// Name in the language asked.
    pub shown: String,
    /// Name in English.
    pub english: String,
}

/// English names and classes: every language lists the same bases.
fn classes() -> &'static HashMap<&'static str, &'static str> {
    static CLASSES: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let all: &'static Dictionary = CLIENTS[0].dictionary();
        all.bases
            .values()
            .flatten()
            .map(|base| (base.name.as_str(), base.class.as_str()))
            .filter(|(_, class)| !class.is_empty()) // left over from an older version
            .collect()
    })
}

/// Class of the base type with this exact English name; `None`: the game has no such base.
#[must_use]
pub fn base_class(english: &str) -> Option<&'static str> {
    classes().get(english).copied()
}

/// Base types that contain every word of `words`, in the language `code` or in English, the
/// shortest first.
#[must_use]
pub fn find_bases(code: &str, words: &str, limit: usize) -> Vec<GameBase> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let english: Vec<String> = classes().keys().map(|name| (*name).to_owned()).collect();
    let shown = from_english(code, &english);
    let fits = |name: &str| {
        let name = name.to_lowercase();
        words.iter().all(|word| name.contains(word))
    };
    let mut found: Vec<GameBase> = english
        .into_iter()
        .zip(shown)
        .map(|(english, shown)| GameBase {
            shown: shown.unwrap_or_else(|| english.clone()),
            english,
        })
        .filter(|base| fits(&base.shown) || fits(&base.english))
        .collect();
    found.sort_by(|a, b| {
        let length = |base: &GameBase| base.shown.chars().count();
        length(a)
            .cmp(&length(b))
            .then_with(|| a.english.cmp(&b.english))
    });
    found.truncate(limit);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_is_known_by_its_exact_name() {
        assert_eq!(base_class("Divine Orb"), Some("Stackable Currency"));
        assert_eq!(base_class("Heavy Belt"), Some("Belts"));
        assert_eq!(
            base_class("Uncut Skill Gem (Level 19)"),
            Some("Uncut Skill Gems")
        );
        assert_eq!(base_class("Divine Orbs"), None);
    }

    #[test]
    fn finds_a_base_in_the_language_of_the_player_or_in_english() {
        let first = |code: &str, words: &str| find_bases(code, words, 5).into_iter().next();

        let orb = first("fr", "orbe divin").expect("French");
        assert_eq!(orb.english, "Divine Orb");
        assert_eq!(first("fr", "divine orb").as_ref(), Some(&orb));
        assert_eq!(
            first("en", "divine orb").expect("English").shown,
            "Divine Orb"
        );
        assert!(first("fr", " ").is_none() && first("fr", "zzzz").is_none());
        assert_eq!(find_bases("en", "orb", 3).len(), 3);
    }
}
