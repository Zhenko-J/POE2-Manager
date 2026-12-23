//! The advice for a slot comes from PoB2's own trade query generator (ADR-0001).
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_pob::PobEngine;

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn pob2_finds_what_improves_a_slot_and_leaves_the_build_alone() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/witch-infernalist-lvl80.xml");
    let xml = std::fs::read_to_string(fixture).expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 starts");
    engine.load_build_xml(&xml, "base").expect("build");
    let before = engine.stats().expect("stats");

    // The belt of this minion build has no minion level: that is the first thing to find.
    let belt = engine.slot_upgrades("Belt", 0.5, 0.5).expect("belt");
    let best = &belt.mods[0];
    assert!(best.text.contains("Level of all Minion Skills"), "{best:?}");
    assert!(best.damage > 0.0 && best.survival == 0.0, "{best:?}");
    assert!(belt.query.expect("query").contains("accessory.belt"));

    // The helmet has runes: they must be kept as they are, not piled up at each try.
    let helmet = engine.slot_upgrades("Helmet", 0.5, 0.5).expect("helmet");
    let best = helmet.best.expect("best item");
    let example = helmet.example.expect("example");
    let total = |mods: &[poe2_model::ModGain]| mods.iter().map(|m| m.survival).sum::<f64>();
    assert!((1..=6).contains(&best.mods.len()), "{best:?}");
    assert!(total(&best.mods) > total(&example.mods), "higher tiers");
    let example = example.text;
    let affixes = example
        .lines()
        .filter(|l| l.starts_with("{custom}"))
        .count();
    assert!((1..=8).contains(&affixes), "{example}");
    let runes = example.lines().filter(|l| l.contains("{rune}")).count();
    assert!((1..=3).contains(&runes), "{example}");

    assert_eq!(
        engine.stats().expect("stats"),
        before,
        "the advice does not touch the build"
    );
    engine
        .equip_item_in(&example, "Helmet")
        .expect("the example can be worn");

    // Asking for damage only must not recommend a resistance.
    engine.load_build_xml(&xml, "base").expect("build");
    let damage = engine.slot_upgrades("Ring 1", 1.0, 0.0).expect("ring");
    assert!(damage.mods.iter().all(|m| m.damage > 0.0), "{damage:?}");

    assert!(engine.slot_upgrades("Nowhere", 0.5, 0.5).is_err());
}
