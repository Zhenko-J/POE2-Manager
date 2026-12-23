//! The game's log, read while the guide is on, and what the guide remembers (ADR-0013).
//!
//! The log is only read, and only once the player turned the guide on. Its lines go through
//! `poe2-guide`, which keeps areas and bonuses; no line is written anywhere.

use std::{
    fs::{self, File},
    io::{Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, bail};
use poe2_assistant::reject_network_path;
use poe2_guide::{Campaign, GuideView, Progress, read_line};
use serde::{Deserialize, Serialize};

use crate::kept::KeptFile;

/// Name of the guide's file inside the app's data folder.
pub const GUIDE_FILE: &str = "guide.json";
const LOG_FILE: &str = "Client.txt";
const LOG_FOLDER: &str = "logs";
const GAME_FOLDER: &str = "Path of Exile 2";
/// The log grows for years: the first reading starts this far from its end.
const FIRST_READING: u64 = 64_000_000;
/// Read at once.
const PIECE: u64 = 4_000_000;
/// Logs whose place is remembered.
const MAX_LOGS: usize = 8;

/// Where the panel stands over the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    TopLeft,
    TopRight,
    #[default]
    MiddleLeft,
    MiddleRight,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The player agreed to have the log read.
    on: bool,
    panel: bool,
    place: Place,
    /// The log chosen by the player; `None`: the one found.
    log: Option<PathBuf>,
    /// The logs read so far, the last one first.
    logs: Vec<Reading>,
    progress: Progress,
    /// The last change could not be written.
    #[serde(skip)]
    unsaved: bool,
}

/// How far a log was read.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Reading {
    /// Its whole path, in small letters: Windows makes no difference.
    log: String,
    /// Another log took its place when its first bytes change.
    start: Start,
    to: u64,
    /// The character it was about.
    run: Option<u32>,
}

/// The first bytes of a log, in short.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Start {
    length: u64,
    sum: u64,
}

impl Start {
    const LONGEST: u64 = 256;

    fn of(file: &mut File, length: u64) -> std::io::Result<Self> {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(0))?;
        let length = file.by_ref().take(length).read_to_end(&mut bytes)? as u64;
        if length == 0 {
            return Ok(Self::default());
        }
        // FNV-1a: the same in every version of the app.
        let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum: u64, byte| {
            (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Ok(Self { length, sum })
    }
}

/// What the page shows.
#[derive(Debug, Serialize)]
pub struct GuideAnswer {
    on: bool,
    panel: bool,
    place: Place,
    /// Path of the log; empty when none was found.
    log: String,
    found: bool,
    /// Why the log could not be read.
    problem: Option<String>,
    guide: GuideView,
}

/// The guide, with the file it lives in.
#[derive(Debug)]
pub struct GuideStore {
    file: KeptFile,
    /// Places the log can be, the likeliest first.
    usual: Vec<PathBuf>,
    saved: Mutex<Saved>,
    problem: Mutex<Option<String>>,
}

impl GuideStore {
    /// Opens the guide at `path`; a missing file means a guide never turned on. An unreadable
    /// one is set aside, and the second value says so.
    #[must_use]
    pub fn open(path: PathBuf, usual: Vec<PathBuf>) -> (Self, Option<String>) {
        let (file, saved, warning) = KeptFile::open(path, "The campaign guide");
        let store = Self {
            file,
            usual,
            saved: Mutex::new(saved),
            problem: Mutex::default(),
        };
        (store, warning)
    }

    /// Everything the page shows.
    #[must_use]
    pub fn answer(&self) -> GuideAnswer {
        let saved = self.saved().clone();
        let log = self.log(&saved);
        GuideAnswer {
            on: saved.on,
            panel: saved.panel,
            place: saved.place,
            found: log.as_deref().is_some_and(Path::is_file),
            log: log.unwrap_or_default().to_string_lossy().into_owned(),
            problem: self.problem().clone(),
            guide: GuideView::new(&saved.progress, Campaign::get()),
        }
    }

    /// Where the panel has to stand; `None`: not to be shown.
    #[must_use]
    pub fn panel_place(&self) -> Option<Place> {
        let saved = self.saved();
        let in_campaign = saved.progress.run().is_some_and(|run| run.area.is_some());
        (saved.on && saved.panel && in_campaign).then_some(saved.place)
    }

    /// Whether the panel is wanted at all.
    #[must_use]
    pub fn panel_wanted(&self) -> bool {
        let saved = self.saved();
        saved.on && saved.panel
    }

    /// Turns the reading of the log on or off.
    ///
    /// # Errors
    ///
    /// The choice cannot be saved.
    pub fn set_on(&self, on: bool) -> Result<()> {
        *self.problem() = None;
        self.update(|saved| saved.on = on)
    }

    /// Shows or hides the panel over the game.
    ///
    /// # Errors
    ///
    /// The choice cannot be saved.
    pub fn set_panel(&self, panel: bool, place: Place) -> Result<()> {
        self.update(|saved| (saved.panel, saved.place) = (panel, place))
    }

    /// Chooses the log: its file, or the folder of the game. `None`: the one found.
    ///
    /// # Errors
    ///
    /// There is no log there, or the choice cannot be saved.
    pub fn set_log(&self, typed: Option<&Path>) -> Result<()> {
        if let Some(typed) = typed {
            reject_network_path(&typed.to_string_lossy())?;
        }
        let log = typed.map(log_at).transpose()?;
        *self.problem() = None;
        self.update(|saved| saved.log = log)
    }

    /// Changes what is remembered of the characters.
    ///
    /// # Errors
    ///
    /// The change cannot be saved.
    pub fn change(&self, change: impl FnOnce(&mut Progress)) -> Result<()> {
        self.update(|saved| change(&mut saved.progress))
    }

    /// Forgets every character. What the log already said is not read again.
    ///
    /// # Errors
    ///
    /// The change cannot be saved.
    pub fn erase(&self) -> Result<()> {
        self.change(|progress| *progress = Progress::default())
    }

    /// Reads what the game added to its log; `true`: the guide changed. Does nothing while
    /// the guide is off.
    pub fn poll(&self) -> bool {
        // Held to the end: a tick of the player must not be lost under an older progress.
        let mut saved = self.saved();
        if !saved.on {
            return false;
        }
        let Some(log) = self.log(&saved) else {
            return false;
        };
        let mut next = saved.clone();
        let mut outcome = read_on(&log, &mut next);
        if let Ok(changed) = outcome
            && (changed || next.unsaved)
        {
            outcome = self.save(&next).map(|()| changed);
            next.unsaved = outcome.is_err();
        }
        *saved = next;
        let problem = outcome.as_ref().err().map(|error| format!("{error:#}"));
        let mut shown = self.problem();
        let changed = *shown != problem;
        *shown = problem;
        changed || outcome.unwrap_or(false)
    }

    fn log(&self, saved: &Saved) -> Option<PathBuf> {
        let found = || self.usual.iter().find(|path| path.is_file()).cloned();
        saved.log.clone().or_else(found)
    }

    fn saved(&self) -> std::sync::MutexGuard<'_, Saved> {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn problem(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.problem.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let mut saved = self.saved();
        let mut next = saved.clone();
        change(&mut next);
        if next != *saved {
            self.save(&next)?;
            *saved = next;
        }
        Ok(())
    }

    fn save(&self, saved: &Saved) -> Result<()> {
        self.file.save(saved)
    }
}

/// Reads `log` from where it was left to its last whole line; `true`: the progress changed.
/// Lines that change nothing can be read again: the place alone is not worth a write.
fn read_on(log: &Path, saved: &mut Saved) -> Result<bool> {
    let cannot = || format!("cannot read the log of the game: {}", log.display());
    let length = match fs::metadata(log) {
        Ok(found) => found.len(),
        // The player erased it: the game makes a new one when it starts.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).with_context(cannot),
    };
    let mut file = File::open(log).with_context(cannot)?;
    let mut changed = choose_log(log, length, saved);
    let Saved { logs, progress, .. } = saved;
    let Some(reading) = logs.first_mut() else {
        return Ok(changed);
    };
    let start = Start::of(&mut file, reading.start.length).with_context(cannot)?;
    if length < reading.to || start != reading.start {
        reading.to = 0; // the game made a new one
        reading.start = Start::default();
    }
    if length == reading.to {
        return Ok(changed);
    }
    if reading.start.length < Start::LONGEST {
        reading.start = Start::of(&mut file, Start::LONGEST).with_context(cannot)?;
    }
    let campaign = Campaign::get();
    file.seek(SeekFrom::Start(reading.to))
        .with_context(cannot)?;
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let read = file
            .by_ref()
            .take(PIECE)
            .read_to_end(&mut bytes)
            .with_context(cannot)?;
        let whole = match bytes.iter().rposition(|byte| *byte == b'\n') {
            Some(end) => end + 1,
            // One line longer than a piece is none of ours.
            None if read as u64 == PIECE => read,
            None => 0,
        };
        for line in bytes[..whole].split(|byte| *byte == b'\n') {
            if let Ok(line) = std::str::from_utf8(line)
                && let Some(entry) = read_line(line)
            {
                changed |= progress.follow(&entry, campaign);
            }
        }
        reading.to += whole as u64;
        reading.run = progress.current;
        if (read as u64) < PIECE {
            return Ok(changed);
        }
        file.seek(SeekFrom::Start(reading.to))
            .with_context(cannot)?;
    }
}

/// Puts `log` first among those read. Another log is about other characters: the one it was
/// about comes back. `true`: the progress changed.
fn choose_log(log: &Path, length: u64, saved: &mut Saved) -> bool {
    let name = fs::canonicalize(log).unwrap_or_else(|_| log.to_owned());
    let name = name.to_string_lossy().to_lowercase();
    let place = saved.logs.iter().position(|one| one.log == name);
    if place == Some(0) {
        return false;
    }
    let first = saved.logs.is_empty();
    let reading = match place {
        Some(place) => saved.logs.remove(place),
        None => Reading {
            log: name,
            to: length.saturating_sub(FIRST_READING),
            ..Reading::default()
        },
    };
    let changed = !first && saved.progress.go_back_to(reading.run);
    saved.logs.insert(0, reading);
    saved.logs.truncate(MAX_LOGS);
    changed
}

/// The log at `typed`, a file or the folder of the game. No other file can be named.
fn log_at(typed: &Path) -> Result<PathBuf> {
    let is_log = |path: &Path| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| name.eq_ignore_ascii_case(LOG_FILE)) && path.is_file()
    };
    let inside = [
        typed.to_owned(),
        typed.join(LOG_FILE),
        typed.join(LOG_FOLDER).join(LOG_FILE),
    ];
    match inside
        .into_iter()
        .find(|path| path.is_absolute() && is_log(path))
    {
        Some(log) => Ok(log),
        None => bail!("there is no log of the game here: {}", typed.display()),
    }
}

/// The logs of the usual installations: the game's own, then every library of Steam.
/// `programs`: the folders of installed programs.
#[must_use]
pub fn usual_logs(programs: &[PathBuf]) -> Vec<PathBuf> {
    let mut games = Vec::new();
    for folder in programs {
        games.push(folder.join("Grinding Gear Games").join(GAME_FOLDER));
        let steam = folder.join("Steam").join("steamapps");
        games.push(steam.join("common").join(GAME_FOLDER));
        let libraries = fs::read_to_string(steam.join("libraryfolders.vdf")).unwrap_or_default();
        for library in steam_libraries(&libraries) {
            games.push(library.join("steamapps").join("common").join(GAME_FOLDER));
        }
        games.push(folder.join("Epic Games").join("PathOfExile2"));
    }
    games
        .into_iter()
        .map(|game| game.join(LOG_FOLDER).join(LOG_FILE))
        .collect()
}

/// The folders of the lines `"path"  "D:\\Games"`.
fn steam_libraries(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("\"path\""))
        .map(|value| value.trim().trim_matches('"').replace(r"\\", r"\"))
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("poe2-guide-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("game").join(LOG_FOLDER)).expect("folder");
            fs::write(path.join("game").join(LOG_FOLDER).join(LOG_FILE), "").expect("log");
            Self(path)
        }

        fn log(&self) -> PathBuf {
            self.0.join("game").join(LOG_FOLDER).join(LOG_FILE)
        }

        fn store(&self) -> GuideStore {
            let (store, warning) = GuideStore::open(self.0.join(GUIDE_FILE), vec![self.log()]);
            assert_eq!(warning, None);
            store
        }

        fn write(&self, text: &str) {
            let mut log = File::options()
                .append(true)
                .open(self.log())
                .expect("open log");
            log.write_all(text.as_bytes()).expect("written");
        }

        fn enter(&self, id: &str) {
            self.write(&format!(
                "2026/01/02 09:00:00 1 2caa [DEBUG Client 4] Generating level 1 area \"{id}\" with seed 1\r\n"
            ));
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn here(store: &GuideStore) -> Option<String> {
        store.answer().guide.here.map(|area| area.id)
    }

    #[test]
    fn nothing_is_read_before_the_player_agrees_nor_after_they_change_their_mind() {
        let dir = TempDir::new("consent");
        dir.enter("G1_2");
        let store = dir.store();
        assert!(!store.poll());
        assert_eq!(here(&store), None);
        assert!(!dir.0.join(GUIDE_FILE).exists());

        store.set_on(true).expect("on");
        assert!(store.poll(), "what the log already says is caught up");
        assert_eq!(here(&store).as_deref(), Some("G1_2"));

        store.set_on(false).expect("off");
        dir.enter("G1_4");
        assert!(!store.poll());
        assert_eq!(here(&store).as_deref(), Some("G1_2"));
    }

    #[test]
    fn the_log_is_followed_across_restarts_and_half_written_lines() {
        let dir = TempDir::new("follow");
        dir.store().set_on(true).expect("on");
        dir.enter("G1_11");
        assert!(dir.store().poll());

        // Read once: a second app must not count the same book again.
        let points = "2026/01/02 09:00:00 1 f0 [INFO Client 4] : You have received 2 Weapon Set Passive Skill Points.";
        let store = dir.store();
        dir.write(points);
        assert!(!store.poll(), "the line is not finished");
        dir.write("\r\n");
        assert!(store.poll());
        assert!(!store.poll());
        assert!(!dir.store().poll());
        let run = |store: &GuideStore| store.saved().progress.run().cloned().expect("run");
        assert_eq!(run(&store).taken.len(), 1);
        assert_eq!(run(&dir.store()).unplaced, 0);

        // The player erased the log to start afresh.
        fs::write(dir.log(), "").expect("emptied");
        assert!(!store.poll());
        dir.enter("G1_12");
        assert!(store.poll());
        assert_eq!(here(&store).as_deref(), Some("G1_12"));
    }

    /// A second log, as of another installation of the game.
    fn other_log(dir: &TempDir) -> PathBuf {
        let folder = dir.0.join("other").join(LOG_FOLDER);
        fs::create_dir_all(&folder).expect("folder");
        folder.join(LOG_FILE)
    }

    fn area(id: &str) -> String {
        format!(
            "2026/01/02 09:00:00 1 2caa [DEBUG Client 4] Generating level 1 area \"{id}\" with seed 1\r\n"
        )
    }

    #[test]
    fn each_log_has_its_own_place_and_its_own_character() {
        let dir = TempDir::new("two-logs");
        let store = dir.store();
        store.set_on(true).expect("on");
        dir.enter("G1_11");
        dir.write("2026/01/02 09:00:00 1 f0 [INFO Client 4] : You have received 2 Weapon Set Passive Skill Points.\r\n");
        assert!(store.poll());

        let other = other_log(&dir);
        fs::write(&other, area("G3_1")).expect("written");
        store.set_log(Some(&other)).expect("other log");
        assert!(store.poll());
        assert_eq!(here(&store).as_deref(), Some("G3_1"));
        assert_eq!(store.saved().progress.runs.len(), 2);

        // Written another way, it is the same file: nothing is read twice.
        let shouted = PathBuf::from(dir.log().to_string_lossy().to_uppercase());
        store.set_log(Some(&shouted)).expect("first log");
        store.poll();
        assert_eq!(here(&store).as_deref(), Some("G1_11"));
        let run = store.saved().progress.run().cloned().expect("run");
        assert_eq!((run.taken.len(), run.unplaced), (1, 0));
        assert_eq!(store.saved().progress.runs.len(), 2);
    }

    #[test]
    fn a_new_log_longer_than_the_old_one_is_read_from_its_start() {
        let dir = TempDir::new("replaced");
        let store = dir.store();
        store.set_on(true).expect("on");
        dir.enter("G1_2");
        assert!(store.poll());

        let longer = format!(
            "{}{}",
            area("G1_4"),
            "2026/01/03 nothing of ours\r\n".repeat(9)
        );
        fs::write(dir.log(), longer).expect("replaced");

        assert!(store.poll());
        assert_eq!(here(&store).as_deref(), Some("G1_4"));
    }

    #[test]
    fn a_change_that_could_not_be_written_is_written_later() {
        let dir = TempDir::new("unsaved");
        let store = dir.store();
        store.set_on(true).expect("on");
        let file = dir.0.join(GUIDE_FILE);
        fs::remove_file(&file).expect("removed");
        fs::create_dir(&file).expect("a folder has its name");
        dir.enter("G1_2");
        assert!(store.poll());
        assert!(store.answer().problem.is_some());
        assert!(!store.poll(), "the same problem is said once");
        assert!(store.answer().problem.is_some(), "and stays said");

        fs::remove_dir(&file).expect("free again");
        assert!(store.poll());
        assert_eq!(store.answer().problem, None);
        assert_eq!(here(&dir.store()).as_deref(), Some("G1_2"));
    }

    #[test]
    fn no_line_and_no_name_is_kept() {
        let dir = TempDir::new("names");
        let store = dir.store();
        store.set_on(true).expect("on");
        dir.enter("G1_2");
        dir.write("2026/01/02 09:00:01 1 3e [INFO Client 4] #Chatter: secret words\n");
        dir.write("2026/01/02 09:00:01 1 3e [INFO Client 4] : Heroine has received +10% to [Resistances|Cold Resistance].\n");
        assert!(store.poll());
        let kept = fs::read_to_string(dir.0.join(GUIDE_FILE)).expect("file");
        assert!(kept.contains("CroneDropUsed"));
        for private in ["Chatter", "secret", "Heroine"] {
            assert!(!kept.contains(private), "{private}");
        }
    }

    #[test]
    fn only_the_log_of_the_game_can_be_chosen() {
        let dir = TempDir::new("choose");
        let store = dir.store();
        store.set_log(Some(&dir.0.join("game"))).expect("folder");
        assert_eq!(store.answer().log, dir.log().to_string_lossy());
        store.set_log(Some(&dir.log())).expect("file");
        fs::write(dir.0.join("notes.txt"), "").expect("notes");
        for wrong in [
            dir.0.join("notes.txt"),
            dir.0.join("nowhere"),
            PathBuf::from(LOG_FILE),
        ] {
            assert!(store.set_log(Some(&wrong)).is_err(), "{}", wrong.display());
        }
        store.set_log(None).expect("default");
        assert!(store.answer().found);
    }

    #[test]
    fn the_panel_shows_only_in_the_campaign() {
        let dir = TempDir::new("panel");
        let store = dir.store();
        store.set_on(true).expect("on");
        store.set_panel(true, Place::TopRight).expect("panel");
        assert!(store.panel_wanted());
        assert_eq!(store.panel_place(), None);
        dir.enter("G1_2");
        store.poll();
        assert_eq!(store.panel_place(), Some(Place::TopRight));
        dir.enter("HideoutFelled");
        store.poll();
        assert_eq!(store.panel_place(), None);
        store.erase().expect("erased");
        assert!(store.answer().guide.runs.is_empty());
    }

    #[test]
    fn an_unreadable_file_is_set_aside() {
        let dir = TempDir::new("bad");
        fs::write(dir.0.join(GUIDE_FILE), "{ not json").expect("write");
        let (store, warning) = GuideStore::open(dir.0.join(GUIDE_FILE), Vec::new());
        assert!(warning.is_some());
        assert!(!store.answer().on);
    }

    #[test]
    fn the_libraries_of_steam_are_read() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n";
        assert_eq!(steam_libraries(text), [PathBuf::from(r"D:\Games\Steam")]);
    }
}
