//! Every change tried on a copy is read again by the real PoB2.
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_advisor::Focus;
use poe2_assistant::{ItemEvaluator, workbench::Wish};
use poe2_model::SureSource;

const DETAILED: &str = "Item Class: Rings
Rarity: Rare
Doom Loop
Sapphire Ring
--------
Requires: Level 40
--------
Item Level: 60
--------
{ Implicit Modifier - Elemental, Cold, Resistance }
+25(20-30)% to Cold Resistance
--------
{ Prefix Modifier \"Robust\" (Tier: 5) - Life }
+55(40-59) to maximum Life
{ Suffix Modifier \"of the Magma\" (Tier: 3) - Elemental, Fire, Resistance }
+38(36-40)% to Fire Resistance";
const JEWEL: &str = "Rarity: Rare
Test Jewel
Ruby
--------
Item Level: 80
--------
15% increased Fire Damage";

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn a_changed_item_is_the_one_that_was_asked_for() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml");
    // With the jewel socket next to the passives taken.
    let xml = std::fs::read_to_string(fixture).expect("fixture").replacen(
        "nodes=\"",
        "nodes=\"28544,",
        1,
    );
    let evaluator = ItemEvaluator::start(&src, &xml).expect("start PoB2");
    let measure = |text: &str, slot: &str| {
        evaluator
            .craft_pool(text, Some(slot), Focus::Balanced)
            .unwrap_or_else(|error| panic!("{error:#}\n{text}"))
    };

    // The detailed copy: remove, replace and improve, then read the names again.
    let pool = measure(DETAILED, "Ring 1");
    let bench = pool.workbench(None);
    assert_eq!(bench.affixes[0].range, Some([40.0, 59.0, 55.0]));
    assert!(
        bench
            .choices
            .iter()
            .any(|c| c.only_from.as_deref() == Some("Runic Alloy"))
    );
    let mut tried = 0;
    for choice in bench
        .choices
        .iter()
        .filter(|c| c.side == "prefix")
        .step_by(2)
    {
        let wish = Wish::Replace {
            index: 0,
            id: choice.id.clone(),
            level: choice.tiers[0].level,
        };
        let view = pool.plan(DETAILED, &wish, None);
        assert!(view.refusal.is_none() || view.ways.is_empty());
        let Some(after) = view.after else { continue };
        let again = evaluator
            .craft(&after, Some("Ring 1"), Focus::Balanced)
            .expect("changed ring");
        assert_eq!(again.affixes.len(), 2, "{after}\n{again:?}");
        assert!(again.unread.is_empty(), "{after}\n{:?}", again.unread);
        tried += 1;
    }
    assert!(tried > 7, "{tried}");
    let better = Wish::Improve {
        index: 0,
        value: 59.0,
    };
    let after = pool.plan(DETAILED, &better, None).after.expect("improved");
    let again = evaluator.craft(&after, Some("Ring 1"), Focus::Balanced);
    assert_eq!(
        again.expect("ring").affixes[0].effect.text,
        "+59 to maximum Life"
    );

    // What the character wears, in PoB2's own format.
    for worn in evaluator.sheet().expect("sheet").items {
        if worn.rarity != "rare" && worn.rarity != "magic" {
            continue;
        }
        let before = evaluator
            .craft(&worn.raw, Some(&worn.slot), Focus::Balanced)
            .expect("worn item");
        if before.affixes.is_empty() || worn.slot != "Belt" && worn.slot != "Boots" {
            continue;
        }
        let pool = measure(&worn.raw, &worn.slot);
        let view = pool.plan(&worn.raw, &Wish::Remove { index: 0 }, None);
        let after = view
            .after
            .unwrap_or_else(|| panic!("{:?}\n{}", view.refusal, worn.raw));
        let left = evaluator
            .craft(&after, Some(&worn.slot), Focus::Balanced)
            .expect("changed item");
        assert_eq!(left.affixes.len() + 1, before.affixes.len(), "{after}");
    }

    // Jewels take liquid emotions; waystones are read without PoB2.
    let jewel = evaluator
        .craft_pool(JEWEL, None, Focus::Balanced)
        .expect("jewel");
    let emotions = jewel.item.essences.iter();
    let emotions = emotions.filter(|e| e.source == SureSource::Emotion);
    assert!(emotions.count() > 5, "{:?}", jewel.item.essences);
    assert_eq!((jewel.item.max_prefix, jewel.item.max_suffix), (2, 2));

    let waystone = "Item Class: Waystones\nRarity: Rare\nX\nWaystone (Tier 15)\n--------\n{ Prefix Modifier \"A\" }\n12(10-15)% increased Y";
    let report = evaluator
        .craft(waystone, None, Focus::Balanced)
        .expect("waystone");
    assert_eq!((report.slot.as_str(), report.affixes.len()), ("", 1));
}
