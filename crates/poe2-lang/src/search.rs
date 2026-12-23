//! A text for the search box of the game's own stash: short pieces of mod lines, in the
//! language of the player's game, that match these mods and as little else as possible.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::dictionary::{CLIENTS, Client};
use crate::display::from_english;

/// Characters the search box takes. Players' guides disagree: 50 in the older ones, 250 in
/// those of 2026.
pub const STASH_SEARCH_MAX: usize = 250;
/// Shortest piece: below it, texts this module does not know (flavour texts) match too.
const SHORTEST: usize = 7;
/// The same in a language written without spaces, where a character says more.
const SHORTEST_UNSPACED: usize = 3;
/// Characters with a meaning in the search box: never part of a piece.
const SPECIAL: &str = "#\"\\.*+?()[]{}|^$!";

/// A mod to look for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchedMod {
    /// The mod in English, with any numbers.
    pub text: String,
    /// Smallest first number; `None`: any.
    pub min: Option<u32>,
}

/// The text to paste in the search box.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StashSearch {
    /// The text; empty when there is nothing to look for.
    pub text: String,
    /// The searched mods then the avoided ones, as the game writes them, `#` for the numbers;
    /// `None` for one the game does not know, left out of the text.
    pub lines: Vec<Option<String>>,
}

/// A mod line of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameMod {
    /// In the language asked, `#` for the numbers.
    pub shown: String,
    /// In English, `1` for the numbers: what [`SearchedMod::text`] takes.
    pub english: String,
}

/// Texts of one language.
struct Pool {
    mods: Vec<GameMod>,
    /// Mods, names and labels in lower case: the search box ignores the case.
    lower: Vec<String>,
    known: HashSet<String>,
    /// Pieces already found: the player changes one mod at a time.
    pieces: Mutex<HashMap<String, Option<(String, bool)>>>,
}

static POOLS: [OnceLock<Pool>; CLIENTS.len() + 1] = [const { OnceLock::new() }; CLIENTS.len() + 1];

fn pool_of(code: &str) -> Option<&'static Pool> {
    if code == "en" {
        // Every dictionary holds the English side.
        return Some(POOLS[CLIENTS.len()].get_or_init(|| Pool::read(&CLIENTS[0], true)));
    }
    let index = CLIENTS.iter().position(|client| client.code == code)?;
    Some(POOLS[index].get_or_init(|| Pool::read(&CLIENTS[index], false)))
}

/// `text` with `number` in place of each number or place of a number, its sign included.
fn with_numbers(text: &str, number: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut at) = (String::new(), 0);
    while at < chars.len() {
        let signed = matches!(chars[at], '+' | '-')
            && (at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '}'));
        let start = at + usize::from(signed);
        let end = match chars.get(start) {
            Some('{') => chars[start..]
                .iter()
                .position(|c| *c == '}')
                .map(|length| start + length + 1),
            Some(c) if c.is_ascii_digit() => {
                let mut end = start;
                while chars.get(end).is_some_and(char::is_ascii_digit)
                    || matches!(chars.get(end), Some('.' | ','))
                        && chars.get(end + 1).is_some_and(char::is_ascii_digit)
                {
                    end += 1;
                }
                Some(end)
            }
            _ => None,
        };
        if let Some(end) = end {
            out.push_str(number);
            at = end;
        } else {
            out.push(chars[at]);
            at += 1;
        }
    }
    out
}

impl Pool {
    fn read(client: &Client, english_side: bool) -> Self {
        let (mut mods, mut lower, mut known) = (Vec::new(), Vec::new(), HashSet::new());
        for line in client.source().lines() {
            let mut fields = line.split('\t');
            let (Some(kind), Some(foreign), Some(english)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let side = if english_side { english } else { foreign };
            if kind != "M" {
                lower.push(side.to_lowercase());
                continue;
            }
            let (many, others): (Vec<&str>, Vec<&str>) =
                (side.split("\\n").collect(), english.split("\\n").collect());
            for (index, one) in many.iter().enumerate() {
                let shown = with_numbers(one, "#");
                let key = shown.to_lowercase();
                if !known.insert(key.clone()) {
                    continue;
                }
                lower.push(key);
                if many.len() == others.len() {
                    mods.push(GameMod {
                        shown,
                        english: with_numbers(others[index], "1"),
                    });
                }
            }
        }
        Self {
            mods,
            lower,
            known,
            pieces: Mutex::default(),
        }
    }

    /// Texts that contain `piece`, counted up to `limit` + 1.
    fn count(&self, piece: &str, limit: usize) -> usize {
        self.lower
            .iter()
            .filter(|line| line.contains(piece))
            .take(limit.saturating_add(1))
            .count()
    }

    /// [`Pool::find_piece`], once per line.
    fn piece(&self, line: &str) -> Option<(String, bool)> {
        let pieces = || self.pieces.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = pieces().get(line) {
            return found.clone();
        }
        let found = self.find_piece(line);
        pieces().insert(line.to_owned(), found.clone());
        found
    }

    /// The shortest piece of `line` that matches no more texts than its longest one does,
    /// and whether it comes after the first number. It starts with a word, so that it can
    /// be read, unless the language has no spaces.
    fn find_piece(&self, line: &str) -> Option<(String, bool)> {
        let first_number = line.find('#').unwrap_or(0);
        let mut at = 0;
        let mut best: Option<(usize, &str, bool)> = None;
        for part in line.split(|c| SPECIAL.contains(c)) {
            let (whole, after) = (part.trim(), at >= first_number);
            at += part.len() + 1;
            if whole.is_empty() {
                continue;
            }
            let count = self.count(&whole.to_lowercase(), usize::MAX);
            if best.is_none_or(|(least, _, _)| count < least) {
                best = Some((count, whole, after));
            }
        }
        let (count, whole, after) = best?;
        let starts: Vec<usize> = whole
            .char_indices()
            .map(|(at, _)| at)
            .chain([whole.len()])
            .collect();
        let length = starts.len() - 1;
        let spaced = whole.contains(' ');
        let shortest = if spaced { SHORTEST } else { SHORTEST_UNSPACED };
        for size in shortest.min(length)..length {
            for from in 0..=length - size {
                if spaced && from > 0 && !whole[..starts[from]].ends_with(' ') {
                    continue;
                }
                let piece = &whole[starts[from]..starts[from + size]];
                // A space at an end is easy to lose when the text is copied.
                if piece.trim().len() == piece.len()
                    && self.count(&piece.to_lowercase(), count) <= count
                {
                    return Some((piece.to_owned(), after));
                }
            }
        }
        Some((whole.to_owned(), after))
    }
}

/// Pattern of the whole numbers from `min` up.
fn at_least(min: u32) -> String {
    fn from(digits: &[u8]) -> Vec<String> {
        let any = r"\d".repeat(digits.len() - 1);
        let class = |low: u8| match low {
            b'0' => r"\d".to_owned(),
            b'9' => "9".to_owned(),
            low => format!("[{}-9]", char::from(low)),
        };
        if digits[1..].iter().all(|digit| *digit == b'0') {
            return vec![class(digits[0]) + &any];
        }
        let mut all: Vec<String> = from(&digits[1..])
            .into_iter()
            .map(|rest| format!("{}{rest}", char::from(digits[0])))
            .collect();
        if digits[0] < b'9' {
            all.push(class(digits[0] + 1) + &any);
        }
        all
    }
    let digits = min.to_string();
    let mut all = from(digits.as_bytes());
    all.push(r"\d".repeat(digits.len() + 1));
    format!("({})", all.join("|"))
}

/// The text that finds, in a game in the language `code`, the items with `all` the `want`ed
/// mods (or any of them), and none of the `avoid`ed ones. `None`: not a language of the game.
#[must_use]
pub fn stash_search(
    code: &str,
    want: &[SearchedMod],
    avoid: &[SearchedMod],
    all: bool,
) -> Option<StashSearch> {
    let pool = pool_of(code)?;
    let mut lines = Vec::new();
    let mut patterns = |mods: &[SearchedMod]| {
        let mut found: Vec<String> = Vec::new();
        for one in mods {
            let text = one.text.lines().next().unwrap_or_default().to_owned();
            let said = if code == "en" {
                Some(text)
            } else {
                from_english(code, &[text]).remove(0)
            };
            let line = said
                .map(|line| with_numbers(&line, "#"))
                .filter(|line| pool.known.contains(&line.to_lowercase()));
            if let Some((piece, after)) = line.as_deref().and_then(|line| pool.piece(line)) {
                let pattern = match one.min.filter(|min| *min > 0) {
                    None => piece,
                    Some(min) if after => format!("{}.*{piece}", at_least(min)),
                    Some(min) => format!("{piece}.*{}", at_least(min)),
                };
                if !found.contains(&pattern) {
                    found.push(pattern);
                }
            }
            lines.push(line);
        }
        found
    };
    let (want, avoid) = (patterns(want), patterns(avoid));
    let mut terms: Vec<String> = Vec::new();
    if all {
        terms.extend(want.iter().map(|one| format!("\"{one}\"")));
    } else if !want.is_empty() {
        terms.push(format!("\"{}\"", want.join("|")));
    }
    if !avoid.is_empty() {
        terms.push(format!("\"!{}\"", avoid.join("|")));
    }
    Some(StashSearch {
        text: terms.join(" "),
        lines,
    })
}

/// The mod lines that contain every word of `words`, the shortest first.
#[must_use]
pub fn find_mods(code: &str, words: &str, limit: usize) -> Vec<GameMod> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let Some(pool) = pool_of(code).filter(|_| !words.is_empty()) else {
        return Vec::new();
    };
    let mut found: Vec<&GameMod> = pool
        .mods
        .iter()
        .filter(|one| {
            let line = one.shown.to_lowercase();
            words.iter().all(|word| line.contains(word))
        })
        .collect();
    found.sort_by_key(|one| one.shown.chars().count());
    found.into_iter().take(limit).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(text: &str, min: Option<u32>) -> SearchedMod {
        SearchedMod {
            text: text.to_owned(),
            min,
        }
    }

    /// Enough of the pattern language to read what [`at_least`] writes.
    fn fits(pattern: &str, number: &str) -> bool {
        pattern.trim_matches(['(', ')']).split('|').any(|one| {
            let (mut rest, mut digits) = (one, number.chars());
            while !rest.is_empty() {
                let Some(digit) = digits.next() else {
                    return false;
                };
                let (low, length) = match rest.as_bytes() {
                    [b'\\', b'd', ..] => ('0', 2),
                    [b'[', low, ..] => (char::from(*low), 5),
                    [exact, ..] if char::from(*exact) == digit => (digit, 1),
                    _ => return false,
                };
                if digit < low {
                    return false;
                }
                rest = &rest[length..];
            }
            digits.next().is_none()
        })
    }

    #[test]
    fn a_minimum_takes_every_number_from_it_and_none_below() {
        for min in [1, 5, 9, 10, 45, 50, 99, 100, 105, 128, 999] {
            let pattern = at_least(min);
            for number in 0..min * 10 {
                let fits = fits(&pattern, &number.to_string());
                assert_eq!(fits, number >= min, "{min} {number} {pattern}");
            }
        }
        assert_eq!(at_least(45), r"(4[5-9]|[5-9]\d|\d\d\d)");
        assert_eq!(at_least(50), r"([5-9]\d|\d\d\d)");
    }

    #[test]
    fn a_piece_matches_no_more_lines_than_the_words_around_it() {
        for code in ["en", "fr", "ja", "ru", "th"] {
            let pool = pool_of(code).expect("language of the game");
            let text = "+30% to Fire Resistance";
            let search = stash_search(code, &[wanted(text, None)], &[], true).expect("search");
            let line = search.lines[0].clone().expect("known line").to_lowercase();
            let piece = search.text.trim_matches('"').to_lowercase();
            assert!(line.contains(&piece), "{code}: {piece} in {line}");
            let least = line
                .split(|c| SPECIAL.contains(c))
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(|part| pool.count(part, usize::MAX))
                .min();
            assert_eq!(
                Some(pool.count(&piece, usize::MAX)),
                least,
                "{code}: {piece}"
            );
        }
    }

    #[test]
    fn wanted_and_avoided_mods_are_joined_the_way_the_search_box_reads_them() {
        let want = [
            wanted("+64 to maximum Life", Some(80)),
            wanted("+30% to Fire Resistance", None),
        ];
        let avoid = [wanted("12% increased Light Radius", None)];
        let all = stash_search("en", &want, &avoid, true)
            .expect("search")
            .text;
        assert_eq!(all.matches('"').count(), 6, "{all}");
        assert!(all.starts_with(r#""([8-9]\d|\d\d\d).*"#), "{all}");
        assert!(all.contains(" \"!"), "{all}");
        let any = stash_search("en", &want, &[], false).expect("search").text;
        assert_eq!(any.matches('"').count(), 2, "{any}");
        assert!(any.chars().count() < STASH_SEARCH_MAX);
    }

    #[test]
    fn unknown_mods_and_languages_are_said() {
        let found = stash_search("fr", &[wanted("Not a mod", None)], &[], true).expect("search");
        assert_eq!((found.text.as_str(), found.lines), ("", vec![None]));
        assert!(stash_search("ar", &[], &[], true).is_none());
        assert!(find_mods("fr", "  ", 5).is_empty());
    }

    #[test]
    fn a_mod_is_found_by_its_words_and_can_be_searched() {
        for (code, words) in [("en", "maximum life"), ("fr", "vie maximale")] {
            let found = find_mods(code, words, 8);
            assert_eq!(found.len(), 8, "{code}");
            let life = |one: &GameMod| one.english == "1 to maximum Life";
            assert!(found.iter().any(life), "{found:?}");
            let picked: Vec<SearchedMod> =
                found.iter().map(|one| wanted(&one.english, None)).collect();
            let search = stash_search(code, &picked, &[], false).expect("search");
            let read = search.lines.iter().flatten().count();
            assert!(read >= 6, "{search:?}");
        }
    }
}
