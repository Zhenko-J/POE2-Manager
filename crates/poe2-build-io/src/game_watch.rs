//! Change detection for one game `.build` file.
//!
//! The game rewrites the file when the player saves a build in the in-game planner. Like
//! [`BuildWatcher`](crate::BuildWatcher) this polls (no file-watching dependency): the
//! caller asks now and then whether the file changed since the last answer. A change is
//! a different modification time **or** a different size, so a rewrite within the clock's
//! resolution is not missed.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The watched file cannot be inspected.
#[derive(Debug, thiserror::Error)]
#[error("{}", self.describe())]
pub struct GameFileError {
    /// File watched.
    pub path: PathBuf,
    /// System cause (usually "not found").
    pub source: io::Error,
}

impl GameFileError {
    /// A file that is gone (moved, renamed, drive missing) gets its own wording: it is the
    /// usual failure of a path remembered from an earlier run.
    fn describe(&self) -> String {
        if self.source.kind() == io::ErrorKind::NotFound {
            format!(
                "Live .build file not found: {}. Pick the file again, or switch to the PoB2 folder",
                self.path.display()
            )
        } else {
            format!(
                "cannot read the .build file {}: {}. Check the path in the settings",
                self.path.display(),
                self.source
            )
        }
    }
}

/// Remembers the last seen state of one `.build` file.
#[derive(Debug)]
pub struct GameFileWatcher {
    path: PathBuf,
    seen: Option<(SystemTime, u64)>,
}

impl GameFileWatcher {
    /// Watches `path`. Nothing is read before the first [`poll`](Self::poll).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path, seen: None }
    }

    /// The watched file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// True when the file is new to this watcher (first call) or changed since the
    /// previous call.
    ///
    /// # Errors
    ///
    /// [`GameFileError`] when the file's metadata cannot be read (missing, no permission).
    pub fn poll(&mut self) -> Result<bool, GameFileError> {
        let state = fs::metadata(&self.path)
            .and_then(|meta| Ok((meta.modified()?, meta.len())))
            .map_err(|source| GameFileError {
                path: self.path.clone(),
                source,
            })?;
        let changed = self.seen != Some(state);
        self.seen = Some(state);
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{File, FileTimes},
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };

    use super::*;

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(content: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir()
                .join(format!("poe2-game-watch-{}-{n}.build", std::process::id()));
            fs::write(&path, content).expect("write temp file");
            Self(path)
        }

        fn set_age(&self, seconds: u64) {
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + seconds);
            File::options()
                .write(true)
                .open(&self.0)
                .expect("open")
                .set_times(FileTimes::new().set_modified(time))
                .expect("set mtime");
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn the_first_poll_reports_the_file_then_silence() {
        let file = TempFile::new("{}");
        let mut watcher = GameFileWatcher::new(file.0.clone());

        assert!(watcher.poll().expect("first"));
        assert!(!watcher.poll().expect("second"));
    }

    #[test]
    fn a_new_modification_time_is_a_change() {
        let file = TempFile::new("{}");
        file.set_age(1);
        let mut watcher = GameFileWatcher::new(file.0.clone());
        watcher.poll().expect("first");

        file.set_age(2);

        assert!(watcher.poll().expect("after"));
    }

    #[test]
    fn a_rewrite_with_the_same_time_but_another_size_is_a_change() {
        let file = TempFile::new("{}");
        file.set_age(1);
        let mut watcher = GameFileWatcher::new(file.0.clone());
        watcher.poll().expect("first");

        fs::write(&file.0, r#"{ "name": "longer" }"#).expect("rewrite");
        file.set_age(1);

        assert!(watcher.poll().expect("after"));
    }

    #[test]
    fn a_vanished_file_says_it_was_not_found_and_what_to_do() {
        let mut watcher = GameFileWatcher::new(PathBuf::from("no/such/live.build"));

        let message = watcher.poll().expect_err("missing").to_string();

        assert!(
            message.starts_with("Live .build file not found: no/such/live.build"),
            "{message}"
        );
        assert!(message.contains("switch to the PoB2 folder"), "{message}");
    }

    #[test]
    fn a_missing_file_is_an_error_naming_the_path() {
        let mut watcher = GameFileWatcher::new(PathBuf::from("no/such/live.build"));

        let error = watcher.poll().expect_err("missing");

        assert!(error.to_string().contains("no/such/live.build"), "{error}");
    }
}
