//! An item's panel read in a picture of the game, turned into the text the game would have copied
//! (ADR-0022).
//!
//! What a text recogniser says is never taken as it is: a line counts only when it is one of the
//! game's own texts, but for a letter or two, and its numbers only when two readings of the same
//! line agree. The rest is reported as not read: a wrong mod is worse than a missing one.

use std::{
    cmp::Reverse,
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
};

use crate::{
    SEPARATOR,
    dictionary::{Base, CLIENTS, Client},
    template::{self, Number, Template, fold},
};

/// One line of the panel, from top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenLine {
    /// The same line, read several times in different ways. None: a line is there, and nothing of
    /// it could be read.
    pub readings: Vec<String>,
    /// Where it stands, counted in lines of the panel: 1 further is the next line of a block.
    pub top: f32,
}

/// What a panel says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelReading {
    /// The item as the game copies it, in English, without the lines of `unread`.
    pub text: String,
    /// Its base type.
    pub base: String,
    /// Its class: `Rings`...
    pub class: String,
    /// Mods read.
    pub mods: usize,
    /// Lines that may be mods and are none of the game's texts, or whose numbers are not sure.
    pub unread: Vec<String>,
}

/// Title of the player's own stash in the game, in each of its languages.
const STASH: [(&str, &str); 12] = [
    ("en", "Stash"),
    ("fr", "Réserve"),
    ("de", "Truhe"),
    ("es", "Alijo"),
    ("pt-BR", "Baú"),
    ("tr", "Depo"),
    ("ru", "Тайник"),
    ("ja", "スタッシュ"),
    ("ko", "보관함"),
    ("zh-Hans", "仓库"),
    ("zh-Hant", "倉庫"),
    ("th", "คลังเก็บของ"),
];

/// The language of a game whose stash has this title, as a recogniser saw it. `None`: this is not
/// the stash of the player. The stash of a guild and the shop of a merchant have longer titles.
#[must_use]
pub fn stash_language(title: &str) -> Option<&'static str> {
    let title = plain(title.trim());
    let is_it = |name: &str| {
        let name = plain(name);
        let most = usize::from(name.len() > 4);
        distance(&title, &name, most).is_some()
    };
    STASH
        .iter()
        .find(|(_, name)| is_it(name))
        .map(|(code, _)| *code)
}

/// Two readings must agree on the numbers of a line.
const AGREED: usize = 2;
/// Lines the longest mods are cut into.
const TALLEST: usize = 3;
/// Between two blocks of the panel, in lines. Measured on 24 real panels: 0.86 to 1.18 between two lines
/// of a block, 1.24 to 1.5 between two blocks.
const BLOCK: f32 = 1.21;

/// A text of the game as a recogniser can see it: without case, spaces, accents and small signs.
fn plain(text: &str) -> Vec<char> {
    fold(text).chars().filter_map(plain_letter).collect()
}

fn plain_letter(c: char) -> Option<char> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ı' | 'l' | '|' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ş' => 's',
        'ğ' => 'g',
        '\'' | '"' | ',' | '.' | ':' | ';' | '«' | '»' | '`' | '-' | '\u{307}' => return None,
        other => other,
    })
}

/// The lines each base has of its own, without their numbers (`tools/languages/build_implicits.py`).
static IMPLICITS: LazyLock<HashMap<&str, Vec<String>>> = LazyLock::new(|| {
    let mut all: HashMap<&str, Vec<String>> = HashMap::new();
    for line in include_str!("../data/implicits.tsv").lines() {
        let mut fields = line.split('\t');
        let base = all.entry(fields.next().unwrap_or_default()).or_default();
        for text in fields {
            let skeleton = template::read_line(&lowest(text)).0;
            if !base.contains(&skeleton) {
                base.push(skeleton);
            }
        }
    }
    all
});

fn implicits_of(base: &str) -> Vec<String> {
    IMPLICITS.get(base).cloned().unwrap_or_default()
}

/// `+(20-30)% to Fire Resistance` as an item can have it: `+20% to Fire Resistance`.
fn lowest(text: &str) -> String {
    let (mut all, mut rest) = (String::new(), text);
    while let Some((before, (inside, after))) = rest
        .split_once('(')
        .and_then(|(before, after)| Some((before, after.split_once(')')?)))
    {
        let is_range = inside
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'));
        let least = inside.split('-').find(|number| !number.is_empty());
        all.push_str(before);
        match least.filter(|_| is_range) {
            Some(least) => all.push_str(least),
            None => all.push_str(&format!("({inside})")),
        }
        rest = after;
    }
    all + rest
}

/// How many letters differ, or `None` above `most`.
fn distance(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        let mut least = row[0];
        for (j, y) in b.iter().enumerate() {
            let changed = before + usize::from(x != y);
            before = row[j + 1];
            row[j + 1] = changed.min(before + 1).min(row[j] + 1);
            least = least.min(row[j + 1]);
        }
        if least > most {
            return None;
        }
    }
    row.last().copied().filter(|d| *d <= most)
}

/// Letters that may differ in a text of this length.
fn allowed(length: usize) -> usize {
    match length {
        0..=5 => 0,
        6..=11 => 1,
        12..=23 => 2,
        _ => 3,
    }
}

/// Texts to compare with, each with what it stands for.
struct Known<T> {
    entries: Vec<(Vec<char>, T)>,
    exact: HashMap<Vec<char>, Vec<usize>>,
}

impl<T> Known<T> {
    fn new(all: impl Iterator<Item = (Vec<char>, T)>) -> Self {
        let entries: Vec<_> = all.filter(|(text, _)| !text.is_empty()).collect();
        let mut exact: HashMap<_, Vec<usize>> = HashMap::new();
        for (at, (text, _)) in entries.iter().enumerate() {
            exact.entry(text.clone()).or_default().push(at);
        }
        Self { entries, exact }
    }

    /// The text `seen` is, and what it stands for. Nothing when another text is nearly as close.
    fn closest(&self, seen: &[char]) -> Option<(&[char], Vec<&T>)> {
        let of = |text: &[char]| {
            let (text, places) = self.exact.get_key_value(text)?;
            let values = places.iter().map(|at| &self.entries[*at].1).collect();
            Some((text.as_slice(), values))
        };
        if let Some(found) = of(seen) {
            return Some(found);
        }
        let most = allowed(seen.len());
        if most == 0 {
            return None;
        }
        let near: Vec<(usize, &[char])> = self
            .exact
            .keys()
            .filter_map(|known| Some((distance(seen, known, most + 1)?, known.as_slice())))
            .collect();
        let (least, best) = near.iter().min().copied()?;
        let is_doubtful = near
            .iter()
            .any(|(d, known)| *known != best && *d <= least + 1);
        if least > most || is_doubtful {
            return None;
        }
        of(best)
    }
}

/// The texts of one language that a panel can show.
struct Words {
    mods: Known<Template>,
    bases: Known<Base>,
    uniques: Known<String>,
    /// Properties, needs and states, in English.
    labels: Known<String>,
    /// `Superior {0}`: what comes before and after the name, and its English.
    wrappers: Vec<(Vec<char>, Vec<char>, String)>,
}

/// The words of a language, read once and kept for as long as the program runs.
fn words_of(code: &str) -> Option<&'static Words> {
    static ALL: Mutex<Vec<(String, &'static Words)>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, words)) = all.iter().find(|(known, _)| known == code) {
        return Some(words);
    }
    let in_english = code == "en";
    let mut clients = CLIENTS.iter();
    let client = clients.find(|client| client.code == code || in_english)?;
    let words: &'static Words = Box::leak(Box::new(Words::new(client, in_english)));
    all.push((code.to_owned(), words));
    Some(words)
}

impl Words {
    /// The words of `client`, or the English ones they are paired with.
    fn new(client: &Client, in_english: bool) -> Self {
        let source = client.source();
        let rows = || {
            source.lines().filter_map(|line| {
                let mut fields = line.split('\t');
                let (kind, foreign, english) = (fields.next()?, fields.next()?, fields.next()?);
                let shown = if in_english { english } else { foreign };
                Some((kind, shown, english, fields))
            })
        };
        let named = |wanted: &'static [&'static str]| {
            rows()
                .filter(move |(kind, ..)| wanted.contains(kind))
                .map(|(_, shown, english, _)| (plain(shown), english.to_owned()))
        };
        let mods = rows()
            .filter(|(kind, ..)| *kind == "M")
            .map(|(_, shown, english, _)| {
                // What another language shows with the other sign is as it is in English.
                let own = shown.replace("-}", "}");
                let (shown, english) = if in_english {
                    (own.as_str(), own.as_str())
                } else {
                    (shown, english)
                };
                let (key, template) =
                    Template::new(&shown.replace("\\n", "\n"), &english.replace("\\n", "\n"));
                (key.chars().filter_map(plain_letter).collect(), template)
            });
        // `Ring`, a base of its own, is what every ring says below its name.
        let is_class = |name: &str, class: Option<&&str>| {
            class.and_then(|class| class.strip_prefix(name)) == Some("s") && !name.contains(' ')
        };
        let bases = rows()
            .filter(|(kind, _, english, fields)| {
                *kind == "B" && !is_class(english, fields.clone().next().as_ref())
            })
            .map(|(_, shown, english, mut fields)| {
                let base = Base {
                    name: english.to_owned(),
                    class: fields.next().unwrap_or_default().to_owned(),
                    level: fields.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                };
                (plain(shown), base)
            });
        let wrappers = named(&["W"]).filter_map(|(shown, english)| {
            let hole = shown.windows(3).position(|w| w == ['{', '0', '}'])?;
            Some((shown[..hole].to_vec(), shown[hole + 3..].to_vec(), english))
        });
        Self {
            mods: Known::new(mods),
            bases: Known::new(bases),
            uniques: Known::new(named(&["U"])),
            labels: Known::new(named(&["L", "F", "C"])),
            wrappers: wrappers.collect(),
        }
    }

    /// The mod of a line, in English.
    fn mod_line(&self, readings: &[String]) -> Option<String> {
        let read: Vec<Read> = readings
            .iter()
            .flat_map(|text| [Some(Read::new(text)), Read::with_percents(text)])
            .flatten()
            .collect();
        let (wording, templates) = read
            .iter()
            .find_map(|one| self.mods.closest(&one.skeleton))?;
        let numbers = agreed(&read, wording)?;
        templates
            .into_iter()
            .filter(|template| template.has_its_signs(&numbers))
            .filter_map(|template| template.apply(&numbers))
            // The wording with the most numbers of its own, then the first of the dictionary.
            .rev()
            .max_by_key(|(fixed, _)| *fixed)
            .map(|(_, line)| line)
    }

    /// The base a line is the name of, in English.
    fn base(&self, readings: &[String]) -> Option<(String, &Base)> {
        readings.iter().map(|text| plain(text)).find_map(|name| {
            if let Some((_, bases)) = self.bases.closest(&name) {
                return bases.first().map(|base| (base.name.clone(), *base));
            }
            self.wrappers.iter().find_map(|(before, after, english)| {
                let inside = name
                    .strip_prefix(before.as_slice())?
                    .strip_suffix(after.as_slice())?;
                let base = *self.bases.closest(inside)?.1.first()?;
                Some((english.replace("{0}", &base.name), base))
            })
        })
    }

    /// The base inside the name of a magic item, among its affixes: the longest one.
    fn base_inside(&self, readings: &[String]) -> Option<&Base> {
        readings.iter().find_map(|text| {
            // Where words start and end. Japanese and Chinese write none.
            let (mut name, mut edges) = (Vec::new(), vec![0]);
            for word in text.split_whitespace() {
                for letter in plain(word) {
                    if letter >= '\u{3000}' {
                        edges.push(name.len());
                    }
                    name.push(letter);
                }
                edges.push(name.len());
            }
            let is_inside = |base: &[char]| {
                let mut from = edges.iter().filter(|from| name[**from..].starts_with(base));
                from.any(|from| edges.contains(&(from + base.len())))
            };
            self.bases
                .entries
                .iter()
                .filter(|(base, _)| is_inside(base))
                .max_by_key(|(base, _)| base.len())
                .map(|(_, base)| base)
        })
    }

    fn unique(&self, readings: &[String]) -> Option<String> {
        let mut names = readings.iter().map(|text| plain(text));
        names.find_map(|name| self.uniques.closest(&name)?.1.first().map(|n| (*n).clone()))
    }

    /// The label of a property or a state, in English, and whether a value follows.
    fn label(&self, readings: &[String]) -> Option<(String, bool)> {
        readings.iter().find_map(|text| {
            let known = |text: &str| Some((*self.labels.closest(&plain(text))?.1.first()?).clone());
            if let Some(label) = known(text) {
                return Some((label, false));
            }
            // The colon is small, and often read as something else: the value starts at a digit.
            let end = text
                .find([':', '\u{ff1a}', '+'])
                .or_else(|| text.find(|c: char| c.is_ascii_digit()).filter(|at| *at > 0))?;
            Some((known(&text[..end])?, true))
        })
    }
}

/// One reading of a line: its skeleton, and its numbers.
struct Read {
    skeleton: Vec<char>,
    numbers: Vec<Number>,
}

impl Read {
    fn new(text: &str) -> Self {
        let (skeleton, numbers) = template::read_line(text);
        Self {
            skeleton: skeleton.chars().filter_map(plain_letter).collect(),
            numbers,
        }
    }

    /// The same, its percent signs taken for digits put back: `30%` is often read `300/6`, `300,6`
    /// or `3096`. Only a text of the game with a percent sign there is then found.
    fn with_percents(text: &str) -> Option<Self> {
        /// What the sign is taken for, the longest first.
        const SIGNS: [&str; 8] = ["0/0", "0/6", "9/0", "0,6", "0,0", "96", "/0", "/6"];
        let is_part = |c: char| c.is_ascii_digit() || matches!(c, '/' | ',' | '.' | '+' | '-');
        let words = text.split(' ').map(|word| {
            let sign = SIGNS.iter().find(|sign| word.ends_with(*sign));
            let number = sign.and_then(|sign| word.strip_suffix(sign));
            match number {
                Some(number)
                    if word.chars().all(is_part)
                        && number.ends_with(|c: char| c.is_ascii_digit()) =>
                {
                    format!("{number}%")
                }
                _ => word.to_owned(),
            }
        });
        let words: Vec<String> = words.collect();
        let put_back = words.join(" ");
        (put_back != text).then(|| Self::new(&put_back))
    }

    /// Whether the letters beside each number are those of the wording: a digit read as a letter
    /// leaves its trace there.
    fn is_clean(&self, wording: &[char]) -> bool {
        let pieces = |text: &[char]| -> Vec<Vec<char>> {
            text.split(|c| *c == '#').map(<[char]>::to_vec).collect()
        };
        let (seen, known) = (pieces(&self.skeleton), pieces(wording));
        let same_ends = |(a, b): (&Vec<char>, &Vec<char>)| {
            (a.first(), a.last(), a.is_empty()) == (b.first(), b.last(), b.is_empty())
        };
        seen.len() == known.len() && seen.iter().zip(&known).all(same_ends)
    }
}

/// The numbers the readings agree on.
fn agreed(read: &[Read], wording: &[char]) -> Option<Vec<Number>> {
    if !wording.contains(&'#') {
        return Some(Vec::new());
    }
    let mut votes: Vec<(&Vec<Number>, usize)> = Vec::new();
    for one in read.iter().filter(|one| one.is_clean(wording)) {
        match votes
            .iter_mut()
            .find(|(numbers, _)| **numbers == one.numbers)
        {
            Some((_, count)) => *count += 1,
            None => votes.push((&one.numbers, 1)),
        }
    }
    votes.sort_by_key(|(_, count)| Reverse(*count));
    let (numbers, count) = *votes.first()?;
    let second = votes.get(1).map_or(0, |(_, count)| *count);
    // `9.5` read `95`: the point is small, and easily lost.
    let has_lost_a_point = |(other, _): &(&Vec<Number>, usize)| {
        let mut pairs = numbers.iter().zip(*other);
        pairs.any(|(a, b)| a.digits() != b.digits() && a.digits() == b.digits().replace('.', ""))
    };
    let is_sure =
        count >= AGREED && count >= AGREED * second && !votes.iter().any(has_lost_a_point);
    is_sure.then(|| numbers.clone())
}

/// `VIPER LOOP` as the game copies it.
fn with_capitals(name: &str) -> String {
    let word = |word: &str| {
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |first| {
            first
                .to_uppercase()
                .chain(letters.flat_map(char::to_lowercase))
                .collect()
        })
    };
    let words: Vec<String> = name.split_whitespace().map(word).collect();
    words.join(" ")
}

/// The reading most others are the same as, but for the case.
fn most_read(readings: &[String]) -> &str {
    let same = |text: &str| {
        readings
            .iter()
            .filter(|one| fold(one) == fold(text))
            .count()
    };
    let best = readings.iter().rev().max_by_key(|text| same(text));
    best.map_or("", String::as_str)
}

/// What the game calls the rarity of what is not a piece of gear, by class.
fn rarity_of(class: &str) -> Option<&'static str> {
    const CURRENCIES: [&str; 5] = [
        "Stackable Currency",
        "Omen",
        "Augment",
        "Incubators",
        "Pinnacle Keys",
    ];
    if class.ends_with("Gems") {
        Some(if class.starts_with("Uncut") {
            "Currency"
        } else {
            "Gem"
        })
    } else {
        CURRENCIES.contains(&class).then_some("Currency")
    }
}

/// Reads the panel of an item, in the game's language `code` (`en`, `fr`...). `None`: its base is
/// not known, so this is not the panel of an item, or it cannot be read.
#[must_use]
pub fn read_panel(code: &str, lines: &[SeenLine]) -> Option<PanelReading> {
    let words = words_of(code)?;
    let first = lines.first()?;
    // A name of its own, then the base; or the base alone, among the affixes of a magic item.
    let below = lines.get(1).and_then(|line| words.base(&line.readings));
    let mut head = Vec::new();
    let (from, base, rarity) = if let Some((name, base)) = below {
        let unique = words.unique(&first.readings);
        let rarity = if unique.is_some() { "Unique" } else { "Rare" };
        head.push(unique.unwrap_or_else(|| with_capitals(most_read(&first.readings))));
        head.push(name);
        (2, base, rarity)
    } else if let Some((name, base)) = words.base(&first.readings) {
        head.push(name);
        (1, base, "Normal")
    } else {
        let base = words.base_inside(&first.readings)?;
        head.push(base.name.clone());
        (1, base, "Magic")
    };
    let mut found = Body::default();
    found.read(words, &lines[from..]);
    let stack = rarity_of(&base.class);
    let rarity = stack.unwrap_or(rarity);
    if stack.is_some() {
        found.blocks.clear(); // what it does
    }
    found.forget_help(base, rarity);
    let is_hidden = found.states.iter().any(|state| state == "Unidentified");
    let mods = found.marked(base, rarity, is_hidden);
    let mut sections = vec![
        [
            format!("Item Class: {}", base.class),
            format!("Rarity: {rarity}"),
        ]
        .into_iter()
        .chain(head)
        .collect::<Vec<_>>(),
    ];
    sections.extend(found.properties);
    let count = mods.iter().map(Vec::len).sum();
    sections.extend(mods);
    sections.extend(found.states.into_iter().map(|state| vec![state]));
    let sections: Vec<String> = sections.iter().map(|lines| lines.join("\n")).collect();
    Some(PanelReading {
        text: sections.join(&format!("\n{SEPARATOR}\n")),
        base: base.name.clone(),
        class: base.class.clone(),
        mods: count,
        unread: found.unread,
    })
}

/// A line of a block of mods.
enum Line {
    /// In English.
    Mod(String),
    /// What could be read of it.
    Unread(String),
}

/// What stands below the name.
#[derive(Default)]
struct Body {
    properties: Vec<Vec<String>>,
    blocks: Vec<Vec<Line>>,
    states: Vec<String>,
    /// Properties that were not read.
    unread: Vec<String>,
}

impl Body {
    fn read(&mut self, words: &Words, lines: &[SeenLine]) {
        // The first line is the class of the item: a word or two, without a number.
        let is_class =
            |at: usize, text: &str| at == 1 && !text.contains(|c: char| c.is_ascii_digit());
        let mut at = 0;
        // Where the last line of the block of mods in progress stands.
        let mut block_at = None::<f32>;
        while at < lines.len() {
            let line = &lines[at];
            let is_same_block = block_at.is_some_and(|top| line.top - top < BLOCK);
            let found = mod_at(words, &lines[at..]);
            at += found.as_ref().map_or(1, |(used, _)| *used);
            let text = line.readings.first().map_or("", String::as_str);
            let read = if let Some((_, english)) = found {
                english.into_iter().map(Line::Mod).collect()
            } else if let Some((label, has_value)) = words.label(&line.readings) {
                self.property(&label, has_value, &line.readings);
                block_at = None;
                continue;
            } else if is_class(at, text) || is_property(&line.readings) {
                continue; // the base says the class
            } else {
                vec![Line::Unread(text.to_owned())]
            };
            match self.blocks.last_mut() {
                Some(block) if is_same_block => block.extend(read),
                _ => self.blocks.push(read),
            }
            block_at = Some(lines[at - 1].top);
        }
    }

    /// What an item says of its use or its story, below its mods, is not a mod that was not read.
    fn forget_help(&mut self, base: &Base, rarity: &str) {
        const EXPLAINED: [&str; 7] = [
            "Jewels",
            "Life Flasks",
            "Mana Flasks",
            "Charms",
            "Waystones",
            "Tablet",
            "Relics",
        ];
        let is_read = |line: &Line| matches!(line, Line::Mod(_));
        let Some(last) = self
            .blocks
            .iter()
            .rposition(|block| block.iter().any(is_read))
        else {
            return;
        };
        let is_explained = EXPLAINED.contains(&base.class.as_str());
        // The story of a unique stands apart from its mods, once these are known to be there.
        let own = implicits_of(&base.name);
        let is_explicit = |line: &Line| match line {
            Line::Mod(text) => !own.contains(&template::read_line(text).0),
            Line::Unread(_) => false,
        };
        let is_followed = last + 1 < self.blocks.len();
        let has_explicit = self.blocks[last].iter().any(is_explicit);
        if is_explained && !has_explicit && matches!(rarity, "Magic" | "Rare") {
            self.blocks.truncate(last + 2); // its own mods, not read
            return;
        }
        if is_explained || rarity == "Unique" && has_explicit {
            self.blocks.truncate(last + 1);
        }
        // The use of the item stands apart, or it was read with the mods.
        if is_explained && !is_followed {
            let block = &mut self.blocks[last];
            let end = block.iter().rposition(is_read).map_or(0, |at| at + 1);
            block.truncate(end);
        }
    }

    /// The mods block by block, each with what the game writes behind it when it does not come from the
    /// item itself. The panel does not say it: the base tells its own, and what stands in a block above
    /// the last one and is not from the base was put there by the player.
    fn marked(&mut self, base: &Base, rarity: &str, is_hidden: bool) -> Vec<Vec<String>> {
        let has_explicits = rarity != "Normal" && !is_hidden;
        /// What the bases of PoB2 do not have.
        const OTHERS: [&str; 3] = ["Waystones", "Tablet", "Relics"];
        /// They have no socket for a rune.
        const PLAIN: [&str; 9] = [
            "Amulets",
            "Belts",
            "Charms",
            "Jewels",
            "Life Flasks",
            "Mana Flasks",
            "Quivers",
            "Rings",
            "Traps",
        ];
        let class = base.class.as_str();
        let added = if OTHERS.contains(&class) {
            " (implicit)"
        } else if PLAIN.contains(&class) {
            " (enchant)"
        } else {
            " (rune)"
        };
        let mut own = implicits_of(&base.name);
        // Something else can be read below the panel, or through it: only a mod says where they end.
        let is_mod = |line: &Line| matches!(line, Line::Mod(_));
        let last = self
            .blocks
            .iter()
            .rposition(|block| block.iter().any(is_mod));
        let above = last.filter(|_| has_explicits).unwrap_or(self.blocks.len());
        let count = self.blocks.len();
        // A rare has more lines of its own: those stand below, and nothing says what this one is.
        let is_lost = |at: usize, block: &[Line]| {
            rarity == "Rare" && at == above && block.len() < 3 && at + 1 < count
        };
        let mut is_doubtful = false;
        let mut marked = Vec::new();
        for (at, block) in std::mem::take(&mut self.blocks).into_iter().enumerate() {
            let is_lost = is_lost(at, &block);
            let mut lines = Vec::new();
            // Nothing but lines of the base so far.
            let mut is_start = true;
            for line in block {
                let text = match line {
                    Line::Mod(text) => text,
                    Line::Unread(text) => {
                        self.unread.push(text);
                        // It can be the one of the base.
                        (is_start, is_doubtful) = (false, true);
                        continue;
                    }
                };
                let skeleton = template::read_line(&text).0;
                let place = own.iter().position(|one| *one == skeleton);
                let is_own = at < above || is_start && !is_doubtful;
                if let Some(place) = place.filter(|_| is_own) {
                    own.remove(place);
                    lines.push(format!("{text} (implicit)"));
                } else if is_lost {
                    self.unread.push(text);
                } else {
                    is_start = false;
                    let ending = if at < above { added } else { "" };
                    lines.push(format!("{text}{ending}"));
                }
            }
            if !lines.is_empty() {
                marked.push(lines);
            }
        }
        marked
    }

    fn property(&mut self, label: &str, has_value: bool, readings: &[String]) {
        /// States of an item, written alone on their line.
        const STATES: [&str; 7] = [
            "Corrupted",
            "Twice Corrupted",
            "Mirrored",
            "Unidentified",
            "Unmodifiable",
            "Sanctified",
            "Fractured Item",
        ];
        if !has_value {
            if STATES.contains(&label) {
                self.states.push(label.to_owned());
            }
            return;
        }
        // The others follow from the base, the quality and the mods.
        if label == "Stack Size" {
            // `15/20`: how many there are, and how many fit in one place.
            let read = readings.iter().map(|text| template::read_line(text).1);
            let counts: Vec<(String, String)> = read
                .filter_map(|numbers| {
                    let [count, most] = numbers.as_slice() else {
                        return None;
                    };
                    let whole = |number: &Number| number.digits().replace(',', "");
                    (!count.digits().contains('.')).then(|| (whole(count), whole(most)))
                })
                .collect();
            let same =
                |one: &(String, String)| counts.iter().filter(|other| other.0 == one.0).count();
            match counts.iter().max_by_key(|one| same(one)) {
                Some(one) if same(one) >= AGREED && 2 * same(one) > counts.len() => {
                    let (count, most) = one;
                    self.properties
                        .push(vec![format!("Stack Size: {count}/{most}")]);
                }
                _ => self.unread.push(readings[0].clone()),
            }
        } else if label == "Quality" {
            let numbers = |text: &String| template::read_line(text).1;
            let read: Vec<_> = readings.iter().map(numbers).collect();
            let quality = read.iter().find_map(|one| {
                let [number] = one.as_slice() else {
                    return None;
                };
                (read.iter().filter(|other| *other == one).count() >= AGREED)
                    .then(|| number.digits().to_owned())
            });
            match quality {
                Some(quality) => self
                    .properties
                    .push(vec![format!("Quality: +{quality}% (augmented)")]),
                None => self.unread.push(readings[0].clone()),
            }
        }
    }
}

/// A line with a value after its colon is about the item, not a mod: what it needs, its level...
fn is_property(readings: &[String]) -> bool {
    let has_colon = |text: &String| {
        text.split_once([':', '\u{ff1a}'])
            .is_some_and(|(label, _)| label.chars().any(char::is_alphabetic))
    };
    readings.iter().any(has_colon)
}

/// The mod that starts at the first of `lines`: how many lines it takes, and its English.
fn mod_at(words: &Words, lines: &[SeenLine]) -> Option<(usize, Vec<String>)> {
    (1..=lines.len().min(TALLEST)).rev().find_map(|count| {
        let apart = |pair: &[SeenLine]| pair[1].top - pair[0].top > BLOCK;
        if lines[..count].windows(2).any(apart) {
            return None;
        }
        let most = lines[..count]
            .iter()
            .map(|line| line.readings.len())
            .min()?;
        let readings: Vec<String> = (0..most)
            .map(|way| {
                let parts: Vec<&str> = lines[..count]
                    .iter()
                    .map(|line| line.readings[way].as_str())
                    .collect();
                parts.join(" ")
            })
            .collect();
        let english = words.mod_line(&readings)?;
        Some((count, english.lines().map(str::to_owned).collect()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines read the same way twice, one below the other; an empty one is the line between two
    /// blocks.
    fn panel(lines: &[&str]) -> Vec<SeenLine> {
        seen(&lines.iter().map(|line| [*line, *line]).collect::<Vec<_>>())
    }

    fn seen(lines: &[[&str; 2]]) -> Vec<SeenLine> {
        let mut top = 0.0;
        let mut all = Vec::new();
        for line in lines {
            if line[0].is_empty() {
                top += 0.4;
                continue;
            }
            all.push(SeenLine {
                readings: line.iter().map(|text| (*text).to_owned()).collect(),
                top,
            });
            top += 1.0;
        }
        all
    }

    #[test]
    fn the_title_of_the_stash_says_the_language_of_the_game() {
        for (title, code) in [
            ("Stash", Some("en")),
            ("STASH", Some("en")),
            ("Reserve", Some("fr")),
            ("Truhe", Some("de")),
            ("Тайник", Some("ru")),
            ("Guild Stash", None),
            ("Réserve de guilde", None),
            ("Ange", None),
            ("", None),
        ] {
            assert_eq!(stash_language(title), code, "{title}");
        }
    }

    #[test]
    fn a_rare_amulet_reads_as_the_game_copies_it() {
        let read = read_panel(
            "en",
            &panel(&[
                "TORMENT MEDALLION",
                "SOLAR AMULET",
                "AMULET",
                "REQUIRES:4EVEL 30",
                "",
                "+12 TO SPIRIT",
                "",
                "+11 TO MAXIMUM LIFE",
                "+7 TO DEXTERITY",
                "12% OF DAMAGE TAKEN RECOUPEDOS LIFE",
            ]),
        )
        .expect("an item");

        assert_eq!(
            read.text,
            "Item Class: Amulets\nRarity: Rare\nTorment Medallion\nSolar Amulet\n--------\n\
             +12 to Spirit (implicit)\n--------\n+11 to maximum Life\n+7 to Dexterity\n\
             12% of Damage taken Recouped as Life"
        );
        assert_eq!((read.mods, read.unread.len()), (4, 0));
    }

    #[test]
    fn numbers_that_two_readings_do_not_share_are_not_read() {
        let read = read_panel(
            "en",
            &seen(&[
                ["Viper Loop", "Viper Loop"],
                ["Ruby Ring", "Ruby Ring"],
                ["+11 to maximum Life", "+17 to maximum Life"],
                ["+l1 to maximum Mana", "+1 to maximum Mana"],
                ["7 to Dexterity", "7 to Dexterity"],
                ["+8 to Strength", "+8 to Strength"],
            ]),
        )
        .expect("an item");

        assert!(
            read.text.ends_with("--------\n+8 to Strength"),
            "{}",
            read.text
        );
        assert_eq!(read.unread.len(), 3, "{:?}", read.unread);
    }

    #[test]
    fn a_percent_sign_read_as_digits_is_put_back() {
        let read = read_panel(
            "en",
            &seen(&[
                ["Viper Loop", "Viper Loop"],
                ["Ruby Ring", "Ruby Ring"],
                [
                    "300/6 increased Mana Regeneration Rate",
                    "3096 increased Mana Regeneration Rate",
                ],
                ["+196 to maximum Life", "+196 to maximum Life"],
                ["+1096 to Fire Resistance", "+10% to Fire Resistance"],
                ["+2096 to Cold Resistance", "+26% to Cold Resistance"],
            ]),
        )
        .expect("an item");

        assert!(
            read.text.ends_with(
                "--------\n30% increased Mana Regeneration Rate\n+196 to maximum Life\n\
                 +10% to Fire Resistance"
            ),
            "{}",
            read.text
        );
        assert_eq!(read.unread.len(), 1, "{:?}", read.unread);
    }

    #[test]
    fn a_line_that_was_seen_and_not_read_is_told() {
        let mut lines = panel(&[
            "Viper Loop",
            "Ruby Ring",
            "Ring",
            "Reqires : Levl 40",
            "+8 to Strength",
            "+9 to Dexterity",
        ]);
        lines[4].readings.clear();
        let read = read_panel("en", &lines).expect("an item");

        assert_eq!((read.mods, read.unread.len()), (1, 1), "{:?}", read.unread);
    }

    #[test]
    fn what_a_jewel_says_of_its_use_is_not_a_missing_mod() {
        let read = read_panel(
            "en",
            &panel(&[
                "Pandemonium Bane",
                "Emerald",
                "Jewel",
                "",
                "15% increased Damage with Bows",
                "",
                "Place into an allocated Jewel Socket.",
            ]),
        )
        .expect("an item");

        assert_eq!((read.mods, read.unread.len()), (1, 0), "{:?}", read.unread);
    }

    #[test]
    fn the_base_says_which_lines_are_its_own() {
        let read = |lines: &[&str]| {
            let read = read_panel("en", &panel(lines)).expect("an item");
            let (_, mods) = read.text.split_once(SEPARATOR).expect("mods");
            mods.trim()
                .replace(&format!("\n{SEPARATOR}\n"), " | ")
                .replace('\n', ", ")
        };
        let ring = ["Viper Loop", "Ruby Ring", "Ring", ""];
        let fire = "+27% to Fire Resistance";
        // Its only affix was not read, the one of the base neither, then all of it.
        for (lines, expected) in [
            (
                vec![fire, "", "+4O to maxinum Lyfe"],
                "+27% to Fire Resistance (implicit)",
            ),
            (
                vec!["+2? to F1re Resist", "", fire],
                "+27% to Fire Resistance",
            ),
            (
                vec![fire, "", fire, "+8 to Strength"],
                "+27% to Fire Resistance (implicit) | +27% to Fire Resistance, +8 to Strength",
            ),
            // The step between the two blocks was missed.
            (
                vec![fire, "+8 to Strength"],
                "+27% to Fire Resistance (implicit), +8 to Strength",
            ),
        ] {
            assert_eq!(read(&[&ring[..], &lines].concat()), expected);
        }
        // A rune is no line of the base: nobody else has to have it.
        assert_eq!(
            read(&[
                "Dread Skewer",
                "Greatsword",
                "Two Hand Sword",
                "",
                "36% increased Physical Damage",
                "",
                "25% increased Melee Strike Range with this weapon",
                "",
                "+330 to Accuracy Rating",
            ]),
            "36% increased Physical Damage (rune) | \
             25% increased Melee Strike Range with this weapon (implicit) | +330 to Accuracy Rating"
        );
    }

    #[test]
    fn every_base_has_its_lines_without_their_ranges() {
        assert_eq!(
            lowest("+(20-30)% to Fire Resistance"),
            "+20% to Fire Resistance"
        );
        assert_eq!(
            lowest("Adds (1-2) to (4.5-6) Damage"),
            "Adds 1 to 4.5 Damage"
        );
        assert_eq!(lowest("Has 3 Sockets (or less)"), "Has 3 Sockets (or less)");
        assert_eq!(implicits_of("Ruby Ring"), ["#%tofireresistance"]);
        assert!(IMPLICITS.len() > 400, "{}", IMPLICITS.len());
        let ranges = IMPLICITS
            .values()
            .flatten()
            .filter(|line| line.contains("(#"));
        assert_eq!(ranges.collect::<Vec<_>>(), Vec::<&String>::new());
    }

    #[test]
    fn a_stack_is_a_currency_with_its_number() {
        let orbs = |count: [&str; 2]| {
            let lines = [
                ["CHAOS ORB", "CHAOS ORB"],
                ["Stackable Currency", "Stackable Currency"],
                count,
                ["Removes a random modifier", "Removes a random modifier"],
            ];
            read_panel("en", &seen(&lines)).expect("an item")
        };
        let read = orbs(["Stack Size: 15/20", "Stack Size: 15/20"]);
        assert_eq!(
            read.text,
            "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 15/20"
        );
        assert!(read.unread.is_empty(), "{:?}", read.unread);
        let read = orbs(["Stack Size: 15/20", "Stack Size: 75/20"]);
        assert!(!read.text.contains("Stack Size"), "{}", read.text);
        assert_eq!(read.unread.len(), 1);
    }

    #[test]
    fn the_story_of_a_unique_is_not_a_missing_mod() {
        let read = read_panel(
            "en",
            &panel(&[
                "Goldrim",
                "Felt Cap",
                "Helmet",
                "",
                "+30% to all Elemental Resistances",
                "Sone word it cannot tell",
                "",
                "No metal slips as easily through the fingers as gold.",
            ]),
        )
        .expect("an item");
        assert_eq!(read.unread, ["Sone word it cannot tell"]);
    }

    #[test]
    fn what_stands_below_a_panel_does_not_make_runes_of_its_mods() {
        let read = read_panel(
            "en",
            &panel(&[
                "Dread Skewer",
                "Greatsword",
                "Two Hand Sword",
                "",
                "+330 to Accuracy Rating",
                "+30 to Strength",
                "+20 to Dexterity",
                "",
                "2x Mirror of Kalandra",
            ]),
        )
        .expect("an item");
        assert!(
            read.text
                .ends_with("--------\n+330 to Accuracy Rating\n+30 to Strength\n+20 to Dexterity"),
            "{}",
            read.text
        );
    }

    #[test]
    fn what_was_put_on_a_rare_is_not_taken_for_its_own_mods_when_these_are_unread() {
        let lines = [
            "Dread Skewer",
            "Greatsword",
            "Two Hand Sword",
            "",
            "+330 to Accuracy Rating",
            "",
            "Xqzt vbnm",
            "Wrtp sdfg",
        ];
        let read = read_panel("en", &panel(&lines)).expect("an item");
        assert_eq!((read.mods, read.unread.len()), (0, 3), "{}", read.text);
    }

    #[test]
    fn the_last_mod_of_a_jewel_is_unread_and_not_forgotten() {
        let lines = [
            "Viper Loop",
            "Ruby",
            "Jewel",
            "",
            "10% increased Fire Damage",
            "Xqzt vbnm",
            "",
            "Place into an allocated Jewel Socket",
        ];
        let read = read_panel("en", &panel(&lines)).expect("an item");
        assert_eq!(read.unread, ["Xqzt vbnm"], "{}", read.text);
        // Nor when it is the only one that was read.
        let lines = [&lines[..4], &lines[5..]].concat();
        let read = read_panel("en", &panel(&lines)).expect("an item");
        assert!(!read.unread.is_empty(), "{}", read.text);
    }

    #[test]
    fn a_belt_with_several_charm_slots_has_them_from_its_base() {
        let lines = [
            "Viper Loop",
            "Double Belt",
            "Belt",
            "",
            "Has 2 Charm Slots",
            "",
            "+30 to Strength",
        ];
        let read = read_panel("en", &panel(&lines)).expect("an item");
        assert!(
            read.text.contains("Has 2 Charm Slots (implicit)"),
            "{}",
            read.text
        );
    }

    #[test]
    fn a_point_that_one_reading_saw_is_not_forgotten() {
        let mut lines = panel(&["Viper Loop", "Ruby Ring", "Ring", "x"]);
        let with = |text: &str| text.to_owned();
        lines[3].readings = vec![
            with("95 Life Regeneration per second"),
            with("95 Life Regeneration per second"),
            with("9.5 Life Regeneration per second"),
        ];
        let read = read_panel("en", &lines).expect("an item");
        assert_eq!((read.mods, read.unread.len()), (0, 1), "{}", read.text);
    }

    #[test]
    fn a_panel_in_french_becomes_english() {
        let read = read_panel(
            "fr",
            &panel(&[
                "BOUCLE FUNESTE",
                "BAGUE DE RUBIS",
                "BAGUE",
                "+27 DE VIE MAXIMALE",
            ]),
        )
        .expect("an item");

        assert!(read.text.contains("Ruby Ring"), "{}", read.text);
        assert!(read.text.ends_with("+27 to maximum Life"), "{}", read.text);
    }

    #[test]
    fn a_window_that_is_not_an_item_is_nothing() {
        assert_eq!(read_panel("en", &panel(&["REFORGING BENCH", "JADO"])), None);
    }
}
