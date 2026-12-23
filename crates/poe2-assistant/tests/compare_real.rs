//! Live-versus-target comparison on the real PoB2 engine: the Witch Infernalist fixture
//! against a copy with one item and one support gem removed.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::{
    ItemEvaluator,
    compare::{GearStatus, SkillStatus, compare_sheets},
};

const FIXTURE: &str = "../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml";
const BELT_SLOT: &str = r#"<Slot itemId="4" itemPbURL="" name="Belt"/>"#;
const NO_BELT_SLOT: &str = r#"<Slot itemId="0" itemPbURL="" name="Belt"/>"#;
const REMOVED_SUPPORT: &str = "Lightning Attunement";

/// The fixture without its belt and without the Lightning Attunement support gem.
fn modified(xml: &str) -> String {
    assert!(
        xml.contains(BELT_SLOT),
        "fixture changed: belt slot not found"
    );
    let lines: Vec<&str> = xml
        .lines()
        .filter(|line| !line.contains(&format!("nameSpec=\"{REMOVED_SUPPORT}\"")))
        .collect();
    assert_eq!(
        lines.len() + 1,
        xml.lines().count(),
        "exactly one gem line removed"
    );
    lines.join("\n").replace(BELT_SLOT, NO_BELT_SLOT)
}

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn the_comparison_finds_exactly_the_removed_belt_and_support_gem() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let live_xml = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE))
        .expect("fixture");
    let target_xml = modified(&live_xml);
    let mut evaluator = ItemEvaluator::start(&src, &live_xml).expect("start PoB2");
    let live = evaluator.sheet().expect("live sheet");

    let target = evaluator
        .with_other_build(&target_xml, &live_xml, |engine| engine.sheet())
        .expect("target sheet");
    let live_again = evaluator.sheet().expect("live sheet after");
    let comparison = compare_sheets(&live, &target);

    assert_eq!(live_again, live, "the engine is back on the live build");
    assert_eq!(target.items.len(), 14, "the target has no belt");
    let changed: Vec<(&str, GearStatus)> = comparison
        .gear
        .iter()
        .filter(|diff| diff.status != GearStatus::Same)
        .map(|diff| (diff.slot.as_str(), diff.status))
        .collect();
    assert_eq!(changed, [("Belt", GearStatus::EmptyInTarget)]);
    assert_eq!(comparison.gear.len(), 15);

    let differing: Vec<_> = comparison
        .skills
        .iter()
        .filter(|skill| {
            skill.status != SkillStatus::Matched
                || !skill.to_add.is_empty()
                || !skill.to_remove.is_empty()
                || !skill.gem_gaps.is_empty()
        })
        .collect();
    // The belt's "Physical Thorns damage" is what grants the Thorns group: removing the
    // belt removes that skill from the target too.
    let summary: Vec<(&str, SkillStatus)> = differing
        .iter()
        .map(|skill| (skill.skill.as_str(), skill.status))
        .collect();
    assert_eq!(
        summary,
        [
            ("Skeletal Storm Mage", SkillStatus::Matched),
            ("Thorns", SkillStatus::LiveOnly)
        ],
        "{differing:?}"
    );
    assert_eq!(differing[0].to_remove, [REMOVED_SUPPORT]);
    assert!(differing[0].to_add.is_empty() && differing[0].gem_gaps.is_empty());

    let life = comparison
        .stats
        .iter()
        .find(|s| s.id == "life")
        .expect("life");
    assert_eq!(life.live.round(), 1408.0);
}
