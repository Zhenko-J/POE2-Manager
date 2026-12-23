//! Builds and items that used to be misread, on the real PoB2.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_advisor::{Focus, Verdict};
use poe2_assistant::ItemEvaluator;

const FIXTURE: &str = "../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml";
const RUBY_CHARM: &str = "Item Class: Charms
Rarity: Magic
Ruby Charm of the Doctor
--------
Lasts 4 Seconds
Consumes 40 of 80 Charges on use
Currently has 80 Charges
+25% to Fire Resistance
--------
Requires: Level 5
--------
Item Level: 65
--------
Used when you take Fire damage from a Hit (implicit)
--------
Recover 100 Life when Used
--------
Note: ~price 1 exalted";
const PLAIN_ROBE: &str = "Item Class: Body Armours
Rarity: Rare
Foe Guardian
Votive Raiment
--------
Requires: Level 92
--------
Item Level: 70
--------
+80 to maximum Life";

/// `xml` with `from` changed into `to`, which must be there.
fn changed(xml: &str, from: &str, to: &str) -> String {
    assert!(xml.contains(from), "not in the fixture: {from}");
    xml.replacen(from, to, 1)
}

/// The same character with its weapons in the second set, in use.
fn second_set(xml: &str) -> String {
    let mut moved = changed(
        xml,
        r#"title="Default" weaponSet="1""#,
        r#"title="Default" weaponSet="2""#,
    );
    for (item, slot) in [("1", "Weapon 1"), ("11", "Weapon 2")] {
        let line =
            |id: &str, name: &str| format!(r#"<Slot itemId="{id}" itemPbURL="" name="{name}"/>"#);
        moved = changed(&moved, &line(item, slot), &line("0", slot));
        let swap = format!("{slot} Swap");
        moved = changed(&moved, &line("0", &swap), &line(item, &swap));
    }
    moved
}

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn awkward_builds_and_items_are_read_as_the_game_means_them() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let xml = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE))
        .expect("fixture");
    let mut evaluator = ItemEvaluator::start(&src, &xml).expect("start PoB2");
    let base = *evaluator.base_stats();
    let gear = evaluator.sheet().expect("sheet").items;

    // A build PoB2 cannot read leaves the character in use, whatever PoB2 broke on the way.
    let newer = changed(&xml, r#"treeVersion=""#, r#"treeVersion="9"#);
    let without_level = changed(
        &xml,
        r#"SkillGemSkeletalStormMage" level="17""#,
        r#"SkillGemSkeletalStormMage""#,
    );
    for (build, reason) in [
        (&newer, "newer Path of Building 2"),
        (&without_level, "refused"),
    ] {
        let error = format!("{:#}", evaluator.set_build(build).expect_err("refused"));
        assert!(
            error.contains(reason) && !error.contains("restart the app"),
            "{error}"
        );
        assert_eq!(evaluator.sheet().expect("still there").items, gear);
    }

    // What is hidden, or out of reach, is said.
    let hidden = "Item Class: Rings\nRarity: Rare\nSapphire Ring\n--------\nUnidentified";
    let error = evaluator
        .evaluate(hidden, Focus::Balanced)
        .expect_err("hidden");
    assert!(
        format!("{error:#}").contains("identify it first"),
        "{error:#}"
    );
    let robe = evaluator
        .evaluate(PLAIN_ROBE, Focus::Balanced)
        .expect("robe");
    assert!(
        robe.comparison.new_alerts[0].message.contains("level 92"),
        "{robe:?}"
    );
    // It has no rune: it is measured with those of the armour it replaces, and says so.
    assert!(robe.borrowed);

    // A charm is compared with an empty slot switched on, and its own lines are not affixes.
    let exposed = changed(
        &xml,
        r#"<Slot active="true" itemId="8" itemPbURL="" name="Charm 1"/>"#,
        r#"<Slot itemId="0" itemPbURL="" name="Charm 1"/>"#,
    );
    let exposed = changed(
        &exposed,
        r#"<Slot itemId="6" itemPbURL="" name="Ring 2"/>"#,
        r#"<Slot itemId="0" itemPbURL="" name="Ring 2"/>"#,
    );
    evaluator
        .set_build(&exposed)
        .expect("without a charm nor a ring");
    let charm = evaluator
        .evaluate(RUBY_CHARM, Focus::Balanced)
        .expect("charm");
    assert_eq!(
        (charm.slot.as_str(), charm.comparison.verdict),
        ("Charm 1", Verdict::Upgrade)
    );
    let advice = evaluator
        .craft(RUBY_CHARM, None, Focus::Balanced)
        .expect("charm");
    assert_eq!(advice.unread, Vec::<String>::new());
    assert_eq!(advice.affixes.len(), 1, "{:?}", advice.affixes);

    // The second weapon set in use: the same numbers, and the same advice on the weapon.
    evaluator.set_build(&second_set(&xml)).expect("second set");
    assert_eq!(*evaluator.base_stats(), base);
    assert_eq!(evaluator.sheet().expect("sheet").items, gear);
    let sceptre = &gear
        .iter()
        .find(|item| item.slot == "Weapon 1")
        .expect("weapon")
        .raw;
    let advice = evaluator
        .craft(sceptre, Some("Weapon 1"), Focus::Balanced)
        .expect("sceptre");
    assert!(
        advice
            .affixes
            .iter()
            .any(|affix| affix.effect.damage.is_some_and(|gain| gain > 1.0)),
        "{:?}",
        advice.affixes
    );
    let found = evaluator
        .slot_upgrades("Weapon 1", Focus::Balanced)
        .expect("search");
    assert!(
        !found.mods.is_empty(),
        "nothing found for the weapon in use"
    );
}
