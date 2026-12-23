//! Loot filters on the disk, and what the player chose for theirs (ADR-0012).
//!
//! The player's filters are only read. The app writes one file of its own beside them, and
//! refuses to write over a file it did not make.

use std::{
    fs::{self, File},
    io::Read as _,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, bail};
use poe2_assistant::{
    loot::{LootPlan, MARK},
    reject_network_path,
};
use serde::{Deserialize, Serialize};

use crate::kept::{KeptFile, write_whole};

/// Name of the file of choices inside the app's data folder.
pub const LOOT_FILE: &str = "loot-filter.json";
/// Folder of the filters, inside the player's documents.
const GAME_FOLDER: [&str; 2] = ["My Games", "Path of Exile 2"];
/// Filters followed on the game's site: files without an extension, named by the site.
const ONLINE_FOLDER: &str = "OnlineFilters";
/// Line that gives the name of such a filter.
const ONLINE_NAME: &str = "#name:";
const FILTER: &str = "filter";
const SOUNDS: [&str; 3] = ["mp3", "wav", "ogg"];
/// The largest known filter is under 1 MB.
const MAX_BYTES: u64 = 10_000_000;
/// Enough of a file to know who made it and its name.
const HEAD_BYTES: u64 = 2_000;

/// A filter the copy can be made from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Source {
    /// Path inside the folder.
    pub id: String,
    /// Name shown.
    pub name: String,
}

/// The copy, once written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Made {
    /// File name, without its extension: how the game lists it.
    pub name: String,
    /// Unix time, in seconds.
    pub when: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    folder: Option<PathBuf>,
    plan: LootPlan,
    made: Option<Made>,
}

/// The player's choices, with the file they live in.
#[derive(Debug)]
pub struct LootStore {
    file: KeptFile,
    documents: Option<PathBuf>,
    saved: Mutex<Saved>,
}

impl LootStore {
    /// Opens the choices at `path`; a missing file means the default ones. An unreadable one is
    /// set aside, and the second value says so. `documents`: the player's documents folder.
    #[must_use]
    pub fn open(path: PathBuf, documents: Option<PathBuf>) -> (Self, Option<String>) {
        let (file, saved, warning) = KeptFile::open(path, "The choices of the loot filter");
        let store = Self {
            file,
            documents,
            saved: Mutex::new(saved),
        };
        (store, warning)
    }

    /// Folder of the filters: the player's choice, otherwise the one of the game.
    #[must_use]
    pub fn folder(&self) -> Option<PathBuf> {
        let chosen = self.read(|saved| saved.folder.clone());
        chosen.or_else(|| {
            let documents = self.documents.as_ref()?;
            Some(documents.join(GAME_FOLDER.iter().collect::<PathBuf>()))
        })
    }

    /// The player's choices.
    #[must_use]
    pub fn plan(&self) -> LootPlan {
        self.read(|saved| saved.plan.clone())
    }

    /// The last copy written.
    #[must_use]
    pub fn made(&self) -> Option<Made> {
        self.read(|saved| saved.made.clone())
    }

    /// Changes the folder; `None`: the one of the game.
    ///
    /// # Errors
    ///
    /// The folder does not exist, or the choice cannot be saved.
    pub fn set_folder(&self, folder: Option<PathBuf>) -> Result<()> {
        if let Some(folder) = &folder {
            reject_network_path(&folder.to_string_lossy())?;
        }
        if let Some(folder) = &folder
            && !(folder.is_absolute() && folder.is_dir())
        {
            bail!("this folder does not exist: {}", folder.display());
        }
        self.update(|saved| {
            saved.folder = folder;
            saved.plan.source = None;
        })
    }

    /// Saves the player's choices.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_plan(&self, plan: LootPlan) -> Result<()> {
        self.update(|saved| saved.plan = plan)
    }

    /// The player's filters, by name. Those the app wrote are not among them.
    #[must_use]
    pub fn sources(&self) -> Vec<Source> {
        let Some(folder) = self.folder() else {
            return Vec::new();
        };
        let mut sources: Vec<Source> = files(&folder)
            .into_iter()
            .filter(|path| has_extension(path, &[FILTER]))
            .filter(|path| !head(path).is_ok_and(|text| text.starts_with(MARK)))
            .filter_map(|path| {
                Some(Source {
                    id: path.file_name()?.to_str()?.to_owned(),
                    name: path.file_stem()?.to_str()?.to_owned(),
                })
            })
            .collect();
        sources.extend(
            files(&folder.join(ONLINE_FOLDER))
                .iter()
                .filter_map(|path| {
                    let file = path.file_name()?.to_str()?;
                    let head = head(path).ok()?;
                    let name = head
                        .lines()
                        .find_map(|line| line.strip_prefix(ONLINE_NAME))
                        .map(str::trim)
                        .filter(|name| !name.is_empty());
                    Some(Source {
                        id: format!("{ONLINE_FOLDER}/{file}"),
                        name: name.unwrap_or(file).to_owned(),
                    })
                }),
        );
        sources.sort_by_key(|source| source.name.to_lowercase());
        sources
    }

    /// Sound files of the folder.
    #[must_use]
    pub fn sounds(&self) -> Vec<String> {
        let folder = self.folder().unwrap_or_default();
        let mut names: Vec<String> = files(&folder)
            .into_iter()
            .filter(|path| has_extension(path, &SOUNDS))
            .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// Text of the filter `id` of [`LootStore::sources`].
    ///
    /// # Errors
    ///
    /// It is not in the list any more, or cannot be read as text.
    pub fn read_source(&self, id: &str) -> Result<String> {
        // Only what was listed: the page cannot name a file elsewhere.
        let source = self.known(id)?;
        let folder = self.folder().unwrap_or_default();
        let path = folder.join(&source.id);
        let size = fs::metadata(&path)
            .with_context(|| format!("cannot read {}", source.name))?
            .len();
        if size > MAX_BYTES {
            bail!("this filter is too large: {}", source.name);
        }
        let bytes = fs::read(&path).with_context(|| format!("cannot read {}", source.name))?;
        String::from_utf8(bytes)
            .ok()
            .with_context(|| format!("this filter is not plain text (UTF-8): {}", source.name))
    }

    /// Writes the copy made from `source` and remembers it. Never over a file of the player.
    ///
    /// # Errors
    ///
    /// The folder is missing, a file of the player has this name, or it cannot be written.
    pub fn write_copy(&self, source: Option<&str>, text: &str, now: u64) -> Result<Made> {
        let folder = self
            .folder()
            .filter(|folder| folder.is_dir())
            .context("the folder of the filters does not exist")?;
        let name = match source {
            Some(id) => format!("{} + POE2 Manager", file_words(&self.known(id)?.name)),
            None => "POE2 Manager".to_owned(),
        };
        let path = folder.join(format!("{name}.{FILTER}"));
        if path.exists() && !head(&path)?.starts_with(MARK) {
            bail!("a filter of yours already has this name, it was left as it is: {name}");
        }
        write_whole(&path, text.as_bytes())?;
        let made = Made { name, when: now };
        self.update(|saved| saved.made = Some(made.clone()))?;
        Ok(made)
    }

    fn known(&self, id: &str) -> Result<Source> {
        self.sources()
            .into_iter()
            .find(|source| source.id == id)
            .with_context(|| format!("this filter is not in the folder any more: {id}"))
    }

    fn read<T>(&self, take: impl FnOnce(&Saved) -> T) -> T {
        take(&self.saved.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn update(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = saved.clone();
        change(&mut next);
        if next != *saved {
            self.file.save(&next)?;
            *saved = next;
        }
        Ok(())
    }
}

/// Files of `folder`; none when it cannot be read.
fn files(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect()
        })
        .unwrap_or_default()
}

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|found| found.to_str())
        .is_some_and(|found| list.iter().any(|one| found.eq_ignore_ascii_case(one)))
}

/// First lines of a file.
fn head(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(HEAD_BYTES).read_to_end(&mut bytes))
        .with_context(|| format!("cannot read {}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// `name` without what Windows refuses in a file name.
fn file_words(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|letter| !letter.is_control() && !r#"<>:"/\|?*"#.contains(*letter))
        .take(100)
        .collect();
    kept.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("poe2-loot-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("filters").join(ONLINE_FOLDER)).expect("folder");
            Self(path)
        }

        fn store(&self) -> LootStore {
            let (store, warning) = LootStore::open(self.0.join(LOOT_FILE), None);
            assert_eq!(warning, None);
            store
                .set_folder(Some(self.0.join("filters")))
                .expect("folder");
            store
        }

        fn put(&self, name: &str, text: &str) {
            fs::write(self.0.join("filters").join(name), text).expect("written");
        }

        fn text(&self, name: &str) -> String {
            fs::read_to_string(self.0.join("filters").join(name)).expect("read")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lists_the_filters_of_the_player_and_not_ours() {
        let dir = TempDir::new("list");
        dir.put("Mine.filter", "Show\n");
        dir.put("Ours.filter", &format!("{MARK}. x\n"));
        dir.put("drop.mp3", "");
        dir.put("notes.txt", "");
        dir.put(
            "OnlineFilters/abc",
            "#Online Item Filter\n#name:Followed\nShow\n",
        );
        let store = dir.store();

        let names: Vec<String> = store.sources().into_iter().map(|one| one.name).collect();
        assert_eq!(names, ["Followed", "Mine"]);
        assert_eq!(store.sounds(), ["drop.mp3"]);
        assert!(store.read_source("OnlineFilters/abc").is_ok());
        for elsewhere in ["../loot-filter.json", "notes.txt", "Ours.filter"] {
            assert!(store.read_source(elsewhere).is_err(), "{elsewhere}");
        }
    }

    #[test]
    fn writes_beside_the_filter_and_never_over_one_of_the_player() {
        let dir = TempDir::new("write");
        dir.put("Mine.filter", "Show\n");
        let store = dir.store();
        let ours = format!("{MARK}\nHide\n");

        let made = store.write_copy(Some("Mine.filter"), &ours, 5).expect("ok");
        assert_eq!(made.name, "Mine + POE2 Manager");
        assert!(store.write_copy(Some("Mine.filter"), &ours, 6).is_ok());
        assert_eq!(dir.text("Mine.filter"), "Show\n");
        assert_eq!(store.made().map(|made| made.when), Some(6));

        dir.put("POE2 Manager.filter", "Show\n");
        assert!(store.write_copy(None, &ours, 7).is_err());
        assert_eq!(dir.text("POE2 Manager.filter"), "Show\n");
    }

    #[test]
    fn choices_are_kept_and_an_unreadable_file_is_set_aside() {
        let dir = TempDir::new("choices");
        let store = dir.store();
        let plan = LootPlan {
            hide_below: 0.5,
            ..LootPlan::default()
        };
        store.set_plan(plan.clone()).expect("saved");

        let file = dir.0.join(LOOT_FILE);
        assert_eq!(LootStore::open(file.clone(), None).0.plan(), plan);
        fs::write(&file, "{ not json").expect("write");
        let (store, warning) = LootStore::open(file, None);
        assert_eq!(store.plan(), LootPlan::default());
        assert!(warning.is_some());
    }

    #[test]
    fn a_name_from_the_site_makes_a_file_name() {
        assert_eq!(file_words("A/B: \"c\" ..\\d?"), "AB c ..d");
    }
}
