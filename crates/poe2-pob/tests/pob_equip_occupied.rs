//! Regression: on a **complete** build, equipping an item must replace the one in
//! the slot. On its own PoB2 only equips into an empty slot; without the explicit
//! replacement (`poe2_equip_item`), the item stayed in the list and the stats did
//! not move (`poe2 bis` and `poe2 item` showed zero deltas).
//!
//! Separate file: a single PoB2 engine per process.

use std::path::PathBuf;

use poe2_pob::PobEngine;

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn an_item_replaces_the_one_in_an_occupied_slot() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let xml = std::fs::read_to_string(dir.join("witch-infernalist-lvl80.xml")).expect("build");
    let amulet = std::fs::read_to_string(dir.join("rare-amulet.txt")).expect("item");
    let engine = PobEngine::start(&src).expect("PoB2 start-up");
    engine.load_build_xml(&xml, "base").expect("build");
    let before = engine.stats().expect("stats");

    let with_item = engine
        .stats_with_item(&xml, "base", &amulet)
        .expect("equipped");

    assert!(
        with_item.life > before.life && with_item.energy_shield > before.energy_shield,
        "life {} → {}, ES {} → {}",
        before.life,
        with_item.life,
        before.energy_shield,
        with_item.energy_shield
    );
    let slot = engine.equip_item(&amulet).expect("slot");
    assert_eq!(slot, "Amulet", "the replaced slot is announced");

    engine.load_build_xml(&xml, "base").expect("build");
    let ring = std::fs::read_to_string(dir.join("rare-ring.txt")).expect("ring");
    let ring_slot = engine.equip_item(&ring).expect("ring equipped");
    assert!(ring_slot.starts_with("Ring"), "{ring_slot}");

    engine.load_build_xml(&xml, "base").expect("build");
    let jewel = std::fs::read_to_string(dir.join("rare-jewel.txt")).expect("jewel");
    let error = engine.equip_item(&jewel).expect_err("jewel without a slot");
    assert!(error.to_string().contains("no compatible slot"), "{error}");

    let again = engine
        .stats_with_item(&xml, "base", &amulet)
        .expect("replayed");
    assert_eq!(
        with_item, again,
        "each evaluation starts again from the original build"
    );
}
