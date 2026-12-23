//! Integration test with the real PoB2: evaluation of the uniques.
//!
//! Separate file from `pob_headless.rs`: only one PoB2 engine can live per
//! process, and each file of `tests/` is its own binary.

use std::path::PathBuf;

use poe2_pob::PobEngine;

/// PoB2's uniques can be read and evaluated: each one, equipped on a build,
/// gives stats or an explicit error, never a broken engine.
#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn evaluates_the_uniques_of_a_slot_on_a_build() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let uniques = poe2_pob::read_uniques(&src, "amulet").expect("amulet uniques");
    assert!(uniques.len() > 5, "{} amulets read", uniques.len());
    assert!(
        uniques
            .iter()
            .all(|u| !u.name.is_empty() && u.raw.starts_with(&u.name))
    );

    let engine = PobEngine::start(&src).expect("PoB2 start-up");
    let xml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robe.xml"),
    )
    .expect("robe.xml fixture");
    engine.load_build_xml(&xml, "base").expect("base build");
    let base = engine.stats().expect("base stats");

    let mut evaluated = Vec::new();
    for unique in &uniques {
        match engine.stats_with_item(&xml, "base", &unique.raw) {
            Ok(stats) => {
                assert!(stats.life.is_finite() && stats.energy_shield.is_finite());
                evaluated.push((unique, stats));
            }
            Err(error) => eprintln!("{} refused: {error}", unique.name),
        }
    }
    eprintln!("{} evaluated out of {}", evaluated.len(), uniques.len());
    assert!(
        evaluated.len() > uniques.len() / 2,
        "too many uniques refused: incompatible format?"
    );
    // The gear has an effect: at least one unique changes life or energy shield.
    assert!(
        evaluated
            .iter()
            .any(|(_, s)| s.life != base.life || s.energy_shield != base.energy_shield),
        "no unique changes the stats: is the item not equipped?"
    );
    // Independence: the same item gives the same stats, whether or not another item
    // was evaluated in between (each call starts again from the original build).
    let (first, first_stats) = &evaluated[0];
    let (other, _) = &evaluated[evaluated.len() - 1];
    engine
        .stats_with_item(&xml, "base", &other.raw)
        .expect("other unique");
    let replayed = engine
        .stats_with_item(&xml, "base", &first.raw)
        .expect("first unique replayed");
    assert_eq!(&replayed, first_stats);
}
