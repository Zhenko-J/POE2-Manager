//! Reference: the stats computed by the headless PoB2 bridge must equal those
//! that the PoB2 interface saved (`<PlayerStat>`) in the same build file.
//! Fixture: a level 80 Witch/Infernalist provided by the user
//! (decoded build code, no personal data).
//!
//! Separate file: a single PoB2 engine per process.

use std::path::PathBuf;

use poe2_pob::PobEngine;

/// Value of a `<PlayerStat stat="…" value="…"/>` of the XML.
fn saved_stat(xml: &str, stat: &str) -> f64 {
    let marker = format!("<PlayerStat stat=\"{stat}\" value=\"");
    let start = xml
        .find(&marker)
        .unwrap_or_else(|| panic!("PlayerStat {stat} missing from the fixture"))
        + marker.len();
    let end = xml[start..].find('"').expect("closing quote") + start;
    xml[start..end].parse().expect("number")
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn the_bridge_matches_the_stats_saved_by_the_pob2_interface() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let xml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/witch-infernalist-lvl80.xml"),
    )
    .expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 start-up");
    engine.load_build_xml(&xml, "reference").expect("build");
    let stats = engine.stats().expect("stats");

    let r = &stats.resistances;
    let comparisons = [
        ("Life", stats.life),
        ("EnergyShield", stats.energy_shield),
        ("Mana", stats.mana),
        ("Spirit", stats.spirit),
        ("SpiritUnreserved", stats.spirit_unreserved),
        ("Str", stats.attributes.strength),
        ("Dex", stats.attributes.dexterity),
        ("Int", stats.attributes.intelligence),
        ("FireResist", r.fire),
        ("ColdResist", r.cold),
        ("LightningResist", r.lightning),
        ("ChaosResist", r.chaos),
        ("TotalEHP", stats.total_ehp),
    ];
    let mut mismatches = Vec::new();
    for (key, ours) in comparisons {
        let theirs = saved_stat(&xml, key);
        // Tiny relative tolerance: only PoB2's display rounding gets through.
        if (ours - theirs).abs() > theirs.abs().max(1.0) * 1e-6 {
            mismatches.push(format!("{key}: bridge {ours} ≠ interface {theirs}"));
        }
    }
    // Minion build: the player deals nothing, the damage is the minions' (`<MinionStat>`).
    let minion_dps: f64 = xml
        .split_once("<MinionStat stat=\"CombinedDPS\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .and_then(|(value, _)| value.parse().ok())
        .expect("the fixture is a minion build");
    let expected = saved_stat(&xml, "CombinedDPS") + minion_dps;
    if (stats.combined_dps - expected).abs() > expected * 1e-6 {
        mismatches.push(format!(
            "CombinedDPS: bridge {} != interface {expected}",
            stats.combined_dps
        ));
    }
    assert!(
        mismatches.is_empty(),
        "mismatches:\n{}",
        mismatches.join("\n")
    );
}
