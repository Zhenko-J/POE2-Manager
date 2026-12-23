//! Character sheet on the real PoB2 engine, with the Witch Infernalist fixture.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::{ItemEvaluator, sheet::GRID_SLOTS};

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn the_sheet_of_the_infernalist_fixture_has_character_items_stats_and_skills() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml");
    let xml = std::fs::read_to_string(fixture).expect("fixture");
    let evaluator = ItemEvaluator::start(&src, &xml).expect("start PoB2");

    let sheet = evaluator.sheet().expect("sheet");

    assert_eq!(sheet.character.class_name, "Witch");
    assert_eq!(sheet.character.ascendancy.as_deref(), Some("Infernalist"));
    assert_eq!(sheet.character.level, 80);
    assert_eq!(
        sheet.character.main_skill.as_deref(),
        Some("Skeletal Storm Mage")
    );
    assert_eq!(sheet.items.len(), 15);
    assert_eq!(sheet.defences.life.round(), 1408.0);
    let slots: Vec<&str> = sheet.items.iter().map(|item| item.slot.as_str()).collect();
    for slot in GRID_SLOTS {
        assert!(
            slots.contains(&slot),
            "grid slot {slot} missing from {slots:?}"
        );
    }
    for slot in ["Flask 1", "Flask 2", "Charm 1", "Charm 2", "Charm 3"] {
        assert!(slots.contains(&slot), "{slot} missing from {slots:?}");
    }
    assert_eq!(sheet.grid_slots, GRID_SLOTS.to_vec());
    assert!(sheet.stale_warning.is_none());
    assert!(!sheet.skill_groups.is_empty());
    assert!(sheet.skill_groups.iter().any(|g| g.is_main));
}
