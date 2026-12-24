//! What is known of both armies, from cards read one after the other while the mouse moves over
//! them (ADR-0019).
//!
//! A troop counts once it was at the same place in two pictures in a row: the pages of the game
//! slide. A clear number is then kept at once; after that it changes only when readings in a row
//! say the same new one, and a number that could not be read changes nothing.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{
    battle::{COLUMNS, Rank},
    book::{Battle, Book, Enemy},
};

/// Places of a side.
const PLACES: usize = 2 * COLUMNS;
/// Four armies of eight and as many in reserve were seen together: more than that.
const MOST_GROUPS: usize = 72;
const MOST_TROOPS: u32 = 99_999;
/// Readings in a row that change what was read once.
const AGREED: u8 = 2;
/// The same when it had been read several times: something may be over the card for a moment.
const AGREED_AGAINST_SEVERAL: u8 = 3;
/// The same for a card that contradicts its sheet or the player: the sheet opens meanwhile.
const AGREED_AGAINST_SURE: u8 = 10;
/// Time without a troop of a side after which its cards may be elsewhere on the screen.
const PAUSE: Duration = Duration::from_secs(60);
/// From a card to the next one, in cards: measured on public screenshots.
const PITCH: (f32, f32) = (1.085, 1.097);

/// Whose troops they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Own,
    Enemy,
}

/// Where a card is on the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Spot {
    /// Cards across and down from `self` to `other`.
    fn to(self, other: Self) -> (f32, f32) {
        (
            (other.left - self.left) / (self.width * PITCH.0),
            (other.top - self.top) / (self.height * PITCH.1),
        )
    }

    fn is(self, other: Self) -> bool {
        let (across, down) = self.to(other);
        self.has_size_of(other) && across.abs() < 0.3 && down.abs() < 0.3
    }

    fn has_size_of(self, other: Self) -> bool {
        (self.height / other.height - 1.0).abs() < 0.1
    }

    /// Whether both can be cards of the same battlefield.
    fn is_beside(self, other: Self) -> bool {
        let (across, down) = self.to(other);
        let is_whole = |cards: f32| (cards - cards.round()).abs() < 0.2;
        self.has_size_of(other) && is_whole(across) && is_whole(down)
    }
}

/// Where a troop was seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeenAt {
    Card(Spot),
    /// On the map of the battlefield: its column, and how far from the player, in columns.
    Field {
        column: f32,
        depth: f32,
    },
}

impl SeenAt {
    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Card(one), Self::Card(other)) => one.is(other),
            // The cursor can be anywhere on the troops.
            (
                Self::Field { column, depth },
                Self::Field {
                    column: c,
                    depth: d,
                },
            ) => (column - c).abs() < 0.5 && (depth - d).abs() < 0.3,
            _ => false,
        }
    }

    /// Whether nothing moved from a picture to the next one.
    fn is_still(self, other: Self) -> bool {
        match (self, other) {
            (Self::Card(one), Self::Card(other)) => {
                let (across, down) = one.to(other);
                one.has_size_of(other) && across.abs() < 0.04 && down.abs() < 0.04
            }
            _ => self.is(other),
        }
    }

    fn card(self) -> Option<Spot> {
        match self {
            Self::Card(spot) => Some(spot),
            Self::Field { .. } => None,
        }
    }
}

/// A troop read on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sighting<'a> {
    pub troop: &'a str,
    pub side: Side,
    /// The number of its card. `None`: it is there, but could not be read.
    pub count: Option<u32>,
    /// The number of its sheet, larger and so surer, when the game opened it.
    pub sheet: Option<u32>,
    /// `None`: it cannot be said.
    pub rank: Option<Rank>,
    pub place: SeenAt,
    /// The mouse is on it. The others can be half under its sheet: they add what is not known,
    /// they change nothing.
    pub under: bool,
}

impl Sighting<'_> {
    fn read(&self) -> Option<u32> {
        self.sheet.or(self.count)
    }
}

/// Says whether a card of this troop is still at this place of the screen.
pub type StillThere<'a> = dyn FnMut(&str, Spot) -> bool + 'a;

/// A number, and how much it can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Tally {
    /// Readings that agree with it; 0: it comes from another time.
    votes: u8,
    /// It was read on a sheet, or written by the player.
    sure: bool,
    /// Another number, and how many times in a row it was read.
    other: Option<(u32, u8)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Nothing,
    /// The number kept is a new one.
    Changed,
    /// It replaces one that several readings had agreed on.
    Overturned,
}

impl Tally {
    /// Compares what was read with the number `kept`; `misread`: what is read on the card when it
    /// is `kept`.
    fn hear(&mut self, kept: &mut u32, misread: &mut Option<u32>, seen: &Sighting<'_>) -> Heard {
        let written = |count: &u32| (1..=MOST_TROOPS).contains(count);
        let (card, sheet) = (seen.count.filter(written), seen.sheet.filter(written));
        let Some(read) = sheet.or(card) else {
            return Heard::Nothing;
        };
        if read == *kept || sheet.is_none() && *misread == Some(read) {
            // Seen beside the mouse, however long, it is only read once.
            self.votes = if seen.under {
                self.votes.saturating_add(1)
            } else {
                self.votes.max(1)
            };
            self.other = None;
            if sheet == Some(*kept) {
                self.sure = true;
                *misread = card.filter(|card| card != kept).or(*misread);
            }
            return Heard::Nothing;
        }
        // What the card said is worth less than its sheet.
        let known = if sheet.is_some() && !self.sure {
            0
        } else {
            self.votes
        };
        if known > 0 {
            if !seen.under {
                return Heard::Nothing;
            }
            let times = match self.other {
                Some((other, times)) if other == read => times + 1,
                _ => 1,
            };
            let needed = if self.sure && sheet.is_none() {
                AGREED_AGAINST_SURE
            } else if known > 1 {
                AGREED_AGAINST_SEVERAL
            } else {
                AGREED
            };
            if times < needed {
                self.other = Some((read, times));
                return Heard::Nothing;
            }
        }
        *kept = read;
        *misread = sheet.and(card).filter(|card| *card != read);
        *self = Self {
            votes: if known > 0 { AGREED } else { 1 },
            sure: sheet.is_some(),
            other: None,
        };
        if known < AGREED {
            Heard::Changed
        } else {
            Heard::Overturned
        }
    }
}

/// Some of the player's troops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Owned {
    pub troop: String,
    #[serde(default)]
    pub rank: Rank,
    /// 0: seen, but the number could not be read yet.
    pub count: u32,
    /// Missing while most of the others were seen: lost, or left behind.
    #[serde(default)]
    pub away: bool,
    /// What the app read when the player wrote `count` in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    misread: Option<u32>,
    /// The same for the rank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    misranked: Option<Rank>,
    /// Where it was seen this time.
    #[serde(skip)]
    place: Option<SeenAt>,
    #[serde(skip)]
    tally: Tally,
}

impl Owned {
    #[must_use]
    pub fn new(troop: &str, rank: Rank, count: u32) -> Self {
        Self {
            troop: troop.to_owned(),
            rank,
            count,
            away: false,
            misread: None,
            misranked: None,
            place: None,
            tally: Tally::default(),
        }
    }
}

/// How an enemy of the battle to come was seen.
#[derive(Debug, Clone, PartialEq, Default)]
struct EnemyCard {
    /// `None`: not seen, the game's tables say that it is there.
    place: Option<SeenAt>,
    /// On the map of the battlefield as well, after the page of the mission.
    on_field: Option<SeenAt>,
    tally: Tally,
    misread: Option<u32>,
}

impl EnemyCard {
    fn is_seen(&self) -> bool {
        self.place.is_some()
    }

    fn spot(&self) -> Option<Spot> {
        self.place.and_then(SeenAt::card)
    }

    fn is_on_map_only(&self) -> bool {
        self.on_field.is_some() && self.spot().is_none()
    }
}

/// Both armies: what is kept from one time to the next, and how sure it is.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Army {
    pub own: Vec<Owned>,
    /// The battle of the campaign, once recognised.
    pub battle: Option<String>,
    pub enemies: Vec<Enemy>,
    /// A siege weapon was seen among the player's troops.
    pub siege: bool,
    /// One for each of `enemies`, or none when they come from another time.
    #[serde(skip)]
    cards: Vec<EnemyCard>,
    /// An enemy that does not go with the others, seen once: perhaps another battle.
    #[serde(skip)]
    newcomer: Option<(String, SeenAt)>,
    /// The enemies before the last change of battle: a page seen in part, or a wrong reading.
    #[serde(skip)]
    former: Option<Box<(Vec<Enemy>, Vec<EnemyCard>)>>,
    /// What the last picture showed.
    #[serde(skip)]
    before: Vec<(String, Side, SeenAt)>,
    /// When a troop of each side was last seen.
    #[serde(skip)]
    last: (Option<Duration>, Option<Duration>),
}

impl Army {
    /// Keeps only troops the game has, at places it has: the file may have been changed.
    #[must_use]
    pub fn checked(mut self) -> Self {
        let book = Book::get();
        self.own.retain(|one| book.troop(&one.troop).is_some());
        self.own.truncate(MOST_GROUPS);
        for one in &mut self.own {
            one.count = one.count.min(MOST_TROOPS);
        }
        self.battle = self.battle.filter(|name| book.battle(name).is_some());
        self.enemies
            .retain(|one| book.troop(&one.troop).is_some() && one.column < COLUMNS);
        self.enemies.truncate(PLACES);
        for one in &mut self.enemies {
            one.count = one.count.min(MOST_TROOPS);
        }
        self.cards.clear();
        self
    }

    /// Power under which the battle does not start; 0 when it is not known.
    #[must_use]
    pub fn needed(&self) -> u32 {
        self.known_battle().map_or(0, |battle| battle.needed)
    }

    /// Whether a siege weapon takes one of the player's places.
    #[must_use]
    pub fn has_siege(&self) -> bool {
        self.siege || self.known_battle().is_some_and(|battle| battle.siege)
    }

    /// Whether there may be other enemies: the map of the battlefield names them one by one, the
    /// page of a mission shows them all.
    #[must_use]
    pub fn is_partial(&self) -> bool {
        let seen = self.cards.iter().any(EnemyCard::is_on_map_only);
        seen && self.battle.is_none() && !self.is_full()
    }

    fn known_battle(&self) -> Option<&'static Battle> {
        self.battle
            .as_deref()
            .and_then(|name| Book::get().battle(name))
    }

    /// The player starts watching: the enemies of the last battle go, the player's troops stay.
    pub fn start(&mut self) {
        self.forget_battle();
        self.former = None;
        self.forget_places();
        self.before.clear();
        self.last = (None, None);
    }

    /// The player's troops are forgotten: another character, another league.
    pub fn remove_own(&mut self) -> bool {
        let changed = !self.own.is_empty();
        self.own.clear();
        changed
    }

    fn forget_battle(&mut self) {
        self.battle = None;
        self.enemies.clear();
        self.cards.clear();
        self.newcomer = None;
        self.siege = false;
    }

    fn forget_places(&mut self) {
        for one in &mut self.own {
            one.place = None;
            one.tally = Tally::default();
        }
    }

    /// Whether this troop has a number that was read this time.
    #[must_use]
    pub fn knows(&self, seen: &Sighting<'_>) -> bool {
        let is_there = |place: Option<SeenAt>| place.is_some_and(|place| place.is(seen.place));
        match seen.side {
            Side::Own => self.own.iter().any(|one| {
                let read = one.count > 0 && one.tally.votes > 0;
                one.troop == seen.troop && is_there(one.place) && read
            }),
            Side::Enemy => self.enemies.iter().zip(&self.cards).any(|(one, card)| {
                let there = is_there(card.place) || is_there(card.on_field);
                one.troop == seen.troop && there && one.count > 0
            }),
        }
    }

    /// A siege weapon of the player was seen.
    pub fn see_siege(&mut self) {
        self.siege = true;
    }

    /// Takes into account what one picture shows; `now` is the time since any fixed moment.
    /// `still` is asked about places out of the picture, when a troop is found twice. Answers
    /// whether something changed.
    pub fn look(
        &mut self,
        picture: &[Sighting<'_>],
        now: Duration,
        still: &mut StillThere<'_>,
    ) -> bool {
        let mut is_there = |troop: &str, spot: Spot| {
            let mut cards = picture.iter().filter(|seen| seen.troop == troop);
            cards.any(|seen| seen.place.is(SeenAt::Card(spot))) || still(troop, spot)
        };
        let before = std::mem::take(&mut self.before);
        let mut changed = false;
        for seen in picture {
            let still = before.iter().any(|(troop, side, place)| {
                troop == seen.troop && *side == seen.side && place.is_still(seen.place)
            });
            if still {
                changed |= self.see(seen, now, &mut is_there);
            }
            self.before
                .push((seen.troop.to_owned(), seen.side, seen.place));
        }
        changed
    }

    fn see(&mut self, seen: &Sighting<'_>, now: Duration, still: &mut StillThere<'_>) -> bool {
        if Book::get().troop(seen.troop).is_none() {
            return false;
        }
        match seen.side {
            Side::Own => self.see_own(seen, now, still),
            Side::Enemy => self.see_enemy(seen, now),
        }
    }

    fn see_own(&mut self, seen: &Sighting<'_>, now: Duration, still: &mut StillThere<'_>) -> bool {
        if self
            .last
            .0
            .is_none_or(|last| now.saturating_sub(last) > PAUSE)
        {
            self.forget_places();
        }
        self.last.0 = Some(now);
        let before = self.own.clone();
        let Some(row) = self.row_of(seen, still) else {
            return false;
        };
        let one = &mut self.own[row];
        one.place = Some(seen.place);
        one.away = false;
        let is_new = one.tally.votes == 0;
        one.tally.hear(&mut one.count, &mut one.misread, seen);
        if let Some(rank) = seen.rank
            && (seen.under || is_new)
            && one.misranked != Some(rank)
        {
            one.rank = rank;
            one.misranked = None;
        }
        let there = self.own.iter().filter(|one| one.place.is_some()).count();
        if there * 2 > self.own.len() {
            for one in &mut self.own {
                // The player can have written it this time.
                one.away = one.place.is_none() && one.tally.votes == 0;
            }
        }
        self.own.len() != before.len()
            || self.own.iter().zip(&before).any(|(one, old)| {
                (one.count, one.rank, one.away) != (old.count, old.rank, old.away)
            })
    }

    /// The troops this is about, added when they are new. `None`: it cannot be said.
    fn row_of(&mut self, seen: &Sighting<'_>, still: &mut StillThere<'_>) -> Option<usize> {
        let mut rows = self.own.iter().enumerate();
        let here = rows.position(|(_, one)| {
            one.troop == seen.troop && one.place.is_some_and(|place| place.is(seen.place))
        });
        if here.is_some() {
            return here;
        }
        let read = seen.read();
        let mut is_known = false;
        let mut best: Option<((bool, bool, u32), usize)> = None;
        for (row, one) in self.own.iter().enumerate() {
            if one.troop != seen.troop {
                continue;
            }
            is_known = true;
            // Seen elsewhere this time: only its number says whether it is the same group.
            if read.is_none() && one.place.is_some() {
                continue;
            }
            let is_read = Some(one.count) == read;
            // The player can have the same troop in two groups: the first is still where it was.
            // The bar at the bottom shows again, smaller, what a page of the game shows.
            let spots = (one.place.and_then(SeenAt::card), seen.place.card());
            if let (Some(old), Some(new)) = spots
                && old.has_size_of(new)
                && (!is_read || old.is_beside(new))
                && still(&one.troop, old)
            {
                continue;
            }
            // The one with this number, then one not seen yet this time, then the nearest number.
            let apart = read.map_or(0, |read| read.abs_diff(one.count));
            let key = (!is_read, one.place.is_some(), apart);
            if best.is_none_or(|(other, _)| key < other) {
                best = Some((key, row));
            }
        }
        if let Some((_, row)) = best {
            return Some(row);
        }
        if is_known {
            read?; // another group of a troop, but which number?
        }
        if self.own.len() >= MOST_GROUPS {
            // One that was not seen this time leaves its row, a missing one first.
            let gone = |one: &Owned| one.place.is_none() && one.tally.votes == 0;
            let mut rows = self.own.iter();
            let row = rows
                .position(|one| gone(one) && one.away)
                .or_else(|| self.own.iter().position(gone))?;
            self.own.remove(row);
        }
        self.own.push(Owned::new(seen.troop, Rank::Regular, 0));
        Some(self.own.len() - 1)
    }

    fn see_enemy(&mut self, seen: &Sighting<'_>, now: Duration) -> bool {
        let late = self
            .last
            .1
            .is_none_or(|last| now.saturating_sub(last) > PAUSE);
        self.last.1 = Some(now);
        if self.cards.is_empty() {
            // The siege weapon is among the player's troops, seen first.
            let siege = self.siege;
            self.forget_battle();
            self.siege = siege;
            self.add_enemy(seen);
            return true;
        }
        match seen.place {
            SeenAt::Card(spot) => self.see_card(seen, spot, late),
            SeenAt::Field { column, depth } => self.see_on_field(seen, (column, depth), late),
        }
    }

    /// An enemy of the page of the mission: each has its place in a grid.
    fn see_card(&mut self, seen: &Sighting<'_>, spot: Spot, late: bool) -> bool {
        let here = self
            .cards
            .iter()
            .position(|card| card.spot().is_some_and(|other| other.is(spot)));
        if let Some(row) = here {
            if self.enemies[row].troop != seen.troop {
                return self.see_newcomer(seen);
            }
            return self.see_again(row, seen);
        }
        let read = seen.read();
        // The tables said it would be there, or the map showed it.
        let known = self
            .enemies
            .iter()
            .zip(&self.cards)
            .position(|(one, card)| {
                let same = read.is_none_or(|count| count == one.count);
                card.spot().is_none() && one.troop == seen.troop && same
            });
        let mut spots = self.cards.iter().filter_map(EnemyCard::spot);
        let fits = spots.all(|other| other.is_beside(spot)) && self.is_on_the_field(spot);
        // The page of a mission comes before its battlefield, not after.
        let goes_on = !late
            && self.newcomer.is_none()
            && !self.is_full()
            && !self.cards.iter().any(EnemyCard::is_on_map_only);
        if !fits || known.is_none() && !goes_on {
            return self.see_newcomer(seen);
        }
        if let Some(row) = known {
            self.cards[row].place = Some(seen.place);
            return self.see_again(row, seen);
        }
        // Not the battle the tables have: only what was seen is sure.
        self.keep_seen();
        self.add_enemy(seen);
        true
    }

    /// An enemy of the map of the battlefield. The cursor only says about where it is, so it is
    /// known by its number: the sheet shows it large.
    fn see_on_field(
        &mut self,
        seen: &Sighting<'_>,
        (column, depth): (f32, f32),
        late: bool,
    ) -> bool {
        let read = seen.read();
        let find = |fits: &dyn Fn(&Enemy, &EnemyCard) -> bool| {
            let mut rows = self.enemies.iter().zip(&self.cards);
            rows.position(|(one, card)| one.troop == seen.troop && fits(one, card))
        };
        let same = |one: &Enemy| one.count == 0 || read.is_none_or(|count| count == one.count);
        let near = |card: &EnemyCard| match card.on_field {
            Some(SeenAt::Field {
                column: c,
                depth: d,
            }) => (column - c).abs() < 0.95 && (depth - d).abs() < 0.5,
            _ => false,
        };
        let known = find(&|one, card| same(one) && near(card))
            .or_else(|| find(&|one, card| same(one) && card.on_field.is_none()))
            // The page of the mission showed another number, in smaller digits.
            .or_else(|| {
                find(&|_, card| {
                    card.on_field.is_none() && card.spot().is_some() && !card.tally.sure
                })
            });
        if let Some(row) = known {
            self.cards[row].on_field = Some(seen.place);
            self.cards[row].place = self.cards[row].place.or(Some(seen.place));
            return self.see_again(row, seen);
        }
        // The map adds to what it showed, not to the page of another mission.
        let goes_on = self.cards.iter().any(|card| card.on_field.is_some());
        if !goes_on || late || self.newcomer.is_some() || self.is_full() {
            return self.see_newcomer(seen);
        }
        self.keep_seen();
        self.add_enemy(seen);
        true
    }

    fn is_full(&self) -> bool {
        self.cards.iter().filter(|card| card.is_seen()).count() >= PLACES
    }

    fn see_again(&mut self, row: usize, seen: &Sighting<'_>) -> bool {
        if seen.under {
            self.newcomer = None;
        }
        let EnemyCard { tally, misread, .. } = &mut self.cards[row];
        let heard = tally.hear(&mut self.enemies[row].count, misread, seen);
        if heard == Heard::Overturned {
            // The number of an enemy does not move: the same battle with more troops, perhaps. The
            // others stay, for it may be a wrong reading, but the next number replaces theirs.
            for (other, card) in self.cards.iter_mut().enumerate() {
                if other != row {
                    card.tally = Tally::default();
                }
            }
        }
        if heard != Heard::Nothing {
            self.recognise();
        }
        heard != Heard::Nothing
    }

    /// Whether the battlefield, 4 columns and 2 rows, holds the cards seen and this one.
    fn is_on_the_field(&self, spot: Spot) -> bool {
        let places = self
            .cards
            .iter()
            .filter_map(EnemyCard::spot)
            .map(|other| spot.to(other))
            .chain([(0.0, 0.0)]);
        let (mut across, mut down) = ((0.0_f32, 0.0_f32), (0.0_f32, 0.0_f32));
        for (x, y) in places {
            across = (across.0.min(x), across.1.max(x));
            down = (down.0.min(y), down.1.max(y));
        }
        across.1 - across.0 < COLUMNS as f32 - 0.5 && down.1 - down.0 < 1.5
    }

    /// An enemy under the mouse that does not go with the others: the second time in a row, still
    /// at the same place, it starts another battle.
    fn see_newcomer(&mut self, seen: &Sighting<'_>) -> bool {
        if !seen.under {
            return false;
        }
        let again = self
            .newcomer
            .as_ref()
            .is_some_and(|(troop, place)| troop == seen.troop && place.is(seen.place));
        if again {
            self.change_battle(seen);
        } else {
            self.newcomer = Some((seen.troop.to_owned(), seen.place));
        }
        again
    }

    fn change_battle(&mut self, seen: &Sighting<'_>) {
        let on_field = matches!(seen.place, SeenAt::Field { .. });
        // The page of the mission may have been seen in part, before the battlefield.
        let former = on_field && self.cards.iter().all(|card| card.on_field.is_none());
        self.keep_seen();
        let page = (
            std::mem::take(&mut self.enemies),
            std::mem::take(&mut self.cards),
        );
        self.forget_battle();
        self.former = former.then(|| Box::new(page));
        self.add_enemy(seen);
    }

    /// Puts back the enemies of the page of the mission, once one of them is on the battlefield.
    fn join_former(&mut self) {
        let Some(former) = &self.former else {
            return;
        };
        let (enemies, cards) = former.as_ref();
        let same = |one: &Enemy, other: &Enemy| {
            one.troop == other.troop && one.count == other.count && one.count > 0
        };
        let (mut joined, mut kept) = (enemies.clone(), cards.clone());
        let mut found = false;
        for (one, card) in self.enemies.iter().zip(&self.cards) {
            let row = joined
                .iter()
                .zip(&kept)
                .position(|(other, card)| card.on_field.is_none() && same(one, other));
            if let Some(row) = row {
                kept[row].on_field = card.on_field;
                found = true;
            } else {
                joined.push(one.clone());
                kept.push(card.clone());
            }
        }
        if found && joined.len() <= PLACES {
            (self.enemies, self.cards) = (joined, kept);
            self.former = None;
        }
    }

    fn add_enemy(&mut self, seen: &Sighting<'_>) {
        let mut enemy = Enemy {
            troop: seen.troop.to_owned(),
            count: 0,
            back: false,
            column: 0,
        };
        let mut card = EnemyCard {
            place: Some(seen.place),
            on_field: matches!(seen.place, SeenAt::Field { .. }).then_some(seen.place),
            ..EnemyCard::default()
        };
        card.tally.hear(&mut enemy.count, &mut card.misread, seen);
        self.enemies.push(enemy);
        self.cards.push(card);
        self.join_former();
        self.recognise();
    }

    /// Leaves out what only the tables said.
    fn keep_seen(&mut self) {
        self.battle = None;
        let mut seen = self.cards.iter().map(EnemyCard::is_seen);
        self.enemies.retain(|_| seen.next().unwrap_or(false));
        self.cards.retain(EnemyCard::is_seen);
    }

    /// Finds the battle of the campaign these enemies are from, and what is still to be seen of
    /// it. Otherwise their places come from the screen.
    fn recognise(&mut self) {
        self.keep_seen();
        let Some((battle, rows)) = self.battle_seen() else {
            self.place_as_seen();
            return;
        };
        self.battle = Some(battle.name.clone());
        let mut left: Vec<Option<&Enemy>> = battle.enemies.iter().map(Some).collect();
        for (one, row) in self.enemies.iter_mut().zip(rows) {
            if let Some(known) = left[row].take() {
                let count = if one.count == 0 {
                    known.count
                } else {
                    one.count
                };
                *one = Enemy {
                    count,
                    ..known.clone()
                };
            }
        }
        for known in left.into_iter().flatten() {
            self.enemies.push(known.clone());
            self.cards.push(EnemyCard::default());
        }
    }

    /// The one battle of the campaign that has all the enemies seen, once half of it was, and the
    /// row of each of them in it.
    fn battle_seen(&self) -> Option<(&'static Battle, Vec<usize>)> {
        let clear = self.enemies.iter().filter(|one| one.count > 0).count();
        let mut found = Book::get().battles.iter().filter_map(|battle| {
            let all = battle.enemies.len();
            let enough = self.enemies.len() * 2 >= all && clear >= 2.min(all);
            enough.then_some(())?;
            Some((battle, self.rows_in(battle)?))
        });
        let one = found.next()?;
        found.next().is_none().then_some(one)
    }

    fn rows_in(&self, battle: &Battle) -> Option<Vec<usize>> {
        let mut taken = vec![false; battle.enemies.len()];
        // The clear numbers choose first.
        let mut order: Vec<usize> = (0..self.enemies.len()).collect();
        order.sort_by_key(|row| self.enemies[*row].count == 0);
        let mut rows = vec![0; self.enemies.len()];
        for row in order {
            let one = &self.enemies[row];
            // A number written by the player can differ from the tables: they may be old.
            let any = one.count == 0 || self.cards[row].misread.is_some();
            let place = (0..battle.enemies.len()).find(|place| {
                let known = &battle.enemies[*place];
                !taken[*place] && known.troop == one.troop && (any || known.count == one.count)
            })?;
            taken[place] = true;
            rows[row] = place;
        }
        Some(rows)
    }

    /// The game shows the enemy's back row above the front one, a column per card. The map shows
    /// it further.
    fn place_as_seen(&mut self) {
        let spots: Vec<Spot> = self.cards.iter().filter_map(EnemyCard::spot).collect();
        let depths = self.cards.iter().filter_map(|card| match card.on_field {
            Some(SeenAt::Field { depth, .. }) => Some(depth),
            _ => None,
        });
        let depths: Vec<f32> = depths.collect();
        let furthest = depths.iter().copied().fold(0.0, f32::max);
        // Between the two rows; the battlefields of the campaign are deeper.
        let between = if furthest > 1.6 { 1.7 } else { 1.14 };
        let front = depths.iter().any(|depth| *depth < between);
        let corner = spots.first().map(|first| {
            let places: Vec<(f32, f32)> = spots.iter().map(|spot| first.to(*spot)).collect();
            let left = places.iter().map(|one| one.0).fold(f32::MAX, f32::min);
            let lowest = places.iter().map(|one| one.1).fold(f32::MIN, f32::max);
            (*first, left, lowest)
        });
        let mut taken: Vec<(bool, usize)> = Vec::new();
        for (one, card) in self.enemies.iter_mut().zip(&self.cards) {
            let (back, across) = match (card.place, corner) {
                (Some(SeenAt::Card(spot)), Some((first, left, lowest))) => {
                    let (across, down) = first.to(spot);
                    (lowest - down > 0.5, across - left)
                }
                // One row alone is the front one.
                (Some(SeenAt::Field { column, depth }), _) => (front && depth >= between, column),
                _ => (one.back, one.column as f32),
            };
            // As many as the game has: the cast cannot be out of range.
            let column = (across.round() as usize).min(COLUMNS - 1);
            // The map is rough: two troops cannot stand at one place.
            let free = [back, !back]
                .into_iter()
                .flat_map(|back| (0..COLUMNS).map(move |column| (back, column)))
                .filter(|place| !taken.contains(place))
                .min_by_key(|(row, at)| (*row != back, at.abs_diff(column)));
            (one.back, one.column) = free.unwrap_or((back, column));
            taken.push((one.back, one.column));
        }
    }

    /// The player writes a number or a rank in place of what was read. `false`: `troop` is no
    /// longer there.
    pub fn correct(&mut self, side: Side, row: usize, troop: &str, count: u32, rank: Rank) -> bool {
        let count = count.min(MOST_TROOPS);
        let written = |kept: u32, misread: Option<u32>, tally: &mut Tally| {
            let read = (tally.votes > 0 && kept > 0 && kept != count).then_some(kept);
            *tally = Tally {
                votes: AGREED,
                sure: true,
                other: None,
            };
            misread.or(read)
        };
        match side {
            Side::Own => {
                let Some(one) = self.own.get_mut(row).filter(|one| one.troop == troop) else {
                    return false;
                };
                one.misread = written(one.count, one.misread, &mut one.tally);
                if one.rank != rank {
                    one.misranked = Some(one.rank);
                }
                (one.count, one.rank, one.away) = (count, rank, false);
            }
            Side::Enemy => {
                let Some(one) = self.enemies.get_mut(row).filter(|one| one.troop == troop) else {
                    return false;
                };
                if let Some(card) = self.cards.get_mut(row) {
                    card.misread = written(one.count, card.misread, &mut card.tally);
                }
                one.count = count;
            }
        }
        true
    }

    /// Takes a troop out. `false`: `troop` is no longer there.
    pub fn remove(&mut self, side: Side, row: usize, troop: &str) -> bool {
        match side {
            Side::Own => {
                let there = self.own.get(row).is_some_and(|one| one.troop == troop);
                if there {
                    self.own.remove(row);
                }
                there
            }
            Side::Enemy => {
                let there = self.enemies.get(row).is_some_and(|one| one.troop == troop);
                if there {
                    self.enemies.remove(row);
                    if row < self.cards.len() {
                        self.cards.remove(row);
                    }
                    self.battle = None;
                }
                there
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLDIER: &str = "Ezomyte Soldier";
    const ARCHER: &str = "Ezomyte Sharpshooter";
    const CLEAVER: &str = "Ezomyte Cleaver";
    const MAGE: &str = "Iron Thaumaturgist";
    const KARUI: &str = "Karui Warrior";

    /// Readings one after the other, a tenth of a second apart.
    struct Game {
        army: Army,
        now: Duration,
        /// The cards seen before are still on the page.
        still: bool,
        under: bool,
    }

    impl Game {
        fn new() -> Self {
            Self {
                army: Army::default(),
                now: Duration::from_secs(100),
                still: false,
                under: true,
            }
        }

        fn see(
            &mut self,
            side: Side,
            troop: &str,
            count: Option<u32>,
            (column, row): (f32, f32),
        ) -> bool {
            self.now += Duration::from_millis(100);
            // The size of the cards of the mission and of the battlefield, on a 1080p screen.
            let (left, top, width, height) = match side {
                Side::Enemy => (718.0, 605.0, 186.0, 159.0),
                Side::Own => (6.0, 805.0, 149.0, 128.0),
            };
            let seen = Sighting {
                troop,
                side,
                count,
                sheet: None,
                rank: None,
                place: SeenAt::Card(Spot {
                    left: left + column * width * PITCH.0,
                    top: top + row * height * PITCH.1,
                    width,
                    height,
                }),
                under: self.under,
            };
            self.army.see(&seen, self.now, &mut |_, _| self.still)
        }

        /// The same with the number of the sheet, on the map when `depth` is given.
        fn sheet(&mut self, troop: &str, count: u32, column: f32, depth: f32) -> bool {
            self.now += Duration::from_millis(100);
            let seen = Sighting {
                troop,
                side: Side::Enemy,
                count: None,
                sheet: Some(count),
                rank: None,
                place: SeenAt::Field { column, depth },
                under: true,
            };
            self.army.see(&seen, self.now, &mut |_, _| self.still)
        }

        fn enemy(&mut self, troop: &str, count: u32, place: (f32, f32)) -> bool {
            self.see(Side::Enemy, troop, Some(count), place)
        }

        fn own(&mut self, troop: &str, count: u32, column: f32) -> bool {
            self.see(Side::Own, troop, Some(count), (column, 0.0))
        }

        fn enemies(&self) -> Vec<(&str, u32, bool, usize)> {
            self.army
                .enemies
                .iter()
                .map(|one| (one.troop.as_str(), one.count, one.back, one.column))
                .collect()
        }

        fn troops(&self) -> Vec<(&str, u32)> {
            self.army
                .own
                .iter()
                .map(|one| (one.troop.as_str(), one.count))
                .collect()
        }
    }

    #[test]
    fn half_of_a_battle_of_the_campaign_is_enough_to_know_the_rest() {
        let mut game = Game::new();
        assert!(game.enemy(ARCHER, 18, (0.0, 0.0)));
        assert_eq!(game.army.battle, None);
        assert!(game.enemy(CLEAVER, 15, (1.0, 1.0)));
        assert_eq!(game.army.battle.as_deref(), Some("Threatened Village"));
        assert_eq!(game.army.needed(), 114);
        let mut all = game.enemies();
        all.sort_unstable();
        assert_eq!(
            all,
            [
                (CLEAVER, 15, false, 1),
                (ARCHER, 18, true, 0),
                (SOLDIER, 12, false, 0),
                (MAGE, 3, true, 1)
            ]
        );
        // The others are where the tables say: nothing new.
        assert!(!game.enemy(SOLDIER, 12, (0.0, 1.0)));
        assert!(!game.enemy(MAGE, 3, (1.0, 0.0)));
        assert_eq!(game.army.enemies.len(), 4);
    }

    #[test]
    fn a_battle_that_only_looks_like_one_of_the_campaign_keeps_what_was_seen() {
        let mut game = Game::new();
        game.enemy(ARCHER, 18, (0.0, 0.0));
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        assert!(game.enemy(KARUI, 40, (2.0, 1.0)));
        assert_eq!(game.army.battle, None);
        assert_eq!(
            game.enemies(),
            [
                (ARCHER, 18, true, 0),
                (CLEAVER, 15, false, 1),
                (KARUI, 40, false, 2)
            ]
        );
    }

    #[test]
    fn the_same_troop_can_be_at_several_places_of_the_enemy() {
        let mut game = Game::new();
        game.enemy(KARUI, 30, (0.0, 1.0));
        game.enemy(KARUI, 30, (1.0, 1.0));
        game.enemy(KARUI, 44, (3.0, 0.0));
        game.enemy(KARUI, 30, (1.0, 1.0));
        assert_eq!(
            game.enemies(),
            [
                (KARUI, 30, false, 0),
                (KARUI, 30, false, 1),
                (KARUI, 44, true, 3)
            ]
        );
    }

    #[test]
    fn a_doubtful_number_never_replaces_a_sure_one() {
        let mut game = Game::new();
        game.enemy(KARUI, 30, (0.0, 0.0));
        game.enemy(KARUI, 30, (0.0, 0.0));
        assert!(!game.see(Side::Enemy, KARUI, None, (0.0, 0.0)));
        // Read once, half hidden: it is not believed until it is read again.
        assert!(!game.enemy(KARUI, 3, (0.0, 0.0)));
        assert!(!game.enemy(KARUI, 30, (0.0, 0.0)));
        assert!(!game.enemy(KARUI, 3, (0.0, 0.0)));
        assert_eq!(game.enemies(), [(KARUI, 30, false, 0)]);

        game.own(SOLDIER, 152, 0.0);
        assert!(!game.see(Side::Own, SOLDIER, None, (0.0, 0.0)));
        assert!(!game.own(SOLDIER, 15, 0.0));
        assert_eq!(game.troops(), [(SOLDIER, 152)]);
        // Twice in a row: troops were lost, or hired.
        assert!(game.own(SOLDIER, 15, 0.0));
        assert_eq!(game.troops(), [(SOLDIER, 15)]);
    }

    #[test]
    fn a_first_reading_that_was_wrong_is_put_right_and_the_battle_recognised() {
        let mut game = Game::new();
        game.enemy(ARCHER, 18, (0.0, 0.0));
        game.enemy(CLEAVER, 5, (1.0, 1.0));
        assert_eq!(game.army.battle, None);
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        assert_eq!(game.army.battle.as_deref(), Some("Threatened Village"));
        assert_eq!(game.army.enemies.len(), 4);
    }

    #[test]
    fn an_enemy_without_a_number_waits_for_it_and_the_tables_can_give_it() {
        let mut game = Game::new();
        assert!(game.see(Side::Enemy, SOLDIER, None, (0.0, 1.0)));
        assert_eq!(game.enemies(), [(SOLDIER, 0, false, 0)]);
        game.enemy(ARCHER, 18, (0.0, 0.0));
        assert_eq!(game.army.battle, None);
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        assert_eq!(game.army.battle.as_deref(), Some("Threatened Village"));
        assert_eq!(game.enemies()[0], (SOLDIER, 12, false, 0));
    }

    #[test]
    fn another_battle_takes_the_place_of_the_last_one() {
        let mut game = Game::new();
        game.enemy(ARCHER, 18, (0.0, 0.0));
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        // Another troop where the archers were, seen twice.
        assert!(!game.enemy(KARUI, 40, (0.0, 0.0)));
        assert_eq!(game.army.enemies.len(), 4);
        assert!(game.enemy(KARUI, 40, (0.0, 0.0)));
        assert_eq!(game.enemies(), [(KARUI, 40, false, 0)]);

        // The same troop with another number: the others stay until they are seen again.
        game.enemy(KARUI, 40, (0.0, 0.0));
        game.enemy(MAGE, 9, (1.0, 0.0));
        for _ in 0..AGREED_AGAINST_SEVERAL {
            assert_eq!(game.army.enemies.len(), 2);
            game.enemy(KARUI, 22, (0.0, 0.0));
        }
        assert_eq!(game.enemies(), [(KARUI, 22, false, 0), (MAGE, 9, false, 1)]);
        game.under = false;
        game.enemy(MAGE, 14, (1.0, 0.0));
        game.under = true;
        assert_eq!(game.enemies()[1], (MAGE, 14, false, 1));

        // Cards that are not on the same lines: another page.
        game.enemy(KARUI, 22, (0.0, 0.0));
        game.enemy(MAGE, 9, (1.5, 0.4));
        assert_eq!(game.army.enemies.len(), 2);
        game.enemy(MAGE, 9, (1.5, 0.4));
        assert_eq!(game.enemies(), [(MAGE, 9, false, 0)]);

        // Long after: what is new is not added to the battle that was fought.
        game.now += Duration::from_secs(300);
        game.enemy(SOLDIER, 50, (2.5, 0.4));
        game.enemy(SOLDIER, 50, (2.5, 0.4));
        assert_eq!(game.enemies(), [(SOLDIER, 50, false, 0)]);
    }

    /// A card of the mission, `left` and `top` in pixels.
    fn card(troop: &str, count: Option<u32>, left: f32, top: f32) -> Sighting<'_> {
        Sighting {
            troop,
            side: Side::Enemy,
            count,
            sheet: None,
            rank: Some(Rank::Regular),
            place: SeenAt::Card(Spot {
                left,
                top,
                width: 76.0,
                height: 65.0,
            }),
            under: true,
        }
    }

    #[test]
    fn a_card_alone_takes_longer_to_contradict_its_sheet() {
        let mut army = Army::default();
        let mut now = Duration::from_secs(1);
        let mut look = |army: &mut Army, count, sheet| {
            now += Duration::from_millis(100);
            let seen = Sighting {
                sheet,
                ..card(KARUI, Some(count), 600.0, 500.0)
            };
            army.look(&[seen], now, &mut |_, _| false)
        };
        for _ in 0..2 {
            look(&mut army, 56, Some(56));
        }
        // Half a second of another number: the card is under something.
        for _ in 0..5 {
            assert!(!look(&mut army, 86, None));
        }
        assert_eq!(army.enemies[0].count, 56);
        // It really is another one, and this page has no sheet.
        for _ in 0..AGREED_AGAINST_SURE {
            look(&mut army, 86, None);
        }
        assert_eq!(army.enemies[0].count, 86);
    }

    #[test]
    fn a_troop_counts_once_its_card_no_longer_moves() {
        let mut army = Army::default();
        let mut now = Duration::from_secs(1);
        let mut look = |army: &mut Army, cards: &[Sighting<'_>]| {
            now += Duration::from_millis(100);
            army.look(cards, now, &mut |_, _| false)
        };
        // The page of the mission slides in.
        for top in [900.0, 760.0, 640.0, 560.0, 515.0] {
            assert!(!look(&mut army, &[card(KARUI, Some(30), 600.0, top)]));
        }
        let page = [
            card(KARUI, Some(30), 600.0, 500.0),
            card(MAGE, Some(9), 682.5, 500.0),
        ];
        assert!(!look(&mut army, &page));
        assert!(look(&mut army, &page));
        assert_eq!(army.enemies.len(), 2);
        // Then out, past the places of the others.
        for top in [520.0, 571.3, 640.0, 800.0] {
            assert!(!look(&mut army, &[card(MAGE, Some(9), 600.0, top)]));
        }
        assert_eq!((army.enemies.len(), army.enemies[0].count), (2, 30));
    }

    #[test]
    fn the_number_of_the_sheet_is_worth_more_than_the_one_of_the_card() {
        let mut game = Game::new();
        // Small digits: an 8 for a 5, always the same.
        for _ in 0..3 {
            game.enemy(KARUI, 86, (0.0, 0.0));
        }
        game.enemy(MAGE, 9, (1.0, 0.0));
        let place = game.army.cards[0].place.expect("seen");
        let mut seen = Sighting {
            troop: KARUI,
            side: Side::Enemy,
            count: Some(86),
            sheet: Some(56),
            rank: None,
            place,
            under: true,
        };
        assert!(game.army.see(&seen, game.now, &mut |_, _| false));
        assert_eq!(game.enemies()[0], (KARUI, 56, false, 0));
        // The sheet closes, the card still says the same.
        seen.sheet = None;
        for _ in 0..4 {
            assert!(!game.army.see(&seen, game.now, &mut |_, _| false));
        }
        assert_eq!(game.enemies()[0].1, 56);
        assert_eq!(game.army.enemies.len(), 2);
    }

    #[test]
    fn the_map_of_the_battlefield_goes_on_with_the_page_of_the_mission() {
        let mut game = Game::new();
        game.enemy(KARUI, 1261, (0.0, 0.0));
        game.enemy(MAGE, 943, (1.0, 0.0));
        game.enemy(SOLDIER, 1475, (0.0, 1.0));
        // The first one hovered was not seen on the page: another battle, perhaps.
        assert!(!game.sheet(ARCHER, 929, 1.1, 0.95));
        assert!(game.sheet(ARCHER, 929, 1.0, 0.92));
        assert_eq!(game.enemies(), [(ARCHER, 929, false, 1)]);
        // No: this one was on the page, and the others come back.
        assert!(game.sheet(SOLDIER, 1475, 0.1, 0.9));
        let mut all = game.enemies();
        all.sort_unstable();
        assert_eq!(
            all,
            [
                (ARCHER, 929, false, 1),
                (SOLDIER, 1475, false, 0),
                (MAGE, 943, true, 1),
                (KARUI, 1261, true, 0),
            ]
        );
        assert!(!game.sheet(KARUI, 1261, 0.2, 1.3));
        assert_eq!(game.army.enemies.len(), 4);
    }

    #[test]
    fn the_map_alone_gives_the_enemies_and_their_rows() {
        let mut game = Game::new();
        assert!(game.sheet(KARUI, 1475, 0.1, 0.93));
        // Another end of the same troops, then the same troop beside with another number.
        assert!(!game.sheet(KARUI, 1475, 0.7, 0.8));
        assert!(game.sheet(KARUI, 1100, 1.2, 0.95));
        assert!(!game.sheet(KARUI, 1475, 0.6, 0.95));
        assert!(!game.sheet(KARUI, 1100, 0.9, 0.95));
        game.sheet(MAGE, 1261, 0.1, 1.34);
        game.sheet(ARCHER, 1036, 1.3, 1.3);
        assert_eq!(
            game.enemies(),
            [
                (KARUI, 1475, false, 0),
                (KARUI, 1100, false, 1),
                (MAGE, 1261, true, 0),
                (ARCHER, 1036, true, 1)
            ]
        );
        // The page of another mission is not added to them.
        assert!(!game.enemy(SOLDIER, 40, (0.0, 0.0)));
        assert!(game.enemy(SOLDIER, 40, (0.0, 0.0)));
        assert!(game.enemy(MAGE, 7, (1.0, 0.0)));
        assert_eq!(
            game.enemies(),
            [(SOLDIER, 40, false, 0), (MAGE, 7, false, 1)]
        );
        // The page of the mission showed them all.
        assert!(!game.army.is_partial());
        // The battlefield of the campaign is deeper, and the tables know it.
        let mut game = Game::new();
        game.sheet(CLEAVER, 15, 1.0, 1.4);
        assert!(game.army.is_partial());
        game.sheet(ARCHER, 18, 2.0, 2.0);
        assert_eq!(game.army.battle.as_deref(), Some("Threatened Village"));
        assert!(!game.army.is_partial());
        // Another battle, long after: nothing of the first one is left.
        game.now += Duration::from_secs(300);
        game.sheet(MAGE, 71, 0.0, 1.0);
        game.sheet(MAGE, 71, 0.0, 1.0);
        assert_eq!(game.enemies(), [(MAGE, 71, false, 0)]);
    }

    #[test]
    fn the_two_sides_do_not_mix() {
        let mut game = Game::new();
        game.own(SOLDIER, 152, 1.0);
        game.enemy(SOLDIER, 12, (0.0, 1.0));
        game.own(ARCHER, 132, 2.0);
        assert_eq!(game.troops(), [(SOLDIER, 152), (ARCHER, 132)]);
        assert_eq!(game.enemies(), [(SOLDIER, 12, false, 0)]);
        // A new battle, or the key pressed again: the player's troops stay.
        game.army.start();
        assert_eq!((game.troops().len(), game.army.enemies.len()), (2, 0));
    }

    #[test]
    fn the_troops_of_last_time_count_until_most_of_the_others_are_seen() {
        let mut game = Game::new();
        game.army.own = vec![
            Owned::new(KARUI, Rank::Elite, 5),
            Owned::new(SOLDIER, Rank::Regular, 152),
            Owned::new(MAGE, Rank::Regular, 9),
        ];
        assert!(game.own(KARUI, 12, 0.0), "what is kept is replaced at once");
        assert!(game.army.own.iter().all(|one| !one.away));
        assert_eq!(game.army.own[0].rank, Rank::Elite);
        game.own(SOLDIER, 140, 1.0);
        let away: Vec<bool> = game.army.own.iter().map(|one| one.away).collect();
        assert_eq!(away, [false, false, true]);
        game.see(Side::Own, MAGE, None, (2.0, 0.0));
        assert_eq!(game.troops()[2], (MAGE, 9));
        assert!(!game.army.own[2].away);
    }

    #[test]
    fn the_same_troop_at_two_ranks_makes_two_groups_but_not_when_it_moves() {
        let mut game = Game::new();
        game.still = true;
        game.own(KARUI, 60, 0.0);
        game.own(KARUI, 12, 1.0);
        assert_eq!(game.troops(), [(KARUI, 60), (KARUI, 12)]);
        // The game sorts the list again.
        game.still = false;
        game.own(KARUI, 60, 3.0);
        game.now += Duration::from_secs(300);
        game.own(KARUI, 12, 0.0);
        game.own(KARUI, 60, 1.0);
        assert_eq!(game.troops(), [(KARUI, 60), (KARUI, 12)]);
    }

    #[test]
    fn the_page_of_the_armies_shows_a_troop_in_two_lists_and_in_the_bar() {
        let card = |count, left, top, height| Sighting {
            side: Side::Own,
            place: SeenAt::Card(Spot {
                left,
                top,
                width: height * 1.17,
                height,
            }),
            ..card(KARUI, count, 0.0, 0.0)
        };
        // In the army, in the reserve, which is not on the same lines, and in the bar.
        let army = card(Some(5252), 580.0, 221.0, 80.0);
        let reserve = card(Some(252), 737.0, 397.0, 80.0);
        let bar = card(Some(5252), 825.0, 934.0, 60.0);
        let counts = |army: &Army| army.own.iter().map(|one| one.count).collect::<Vec<_>>();
        let mut kept = Army::default();
        let mut now = Duration::from_secs(1);
        let mut look = |kept: &mut Army, cards: &[Sighting<'_>], there: &[Sighting<'_>]| {
            for _ in 0..=AGREED_AGAINST_SEVERAL {
                now += Duration::from_millis(100);
                kept.look(cards, now, &mut |troop, spot| {
                    let mut cards = there.iter().filter(|one| one.troop == troop);
                    cards.any(|one| one.place.is(SeenAt::Card(spot)))
                });
            }
        };
        let page = [army, reserve, bar];
        for seen in [army, reserve, bar, army, reserve] {
            look(&mut kept, &[seen], &page);
        }
        assert_eq!(counts(&kept), [5252, 252]);
        // Two groups with the same number, side by side.
        let twin = card(Some(252), 737.0 + 80.0 * 1.17 * PITCH.0, 397.0, 80.0);
        look(&mut kept, &[reserve, twin], &page);
        assert_eq!(counts(&kept), [5252, 252, 252]);
        // Another page after the battle: the numbers say which group it is.
        let bar = card(Some(5100), 825.0, 934.0, 60.0);
        look(&mut kept, &[bar], &[bar]);
        assert_eq!(counts(&kept), [5100, 252, 252]);
        // Dragged elsewhere in the army: nothing is where it was.
        look(&mut kept, &[card(Some(5100), 380.0, 221.0, 80.0)], &[]);
        assert_eq!(counts(&kept), [5100, 252, 252]);
    }

    #[test]
    fn a_new_troop_takes_the_row_of_a_missing_one_once_the_list_is_full() {
        let mut game = Game::new();
        let names: Vec<&str> = Book::get()
            .troops
            .iter()
            .map(|troop| troop.name.as_str())
            .filter(|name| *name != KARUI && *name != MAGE)
            .collect();
        game.army.own = names[..MOST_GROUPS]
            .iter()
            .map(|name| Owned::new(name, Rank::Regular, 7))
            .collect();
        game.army.own[5].away = true;
        assert!(game.own(KARUI, 60, 0.0));
        assert!(game.own(MAGE, 9, 1.0));
        let kept: Vec<&str> = game.troops().iter().map(|one| one.0).collect();
        assert_eq!(kept.len(), MOST_GROUPS);
        assert!(kept.ends_with(&[KARUI, MAGE]));
        assert!(!kept.contains(&names[5]) && !kept.contains(&names[0]));
    }

    #[test]
    fn a_card_beside_the_mouse_adds_but_changes_nothing() {
        let mut game = Game::new();
        game.under = false;
        assert!(game.enemy(KARUI, 30, (0.0, 0.0)));
        assert!(game.enemy(MAGE, 9, (1.0, 0.0)));
        // Half under the sheet of the one the mouse is on, for as long as it stays there.
        for _ in 0..20 {
            assert!(!game.enemy(KARUI, 3, (0.0, 0.0)));
            assert!(!game.enemy(ARCHER, 18, (1.0, 0.0)));
        }
        assert_eq!(game.enemies(), [(KARUI, 30, false, 0), (MAGE, 9, false, 1)]);
        // It was the first reading that was wrong: the others stay.
        game.under = true;
        game.enemy(KARUI, 38, (0.0, 0.0));
        assert!(game.enemy(KARUI, 38, (0.0, 0.0)));
        assert_eq!(game.enemies(), [(KARUI, 38, false, 0), (MAGE, 9, false, 1)]);
    }

    #[test]
    fn another_battle_starts_although_two_of_its_cards_are_seen_at_once() {
        let mut army = Army::default();
        let mut now = Duration::from_secs(1);
        let mut look = |army: &mut Army, cards: &[Sighting<'_>]| {
            for _ in 0..4 {
                now += Duration::from_millis(100);
                army.look(cards, now, &mut |_, _| false);
            }
        };
        let beside = |seen: Sighting<'static>| Sighting {
            under: false,
            ..seen
        };
        let (first, second) = (76.0 * PITCH.0 + 600.0, 76.0 * 2.0 * PITCH.0 + 600.0);
        look(
            &mut army,
            &[
                card(KARUI, Some(30), 600.0, 500.0),
                beside(card(MAGE, Some(9), first, 500.0)),
            ],
        );
        assert_eq!(army.enemies.len(), 2);
        look(
            &mut army,
            &[
                beside(card(SOLDIER, Some(70), 600.0, 500.0)),
                card(ARCHER, Some(18), first, 500.0),
                beside(card(MAGE, Some(5), second, 500.0)),
            ],
        );
        let mut all: Vec<_> = army
            .enemies
            .iter()
            .map(|one| (one.count, one.column))
            .collect();
        all.sort_unstable();
        assert_eq!(all, [(5, 2), (18, 1), (70, 0)]);
    }

    #[test]
    fn a_siege_weapon_seen_with_the_troops_still_counts_once_the_enemy_is_seen() {
        let mut game = Game::new();
        game.army.start();
        game.own(SOLDIER, 152, 0.0);
        game.army.see_siege();
        game.enemy(KARUI, 40, (0.0, 0.0));
        assert!(game.army.has_siege());
        game.army.start();
        assert!(!game.army.has_siege());
    }

    #[test]
    fn what_the_player_corrected_holds_until_the_game_says_something_else() {
        let mut game = Game::new();
        game.army.own = vec![
            Owned::new(KARUI, Rank::Regular, 60),
            Owned::new(MAGE, Rank::Regular, 9),
        ];
        let place = SeenAt::Card(Spot {
            left: 6.0,
            top: 805.0,
            width: 149.0,
            height: 128.0,
        });
        let ranked = |rank| Sighting {
            side: Side::Own,
            rank: Some(rank),
            place,
            ..card(KARUI, Some(60), 0.0, 0.0)
        };
        let see = |army: &mut Army, seen: Sighting<'_>| {
            army.see(&seen, Duration::from_secs(1), &mut |_, _| false)
        };
        see(&mut game.army, ranked(Rank::Elite));
        assert!(game.army.correct(Side::Own, 0, KARUI, 60, Rank::Veteran));
        see(&mut game.army, ranked(Rank::Elite));
        assert_eq!(game.army.own[0].rank, Rank::Veteran);
        see(&mut game.army, ranked(Rank::Regular));
        assert_eq!(game.army.own[0].rank, Rank::Regular);

        // Said to be there by the player, although the mouse did not go over it.
        game.army.own.truncate(2);
        game.army.own[1].away = true;
        assert!(game.army.correct(Side::Own, 1, MAGE, 9, Rank::Regular));
        see(&mut game.army, ranked(Rank::Regular));
        assert!(!game.army.own[1].away);

        // The troops died, the player wrote it, then hired as many again.
        assert!(game.army.correct(Side::Own, 0, KARUI, 45, Rank::Regular));
        see(&mut game.army, ranked(Rank::Regular));
        assert_eq!(game.army.own[0].count, 45);
        let sheet = Sighting {
            sheet: Some(60),
            ..ranked(Rank::Regular)
        };
        for _ in 0..AGREED_AGAINST_SEVERAL {
            see(&mut game.army, sheet);
        }
        assert_eq!(game.army.own[0].count, 60);
    }

    #[test]
    fn a_number_written_by_the_player_is_not_misread_again() {
        let mut game = Game::new();
        game.own(KARUI, 18, 0.0);
        assert!(game.army.correct(Side::Own, 0, KARUI, 78, Rank::Veteran));
        for _ in 0..4 {
            assert!(!game.own(KARUI, 18, 0.0));
        }
        assert_eq!(game.troops(), [(KARUI, 78)]);
        assert_eq!(game.army.own[0].rank, Rank::Veteran);
        // Troops were lost: another number is read, again and again.
        for _ in 0..AGREED_AGAINST_SURE {
            game.own(KARUI, 60, 0.0);
        }
        assert_eq!(game.troops(), [(KARUI, 60)]);

        game.enemy(ARCHER, 18, (0.0, 0.0));
        game.enemy(CLEAVER, 15, (1.0, 1.0));
        assert!(game.army.correct(Side::Enemy, 0, ARCHER, 20, Rank::Regular));
        game.enemy(ARCHER, 18, (0.0, 0.0));
        game.enemy(SOLDIER, 12, (0.0, 1.0));
        assert_eq!(game.army.enemies.len(), 4);
        assert_eq!(game.enemies()[0], (ARCHER, 20, true, 0));

        // The page is late: what it speaks of is no longer there.
        assert!(!game.army.correct(Side::Own, 0, MAGE, 3, Rank::Regular));
        assert!(!game.army.remove(Side::Enemy, 9, ARCHER));
        assert!(game.army.remove(Side::Own, 0, KARUI));
        assert!(game.army.remove(Side::Enemy, 0, ARCHER));
        assert_eq!((game.army.own.len(), game.army.enemies.len()), (0, 3));
    }

    #[test]
    fn a_file_changed_by_hand_cannot_break_the_estimate() {
        let kept = r#"{"own":[{"troop":"Nobody","count":3},{"troop":"Karui Warrior","count":4294967295}],
            "battle":"Nowhere","enemies":[{"troop":"Karui Warrior","count":4,"back":false,"column":9}]}"#;
        let army = serde_json::from_str::<Army>(kept)
            .expect("an army")
            .checked();
        assert_eq!((army.own.len(), army.own[0].count), (1, MOST_TROOPS));
        assert_eq!((army.battle, army.enemies.len()), (None, 0));
    }
}
