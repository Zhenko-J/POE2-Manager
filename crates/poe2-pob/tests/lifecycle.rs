//! Engine life cycle, tested with fake PoB2 folders (a minimal
//! `HeadlessWrapper.lua`): no real PoB2 needed.
//!
//! A single test: the current folder and the "one engine at a time" flag
//! are global to the process, so the scenarios run one after the other, in order.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use poe2_pob::{PobEngine, PobError};

/// Creates a fake PoB2 `src` folder whose wrapper holds `wrapper_lua`.
fn fake_pob(name: &str, wrapper_lua: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("poe2-pob-lifecycle-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).expect("fake PoB2 folder creation");
    fs::write(dir.join("HeadlessWrapper.lua"), wrapper_lua).expect("wrapper writing");
    dir
}

fn current_dir() -> PathBuf {
    env::current_dir().expect("readable current folder")
}

fn same_dir(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).expect("canonicalisation a")
        == fs::canonicalize(b).expect("canonicalisation b")
}

#[test]
fn the_engine_restores_the_current_folder_and_releases_its_flag() {
    let origin = current_dir();
    let crashing = fake_pob("crashing", "error('boom')");
    let silent = fake_pob("silent", "print('log line')");
    let healthy = fake_pob("healthy", "build = {}");

    // 1. Wrapper that crashes: Lua error, folder restored, flag released.
    assert!(matches!(PobEngine::start(&crashing), Err(PobError::Lua(_))));
    assert!(
        same_dir(&current_dir(), &origin),
        "folder not restored after a failure"
    );

    // 2. Wrapper that stops without defining `build`: StartupFailed with the PoB2 log.
    let failure = PobEngine::start(&silent).err().expect("must fail");
    assert!(
        matches!(&failure, PobError::StartupFailed(log) if log.contains("log line")),
        "got {failure:?}"
    );
    assert!(same_dir(&current_dir(), &origin));

    // 3. Successful start: we are in the PoB2 folder, a second engine is refused.
    let engine = PobEngine::start(&healthy).expect("fake PoB2 start-up");
    assert!(same_dir(&current_dir(), &healthy));
    assert!(matches!(
        PobEngine::start(&healthy),
        Err(PobError::AlreadyStarted)
    ));
    // `stats()` with no build loaded: a clear error, not an unreadable conversion.
    assert!(matches!(engine.stats(), Err(PobError::NoBuild)));

    // 4. After `drop`: folder restored and a new engine can start.
    drop(engine);
    assert!(
        same_dir(&current_dir(), &origin),
        "folder not restored after drop"
    );
    PobEngine::start(&healthy).expect("restart after drop");
}
