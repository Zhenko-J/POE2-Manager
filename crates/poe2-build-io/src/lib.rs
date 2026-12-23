//! Path of Building 2 build files: where they live and when they change.
//!
//! The character reaches the assistant through PoB2: the player does "Update"
//! then saves in PoB2, which writes an `.xml` file in its builds
//! folder. This crate spots those saves. It only reads files written by PoB2,
//! never those of the game, and sends nothing to the game.
//!
//! Detection by periodic polling (`poll`) avoids a file-watching dependency:
//! a few dozen lines of `std` are enough.
//!
//! # Example
//!
//! ```no_run
//! use poe2_build_io::BuildWatcher;
//!
//! # fn main() -> Result<(), poe2_build_io::BuildDirError> {
//! let mut watcher = BuildWatcher::new("C:/builds".into());
//! if let Some(path) = watcher.poll()? {
//!     println!("build to reload: {}", path.display());
//! }
//! # Ok(())
//! # }
//! ```

mod code;
mod game_build;
mod game_watch;

pub use code::{BuildCodeError, build_xml_from_text, decode_build_code};
pub use game_build::{
    GameBuild, GameBuildError, GameItemSlot, GamePassive, GameSkill, GameSupport, GemSettings,
    MAX_GAME_BUILD_BYTES, parse_game_build,
};
pub use game_watch::{GameFileError, GameFileWatcher};

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Builds subfolder, relative to the user's "Documents" folder.
const BUILDS_SUBDIR: [&str; 2] = ["Path of Building (PoE2)", "Builds"];
/// Extension of PoB2 build files.
const BUILD_EXTENSION: &str = "xml";

/// Errors reading the builds folder.
#[derive(Debug, thiserror::Error)]
pub enum BuildDirError {
    /// The builds folder does not exist or is not readable.
    #[error(
        "builds folder unreadable: {path} ({source}). Give it with --builds-dir \
         or launch PoB2 once so that it creates it"
    )]
    Unreadable {
        /// Target folder.
        path: PathBuf,
        /// System cause.
        source: io::Error,
    },
}

/// Default PoB2 builds folder: `%USERPROFILE%\Documents\Path of Building (PoE2)\Builds`.
///
/// Returns `None` if `USERPROFILE` is not set. A redirected "Documents"
/// (OneDrive…) is not detected: pass the folder by hand then.
#[must_use]
pub fn default_builds_dir() -> Option<PathBuf> {
    let profile = env::var_os("USERPROFILE")?;
    let mut dir = PathBuf::from(profile).join("Documents");
    dir.extend(BUILDS_SUBDIR);
    Some(dir)
}

/// Spots the most recent build save of a folder (subfolders included).
#[derive(Debug)]
pub struct BuildWatcher {
    dir: PathBuf,
    seen: Option<(PathBuf, SystemTime)>,
}

impl BuildWatcher {
    /// Watches `dir`. No read before the first [`poll`](Self::poll).
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, seen: None }
    }

    /// Returns the build to (re)load if it is new since the last call.
    ///
    /// The first call returns the most recent build (initial state); the
    /// following ones return `Some` only if a more recent file
    /// appears or if the tracked file was saved again.
    ///
    /// # Errors
    ///
    /// [`BuildDirError::Unreadable`] if the folder is not readable.
    pub fn poll(&mut self) -> Result<Option<PathBuf>, BuildDirError> {
        let newest = newest_build(&self.dir).map_err(|source| BuildDirError::Unreadable {
            path: self.dir.clone(),
            source,
        })?;
        match newest {
            Some(found) if self.seen.as_ref() != Some(&found) => {
                let path = found.0.clone();
                self.seen = Some(found);
                Ok(Some(path))
            }
            _ => Ok(None),
        }
    }
}

/// An entry deleted or renamed during the scan is not an error:
/// PoB2 rewrites its files while they are being listed.
fn ignore_vanished<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Most recently modified `.xml` file under `dir`, with its date.
fn newest_build(dir: &Path) -> io::Result<Option<(PathBuf, SystemTime)>> {
    let mut newest: Option<(PathBuf, SystemTime)> = None;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            // A missing root folder is a real error; a subfolder that
            // vanished during the scan is ignored.
            Err(error) if current != dir && error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let Some(entry) = ignore_vanished(entry)? else {
                continue;
            };
            let path = entry.path();
            let Some(file_type) = ignore_vanished(entry.file_type())? else {
                continue;
            };
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(BUILD_EXTENSION))
            {
                let Some(metadata) = ignore_vanished(entry.metadata())? else {
                    continue;
                };
                let modified = metadata.modified()?;
                if newest.as_ref().is_none_or(|(_, best)| modified > *best) {
                    newest = Some((path, modified));
                }
            }
        }
    }
    Ok(newest)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };

    use super::*;

    /// Unique temporary folder, deleted at the end of the test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = env::temp_dir().join(format!("poe2-build-io-{}-{n}", std::process::id()));
            fs::create_dir_all(&dir).expect("temporary folder creation");
            Self(dir)
        }

        /// Creates a file dated `age` seconds after the Unix epoch + 1e9.
        fn write(&self, relative: &str, secs: u64) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("invariant: path with a parent"))
                .expect("subfolder creation");
            let file = File::create(&path).expect("file creation");
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + secs))
                .expect("file dating");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // Test cleanup: a failure here does not change the test result.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn first_poll_returns_the_most_recent_build() {
        let dir = TempDir::new();
        dir.write("old.xml", 1);
        let recent = dir.write("recent.xml", 2);
        let mut watcher = BuildWatcher::new(dir.0.clone());

        assert_eq!(watcher.poll().expect("poll"), Some(recent));
    }

    #[test]
    fn poll_without_change_returns_nothing() {
        let dir = TempDir::new();
        dir.write("build.xml", 1);
        let mut watcher = BuildWatcher::new(dir.0.clone());
        watcher.poll().expect("first poll");

        assert_eq!(watcher.poll().expect("second poll"), None);
    }

    #[test]
    fn detects_a_new_save_in_a_subfolder() {
        let dir = TempDir::new();
        dir.write("a.xml", 1);
        let mut watcher = BuildWatcher::new(dir.0.clone());
        watcher.poll().expect("first poll");
        let added = dir.write("saison/b.xml", 5);

        assert_eq!(watcher.poll().expect("poll"), Some(added));
    }

    #[test]
    fn detects_a_new_save_of_the_same_file() {
        let dir = TempDir::new();
        let path = dir.write("build.xml", 1);
        let mut watcher = BuildWatcher::new(dir.0.clone());
        watcher.poll().expect("first poll");
        dir.write("build.xml", 9);

        assert_eq!(watcher.poll().expect("poll"), Some(path));
    }

    #[test]
    fn ignores_files_that_are_not_builds() {
        let dir = TempDir::new();
        dir.write("notes.txt", 5);
        let mut watcher = BuildWatcher::new(dir.0.clone());

        assert_eq!(watcher.poll().expect("poll"), None);
    }

    #[test]
    fn an_entry_vanished_during_the_scan_is_ignored_but_not_other_errors() {
        let vanished: io::Result<u8> = Err(io::ErrorKind::NotFound.into());
        let refused: io::Result<u8> = Err(io::ErrorKind::PermissionDenied.into());

        assert_eq!(ignore_vanished(Ok(7)).expect("ok"), Some(7));
        assert_eq!(ignore_vanished(vanished).expect("ignored"), None);
        assert!(ignore_vanished(refused).is_err());
    }

    #[test]
    fn a_missing_folder_gives_an_actionable_error() {
        let mut watcher = BuildWatcher::new(env::temp_dir().join("poe2-missing-xyz"));
        let message = watcher.poll().expect_err("must fail").to_string();

        assert!(message.contains("--builds-dir"), "message : {message}");
    }
}
