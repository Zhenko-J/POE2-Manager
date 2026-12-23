//! When PoB2 cannot even go back to the live build, the evaluator must say so instead of
//! answering from whatever PoB2 holds.
//!
//! Separate file: one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::ItemEvaluator;

const FIXTURE: &str = "../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml";

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn an_engine_that_cannot_go_back_to_the_live_build_refuses_every_read() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let live_xml = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE))
        .expect("fixture");
    let mut evaluator = ItemEvaluator::start(&src, &live_xml).expect("start PoB2");

    // The live build is the one PoB2 refuses: nothing right is left to go back to.
    let outcome = evaluator.with_other_build(&live_xml, "<Broken/>", |engine| engine.sheet());

    assert!(outcome.is_err());
    for answer in [
        evaluator.sheet().map(|_| ()),
        evaluator.passive_tree().map(|_| ()),
        evaluator.set_build(&live_xml),
    ] {
        let message = format!("{:#}", answer.expect_err("poisoned"));
        assert!(message.contains("restart the app"), "{message}");
    }
}
