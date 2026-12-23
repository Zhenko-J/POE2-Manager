//! A game `.build` file followed as the target build.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::ItemEvaluator;

const LIVE: &str = include_str!("../../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml");
const TARGET: &str =
    include_str!("../../poe2-build-io/tests/fixtures/live-witch-infernalist.build");

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn a_build_file_is_read_as_the_target_and_the_live_build_comes_back() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let mut evaluator = ItemEvaluator::start(&src, LIVE).expect("start PoB2");
    let live = evaluator.sheet().expect("live sheet");

    let target = evaluator
        .with_other_build(TARGET, LIVE, |engine| engine.sheet())
        .expect("target sheet");

    assert_ne!(target, live);
    assert!(!target.items.is_empty());
    assert!(!target.conversion_warnings.is_empty(), "guesses are said");
    assert_eq!(evaluator.sheet().expect("sheet after"), live);

    // Refused after PoB2 may have started: the live build must still be there.
    assert!(evaluator.set_build(r#"{"name": 3}"#).is_err());
    assert_eq!(evaluator.sheet().expect("sheet after refusal"), live);
}
