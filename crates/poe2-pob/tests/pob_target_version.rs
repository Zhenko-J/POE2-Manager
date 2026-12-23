//! A build saved for an older version of the game (`targetVersion` differs from
//! PoB2's) must load as in the interface after "Convert": without conversion,
//! PoB2 waits for a click in a window and computes nothing (empty character).
//!
//! Separate file: a single PoB2 engine per process.

use std::path::PathBuf;

use poe2_pob::PobEngine;

/// Value of a `<PlayerStat stat="…" value="…"/>` of the XML.
fn saved_stat(xml: &str, stat: &str) -> f64 {
    let marker = format!("<PlayerStat stat=\"{stat}\" value=\"");
    let start = xml
        .find(&marker)
        .unwrap_or_else(|| panic!("PlayerStat {stat} missing"))
        + marker.len();
    let end = xml[start..].find('"').expect("quote") + start;
    xml[start..end].parse().expect("number")
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn a_build_from_another_game_version_is_converted_on_load() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let xml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/witch-infernalist-lvl80.xml"),
    )
    .expect("fixture");
    assert!(xml.contains("targetVersion=\"0_1\""), "the fixture changed");
    let expected_life = saved_stat(&xml, "Life");
    let expected_es = saved_stat(&xml, "EnergyShield");
    // Fresh engine: with nothing else loaded before, an aborted load shows
    // (otherwise the stats of the previous build stay in memory and hide the failure).
    let engine = PobEngine::start(&src).expect("PoB2 start-up");
    let old = xml.replace("targetVersion=\"0_1\"", "targetVersion=\"0_3\"");
    engine.load_build_xml(&old, "old").expect("old build");
    let stats = engine.stats().expect("stats");

    assert!(expected_life > 1000.0, "fixture without saved stats");
    assert!(
        (stats.life - expected_life).abs() < 1.0,
        "life {} instead of {expected_life}",
        stats.life
    );
    assert!(
        (stats.energy_shield - expected_es).abs() < 1.0,
        "energy shield {} instead of {expected_es}",
        stats.energy_shield
    );

    let up_to_date = engine.character().expect("character");
    assert_eq!(up_to_date.tree_version, up_to_date.current_tree_version);

    // The same build on an older passive tree is loaded, and says so.
    let old_tree = xml.replace("treeVersion=\"1_0\"", "treeVersion=\"0_3\"");
    assert_ne!(old_tree, xml, "the fixture changed");
    engine
        .load_build_xml(&old_tree, "old tree")
        .expect("old tree");
    let outdated = engine.character().expect("character");
    assert_eq!(outdated.tree_version, "0_3");
    assert_eq!(
        outdated.current_tree_version,
        up_to_date.current_tree_version
    );
}
