//! The game's own texts of one language, paired with the English ones (see
//! `tools/languages/README.md` for the file format).

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::OnceLock;

use crate::template::{Template, fold};

/// A client language of the game.
pub(crate) struct Client {
    pub(crate) code: &'static str,
    pub(crate) name: &'static str,
    /// How an item copied in this language starts.
    pub(crate) class_label: &'static str,
    pub(crate) rarity_label: &'static str,
    data: &'static [u8],
    dictionary: OnceLock<Dictionary>,
}

macro_rules! client {
    ($code:literal, $name:literal, $class:literal, $rarity:literal) => {
        Client {
            code: $code,
            name: $name,
            class_label: $class,
            rarity_label: $rarity,
            data: include_bytes!(concat!("../data/", $code, ".tsv.gz")),
            dictionary: OnceLock::new(),
        }
    };
}

/// Every language of the game's own client but English.
pub(crate) static CLIENTS: [Client; 10] = [
    client!("fr", "French", "Classe d'objet", "Rareté"),
    client!("de", "German", "Gegenstandsklasse", "Seltenheit"),
    client!("es", "Spanish", "Clase de objeto", "Rareza"),
    client!("pt-BR", "Portuguese", "Classe do Item", "Raridade"),
    client!("ru", "Russian", "Класс предмета", "Редкость"),
    client!("ja", "Japanese", "アイテムクラス", "レアリティ"),
    client!("ko", "Korean", "아이템 종류", "아이템 희귀도"),
    client!("th", "Thai", "ชนิดไอเทม", "ความหายาก"),
    client!("zh-Hant", "Traditional Chinese", "物品種類", "稀有度"),
    client!("tr", "Turkish", "Eşya Sınıfı", "Nadirlik"),
];

/// Mod lines only: the client of mainland China is another program, whose items are not read.
pub(crate) static SIMPLIFIED: Client = client!("zh-Hans", "Simplified Chinese", "", "");

/// A base type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Base {
    pub(crate) name: String,
    pub(crate) class: String,
    /// Level from which it drops.
    pub(crate) level: u32,
}

/// Text around a name: `Superior {0}`.
#[derive(Debug)]
pub(crate) struct Wrapper {
    before: String,
    after: String,
    english: String,
}

impl Wrapper {
    fn new(foreign: &str, english: &str) -> Option<Self> {
        let (before, after) = foreign.split_once("{0}")?;
        Some(Self {
            before: fold(before),
            after: fold(after),
            english: english.to_owned(),
        })
    }

    /// What is inside, folded, if `folded` has this form.
    pub(crate) fn inside<'a>(&self, folded: &'a str) -> Option<&'a str> {
        folded
            .strip_prefix(self.before.as_str())?
            .strip_suffix(self.after.as_str())
    }

    pub(crate) fn around(&self, name: &str) -> String {
        self.english.replace("{0}", name)
    }
}

/// Texts of one language. Every key is folded.
#[derive(Debug, Default)]
pub(crate) struct Dictionary {
    pub(crate) labels: HashMap<String, String>,
    /// Words of "(Tier: 3, Lvl: 40)".
    pub(crate) tiers: HashMap<String, String>,
    pub(crate) rarities: HashMap<String, String>,
    pub(crate) classes: HashMap<String, String>,
    pub(crate) flags: HashMap<String, String>,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) header_wrappers: Vec<Wrapper>,
    pub(crate) name_wrappers: Vec<Wrapper>,
    pub(crate) uniques: HashMap<String, String>,
    pub(crate) skills: HashMap<String, String>,
    pub(crate) prefixes: HashMap<String, Vec<String>>,
    pub(crate) suffixes: HashMap<String, Vec<String>>,
    pub(crate) bases: HashMap<String, Vec<Base>>,
    pub(crate) lines: HashMap<String, Vec<Template>>,
    /// Most lines one mod is written on.
    pub(crate) tallest: usize,
    /// "— Unscalable Value", and its English.
    pub(crate) fixed_value: (String, String),
}

/// Quotes an affix name is written in, in the languages of the game.
pub(crate) const QUOTES: [char; 9] = ['"', '«', '»', '“', '”', '„', '「', '」', '\''];

/// A header line without its quoted name and colon.
pub(crate) fn header_key(text: &str) -> String {
    fold(text).trim_end_matches(':').to_owned()
}

impl Client {
    pub(crate) fn source(&self) -> String {
        let mut text = String::new();
        // The data is part of the program: a damaged file is seen by the tests, and here
        // leaves the texts as they are rather than stopping the app.
        let _ = flate2::read::GzDecoder::new(self.data).read_to_string(&mut text);
        text
    }

    pub(crate) fn dictionary(&self) -> &Dictionary {
        self.dictionary
            .get_or_init(|| Dictionary::read(&self.source()))
    }
}

impl Dictionary {
    fn read(text: &str) -> Self {
        let mut all = Self::default();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(kind), Some(foreign), Some(english)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let single = |map: &mut HashMap<String, String>| {
                map.entry(fold(foreign))
                    .or_insert_with(|| english.to_owned());
            };
            let shared = |map: &mut HashMap<String, Vec<String>>| {
                map.entry(fold(foreign))
                    .or_default()
                    .push(english.to_owned());
            };
            match kind {
                "L" => single(&mut all.labels),
                "T" => single(&mut all.tiers),
                "R" => single(&mut all.rarities),
                "C" => single(&mut all.classes),
                "F" => single(&mut all.flags),
                "U" => single(&mut all.uniques),
                "K" => single(&mut all.skills),
                "P" => shared(&mut all.prefixes),
                "S" => shared(&mut all.suffixes),
                "W" => all.name_wrappers.extend(Wrapper::new(foreign, english)),
                "H" if foreign.contains("{0}") && !english.contains('"') => {
                    all.header_wrappers.extend(Wrapper::new(foreign, english));
                }
                "H" => {
                    let kind = foreign.replace("{0}", "").replace(QUOTES, "");
                    let english = english.replace(" \"{0}\"", "");
                    all.headers.entry(header_key(&kind)).or_insert(english);
                }
                "X" => all.fixed_value = (fold(foreign), english.to_owned()),
                "B" => all.bases.entry(fold(foreign)).or_default().push(Base {
                    name: english.to_owned(),
                    class: fields.next().unwrap_or_default().to_owned(),
                    level: fields.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                }),
                "M" => {
                    let foreign = foreign.replace("\\n", "\n");
                    all.tallest = all.tallest.max(foreign.lines().count());
                    let (key, template) = Template::new(&foreign, &english.replace("\\n", "\n"));
                    all.lines.entry(key).or_default().push(template);
                }
                _ => {}
            }
        }
        all
    }
}
