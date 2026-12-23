//! How an item looks and sounds on the ground, in the words of the official documentation
//! (<https://www.pathofexile.com/item-filter/about>, read on 2026-12-23).

use serde::{Deserialize, Serialize};

/// Lines of a rule that make its look, by part of the look, in the order of [`Look::parts`]; the
/// others are conditions.
const KEYWORDS: [&[&str]; 7] = [
    &["SetFontSize"],
    &["SetTextColor"],
    &["SetBorderColor"],
    &["SetBackgroundColor"],
    &[
        "PlayAlertSound",
        "PlayAlertSoundPositional",
        "CustomAlertSound",
        "CustomAlertSoundOptional",
    ],
    &["PlayEffect"],
    &["MinimapIcon"],
];

/// Whether a line starting with `keyword` is about the look.
pub(crate) fn is_look(keyword: &str) -> bool {
    KEYWORDS.iter().any(|words| words.contains(&keyword))
}

/// Colours of beams and map icons.
pub const COLOURS: [&str; 11] = [
    "Red", "Green", "Blue", "Brown", "White", "Yellow", "Cyan", "Grey", "Orange", "Pink", "Purple",
];
/// Shapes of map icons.
pub const SHAPES: [&str; 12] = [
    "Circle",
    "Diamond",
    "Hexagon",
    "Square",
    "Star",
    "Triangle",
    "Cross",
    "Moon",
    "Raindrop",
    "Kite",
    "Pentagon",
    "UpsideDownHouse",
];
const MAX_FONT: u8 = 45;
const MAX_SOUND: u8 = 16;
const MAX_VOLUME: u16 = 300;
/// Volume when the line gives none, for a sound of the game and for a file.
const GAME_VOLUME: u16 = 50;
const FILE_VOLUME: u16 = 100;

/// Red, green, blue and opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colour(pub [u8; 4]);

/// Sound played when the item drops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sound {
    /// One of the game's own.
    Game {
        /// 1 to 16.
        id: u8,
        /// 0 to 300.
        volume: u16,
    },
    /// A file of the folder of the filters.
    File {
        /// Its name.
        name: String,
        /// 0 to 300.
        volume: u16,
    },
}

/// Beam of light above the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beam {
    /// One of [`COLOURS`].
    pub colour: String,
    /// Only while the item falls.
    pub brief: bool,
}

/// Icon on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Icon {
    /// 0 is the largest, 2 the smallest.
    pub size: u8,
    /// One of [`COLOURS`].
    pub colour: String,
    /// One of [`SHAPES`].
    pub shape: String,
}

/// Look of an item on the ground. What is absent is left to the game.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// 1 to 45.
    pub font_size: Option<u8>,
    /// Letters.
    pub text: Option<Colour>,
    /// Frame.
    pub border: Option<Colour>,
    /// Behind the letters.
    pub background: Option<Colour>,
    /// Sound.
    pub sound: Option<Sound>,
    /// Beam of light.
    pub beam: Option<Beam>,
    /// Icon on the map.
    pub icon: Option<Icon>,
}

impl Look {
    /// Takes one line of a rule into account. A line out of the documented values is ignored.
    pub(crate) fn read(&mut self, keyword: &str, value: &str) {
        let words: Vec<&str> = value.split_whitespace().collect();
        match keyword {
            "SetFontSize" => self.font_size = words.first().and_then(|word| word.parse().ok()),
            "SetTextColor" => self.text = colour(&words, 255),
            "SetBorderColor" => self.border = colour(&words, 255),
            "SetBackgroundColor" => self.background = colour(&words, 240),
            "PlayAlertSound" | "PlayAlertSoundPositional" => {
                // A file wins over the game's own sound, whatever their order.
                if !matches!(self.sound, Some(Sound::File { .. })) {
                    self.sound = game_sound(&words);
                }
            }
            "CustomAlertSound" | "CustomAlertSoundOptional" => {
                if let Some(sound) = file_sound(value) {
                    self.sound = Some(sound);
                }
            }
            "PlayEffect" => {
                self.beam = known(words.first(), &COLOURS).map(|colour| Beam {
                    colour,
                    brief: words.get(1) == Some(&"Temp"),
                });
            }
            "MinimapIcon" => self.icon = icon(&words),
            _ => {}
        }
    }

    /// The lines of this look. A value the game would refuse is brought back within its limits
    /// or left out: one bad line makes the game refuse the whole filter.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.parts().into_iter().flatten().collect()
    }

    /// What turns the lines of a rule that looks like `before` into this look: the keywords of
    /// the lines to remove, and the lines to add. The parts that stay the same keep their lines,
    /// which can say more than a [`Look`] holds.
    pub(crate) fn changes(&self, before: &Self) -> (Vec<&'static str>, Vec<String>) {
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for ((words, was), now) in KEYWORDS.iter().zip(before.parts()).zip(self.parts()) {
            if was != now {
                gone.extend_from_slice(words);
                new.extend(now);
            }
        }
        (gone, new)
    }

    /// The line of each part of the look.
    fn parts(&self) -> [Option<String>; 7] {
        let paint = |keyword: &str, colour: Option<Colour>| {
            colour.map(|Colour([r, g, b, a])| format!("{keyword} {r} {g} {b} {a}"))
        };
        let sound = self.sound.as_ref().and_then(|sound| match sound {
            Sound::Game { id, volume } => Some(format!(
                "PlayAlertSound {} {}",
                (*id).clamp(1, MAX_SOUND),
                (*volume).min(MAX_VOLUME)
            )),
            Sound::File { name, volume } => {
                let safe = !name.is_empty() && !name.contains(['"', '\n', '\r']);
                // Optional: a file that is gone must not break the filter.
                safe.then(|| {
                    format!(
                        "CustomAlertSoundOptional \"{name}\" {}",
                        (*volume).min(MAX_VOLUME)
                    )
                })
            }
        });
        let beam = self.beam.as_ref().and_then(|beam| {
            let colour = known(Some(&beam.colour.as_str()), &COLOURS)?;
            Some(format!(
                "PlayEffect {colour}{}",
                if beam.brief { " Temp" } else { "" }
            ))
        });
        let icon = self.icon.as_ref().and_then(|icon| {
            let colour = known(Some(&icon.colour.as_str()), &COLOURS)?;
            let shape = known(Some(&icon.shape.as_str()), &SHAPES)?;
            Some(format!("MinimapIcon {} {colour} {shape}", icon.size.min(2)))
        });
        [
            self.font_size
                .map(|size| format!("SetFontSize {}", size.clamp(1, MAX_FONT))),
            paint("SetTextColor", self.text),
            paint("SetBorderColor", self.border),
            paint("SetBackgroundColor", self.background),
            sound,
            beam,
            icon,
        ]
    }
}

fn colour(words: &[&str], opacity: u8) -> Option<Colour> {
    let mut parts = words.iter().map(|word| word.parse::<u8>().ok());
    let mut next = || parts.next().flatten();
    let (red, green, blue) = (next()?, next()?, next()?);
    Some(Colour([red, green, blue, next().unwrap_or(opacity)]))
}

fn game_sound(words: &[&str]) -> Option<Sound> {
    Some(Sound::Game {
        id: words.first()?.parse().ok()?,
        volume: words
            .get(1)
            .and_then(|word| word.parse().ok())
            .unwrap_or(GAME_VOLUME),
    })
}

fn file_sound(value: &str) -> Option<Sound> {
    let (name, rest) = value.strip_prefix('"')?.split_once('"')?;
    (!name.is_empty() && name != "None").then(|| Sound::File {
        name: name.to_owned(),
        volume: rest.trim().parse().unwrap_or(FILE_VOLUME),
    })
}

fn icon(words: &[&str]) -> Option<Icon> {
    Some(Icon {
        size: words.first()?.parse().ok()?, // -1: no icon
        colour: known(words.get(1), &COLOURS)?,
        shape: known(words.get(2), &SHAPES)?,
    })
}

fn known(word: Option<&&str>, list: &[&str]) -> Option<String> {
    list.iter()
        .find(|one| word.is_some_and(|word| word.eq_ignore_ascii_case(one)))
        .map(|one| (*one).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[(&str, &str)]) -> Look {
        let mut look = Look::default();
        for (keyword, value) in lines {
            look.read(keyword, value);
        }
        look
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let look = Look {
            font_size: Some(42),
            text: Some(Colour([1, 2, 3, 255])),
            border: Some(Colour([4, 5, 6, 7])),
            background: Some(Colour([0, 0, 0, 240])),
            sound: Some(Sound::File {
                name: "my drop.mp3".to_owned(),
                volume: 200,
            }),
            beam: Some(Beam {
                colour: "Purple".to_owned(),
                brief: true,
            }),
            icon: Some(Icon {
                size: 0,
                colour: "Red".to_owned(),
                shape: "Kite".to_owned(),
            }),
        };

        let lines = look.lines();
        let pairs: Vec<(&str, &str)> = lines
            .iter()
            .filter_map(|line| line.split_once(' '))
            .collect();
        assert_eq!(read(&pairs), look, "{lines:?}");
    }

    #[test]
    fn absent_values_are_those_of_the_documentation() {
        let look = read(&[
            ("SetBackgroundColor", "1 2 3"),
            ("PlayAlertSound", "4"),
            ("PlayEffect", "None"),
            ("MinimapIcon", "-1"),
        ]);

        assert_eq!(look.background, Some(Colour([1, 2, 3, 240])));
        assert_eq!(look.sound, Some(Sound::Game { id: 4, volume: 50 }));
        assert_eq!((look.beam, look.icon), (None, None));
    }

    #[test]
    fn a_file_wins_over_a_sound_of_the_game() {
        let file = ("CustomAlertSound", "\"a.mp3\"");
        let game = ("PlayAlertSound", "1 100");
        let expected = Some(Sound::File {
            name: "a.mp3".to_owned(),
            volume: 100,
        });

        assert_eq!(read(&[file, game]).sound, expected);
        assert_eq!(read(&[game, file]).sound, expected);
        assert_eq!(
            read(&[game, ("CustomAlertSound", "\"None\"")]).sound,
            Some(Sound::Game { id: 1, volume: 100 })
        );
    }

    #[test]
    fn nothing_the_game_would_refuse_is_written() {
        let look = Look {
            font_size: Some(200),
            sound: Some(Sound::Game {
                id: 99,
                volume: 999,
            }),
            beam: Some(Beam {
                colour: "Gold\nHide".to_owned(),
                brief: false,
            }),
            icon: Some(Icon {
                size: 9,
                colour: "red".to_owned(),
                shape: "Star".to_owned(),
            }),
            ..Look::default()
        };

        assert_eq!(
            look.lines(),
            [
                "SetFontSize 45",
                "PlayAlertSound 16 300",
                "MinimapIcon 2 Red Star"
            ]
        );
        let file = Look {
            sound: Some(Sound::File {
                name: "a\"\nHide".to_owned(),
                volume: 1,
            }),
            ..Look::default()
        };
        assert!(file.lines().is_empty());
    }
}
