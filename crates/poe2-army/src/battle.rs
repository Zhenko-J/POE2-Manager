//! One battle, fought once: rounds in which every group strikes the group it can reach.
//!
//! The numbers of the traits are those of the game's texts. What the game does not say is written
//! as a constant here, and explained.

use serde::{Deserialize, Serialize};

use crate::book::Troop;

/// Places of a row; the battlefield has a front and a back row.
pub const COLUMNS: usize = 4;
const PLACES: usize = 2 * COLUMNS;
/// A battle still undecided then is lost: the game has no draw that pays.
const LAST_ROUND: u32 = 80;
/// Not said by the game: how much one strike of a group varies.
const LUCK: f64 = 0.25;
/// Not said by the game: how far our model may be from it, drawn once a battle and a side. It
/// keeps the chance honest when both armies are close.
const DOUBT: f64 = 0.18;
/// Not said by the game: share of the actions a daze prevents.
const DAZED: f64 = 0.35;
/// Not said by the game: life given back each round, and share of the damage leeched.
const REGENERATED: f64 = 0.04;
const LEECHED: f64 = 0.2;
/// Not said by the game: troops one shot from afar strikes. Their volleys and storms fall on an
/// area; with this many, a troop that shoots is worth what the game's own power says it is.
const STRUCK_FROM_AFAR: f64 = 4.0;
/// Not said by the game: share of the group's power a corpse gives to those who use it.
const CORPSES: f64 = 0.15;

/// Rank of the player's troops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rank {
    #[default]
    Regular,
    Veteran,
    Elite,
}

impl Rank {
    /// What a troop of this rank is worth in troops of the first: the game counts its power so.
    #[must_use]
    pub fn worth(self) -> f64 {
        match self {
            Self::Regular => 1.0,
            Self::Veteran => 1.5,
            Self::Elite => 2.0,
        }
    }
}

/// A place on the battlefield, seen from its own side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub back: bool,
    /// From 0 to 3; column 0 faces column 0 of the other side.
    pub column: usize,
}

impl Place {
    pub(crate) fn of(index: usize) -> Self {
        Self {
            back: index >= COLUMNS,
            column: index % COLUMNS,
        }
    }

    pub(crate) fn index(self) -> usize {
        self.column.min(COLUMNS - 1) + if self.back { COLUMNS } else { 0 }
    }

    fn row(self) -> usize {
        usize::from(self.back)
    }

    /// "Directly in front of, behind, left and right".
    fn is_adjacent(self, other: Self) -> bool {
        self.row().abs_diff(other.row()) + self.column.abs_diff(other.column) == 1
    }

    /// "In a line in front of, behind, left and right".
    fn is_aligned(self, other: Self) -> bool {
        self != other && (self.row() == other.row() || self.column == other.column)
    }

    /// Rows between two places of opposite sides: 1 when both are in front.
    fn rows_to(self, enemy: Self) -> usize {
        1 + self.row() + enemy.row()
    }
}

/// Troops of one kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group<'a> {
    pub troop: &'a Troop,
    pub count: u32,
    pub rank: Rank,
}

impl Group<'_> {
    #[must_use]
    pub fn power(&self) -> f64 {
        f64::from(self.troop.power) * f64::from(self.count) * self.rank.worth()
    }
}

/// An army on the battlefield: one group at most at each place.
pub(crate) type Army<'a> = [Option<Group<'a>>; PLACES];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Physical,
    Fire,
    Cold,
    Lightning,
    Unholy,
}

/// A group ready to fight.
#[derive(Debug, Clone)]
struct Fighter<'a> {
    troop: &'a Troop,
    side: usize,
    place: Place,
    /// Life of the whole group, and of one troop.
    whole: f64,
    each: f64,
    /// Damage of the whole group in a round.
    strike: f64,
    elements: Vec<Element>,
    intangible: bool,
    blocks: bool,
    /// Round of its first strike.
    starts: u32,
    reborn: bool,
    regenerates: bool,
    dazed: bool,
    leeches: bool,
    /// Enemies in the order it strikes them, with what its damage becomes against each.
    targets: Vec<(usize, f64)>,
}

/// How a battle ended, for the first side.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Outcome {
    pub won: bool,
    /// Share of its power left, less the share the other side has left: from -1 to 1.
    pub margin: f64,
    /// Share of each group that died, by place.
    pub lost: [f64; PLACES],
}

/// A small generator: the same battle always gives the same estimate.
pub(crate) struct Dice(u64);

impl Dice {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// Between 0 and 1.
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Around 1, `spread` away most of the time.
    fn around_one(&mut self, spread: f64) -> f64 {
        let sum: f64 = (0..4).map(|_| self.roll()).sum();
        (1.0 + (sum - 2.0) * spread * 1.73).max(0.05)
    }
}

/// Both armies with what their own and the other troops do to them, before the first round.
pub(crate) struct Battlefield<'a> {
    fighters: Vec<Fighter<'a>>,
}

impl<'a> Battlefield<'a> {
    pub(crate) fn new(own: &Army<'a>, enemy: &Army<'a>) -> Self {
        let sides = [own, enemy];
        let mut fighters = Vec::with_capacity(2 * PLACES);
        for (side, army) in sides.iter().enumerate() {
            let others = sides[1 - side];
            for (index, group) in army.iter().enumerate() {
                if let Some(group) = group.filter(|one| one.count > 0) {
                    fighters.push(prepare(group, side, Place::of(index), army, others));
                }
            }
        }
        let targets: Vec<_> = fighters
            .iter()
            .map(|one| targets_of(one, &fighters))
            .collect();
        for (fighter, targets) in fighters.iter_mut().zip(targets) {
            fighter.targets = targets;
        }
        Self { fighters }
    }

    pub(crate) fn fight(&self, dice: &mut Dice) -> Outcome {
        const MOST: usize = 2 * PLACES;
        let fighters = &self.fighters;
        let mut lives = [0.0_f64; MOST];
        let mut reborn = [false; MOST];
        for (index, one) in fighters.iter().enumerate() {
            (lives[index], reborn[index]) = (one.whole, one.reborn);
        }
        let sides = [dice.around_one(DOUBT), dice.around_one(DOUBT)];
        for round in 0..LAST_ROUND {
            let (mut blows, mut leeched) = ([0.0_f64; MOST], [0.0_f64; MOST]);
            let mut stands = [false; 2];
            for (index, fighter) in fighters.iter().enumerate() {
                if lives[index] <= 0.0 {
                    continue;
                }
                stands[fighter.side] = true;
                if round < fighter.starts || (fighter.dazed && dice.roll() < DAZED) {
                    continue;
                }
                let target = fighter.targets.iter().find(|one| lives[one.0] > 0.0);
                let Some((target, effect)) = target else {
                    continue;
                };
                let alive = (lives[index] / fighter.each).ceil() * fighter.each / fighter.whole;
                let blow = fighter.strike
                    * alive.min(1.0)
                    * effect
                    * sides[fighter.side]
                    * dice.around_one(LUCK);
                blows[*target] += blow;
                if fighter.leeches {
                    leeched[index] = blow * LEECHED;
                }
            }
            if stands != [true; 2] {
                break;
            }
            for (index, fighter) in fighters.iter().enumerate() {
                let life = &mut lives[index];
                if *life <= 0.0 {
                    continue;
                }
                *life = (*life - blows[index] + leeched[index]).min(fighter.whole);
                if *life <= 0.0 && reborn[index] {
                    *life = fighter.whole;
                    reborn[index] = false;
                } else if *life > 0.0 && fighter.regenerates {
                    *life = (*life + fighter.whole * REGENERATED).min(fighter.whole);
                }
            }
        }
        outcome(fighters, &lives)
    }
}

fn outcome(fighters: &[Fighter<'_>], lives: &[f64]) -> Outcome {
    let left = |side: usize| {
        let (mut left, mut all) = (0.0, 0.0);
        for (one, life) in fighters
            .iter()
            .zip(lives)
            .filter(|(one, _)| one.side == side)
        {
            let worth = one.whole * one.strike;
            all += worth.sqrt();
            left += worth.sqrt() * (life / one.whole).max(0.0);
        }
        if all > 0.0 { left / all } else { 0.0 }
    };
    let mut lost = [0.0; PLACES];
    for (one, life) in fighters.iter().zip(lives).filter(|(one, _)| one.side == 0) {
        let dead = 1.0 - (life / one.whole).clamp(0.0, 1.0);
        // "Not removed from army on death", and "Dies at the end of battle".
        lost[one.place.index()] = if one.troop.has("NeverRemoved") {
            0.0
        } else if one.troop.has("AlwaysRemoved") {
            1.0
        } else {
            dead
        };
    }
    let (own, enemy) = (left(0), left(1));
    Outcome {
        won: own > 0.0 && enemy <= 0.0,
        margin: own - enemy,
        lost,
    }
}

fn is_melee(troop: &Troop) -> bool {
    troop.is("Melee")
}

/// A group with all that changes its life and its damage: "more" multiplies.
fn prepare<'a>(
    group: Group<'a>,
    side: usize,
    place: Place,
    army: &Army<'a>,
    others: &Army<'a>,
) -> Fighter<'a> {
    let troop = group.troop;
    let around = |army: &Army<'a>| {
        army.iter()
            .enumerate()
            .filter_map(|(index, one)| Some((Place::of(index), (*one)?)))
            .filter(|(_, one)| one.count > 0)
            .collect::<Vec<_>>()
    };
    let allies: Vec<_> = around(army)
        .into_iter()
        .filter(|(at, _)| *at != place)
        .collect();
    let enemies = around(others);
    let next_to = |name: &str| {
        allies
            .iter()
            .any(|(at, one)| at.is_adjacent(place) && one.troop.has(name))
    };
    let in_line = |name: &str| {
        allies
            .iter()
            .any(|(at, one)| at.is_aligned(place) && one.troop.has(name))
    };
    let behind = |name: &str| {
        !place.back
            && allies
                .iter()
                .any(|(at, one)| at.back && at.column == place.column && one.troop.has(name))
    };
    // Both sides face each other column by column: the columns count, whatever the row.
    let faced = |name: &str| {
        enemies
            .iter()
            .any(|(at, one)| at.column == place.column && one.troop.has(name))
    };

    let count = f64::from(group.count) * group.rank.worth();
    let (mut life, mut damage) = (troop.life, troop.damage);
    if next_to("BuffAlliedLife") {
        life *= 1.5;
    }
    if faced("SiphoningShot") {
        life *= 0.5;
    }
    if troop.has("Vampiric") {
        let others = allies
            .iter()
            .filter(|(_, one)| one.troop.has("Vampiric"))
            .count();
        let more = 1.0 + 0.2 * others as f64;
        life *= more;
        damage *= more;
    }
    if troop.has("Unleashed") && !allies.iter().any(|(at, _)| at.is_adjacent(place)) {
        life *= 2.0;
        damage *= 2.0;
    }
    damage += allies
        .iter()
        .filter(|(at, one)| at.is_aligned(place) && one.troop.has("Motivating"))
        .map(|(_, one)| one.troop.damage)
        .sum::<f64>();
    if behind("BuffsAllies") {
        damage *= 2.0;
    }
    if in_line("MotivatingPercent") {
        damage *= 1.5;
    }
    if troop.reach >= 200 {
        damage *= STRUCK_FROM_AFAR;
    }
    if troop.has("HitsTwice") {
        damage *= 2.0;
    }
    if troop.has("ExplodesCorpse") || troop.has("SummonsFromCorpse") {
        let denied = enemies.iter().any(|(_, one)| one.troop.has("Consecrates"));
        damage *= if denied { 1.0 } else { 1.0 + CORPSES };
    }

    let mut elements = Vec::new();
    let empowered = |name: &str| is_melee(troop) && next_to(name);
    if troop.has("DamageFire") || empowered("EmpowersMeleeWithFire") {
        elements.push(Element::Fire);
    }
    if troop.has("DamageLightning") || empowered("EmpowersWithLightning") {
        elements.push(Element::Lightning);
    }
    if troop.has("DamageCold") {
        elements.push(Element::Cold);
    }
    if troop.has("UnholyMagic") {
        elements.push(Element::Unholy);
    }
    if elements.is_empty() {
        elements.push(Element::Physical);
    }

    // The longer the reach, the earlier the first strike; a back row in contact has to walk.
    let starts = match troop.reach {
        400.. => 0,
        200.. => 1,
        100.. => 2,
        _ => 3 + u32::from(place.back),
    };
    let far = place.back;
    let dazed = !troop.has("Unstoppable")
        && enemies.iter().any(|(_, one)| {
            one.troop
                .has(if far { "DazeRanged" } else { "DazesFrontline" })
        });
    let whole = life * count;
    Fighter {
        troop,
        side,
        place,
        whole,
        each: whole / f64::from(group.count),
        strike: damage * count,
        elements,
        intangible: troop.has("Intangible") || behind("AlliesIntangible"),
        blocks: troop.has("BlocksRanged") && !faced("ArmourBreaking"),
        starts,
        reborn: next_to("Rebirth"),
        regenerates: next_to("Healing") && !faced("PreventsHealing"),
        leeches: troop.has("Lifesteal") && !faced("PreventsHealing"),
        dazed,
        targets: Vec::new(),
    }
}

/// The nearest enemy first, in front rather than aside; the furthest for those who aim at the
/// back.
fn targets_of(fighter: &Fighter<'_>, all: &[Fighter<'_>]) -> Vec<(usize, f64)> {
    let far = fighter.troop.has("TargetsBackLine");
    let mut enemies: Vec<_> = all
        .iter()
        .enumerate()
        .filter(|(_, one)| one.side != fighter.side)
        .collect();
    enemies.sort_by_key(|(_, one)| {
        let rows = fighter.place.rows_to(one.place);
        let aside = fighter.place.column.abs_diff(one.place.column);
        (if far { 4 - rows } else { rows }, aside)
    });
    enemies
        .into_iter()
        .map(|(index, one)| (index, effect(fighter, one)))
        .collect()
}

/// What the attacker's damage becomes against this target.
fn effect(from: &Fighter<'_>, to: &Fighter<'_>) -> f64 {
    let mut more = 1.0;
    for (name, tag) in [
        ("EffectiveBeasts", "Beast"),
        ("EffectiveHumans", "Human"),
        ("EffectiveUndead", "Undead"),
        ("EffectiveLightweight", "Lightweight"),
        ("EffectiveGargantuan", "Gargantuan"),
    ] {
        if from.troop.has(name) && to.troop.is(tag) {
            more *= 2.0;
        }
    }
    // The best of its elements: the game does not say how several are shared.
    more *= from
        .elements
        .iter()
        .map(|element| resisted(*element, to))
        .fold(0.0, f64::max);
    if to.blocks && !is_melee(from.troop) {
        more *= 0.25;
    }
    more
}

fn resisted(element: Element, to: &Fighter<'_>) -> f64 {
    let known = |name: &str| to.troop.resistances.iter().any(|one| one == name);
    let of = |resistant: &str, vulnerable: &str| {
        (if known(resistant) { 0.5 } else { 1.0 }) * (if known(vulnerable) { 2.0 } else { 1.0 })
    };
    match element {
        Element::Fire => of("FireResistant", "FireVulnerable"),
        Element::Cold => of("ColdResistant", "ColdVulnerable"),
        Element::Lightning => of("LightningResistant", "LightningVulnerable"),
        Element::Unholy if to.troop.has("ImmunityUndeadMagic") => 0.0,
        Element::Unholy => 1.0,
        Element::Physical if to.intangible => 0.1,
        Element::Physical if to.troop.has("Sturdy") => 0.5,
        Element::Physical => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Book;

    fn group(name: &str, count: u32) -> Group<'static> {
        Group {
            troop: Book::get().troop(name).expect("a troop of the game"),
            count,
            rank: Rank::Regular,
        }
    }

    fn army(groups: &[(usize, &str, u32)]) -> Army<'static> {
        let mut army: Army<'static> = [None; PLACES];
        for (place, name, count) in groups {
            army[*place] = Some(group(name, *count));
        }
        army
    }

    fn margin(own: &[(usize, &str, u32)], enemy: &[(usize, &str, u32)]) -> f64 {
        let field = Battlefield::new(&army(own), &army(enemy));
        let mut dice = Dice::new(7);
        (0..200).map(|_| field.fight(&mut dice).margin).sum::<f64>() / 200.0
    }

    #[test]
    fn two_equal_armies_are_equal() {
        let same = [(0, "Ezomyte Soldier", 10), (4, "Ezomyte Sharpshooter", 10)];
        assert!(margin(&same, &same).abs() < 0.12);
    }

    #[test]
    fn more_troops_do_better() {
        let enemy = [(0, "Ezomyte Soldier", 10)];
        assert!(margin(&[(0, "Ezomyte Soldier", 15)], &enemy) > 0.3);
        assert!(margin(&[(0, "Ezomyte Soldier", 6)], &enemy) < -0.3);
    }

    #[test]
    fn traits_change_the_battle_as_the_game_says() {
        // Shields stop arrows.
        let archers = [(0, "Ezomyte Longbowman", 10)];
        let shields = margin(&[(0, "Ezomyte Soldier", 10)], &archers);
        assert!(shields > margin(&[(0, "Faridun Swordsman", 7)], &archers));
        // Horns help those in line only.
        let enemy = [(0, "Karui Warrior", 20)];
        let near = [(0, "Karui Warrior", 17), (1, "Ancestral Hornbearer", 3)];
        let away = [(0, "Karui Warrior", 17), (5, "Ancestral Hornbearer", 3)];
        assert!(margin(&near, &enemy) > margin(&away, &enemy) + 0.1);
        // Unholy magic does nothing to a Royal Knight.
        let priests = [(0, "Spined Necromancer", 8)];
        assert!(margin(&[(0, "Royal Knight", 4)], &priests) > 0.9);
    }

    #[test]
    fn martyrs_die_and_the_undying_stay() {
        let own = army(&[
            (0, "Bloodbound Axewielder", 40),
            (1, "Execratus Poleaxe", 40),
        ]);
        let field = Battlefield::new(&own, &army(&[(0, "Skulking Ghoul", 5)]));
        let end = field.fight(&mut Dice::new(3));
        assert!(end.won);
        assert_eq!((end.lost[0], end.lost[1]), (1.0, 0.0));
    }
}
