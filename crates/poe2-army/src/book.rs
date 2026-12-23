//! What the game's tables say, written by `tools/army/build_troops.mjs`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const DATA: &str = include_str!("../data/troops.json");

/// One kind of troop, at its first rank.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Troop {
    /// English name, also its identifier.
    pub name: String,
    pub faction: String,
    pub power: u32,
    pub life: f64,
    pub damage: f64,
    /// How far it strikes: under 50 in contact, up to 153 thrown, 255 and 511 from afar.
    pub reach: u32,
    pub traits: Vec<String>,
    pub tags: Vec<String>,
    pub resistances: Vec<String>,
    /// The troop it is an upgrade of.
    pub from: Option<String>,
    /// Whether it exists as a veteran and an elite.
    pub ranks: bool,
    /// Whether the player can have it during the campaign.
    pub hired: bool,
    /// Path of its picture among the game's files.
    pub portrait: String,
}

impl Troop {
    pub(crate) fn has(&self, wanted: &str) -> bool {
        self.traits.iter().any(|one| one == wanted)
    }

    pub(crate) fn is(&self, tag: &str) -> bool {
        self.tags.iter().any(|one| one == tag)
    }
}

/// One trait of a troop, in the words of the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trait {
    pub id: String,
    pub name: String,
    pub text: String,
}

/// Some enemies of a battle, together at one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enemy {
    pub troop: String,
    pub count: u32,
    pub back: bool,
    pub column: usize,
}

/// One battle of the campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battle {
    pub name: String,
    pub act: u8,
    /// Power under which the battle does not start.
    pub needed: u32,
    pub supplies: u32,
    /// Whether a siege weapon takes one of the places.
    pub siege: bool,
    pub enemies: Vec<Enemy>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Book {
    pub troops: Vec<Troop>,
    pub traits: Vec<Trait>,
    pub battles: Vec<Battle>,
}

impl Book {
    /// The tables of the game.
    ///
    /// # Panics
    ///
    /// Never: the file is part of the program and read by the tests.
    #[must_use]
    pub fn get() -> &'static Self {
        static BOOK: OnceLock<Book> = OnceLock::new();
        BOOK.get_or_init(|| {
            serde_json::from_str(DATA).expect("troops.json is checked by the tests")
        })
    }

    #[must_use]
    pub fn troop(&self, name: &str) -> Option<&Troop> {
        self.troops.iter().find(|one| one.name == name)
    }

    #[must_use]
    pub fn battle(&self, name: &str) -> Option<&Battle> {
        self.battles.iter().find(|one| one.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::COLUMNS;

    #[test]
    fn every_name_of_the_book_is_in_the_book() {
        let book = Book::get();
        assert!(book.troops.len() > 70 && book.battles.len() > 20);
        for troop in &book.troops {
            assert!(troop.life > 0.0 && troop.damage > 0.0 && troop.power > 0);
            for one in &troop.traits {
                assert!(book.traits.iter().any(|known| known.id == *one), "{one}");
            }
            if let Some(from) = &troop.from {
                assert!(book.troop(from).is_some(), "{from}");
            }
        }
        for enemy in book.battles.iter().flat_map(|battle| &battle.enemies) {
            assert!(book.troop(&enemy.troop).is_some() && enemy.column < COLUMNS);
        }
    }

    #[test]
    fn a_battle_seen_in_the_game_has_the_same_numbers() {
        let book = Book::get();
        let battle = book.battle("Threatened Village").expect("known");
        let power: u32 = battle
            .enemies
            .iter()
            .map(|one| one.count * book.troop(&one.troop).expect("known").power)
            .sum();
        assert_eq!((battle.needed, battle.supplies, power), (114, 55, 234));
    }
}
