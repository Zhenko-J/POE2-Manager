//! Items copied from the game in any of its languages, turned into the English text the rest
//! of the program reads.
//!
//! Only the game's own texts are used, paired by the game's own identifiers (ADR-0009): a
//! line that is not among them is kept as it is and reported, never guessed.

mod bases;
mod dictionary;
mod display;
mod panel;
mod search;
mod template;

pub use bases::{GameBase, base_class, find_bases};
pub use display::from_english;
pub use panel::{PanelReading, SeenLine, read_panel, stash_language};
pub use search::{GameMod, STASH_SEARCH_MAX, SearchedMod, StashSearch, find_mods, stash_search};

use std::borrow::Cow;

use dictionary::{Base, CLIENTS, Client, Dictionary, QUOTES, header_key};
use template::fold;

/// What the game writes behind a mod line, in English whatever its language.
const LINE_ORIGINS: [&str; 10] = [
    "implicit",
    "rune",
    "enchant",
    "crafted",
    "fractured",
    "desecrated",
    "augmented",
    "sanctified",
    "mutated",
    "scourge",
];
/// Block separator of the copied text.
const SEPARATOR: &str = "--------";

/// A copied item, in English.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    /// The text in English; the original one when it was already English, or in no known
    /// language.
    pub text: String,
    /// Language of the game it was copied from; `None` for English and unknown texts.
    pub language: Option<&'static str>,
    /// Lines that carry something about the item and could not be read.
    pub unread: Vec<String>,
    /// Bases that have the same name in this language, the one retained first. Empty when
    /// the name says it all.
    pub same_name: Vec<String>,
}

/// Codes of the languages items can be copied in, English included.
#[must_use]
pub fn item_languages() -> Vec<&'static str> {
    std::iter::once("en")
        .chain(CLIENTS.iter().map(|c| c.code))
        .collect()
}

/// Turns an item copied from the game into its English text.
///
/// # Example
///
/// ```
/// let item = poe2_lang::to_english(
///     "Classe d'objet: Bagues\nRareté: Rare\nBoucle funeste\nAnneau de rubis\n--------\nNiveau de l'objet: 79",
/// );
/// assert_eq!(item.language, Some("French"));
/// assert!(item.text.starts_with("Item Class: Rings\nRarity: Rare\n"));
/// ```
#[must_use]
pub fn to_english(text: &str) -> Reading {
    let text = without_warning(text.trim_start_matches('\u{feff}'));
    let text = text.as_ref();
    let Some(client) = language_of(text) else {
        return Reading {
            text: text.to_owned(),
            ..Reading::default()
        };
    };
    let mut reader = Reader {
        words: client.dictionary(),
        unread: Vec::new(),
        same_name: Vec::new(),
    };
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut sections = lines.split(|line| line.starts_with("-----"));
    let head = sections.next().unwrap_or_default();
    let body: Vec<Vec<String>> = sections.map(|section| reader.section(section)).collect();
    let mut english = vec![reader.head(head, required_level(&body))];
    english.extend(body);
    let text = english
        .iter()
        .map(|section| section.join("\n"))
        .collect::<Vec<_>>()
        .join(&format!("\n{SEPARATOR}\n"));
    Reading {
        text,
        language: Some(client.name),
        unread: reader.unread,
        same_name: reader.same_name,
    }
}

/// The text without the warning of an item the character cannot use, which the game writes
/// where the name is, in a section of its own. It is a sentence; a name never is.
fn without_warning(text: &str) -> Cow<'_, str> {
    let is_sentence = |line: &str| line.contains(". ") || line.contains(['\u{3002}', '\u{ff0e}']);
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let warning = lines
        .by_ref()
        .take_while(|(_, line)| !line.starts_with("-----"))
        .find(|(_, line)| label_and_value(line).is_none() && is_sentence(line))
        .map(|(at, _)| at);
    let Some(at) = warning else {
        return Cow::Borrowed(text);
    };
    let separator = text.lines().skip(at).position(|l| l.starts_with("-----"));
    let kept: Vec<&str> = text
        .lines()
        .enumerate()
        .filter(|(line, _)| *line != at && Some(*line) != separator.map(|after| at + after))
        .map(|(_, line)| line)
        .collect();
    Cow::Owned(kept.join("\n"))
}

/// Language of a copied item, from its first labels; `None` for English and unknown texts.
fn language_of(text: &str) -> Option<&'static Client> {
    let labels: Vec<String> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(3)
        .filter_map(|line| label_and_value(line).map(|(label, _)| fold(label)))
        .collect();
    CLIENTS.iter().find(|client| {
        let known = [fold(client.class_label), fold(client.rarity_label)];
        labels.iter().any(|label| known.contains(label))
    })
}

/// `Label: value`, with the colon of any language.
fn label_and_value(line: &str) -> Option<(&str, &str)> {
    line.split_once([':', '\u{ff1a}'])
        .map(|(label, value)| (label.trim(), value.trim()))
}

/// Level the item asks for, read in the translated text.
fn required_level(body: &[Vec<String>]) -> Option<u32> {
    body.iter().flatten().find_map(|line| {
        let level = line
            .strip_prefix("Requires: Level ")
            .or_else(|| line.strip_prefix("Level: "))?;
        let end = level
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(level.len());
        level[..end].parse().ok()
    })
}

struct Reader<'a> {
    words: &'a Dictionary,
    unread: Vec<String>,
    same_name: Vec<String>,
}

impl Reader<'_> {
    /// Class, rarity and names.
    fn head(&mut self, lines: &[&str], level: Option<u32>) -> Vec<String> {
        let (mut out, mut class, mut rarity) = (Vec::new(), String::new(), String::new());
        let mut names = Vec::new();
        for line in lines.iter().filter(|line| !line.is_empty()) {
            let labelled = label_and_value(line).and_then(|(label, value)| {
                Some((self.words.labels.get(&fold(label))?.as_str(), value))
            });
            match labelled {
                Some(("Item Class", value)) => {
                    class = self.known(&self.words.classes, value);
                    out.push(format!("Item Class: {class}"));
                }
                Some(("Rarity", value)) => {
                    rarity = self.known(&self.words.rarities, value);
                    out.push(format!("Rarity: {rarity}"));
                }
                _ => names.push(*line),
            }
        }
        // The base is the last name; what comes before is the name of the item itself.
        if let Some((base, own)) = names.split_last() {
            for name in own {
                out.push(self.known(&self.words.uniques, name));
            }
            let found = self.base(base, &class, level, rarity == "Magic");
            out.push(found.unwrap_or_else(|| {
                let unique = self.words.uniques.get(&fold(base));
                if unique.is_none() {
                    self.unread.push((*base).to_owned());
                }
                unique.cloned().unwrap_or_else(|| (*base).to_owned())
            }));
        }
        out
    }

    /// The English of `text`, or `text` itself.
    fn known(&self, map: &std::collections::HashMap<String, String>, text: &str) -> String {
        map.get(&fold(text))
            .cloned()
            .unwrap_or_else(|| text.to_owned())
    }

    fn base(&mut self, line: &str, class: &str, level: Option<u32>, magic: bool) -> Option<String> {
        let folded = fold(line);
        if let Some(bases) = self.words.bases.get(&folded) {
            return Some(self.choose(bases, class, level));
        }
        for wrapper in &self.words.name_wrappers {
            if let Some(bases) = wrapper
                .inside(&folded)
                .and_then(|n| self.words.bases.get(n))
            {
                return Some(wrapper.around(&self.choose(bases, class, level)));
            }
        }
        if !magic {
            return None;
        }
        // The name of a magic item is its affixes around its base: the longest base wins.
        let fits = |bases: &Vec<Base>| class.is_empty() || bases.iter().any(|b| b.class == class);
        let (_, bases) = self
            .words
            .bases
            .iter()
            .filter(|(name, bases)| folded.contains(name.as_str()) && fits(bases))
            .max_by_key(|(name, _)| (name.len(), *name))?;
        Some(self.choose(bases, class, level))
    }

    /// Several bases can share a name: those of the item's class, then the best one its level
    /// allows.
    fn choose(&mut self, bases: &[Base], class: &str, level: Option<u32>) -> String {
        let mut fits: Vec<&Base> = bases.iter().filter(|b| b.class == class).collect();
        if fits.is_empty() {
            fits = bases.iter().collect();
        }
        let level = level.unwrap_or(0);
        fits.sort_by_key(|b| (b.level > level, level.abs_diff(b.level)));
        let mut names: Vec<String> = Vec::new();
        for base in fits {
            if !names.contains(&base.name) {
                names.push(base.name.clone());
            }
        }
        let chosen = names[0].clone();
        if names.len() > 1 {
            self.same_name = names;
        }
        chosen
    }

    fn section(&mut self, lines: &[&str]) -> Vec<String> {
        let (mut out, mut missed, mut read) = (Vec::new(), Vec::new(), 0);
        let mut at = 0;
        while at < lines.len() {
            if let Some((used, english)) = self.mods(&lines[at..]) {
                out.extend(english);
                read += 1;
                at += used;
                continue;
            }
            let line = lines[at];
            at += 1;
            if line.is_empty() || line.starts_with('(') && line.ends_with(')') {
                out.push(line.to_owned()); // reminder text of the detailed copy
            } else if let Some(english) = self.line(line) {
                out.push(english);
                read += 1;
            } else {
                missed.push(line.to_owned());
                out.push(line.to_owned());
            }
        }
        // A block where nothing is known and no number shows is a story or a help text.
        let digits = |line: &String| line.contains(|c: char| c.is_ascii_digit());
        if read > 0 || missed.iter().any(digits) {
            self.unread.extend(missed);
        }
        out
    }

    /// The mod that starts at the first of `lines`: how many lines it takes, and its English.
    fn mods(&self, lines: &[&str]) -> Option<(usize, Vec<String>)> {
        let most = lines.len().min(self.words.tallest);
        (1..=most).rev().find_map(|count| {
            let (plain, ends): (Vec<_>, Vec<_>) =
                lines[..count].iter().map(|line| self.ending(line)).unzip();
            let english = template::translate(
                |skeleton| self.words.lines.get(skeleton).cloned(),
                &plain.join("\n"),
            )?;
            let ending = ends.last()?;
            Some((
                count,
                english
                    .lines()
                    .map(|line| format!("{line}{ending}"))
                    .collect(),
            ))
        })
    }

    /// A mod line without what the game adds behind it, and that ending in English:
    /// `(implicit)` is written the same in every language, "Unscalable Value" is not.
    fn ending<'t>(&self, line: &'t str) -> (&'t str, String) {
        let (mut plain, mut ending) = (line, String::new());
        let (foreign, english) = &self.words.fixed_value;
        if let Some(at) = plain.rfind('\u{2014}')
            && fold(&plain[at..]) == *foreign
        {
            plain = plain[..at].trim_end();
            ending = format!(" {english}");
        }
        while let Some(at) = plain.rfind('(')
            && let Some(word) = plain[at + 1..].strip_suffix(')')
            && LINE_ORIGINS.contains(&word)
        {
            ending = format!(" ({word}){ending}");
            plain = plain[..at].trim_end();
        }
        (plain, ending)
    }

    /// A line that is not a mod: header of an affix, state, property.
    fn line(&self, line: &str) -> Option<String> {
        if let Some(header) = line.strip_prefix('{').and_then(|l| l.strip_suffix('}')) {
            return self.affix_header(header);
        }
        if let Some(flag) = self.words.flags.get(&fold(line)) {
            return Some(flag.clone());
        }
        let Some((label, value)) = label_and_value(line) else {
            return self.words.labels.get(&fold(line)).cloned();
        };
        if !value.is_empty() && value.chars().all(|c| matches!(c, 'S' | 'J' | ' ' | '-')) {
            return Some(format!("Sockets: {value}"));
        }
        let folded = fold(label);
        let english = self.words.labels.get(&folded).or_else(|| {
            let (name, _) = folded.split_once('(')?; // quality of one kind of mods
            self.words.labels.get(name)
        })?;
        Some(match english.as_str() {
            "Requires" => format!("Requires: {}", self.requirements(value)?),
            "Requirements" => "Requirements:".to_owned(),
            "Grants Skill" => format!("Grants Skill: {}", self.skill(value)?),
            "Note" => format!("Note: {value}"),
            label => format!("{label}: {}", template::value(value)),
        })
    }

    /// `Level 12, 19 Str`, whatever the order of the words.
    fn requirements(&self, value: &str) -> Option<String> {
        let pieces: Option<Vec<String>> = value
            .split([',', '\u{ff0c}', '\u{3001}'])
            .map(|piece| {
                let number: String = piece.chars().filter(char::is_ascii_digit).collect();
                let word = fold(&piece.replace(|c: char| c.is_ascii_digit(), ""));
                let (word, note) = match word.split_once('(') {
                    Some((word, _)) => (word.to_owned(), " (augmented)"),
                    None => (word, ""),
                };
                let word = word.trim_matches(':');
                Some(match self.words.labels.get(word)?.as_str() {
                    "Level" => format!("Level {number}{note}"),
                    // Languages without a short form of their own.
                    "Strength" => format!("{number} Str{note}"),
                    "Dexterity" => format!("{number} Dex{note}"),
                    "Intelligence" => format!("{number} Int{note}"),
                    other => format!("{number} {other}{note}"),
                })
            })
            .collect();
        pieces.map(|pieces| pieces.join(", "))
    }

    /// `Level 11 Chaos Bolt`: the longest known skill name, and the number.
    fn skill(&self, value: &str) -> Option<String> {
        let folded = fold(value);
        let (_, skill) = self
            .words
            .skills
            .iter()
            .filter(|(name, _)| folded.contains(name.as_str()))
            .max_by_key(|(name, _)| (name.len(), *name))?;
        let level: String = value
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        Some(if level.is_empty() {
            skill.clone()
        } else {
            format!("Level {level} {skill}")
        })
    }

    /// ` Prefix Modifier "Robust" (Tier: 5) — Life `, without the tags.
    fn affix_header(&self, header: &str) -> Option<String> {
        let kind = header.split('\u{2014}').next()?.trim();
        let (kind, name) = match (kind.find(QUOTES_OUTSIDE), kind.rfind(QUOTES_OUTSIDE)) {
            (Some(open), Some(close)) if open < close => {
                let name = kind[open..close].trim_start_matches(QUOTES_OUTSIDE);
                let after = kind[close..].trim_start_matches(QUOTES_OUTSIDE);
                (format!("{} {after}", &kind[..open]), Some(name.trim()))
            }
            _ => (kind.to_owned(), None),
        };
        let (kind, tier) = match kind.rfind(['(', '\u{ff08}']) {
            Some(at) if kind[at..].contains(|c: char| c.is_ascii_digit()) => {
                (kind[..at].to_owned(), self.tier(&kind[at..]))
            }
            _ => (kind, None),
        };
        let kind = self.affix_kind(&header_key(&kind))?;
        let name = name.map(|name| {
            let names = if kind.contains("Prefix") {
                &self.words.prefixes
            } else {
                &self.words.suffixes
            };
            match names.get(&fold(name)).map(Vec::as_slice) {
                Some([only]) => format!(" \"{only}\""),
                // Shared by several affixes: the lines will tell, a wrong name would not.
                _ => format!(" \"{name}\""),
            }
        });
        Some(format!(
            "{{ {kind}{}{} }}",
            name.unwrap_or_default(),
            tier.unwrap_or_default()
        ))
    }

    fn affix_kind(&self, folded: &str) -> Option<String> {
        let wrapped = self.words.header_wrappers.iter().find_map(|wrapper| {
            let kind = self
                .words
                .headers
                .get(header_key(wrapper.inside(folded)?).as_str())?;
            Some(wrapper.around(kind))
        });
        wrapped.or_else(|| self.words.headers.get(folded).cloned())
    }

    /// ` (Tier: 3, Lvl: 40)`.
    fn tier(&self, text: &str) -> Option<String> {
        let pieces: Option<Vec<String>> = fold(text)
            .trim_matches(['(', ')'])
            .split(',')
            .map(|piece| {
                let number: String = piece.chars().filter(char::is_ascii_digit).collect();
                let word: String = piece
                    .chars()
                    .filter(|c| !c.is_ascii_digit() && !matches!(c, ':' | '.'))
                    .collect();
                let word = self.words.tiers.get(&word)?;
                Some(format!("{word}: {number}"))
            })
            .collect();
        Some(format!(" ({})", pieces?.join(", ")))
    }
}

/// [`QUOTES`] without the apostrophe, which French uses inside words.
const QUOTES_OUTSIDE: [char; 8] = {
    let mut outside = ['"'; 8];
    let mut at = 0;
    while at < outside.len() {
        outside[at] = QUOTES[at];
        at += 1;
    }
    outside
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dictionary_opens_and_names_its_own_labels() {
        for client in &CLIENTS {
            let words = client.dictionary();
            assert!(words.lines.len() > 5_000, "{}", client.name);
            for (label, english) in [
                (client.class_label, "Item Class"),
                (client.rarity_label, "Rarity"),
            ] {
                let found = words.labels.get(&fold(label)).map(String::as_str);
                assert_eq!(found, Some(english), "{} {label}", client.name);
            }
        }
    }

    #[test]
    fn labels_tell_the_languages_apart() {
        for client in &CLIENTS {
            let text = format!("{}: x\n{}: y", client.class_label, client.rarity_label);
            assert_eq!(language_of(&text).map(|c| c.name), Some(client.name));
        }
    }

    /// Every wording of the game, with numbers in it, is read back; a few foreign wordings
    /// stand for two English ones, which nothing in the text tells apart.
    #[test]
    fn every_mod_wording_is_read_back() {
        let numbers = |text: &str, signs: bool| {
            (0..10).fold(text.replace("\\n", "\n"), |text, i| {
                let n = 31 + i;
                text.replace(&format!("{{{i}+}}"), &format!("+{n}"))
                    .replace(
                        &format!("{{{i}-}}"),
                        &format!("{}{n}", if signs { "-" } else { "" }),
                    )
                    .replace(&format!("{{{i}}}"), &n.to_string())
            })
        };
        std::thread::scope(|scope| {
            for client in &CLIENTS {
                scope.spawn(move || {
                    let reader = Reader {
                        words: client.dictionary(),
                        unread: Vec::new(),
                        same_name: Vec::new(),
                    };
                    let (mut all, mut other, mut lost) = (0, 0, Vec::new());
                    for row in client
                        .source()
                        .lines()
                        .filter_map(|l| l.strip_prefix("M\t"))
                    {
                        let (foreign, english) = row.split_once('\t').expect("two texts");
                        let foreign = numbers(foreign, false);
                        let lines: Vec<&str> = foreign.lines().collect();
                        all += 1;
                        match reader.mods(&lines) {
                            Some((_, read)) if read.join("\n") == numbers(english, true) => {}
                            Some(_) => other += 1,
                            None => lost.push(foreign.clone()),
                        }
                    }
                    println!(
                        "{}: {all} wordings, {other} shared, {} lost",
                        client.name,
                        lost.len()
                    );
                    assert!(lost.len() * 200 < all, "{}: {:?}", client.name, &lost[..10]);
                    assert!(other * 20 < all, "{}: {other} of {all} shared", client.name);
                });
            }
        });
    }

    #[test]
    fn the_warning_of_an_item_one_cannot_use_is_not_its_name() {
        let ring =
            "Item Class: Rings\nRarity: Rare\nDoom Loop\nSapphire Ring\n--------\nItem Level: 45";
        let warned = ring.replace(
            "Rare\n",
            "Rare\nYou cannot use this item. Its stats will be ignored\n--------\n",
        );

        assert_eq!(to_english(&warned).text, ring);
        assert_eq!(to_english(ring).text, ring);
    }

    #[test]
    fn english_and_unknown_texts_are_left_alone() {
        for text in [
            "Item Class: Rings\nRarity: Rare\nDoom Loop\nRuby Ring",
            "hello",
            "",
        ] {
            let read = to_english(text);
            assert_eq!((read.text.as_str(), read.language), (text, None));
        }
    }
}
