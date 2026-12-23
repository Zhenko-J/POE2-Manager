//! Loot filters of the game.
//!
//! [`Filter::parse`] finds the rules of a filter; [`Filter::edited`] writes it back with some
//! rules changed. Only the lines of a changed look are written again: comments, order and
//! everything this crate does not know stay as they were. Neither disk nor network.

mod look;

use std::collections::{BTreeMap, HashMap};

pub use look::{Beam, COLOURS, Colour, Icon, Look, SHAPES, Sound};
use serde::{Deserialize, Serialize};

/// Words that start a rule.
const STARTS: [&str; 3] = ["Show", "Hide", "Minimal"];
/// Puts another filter there: it belongs to no rule.
const IMPORT: &str = "Import";

/// A filter and where its rules are.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// Lines, with their line ends.
    lines: Vec<String>,
    rules: Vec<Rule>,
}

/// One rule: what it matches, and how that looks on the ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Finds the same rule again, in a newer version of the filter too.
    pub key: String,
    /// Words its author wrote beside it; empty when there are none.
    pub note: String,
    /// Whether the items are hidden.
    pub hidden: bool,
    /// What an item must be: keyword, then the rest of the line.
    pub conditions: Vec<(String, String)>,
    /// How the items look.
    pub look: Look,
    start: usize,
    end: usize,
}

/// A change to one rule. An absent field changes nothing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Edit {
    /// Hide or show the items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// The new look, whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
}

impl Rule {
    /// First name of the `keyword` condition ("BaseType", "Class").
    #[must_use]
    pub fn first_name(&self, keyword: &str) -> Option<&str> {
        let (_, value) = self.conditions.iter().find(|(known, _)| known == keyword)?;
        let value = value.trim_start_matches(['=', '!', '<', '>', ' ']);
        match value.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => value.split_whitespace().next(),
        }
        .filter(|name| !name.is_empty())
    }
}

impl Filter {
    /// Finds the rules of `text`. What is not understood is kept, never an error.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
        let starts: Vec<usize> = (0..lines.len())
            .filter(|index| STARTS.contains(&split(&lines[*index]).0))
            .collect();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let rules = starts
            .iter()
            .enumerate()
            .map(|(place, start)| {
                let next = starts.get(place + 1).copied().unwrap_or(lines.len());
                let end = (*start..next)
                    .find(|index| split(&lines[*index]).0 == IMPORT)
                    .unwrap_or(next);
                let mut rule = read_rule(&lines, *start, end);
                let count = seen.entry(rule.key.clone()).or_default();
                *count += 1;
                if *count > 1 {
                    rule.key = format!("{} #{count}", rule.key);
                }
                rule
            })
            .collect();
        Self { lines, rules }
    }

    /// The rules, in the order the game tries them.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The filter with `edits` (by [`Rule::key`]) done; unknown keys are ignored.
    #[must_use]
    pub fn edited(&self, edits: &BTreeMap<String, Edit>) -> String {
        let mut text = String::new();
        let mut from = 0;
        for rule in &self.rules {
            let Some(edit) = edits.get(&rule.key) else {
                continue;
            };
            text.extend(self.lines[from..rule.start].iter().map(String::as_str));
            text.push_str(&self.edited_rule(rule, edit));
            from = rule.end;
        }
        text.extend(self.lines[from..].iter().map(String::as_str));
        text
    }

    fn edited_rule(&self, rule: &Rule, edit: &Edit) -> String {
        let header = &self.lines[rule.start];
        let mut lines = vec![match edit.hidden {
            Some(hidden) if hidden != rule.hidden => {
                let old = split(header).0;
                header.replacen(old, if hidden { "Hide" } else { "Show" }, 1)
            }
            _ => header.clone(),
        }];
        let body = &self.lines[rule.start + 1..rule.end];
        match &edit.look {
            None => lines.extend_from_slice(body),
            Some(look) => {
                let (gone, new) = look.changes(&rule.look);
                let mut content = 1;
                for line in body {
                    let keyword = split(line).0;
                    if gone.contains(&keyword) {
                        continue;
                    }
                    lines.push(line.clone());
                    if !keyword.is_empty() {
                        content = lines.len();
                    }
                }
                let end = if header.ends_with("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                // The last line of a file may have no end.
                if let Some(last) = lines.get_mut(content - 1)
                    && !last.ends_with('\n')
                {
                    last.push_str(end);
                }
                let written = new.into_iter().map(|one| format!("\t{one}{end}"));
                lines.splice(content..content, written);
            }
        }
        lines.concat()
    }
}

/// One rule as text, ready to put in a filter.
#[must_use]
pub fn write_rule(hidden: bool, conditions: &[String], look: Option<&Look>) -> String {
    let mut text = format!("{}\n", if hidden { "Hide" } else { "Show" });
    for line in conditions
        .iter()
        .cloned()
        .chain(look.map(Look::lines).unwrap_or_default())
    {
        text.push('\t');
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// `BaseType == "A" "B"`. A name the format cannot hold is left out; `None`: none is left.
#[must_use]
pub fn base_types<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let quoted: Vec<String> = names
        .into_iter()
        .filter(|name| !name.is_empty() && !name.contains(['"', '\n', '\r']))
        .map(|name| format!("\"{name}\""))
        .collect();
    (!quoted.is_empty()).then(|| format!("BaseType == {}", quoted.join(" ")))
}

fn read_rule(lines: &[String], start: usize, end: usize) -> Rule {
    let (keyword, _, note) = split(&lines[start]);
    let mut conditions = Vec::new();
    let mut look = Look::default();
    for line in &lines[start + 1..end] {
        let (keyword, value, _) = split(line);
        if look::is_look(keyword) {
            look.read(keyword, value);
        } else if !keyword.is_empty() {
            conditions.push((keyword.to_owned(), value.to_owned()));
        }
    }
    let key = if note.is_empty() {
        let all: Vec<String> = conditions
            .iter()
            .map(|(keyword, value)| format!("{keyword} {value}"))
            .collect();
        all.join("; ")
    } else {
        note.to_owned()
    };
    Rule {
        key,
        note: note.to_owned(),
        hidden: keyword == "Hide",
        conditions,
        look,
        start,
        end,
    }
}

/// Keyword, value and comment of a line. A `#` inside a quoted name starts no comment.
fn split(line: &str) -> (&str, &str, &str) {
    let mut quoted = false;
    let comment = line.char_indices().find_map(|(index, letter)| {
        quoted ^= letter == '"';
        (letter == '#' && !quoted).then_some(index)
    });
    let (content, comment) = match comment {
        Some(index) => (&line[..index], line[index + 1..].trim()),
        None => (line, ""),
    };
    let content = content.trim_start_matches('\u{feff}').trim();
    let (keyword, value) = content
        .split_once(char::is_whitespace)
        .unwrap_or((content, ""));
    (keyword, value.trim(), comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILTER: &str = "# My filter\r\n\r\nShow # $type->currency $tier->a !x\r\n\tClass == \"Stackable Currency\"\r\n\tBaseType == \"Divine Orb\" \"Orb #1\"\r\n\tSetFontSize 45\r\n\tSetTextColor 255 0 0\r\n\tPlayAlertSound 6 300 # loud\r\n\tContinue\r\n\r\n# Next part\r\n#Show # off\r\n#\tClass \"Belts\"\r\n\r\nHide\r\n\tRarity <= Magic\r\n\tDisableDropSound\r\n";

    fn edits(key: &str, edit: Edit) -> BTreeMap<String, Edit> {
        BTreeMap::from([(key.to_owned(), edit)])
    }

    #[test]
    fn only_the_lines_of_what_changed_are_written_again() {
        let kept = "\tPlayAlertSoundPositional 5 200\n\tMinimapIcon -1\n\tPlayEffect None\n\tCustomAlertSound drop.mp3 300\n";
        let import = "\nImport \"other.filter\" Optional\n";
        let text = format!("Show\n\tClass == \"Belts\"\n\tSetFontSize 40\n{kept}{import}");
        let filter = Filter::parse(&text);
        let [rule] = filter.rules() else {
            panic!("one rule: {:?}", filter.rules());
        };
        assert_eq!(rule.conditions.len(), 1, "the import is no condition");
        let with = |look: Look| {
            let look = Some(look);
            filter.edited(&edits(&rule.key, Edit { look, hidden: None }))
        };

        assert_eq!(with(rule.look.clone()), text);

        let larger = Look {
            font_size: Some(45),
            ..rule.look.clone()
        };
        assert_eq!(
            with(larger),
            format!("Show\n\tClass == \"Belts\"\n{kept}\tSetFontSize 45\n{import}")
        );
    }

    #[test]
    fn finds_the_rules_and_nothing_in_the_comments() {
        let filter = Filter::parse(FILTER);

        let [currency, gear] = filter.rules() else {
            panic!("two rules: {:?}", filter.rules());
        };
        assert_eq!(currency.note, "$type->currency $tier->a !x");
        assert_eq!(currency.first_name("BaseType"), Some("Divine Orb"));
        assert_eq!(currency.look.font_size, Some(45));
        assert_eq!(currency.look.text, Some(Colour([255, 0, 0, 255])));
        assert_eq!(
            currency.look.sound,
            Some(Sound::Game { id: 6, volume: 300 })
        );
        assert_eq!(
            (gear.key.as_str(), gear.hidden),
            ("Rarity <= Magic; DisableDropSound ", true)
        );
        assert_eq!(gear.first_name("BaseType"), None);
    }

    #[test]
    fn a_filter_nobody_changes_keeps_every_byte() {
        assert_eq!(Filter::parse(FILTER).edited(&BTreeMap::new()), FILTER);
        let cut = "Show\n\tSetFontSize 40";
        assert_eq!(Filter::parse(cut).edited(&BTreeMap::new()), cut);
    }

    #[test]
    fn a_new_look_replaces_the_old_one_and_touches_nothing_else() {
        let look = Look {
            font_size: Some(30),
            icon: Some(Icon {
                size: 1,
                colour: "Cyan".to_owned(),
                shape: "Star".to_owned(),
            }),
            ..Look::default()
        };
        let edit = Edit {
            hidden: None,
            look: Some(look.clone()),
        };
        let text = Filter::parse(FILTER).edited(&edits("$type->currency $tier->a !x", edit));

        let expected = FILTER.replace(
            "\tSetFontSize 45\r\n\tSetTextColor 255 0 0\r\n\tPlayAlertSound 6 300 # loud\r\n\tContinue\r\n",
            "\tContinue\r\n\tSetFontSize 30\r\n\tMinimapIcon 1 Cyan Star\r\n",
        );
        assert_eq!(text, expected);
        assert_eq!(Filter::parse(&text).rules()[0].look, look);
    }

    #[test]
    fn hiding_changes_one_word() {
        let edit = Edit {
            hidden: Some(false),
            look: None,
        };
        let text = Filter::parse(FILTER).edited(&edits("Rarity <= Magic; DisableDropSound ", edit));

        assert_eq!(text, FILTER.replace("\r\nHide\r\n", "\r\nShow\r\n"));
    }

    #[test]
    fn the_last_rule_may_end_without_a_line_end() {
        let edit = Edit {
            hidden: None,
            look: Some(Look {
                font_size: Some(20),
                ..Look::default()
            }),
        };
        let text = Filter::parse("Show\n\tClass Gems").edited(&edits("Class Gems", edit));

        assert_eq!(text, "Show\n\tClass Gems\n\tSetFontSize 20\n");
    }

    #[test]
    fn rules_with_the_same_words_stay_apart() {
        let filter = Filter::parse("Show # gems\n\tClass A\nShow # gems\n\tClass B\n");

        let keys: Vec<&str> = filter.rules().iter().map(|one| one.key.as_str()).collect();
        assert_eq!(keys, ["gems", "gems #2"]);
    }

    #[test]
    fn writes_a_rule_the_way_the_game_reads_it() {
        let names = base_types(["Divine Orb", "Bad \"name\""]).expect("one name");
        let look = Look {
            font_size: Some(45),
            ..Look::default()
        };

        assert_eq!(
            write_rule(false, &[names], Some(&look)),
            "Show\n\tBaseType == \"Divine Orb\"\n\tSetFontSize 45\n"
        );
        assert_eq!(base_types([""]), None);
    }
}
