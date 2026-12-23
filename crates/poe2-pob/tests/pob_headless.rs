//! Integration tests of the PoB2 bridge: they run the real PoB2.
//!
//! Requirement: environment variable `POB2_SRC` = `src` folder of a clone
//! of PathOfBuilding-PoE2 (version v0.27.0 at the time of writing).
//! Run: `cargo test -p poe2-pob -- --ignored`.
//!
//! A single test with the real PoB2: PoB2 works in the current folder of the process, so
//! only one engine can exist at a time (the test chains them). The engine life
//! cycle is tested apart, without PoB2, in `lifecycle.rs`.

use std::{env, fs, path::PathBuf};

use poe2_pob::{PobEngine, PobError};

const ROBE_PLUS_95_LIFE: &str =
    "New Item\nElementalist Robe\nEnergy Shield: 116\n+95 to maximum Life";

fn pob_src() -> PathBuf {
    env::var_os("POB2_SRC")
        .map(PathBuf::from)
        .expect("POB2_SRC must point to the `src` folder of PathOfBuilding-PoE2")
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 clone)"]
fn pob2_runs_headless_and_the_stats_follow_the_gear() {
    let engine = PobEngine::start(&pob_src()).expect("PoB2 start-up");

    // A second engine in the same process is explicitly refused.
    assert!(matches!(
        PobEngine::start(&pob_src()),
        Err(PobError::AlreadyStarted)
    ));

    // Empty character: base values measured during the spike (2026-12-20).
    engine.new_build().expect("new build");
    let empty = engine.stats().expect("stats of the empty build");
    assert_eq!(empty.life, 42.0);
    assert_eq!(empty.mana, 48.0);
    assert_eq!(empty.resistances.fire, -60.0);

    // Equipping the robe adds exactly +95 life and some energy shield.
    engine
        .equip_item(ROBE_PLUS_95_LIFE)
        .expect("equip the robe");
    let equipped = engine.stats().expect("stats after equipping");
    assert_eq!(equipped.life - empty.life, 95.0);
    assert!(equipped.energy_shield > empty.energy_shield);
    // Attribute requirements and derived outputs (keys read on PoB2 v0.27.0).
    assert_eq!(empty.required_attributes.intelligence, 0.0);
    assert_eq!(equipped.required_attributes.intelligence, 72.0);
    assert_eq!(equipped.attributes.intelligence, 7.0);
    assert_eq!(equipped.spirit_unreserved, 0.0);
    assert!(equipped.total_ehp > 0.0);
    assert!(equipped.combined_dps >= 0.0);

    // Every numeric output of PoB2: the typed stats are a subset
    // of them, and the full list lets new keys be discovered.
    let outputs = engine.output_numbers().expect("numeric outputs");
    assert_eq!(outputs.get("Life"), Some(&equipped.life));
    assert!(outputs.len() > 50, "only {} keys", outputs.len());
    if let Some(path) = env::var_os("POE2_DUMP_KEYS") {
        let lines: Vec<String> = outputs.iter().map(|(k, v)| format!("{k}={v}")).collect();
        fs::write(path, lines.join("\n")).expect("writing the key dump");
    }

    // Round trip: exporting the build then reloading it gives the same stats.
    let xml = engine.export_build_xml().expect("export XML");
    engine.new_build().expect("new build");
    engine.load_build_xml(&xml, "round-trip").expect("reload");
    assert_eq!(engine.stats().expect("reloaded stats"), equipped);

    // An XML that is not a build is refused (PoB2 reports the error by a
    // message, not by an exception) and the engine stays usable afterwards.
    let refusal = engine.load_build_xml("<oops/>", "invalid");
    assert!(
        matches!(&refusal, Err(PobError::BuildRejected(m)) if m.contains("PathOfBuilding2")),
        "expected BuildRejected, got {refusal:?}"
    );
    engine
        .load_build_xml(&xml, "after-refusal")
        .expect("the engine must stay usable after a refusal");
    assert_eq!(engine.stats().expect("stats after refusal"), equipped);
}

#[test]
fn refuses_a_folder_that_is_not_the_pob2_source() {
    let folder = env::temp_dir();
    assert!(matches!(
        PobEngine::start(&folder),
        Err(PobError::NotPobSource(_))
    ));
}
