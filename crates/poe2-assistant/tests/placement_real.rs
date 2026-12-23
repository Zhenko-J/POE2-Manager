//! Slot choice on the real PoB2: a ring goes into one of the two slots, the best gain
//! is kept, and the engine is put back on the original build.
//!
//! Separate file: a single PoB2 engine per process.

use std::path::PathBuf;

use poe2_advisor::{Focus, Weights};
use poe2_assistant::best_placement;
use poe2_pob::{PobEngine, PobError};

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn a_ring_goes_to_the_best_slot_and_a_jewel_is_refused_leaving_the_engine_clean() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../poe2-pob/tests/fixtures");
    let xml = std::fs::read_to_string(fixtures.join("witch-infernalist-lvl80.xml")).expect("build");
    let ring = std::fs::read_to_string(fixtures.join("rare-ring.txt")).expect("ring");
    let engine = PobEngine::start(&src).expect("PoB2 start-up");
    engine.load_build_xml(&xml, "base").expect("build");
    let base = engine.stats().expect("stats");
    let weights = Weights::for_focus(Focus::Balanced);

    let placement = best_placement(&engine, &xml, &ring, &base, &weights).expect("placement");

    assert!(placement.slot.starts_with("Ring"), "{}", placement.slot);
    assert_eq!(
        placement.alternatives.len(),
        1,
        "{:?}",
        placement.alternatives
    );
    assert!(
        placement
            .alternatives
            .iter()
            .all(|(_, gain)| *gain <= placement.gain),
        "the best gain is kept: {} {:?}",
        placement.gain,
        placement.alternatives
    );
    assert_eq!(
        engine.stats().expect("stats"),
        base,
        "the engine is back on the original build"
    );

    // Error case, same engine (only one per process): a jewel has no slot.
    let jewel = std::fs::read_to_string(fixtures.join("rare-jewel.txt")).expect("jewel");
    let error = best_placement(&engine, &xml, &jewel, &base, &weights).expect_err("jewel");
    assert!(matches!(error, PobError::NoCompatibleSlot), "{error:?}");
    assert_eq!(
        engine.stats().expect("stats"),
        base,
        "engine left on the build after the failure"
    );
}
