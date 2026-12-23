//! How each troop does against the enemies of the campaign at equal power, behind or beside as much
//! power of Ezomyte Cleavers: a troop far from the middle shows a trait the model reads wrongly,
//! or a troop worth having.

use poe2_army::{Book, Group, Place, Rank, advise};

fn main() {
    let book = Book::get();
    let Some(cleaver) = book.troop("Ezomyte Cleaver") else {
        return;
    };
    let everywhere: Vec<_> = (0..8)
        .map(|index| {
            Some(Place {
                back: index > 3,
                column: index % 4,
            })
        })
        .collect();
    let mut rows = Vec::new();
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for troop in &book.troops {
        let mut sum = 0_u32;
        let battles = book.battles.iter().step_by(4);
        let count = u32::try_from(battles.len()).unwrap_or(1);
        for battle in battles {
            let power: u32 = battle
                .enemies
                .iter()
                .filter_map(|one| Some(one.count * book.troop(&one.troop)?.power))
                .sum();
            // Eight groups, as strong together as the enemy.
            let group = |troop: &'static poe2_army::Troop| Group {
                troop,
                count: (power / (8 * troop.power)).max(1),
                rank: Rank::Regular,
            };
            let (own, other) = (group(troop), group(cleaver));
            let army = [other, other, other, other, own, own, own, own];
            if let Some(advice) = advise(book, &army, &everywhere, &battle.enemies, 8) {
                sum += u32::from(advice.chance);
            }
        }
        let average = sum / count;
        if troop.reach >= 200 {
            &mut far
        } else {
            &mut near
        }
        .push(average);
        rows.push((average, troop.name.as_str(), troop.traits.join(" ")));
    }
    rows.sort_unstable();
    for (chance, name, traits) in rows {
        println!("{chance:>3} %  {name:<28} {traits}");
    }
    for (name, all) in [("in contact", near), ("from afar", far)] {
        let count = u32::try_from(all.len()).unwrap_or(1).max(1);
        println!("{name}: {} % on average", all.iter().sum::<u32>() / count);
    }
}
