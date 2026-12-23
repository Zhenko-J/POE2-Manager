//! A target that PoB2 refuses late must not leave the engine on the wrong build.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::ItemEvaluator;

const FIXTURE: &str = "../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml";
/// Well-formed, so PoB2's up-front check accepts it, but not a usable build: PoB2 refuses
/// it after it started loading (the spec lacks its ascendancy attributes) and PoB2 is left
/// without a usable build until another one is loaded.
const LATE_REFUSED: &str =
    r#"<PathOfBuilding2><Build/><Tree><Spec nodes="abc" classId="99"/></Tree></PathOfBuilding2>"#;

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn a_target_refused_late_by_pob2_leaves_the_engine_on_the_live_build() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let live_xml = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE))
        .expect("fixture");
    let mut evaluator = ItemEvaluator::start(&src, &live_xml).expect("start PoB2");
    let live = evaluator.sheet().expect("live sheet");
    let live_tree = evaluator.passive_tree().expect("live tree");

    let outcome = evaluator.with_other_build(LATE_REFUSED, &live_xml, |engine| engine.sheet());
    let refused_directly = evaluator.set_build(LATE_REFUSED);

    assert!(outcome.is_err(), "PoB2 should refuse the build");
    assert!(refused_directly.is_err(), "PoB2 should refuse the build");
    assert_eq!(evaluator.sheet().expect("sheet after"), live);
    assert_eq!(evaluator.passive_tree().expect("tree after"), live_tree);
}
