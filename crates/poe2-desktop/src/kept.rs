//! The files the app keeps in its data folder: read once at the start, written whole at each
//! change. What a player chose is never lost because a file was damaged or busy for a moment.

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

/// A backup or an antivirus holds a file for an instant: tried this often before giving up.
const TRIES: u32 = 10;
const BETWEEN_TRIES: Duration = Duration::from_millis(100);

/// A JSON file of the app.
#[derive(Debug)]
pub struct KeptFile {
    path: PathBuf,
    /// It exists and could not be read: writing would erase what it holds.
    unread: bool,
}

impl KeptFile {
    /// Opens the file at `path`: it, what it holds, and what the player must know when a part or
    /// all of it could not be read. `what` names it ("The settings"). A missing file is the
    /// default value; a damaged one is kept beside, under the same name with `.bad`.
    #[must_use]
    pub fn open<T: Default + DeserializeOwned>(
        path: PathBuf,
        what: &str,
    ) -> (Self, T, Option<String>) {
        let text = match read_patiently(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return (
                    Self {
                        path,
                        unread: false,
                    },
                    T::default(),
                    None,
                );
            }
            Err(error) => {
                let warning = format!(
                    "{what} could not be read: {error}. The file is left as it is and nothing is saved in it: start the app again."
                );
                return (Self { path, unread: true }, T::default(), Some(warning));
            }
        };
        let error = match serde_json::from_slice(&text) {
            Ok(value) => {
                return (
                    Self {
                        path,
                        unread: false,
                    },
                    value,
                    None,
                );
            }
            Err(error) => error,
        };
        let kept = bad_name(&path);
        let (value, outcome) = match serde_json::from_slice(&text).ok().and_then(readable_part) {
            // Another version of the app wrote it: what this one knows still counts.
            Some(value) => (value, fs::copy(&path, &kept).map(drop)),
            None => (T::default(), fs::rename(&path, &kept)),
        };
        let outcome = match outcome {
            Ok(()) => format!("It was kept as {}.", kept.display()),
            Err(error) => format!("It could not be set aside ({error})."),
        };
        let warning = format!("{what} could not be read completely: {error}. {outcome}");
        (
            Self {
                path,
                unread: false,
            },
            value,
            Some(warning),
        )
    }

    /// Writes `value`.
    ///
    /// # Errors
    ///
    /// The file cannot be written, or could not be read when it was opened.
    pub fn save(&self, value: &impl Serialize) -> Result<()> {
        if self.unread {
            bail!("this file could not be read at the start: start the app again to save changes");
        }
        write_whole(&self.path, &serde_json::to_vec_pretty(value)?)
    }
}

/// `settings.json.bad`.
fn bad_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".bad");
    path.with_file_name(name)
}

/// The bytes of a file; one that another program holds is tried again for a second.
///
/// # Errors
///
/// The file is missing, or still cannot be read.
pub fn read_patiently(path: &Path) -> io::Result<Vec<u8>> {
    patiently(|| fs::read(path))
}

/// Does `work`, again for a second when another program holds the file.
fn patiently<T>(work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 1;
    loop {
        match work() {
            Err(error) if error.kind() != ErrorKind::NotFound && tries < TRIES => {
                tries += 1;
                thread::sleep(BETWEEN_TRIES);
            }
            result => return result,
        }
    }
}

/// `value` without the fields or the entries `T` cannot hold; `None`: nothing is left.
fn readable_part<T: DeserializeOwned>(value: Value) -> Option<T> {
    let fits = |part: Value| serde_json::from_value::<T>(part).is_ok();
    let part = match value {
        Value::Object(fields) => {
            let known: Map<String, Value> = fields
                .into_iter()
                .filter(|(name, field)| {
                    fits(Value::Object(Map::from_iter([(
                        name.clone(),
                        field.clone(),
                    )])))
                })
                .collect();
            (!known.is_empty()).then_some(Value::Object(known))
        }
        Value::Array(entries) => {
            let known: Vec<Value> = entries
                .into_iter()
                .filter(|entry| fits(Value::Array(vec![entry.clone()])))
                .collect();
            (!known.is_empty()).then_some(Value::Array(known))
        }
        _ => None,
    }?;
    serde_json::from_value(part).ok()
}

/// Writes `bytes` to `path`, creating its folder: beside the file, then renamed, so that neither
/// a crash nor a power cut leaves half a file.
///
/// # Errors
///
/// The folder or file cannot be written; what was at `path` is then intact.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
    }
    let part = path.with_extension("part");
    let written = File::create(&part)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| patiently(|| fs::rename(&part, path)));
    if written.is_err() {
        let _ = fs::remove_file(&part); // nothing of ours stays in the player's folders
    }
    written.with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs::OpenOptions, os::windows::fs::OpenOptionsExt as _};

    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Choices {
        language: Option<String>,
        provider: Option<Provider>,
        sizes: BTreeMap<String, u8>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Provider {
        Known,
    }

    /// A folder removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("poe2-kept-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("folder");
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("choices.json")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open(path: &Path) -> (KeptFile, Choices, Option<String>) {
        KeptFile::open(path.to_owned(), "The choices")
    }

    #[test]
    fn what_is_saved_is_read_back_and_a_missing_file_is_no_problem() {
        let folder = Folder::new("round");
        let (file, value, warning) = open(&folder.file());
        assert_eq!((value, warning), (Choices::default(), None));

        let chosen = Choices {
            language: Some("fr".to_owned()),
            ..Choices::default()
        };
        file.save(&chosen).expect("saved");

        assert_eq!(open(&folder.file()).1, chosen);
        assert!(!folder.file().with_extension("part").exists());
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let folder = Folder::new("damaged");
        fs::write(folder.file(), "{ not json").expect("written");

        let (_, value, warning) = open(&folder.file());

        assert_eq!(value, Choices::default());
        assert!(warning.is_some_and(|text| text.contains("choices.json.bad")));
        let kept = fs::read_to_string(folder.0.join("choices.json.bad")).expect("kept");
        assert_eq!(kept, "{ not json");
    }

    #[test]
    fn a_value_of_another_version_does_not_drop_the_others() {
        let folder = Folder::new("version");
        fs::write(
            folder.file(),
            r#"{ "language": "fr", "provider": "from_the_future", "sizes": { "a": 1 }, "new": 3 }"#,
        )
        .expect("written");

        let (_, value, warning) = open(&folder.file());

        assert_eq!(value.language.as_deref(), Some("fr"));
        assert_eq!((value.provider, value.sizes["a"]), (None, 1));
        assert!(warning.is_some());
        assert!(folder.0.join("choices.json.bad").exists());
    }

    #[test]
    fn a_file_another_program_holds_is_never_overwritten() {
        let folder = Folder::new("held");
        fs::write(folder.file(), r#"{ "language": "fr" }"#).expect("written");
        let held = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(folder.file())
            .expect("held");

        let (file, value, warning) = open(&folder.file());
        drop(held);

        assert_eq!(value, Choices::default());
        assert!(warning.is_some());
        assert!(file.save(&Choices::default()).is_err());
        assert_eq!(open(&folder.file()).1.language.as_deref(), Some("fr"));
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let folder = Folder::new("failed");
        fs::create_dir(folder.file()).expect("a folder has its name");

        assert!(write_whole(&folder.file(), b"{}").is_err());

        assert!(!folder.file().with_extension("part").exists());
    }
}
