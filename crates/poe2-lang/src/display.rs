//! The other way round: English texts of the game shown in the player's language.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::dictionary::{CLIENTS, Client, SIMPLIFIED};
use crate::template::{self, Template, fold};

/// Game texts of one language, filed under the folded English.
#[derive(Debug, Default)]
struct Display {
    names: HashMap<String, String>,
    labels: HashMap<String, String>,
    lines: HashMap<String, Vec<Template>>,
}

static DISPLAYS: [OnceLock<Display>; CLIENTS.len() + 1] =
    [const { OnceLock::new() }; CLIENTS.len() + 1];

fn display_of(code: &str) -> Option<&'static Display> {
    let all = || CLIENTS.iter().chain(std::iter::once(&SIMPLIFIED));
    let index = all().position(|client| client.code == code)?;
    let client = all().nth(index)?;
    Some(DISPLAYS[index].get_or_init(|| Display::read(client)))
}

/// `texts` in the language `code`, `None` for each one the game has no words for.
#[must_use]
pub fn from_english(code: &str, texts: &[String]) -> Vec<Option<String>> {
    let Some(display) = display_of(code) else {
        return vec![None; texts.len()];
    };
    texts.iter().map(|text| display.say(text)).collect()
}

impl Display {
    fn read(client: &Client) -> Self {
        let mut all = Self::default();
        for line in client.source().lines() {
            let mut fields = line.split('\t');
            let (Some(kind), Some(foreign), Some(english)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let map = match kind {
                "B" | "U" | "K" | "C" | "F" | "R" | "N" => &mut all.names,
                "L" => &mut all.labels,
                "M" => {
                    all.line(foreign, english);
                    continue;
                }
                _ => continue,
            };
            map.entry(fold(english))
                .or_insert_with(|| foreign.to_owned());
        }
        all
    }

    fn line(&mut self, foreign: &str, english: &str) {
        let mut file = |foreign: &str, english: &str| {
            let (key, template) = Template::new(english, foreign);
            self.lines.entry(key).or_default().push(template);
        };
        let (many, english_many): (Vec<_>, Vec<_>) = (
            foreign.split("\\n").collect(),
            english.split("\\n").collect(),
        );
        // PoB2 gives the lines of a mod one by one.
        if many.len() == english_many.len() {
            for (one, other) in many.iter().zip(&english_many) {
                file(one, other);
            }
        }
    }

    fn say(&self, text: &str) -> Option<String> {
        let (plain, origin) = match text.rsplit_once(" (") {
            Some((plain, word)) if word.ends_with(')') && word.len() < 14 => {
                (plain, &text[plain.len()..])
            }
            _ => (text, ""),
        };
        if let Some(name) = self.names.get(&fold(text)) {
            return Some(name.clone());
        }
        for (part, end) in [(text, ""), (plain, origin)] {
            let found = template::translate(|skeleton| self.lines.get(skeleton).cloned(), part);
            if let Some(line) = found {
                return Some(format!("{line}{end}"));
            }
        }
        let (label, value) = text.split_once(": ")?;
        let label = self.labels.get(&fold(label))?;
        let shown = self.say(value);
        Some(format!("{label}: {}", shown.as_deref().unwrap_or(value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(code: &str, text: &str) -> Option<String> {
        from_english(code, &[text.to_owned()]).remove(0)
    }

    #[test]
    fn game_texts_are_shown_in_the_players_language() {
        for (code, text, shown) in [
            ("fr", "+64 to maximum Life", "+64 de Vie maximale"),
            ("fr", "Ruby Ring", "Bague de rubis"),
            ("fr", "Armour: 1,254", "Armure: 1,254"),
            ("ja", "+12% to Fire Resistance (rune)", "火耐性 +12% (rune)"),
            ("de", "Witch", "Hexe"),
        ] {
            assert_eq!(say(code, text).as_deref(), Some(shown));
        }
        assert!(say("zh-Hans", "+64 to maximum Life").is_some());
        assert_eq!(say("fr", "My own title"), None);
        assert_eq!(say("ar", "Ruby Ring"), None, "not a language of the game");
    }

    #[test]
    fn what_is_shown_is_read_back_the_same() {
        for client in &CLIENTS {
            let text = "17% increased maximum Energy Shield";
            let shown = say(client.code, text).expect(client.code);
            let item = format!(
                "{}: x\n{}: y\nz\n--------\n{shown}",
                client.class_label, client.rarity_label
            );
            let read = crate::to_english(&item).text;
            assert!(read.ends_with(text), "{}: {shown} / {read}", client.code);
        }
    }
}
