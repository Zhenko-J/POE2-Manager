//! The small settings file kept in the app's data folder (never in the repository).
//!
//! It remembers the target build the user follows and where the live character comes
//! from, so the app comes back as it was. The
//! file is JSON, written atomically (temporary file, then rename). It holds what the
//! user pasted — a build code, or a link with the code downloaded at that moment —
//! and nothing else: no secret, no account.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Mutex,
};

use anyhow::Result;
use poe2_assistant::pasted::PastedBuild;
use poe2_model::{Attribute, AttributeChoice};
use serde::{Deserialize, Serialize};

use crate::{engine::TargetBuild, kept::KeptFile, keys::KeySettings, prices::PriceOptions};

/// Name of the settings file inside the app's data folder.
pub const SETTINGS_FILE: &str = "settings.json";

/// A build the player pasted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BuildSetting {
    /// What it was: a build code, a link, or the path of a file.
    pub source: String,
    /// The build itself when `source` only leads to it: loading it again at startup must not
    /// touch the network, nor need the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloaded_code: Option<String>,
    /// Name of the file the player chose it from: the page only gives its content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The step of it the player looks at; `None`: the one its author left it on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// When it was pasted, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

impl BuildSetting {
    /// What was just pasted, or chosen in a file called `name`.
    #[must_use]
    pub fn new(build: PastedBuild, name: Option<String>, at: Option<u64>) -> Self {
        Self {
            downloaded_code: (build.text != build.source).then_some(build.text),
            source: build.source,
            name,
            step: None,
            at,
        }
    }

    /// The build text PoB2 loads.
    #[must_use]
    pub fn build_text(&self) -> &str {
        self.downloaded_code.as_deref().unwrap_or(&self.source)
    }

    /// The target the engine follows.
    #[must_use]
    pub fn target(&self) -> TargetBuild {
        TargetBuild {
            text: self.build_text().to_owned(),
            step: self.step.clone(),
        }
    }
}

/// Which attribute an attribute passive gives when the game's `.build` file does not say
/// (it never does). Stored as `"auto"`, `"str"`, `"dex"` or `"int"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AttributeSetting {
    /// The target build's choice for the node, else the class's primary attribute.
    #[default]
    Auto,
    /// Strength.
    Str,
    /// Dexterity.
    Dex,
    /// Intelligence.
    Int,
}

impl AttributeSetting {
    /// The choice the engine applies.
    #[must_use]
    pub fn choice(self) -> AttributeChoice {
        match self {
            Self::Auto => AttributeChoice::Auto,
            Self::Str => AttributeChoice::Fixed(Attribute::Strength),
            Self::Dex => AttributeChoice::Fixed(Attribute::Dexterity),
            Self::Int => AttributeChoice::Fixed(Attribute::Intelligence),
        }
    }

    /// Reads what the page sends; `None` for anything but the four values.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "str" => Some(Self::Str),
            "dex" => Some(Self::Dex),
            "int" => Some(Self::Int),
            _ => None,
        }
    }

    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

/// Who answers in the Ask AI tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProvider {
    /// The player's ChatGPT plan (official sign-in).
    ChatGpt,
    /// Claude, with an API key.
    Claude,
    /// `OpenAI`, with an API key.
    OpenAi,
    /// Gemini, with an API key.
    Gemini,
}

impl PriceOptions {
    fn write_in(self, settings: &mut Settings) {
        settings.hover_search = self.on_hover();
        settings.league = self.league;
        settings.trade_search = self.trade_search;
    }
}

/// Everything the app remembers between runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Settings {
    /// The followed build, if any.
    #[serde(default)]
    pub target: Option<BuildSetting>,
    /// The live character, when the player pasted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<BuildSetting>,
    /// Path of the file the live character is read from, again each time it changes. Neither
    /// this nor `live`: the last save of PoB2 (the default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_build: Option<String>,
    /// Attribute given by attribute passives the `.build` file does not decide.
    #[serde(default, skip_serializing_if = "AttributeSetting::is_auto")]
    pub attribute_choice: AttributeSetting,
    /// League of the prices; `None`: the current one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league: Option<String>,
    /// Ask the trade site for the price of magic and rare items (ADR-0005: off unless the
    /// player turned it on).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trade_search: bool,
    /// The same when the mouse rests on one in the stash mode (ADR-0022). Who accepted the first one has not
    /// accepted this one: missing is off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hover_search: bool,
    /// Mods the player does not look at when pricing an item, by trade category.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub price_skips: BTreeMap<String, BTreeSet<String>>,
    /// Add every item checked with the overlay to the stash list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub save_items: bool,
    /// Do not download item pictures.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_item_pictures: bool,
    /// Show the estimated chances in the Craft tab: reads pages of PoE2DB.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub craft_chances: bool,
    /// Who answers in the Ask AI tab; `None`: nobody, the default. Keys and tokens are not here:
    /// see `secrets.rs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_provider: Option<AiProvider>,
    /// Keys chosen by the player.
    #[serde(default, skip_serializing_if = "KeySettings::is_default")]
    pub keys: KeySettings,
    /// The player looked at the prices on the screen once: they are made ready with the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub screen_prices: bool,
    /// Folder of Path of Building 2, when it is not where its installer puts it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pob_folder: Option<String>,
    /// Do not look for a new version of the app at each start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_update_check: bool,
    /// Language of the interface (`fr`, `pt-BR`…); `None`: the one of Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// The settings shared by the commands, with the file they live in.
#[derive(Debug)]
pub struct SettingsStore {
    file: KeptFile,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Opens the settings kept at `path`; the second value says what could not be read.
    #[must_use]
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let (file, settings, warning) = KeptFile::open(path, "The settings");
        let current = Mutex::new(settings);
        (Self { file, current }, warning)
    }

    /// All of them.
    #[must_use]
    pub fn all(&self) -> Settings {
        self.lock().clone()
    }

    /// The remembered target, if any.
    #[must_use]
    pub fn target(&self) -> Option<BuildSetting> {
        self.lock().target.clone()
    }

    /// Language of the interface; `None`: the one of Windows.
    #[must_use]
    pub fn language(&self) -> Option<String> {
        self.lock().language.clone()
    }

    /// Remembers the language of the interface and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_language(&self, language: Option<String>) -> Result<()> {
        self.update(|settings| settings.language = language)
    }

    /// Remembers a change the engine already made, and writes the file. When only the writing
    /// fails the change is kept for this run, so that the page and the engine agree, and the
    /// answer is what to tell the player.
    pub fn adopt(&self, change: impl Fn(&mut Settings)) -> Option<String> {
        let error = self.update(&change).err()?;
        eprintln!("settings not written: {error:#}");
        change(&mut self.lock());
        Some("This will be forgotten when the app closes: its settings cannot be saved".to_owned())
    }

    /// The remembered price options.
    #[must_use]
    pub fn prices(&self) -> PriceOptions {
        let settings = self.lock();
        PriceOptions {
            league: settings.league.clone(),
            trade_search: settings.trade_search,
            // Also for a file written by hand.
            hover_search: settings.trade_search && settings.hover_search,
        }
    }

    /// Remembers the price options and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_prices(&self, options: PriceOptions) -> Result<()> {
        self.update(|settings| options.write_in(settings))
    }

    /// Mods left out of the price of this kind of item.
    #[must_use]
    pub fn price_skips(&self, category: &str) -> BTreeSet<String> {
        self.lock()
            .price_skips
            .get(category)
            .cloned()
            .unwrap_or_default()
    }

    /// Remembers what the player ticked on one item: `kept` counts again, `skipped` does not
    /// any more. What was said about other mods of this kind of item stays.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_price_skips(
        &self,
        category: &str,
        kept: &[String],
        skipped: Vec<String>,
    ) -> Result<()> {
        let before = self.price_skips(category);
        let mut after = before.clone();
        after.retain(|key| !kept.contains(key));
        after.extend(skipped);
        if after == before {
            return Ok(());
        }
        self.update(|settings| {
            if after.is_empty() {
                settings.price_skips.remove(category);
            } else {
                settings.price_skips.insert(category.to_owned(), after);
            }
        })
    }

    /// Whether checked items are added to the stash list.
    #[must_use]
    pub fn save_items(&self) -> bool {
        self.lock().save_items
    }

    /// Turns the stash list on or off and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_save_items(&self, on: bool) -> Result<()> {
        self.update(|settings| settings.save_items = on)
    }

    /// Whether item pictures are downloaded.
    #[must_use]
    pub fn item_pictures(&self) -> bool {
        !self.lock().no_item_pictures
    }

    /// Turns item pictures on or off and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_item_pictures(&self, on: bool) -> Result<()> {
        self.update(|settings| settings.no_item_pictures = !on)
    }

    /// Whether the Craft tab shows estimated chances.
    #[must_use]
    pub fn craft_chances(&self) -> bool {
        self.lock().craft_chances
    }

    /// Shows or hides the estimated chances and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_craft_chances(&self, on: bool) -> Result<()> {
        self.update(|settings| settings.craft_chances = on)
    }

    /// Who answers in the Ask AI tab.
    #[must_use]
    pub fn ai_provider(&self) -> Option<AiProvider> {
        self.lock().ai_provider
    }

    /// Chooses who answers in the Ask AI tab and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_ai_provider(&self, provider: Option<AiProvider>) -> Result<()> {
        self.update(|settings| settings.ai_provider = provider)
    }

    /// The keys chosen by the player.
    #[must_use]
    pub fn keys(&self) -> KeySettings {
        self.lock().keys.clone()
    }

    /// Remembers the keys and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_keys(&self, keys: KeySettings) -> Result<()> {
        self.update(|settings| settings.keys = keys)
    }

    /// Whether the player already looked at the prices on the screen.
    #[must_use]
    pub fn screen_prices(&self) -> bool {
        self.lock().screen_prices
    }

    /// Remembers that the player looks at the prices on the screen; writes the file once.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn use_screen_prices(&self) -> Result<()> {
        if self.screen_prices() {
            return Ok(());
        }
        self.update(|settings| settings.screen_prices = true)
    }

    /// Remembers where PoB2 is and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_pob_folder(&self, folder: Option<String>) -> Result<()> {
        self.update(|settings| settings.pob_folder = folder)
    }

    /// Whether the app looks for a new version at each start.
    #[must_use]
    pub fn look_for_updates(&self) -> bool {
        !self.lock().no_update_check
    }

    /// Remembers it and writes the file.
    ///
    /// # Errors
    ///
    /// The file cannot be written; the in-memory value is then left unchanged.
    pub fn set_look_for_updates(&self, on: bool) -> Result<()> {
        self.update(|settings| settings.no_update_check = !on)
    }

    /// Remembers the price options for this run only.
    pub fn keep_prices_in_memory(&self, options: PriceOptions) {
        options.write_in(&mut self.lock());
    }

    /// Applies `change` to a copy, writes it, and only then adopts it: one setting's
    /// change never loses another's.
    fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut current = self.lock();
        let mut updated = current.clone();
        change(&mut updated);
        self.file.save(&updated)?;
        *current = updated;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Settings> {
        // A poisoned lock only means another command panicked mid-update of a plain value.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("poe2-settings-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn load(path: &Path) -> Settings {
        SettingsStore::open(path.to_owned()).0.all()
    }

    fn link() -> BuildSetting {
        BuildSetting {
            source: "https://pobb.in/abc".to_owned(),
            downloaded_code: Some("<PathOfBuilding2/>".to_owned()),
            ..BuildSetting::default()
        }
    }

    #[test]
    fn the_mods_left_out_of_a_price_are_remembered_by_kind_of_item() {
        let dir = TempDir::new("price-skips");
        let path = dir.0.join(SETTINGS_FILE);
        let store = SettingsStore::open(path.clone()).0;
        let keys =
            |list: &[&str]| -> Vec<String> { list.iter().map(|k| (*k).to_owned()).collect() };

        store
            .set_price_skips("ring", &keys(&["life"]), keys(&["mana", "int"]))
            .expect("saved");
        store
            .set_price_skips("ring", &keys(&["mana"]), Vec::new())
            .expect("saved");

        let read = load(&path);
        assert_eq!(read.price_skips["ring"], BTreeSet::from(["int".to_owned()]));
        assert!(store.price_skips("belt").is_empty());
        store
            .set_price_skips("ring", &keys(&["int"]), Vec::new())
            .expect("saved");
        assert_eq!(load(&path), Settings::default());
    }

    #[test]
    fn a_pasted_code_is_stored_once_and_a_link_keeps_its_download() {
        let pasted = |source: &str| PastedBuild {
            kind: poe2_assistant::pasted::kind_of(source),
            source: source.to_owned(),
            text: "eNrt".to_owned(),
        };

        let code = BuildSetting::new(pasted("eNrt"), None, None);
        let link = BuildSetting::new(pasted("https://pobb.in/abc"), None, Some(12));

        assert_eq!(
            (code.build_text(), code.downloaded_code.as_deref()),
            ("eNrt", None)
        );
        assert_eq!(link.build_text(), "eNrt");
        assert_eq!(link.source, "https://pobb.in/abc");
        assert_eq!(link.target().text, "eNrt");
        let json = serde_json::to_string(&code).expect("json");
        assert_eq!(json, r#"{"source":"eNrt"}"#);
    }

    #[test]
    fn a_change_is_written_and_kept_for_this_run_when_it_cannot_be() {
        let dir = TempDir::new("store");
        let path = dir.0.join(SETTINGS_FILE);
        let store = SettingsStore::open(path.clone()).0;
        let follow = |settings: &mut Settings| settings.target = Some(link());

        assert_eq!(store.adopt(follow), None);
        assert_eq!(store.target(), Some(link()));
        assert_eq!(load(&path).target, Some(link()));

        // A file where the folder should be: writing fails.
        let blocked = TempDir::new("blocked");
        fs::write(&blocked.0, "file").expect("blocker");
        let failing = SettingsStore::open(blocked.0.join(SETTINGS_FILE)).0;
        assert!(
            failing
                .adopt(follow)
                .expect("warning")
                .contains("forgotten")
        );
        assert_eq!(failing.target(), Some(link()));
    }

    #[test]
    fn the_settings_of_the_first_version_are_still_read() {
        let dir = TempDir::new("first-version");
        fs::create_dir_all(&dir.0).expect("dir");
        let path = dir.0.join(SETTINGS_FILE);
        fs::write(
            &path,
            r#"{ "target": { "source": "https://pobb.in/abc", "downloaded_code": "<PathOfBuilding2/>" },
                 "game_build": "C:/live.build" }"#,
        )
        .expect("write");

        let read = load(&path);

        assert_eq!(read.target, Some(link()));
        assert_eq!(read.game_build.as_deref(), Some("C:/live.build"));
        assert_eq!(read.live, None);
    }

    #[test]
    fn the_attribute_rule_is_auto_by_default_and_round_trips_as_short_words() {
        let dir = TempDir::new("attribute");
        let path = dir.0.join(SETTINGS_FILE);
        let store = SettingsStore::open(path.clone()).0;
        assert_eq!(Settings::default().attribute_choice, AttributeSetting::Auto);

        assert_eq!(
            store.adopt(|settings| settings.attribute_choice = AttributeSetting::Int),
            None
        );

        assert!(fs::read_to_string(&path).expect("read").contains("\"int\""));
        assert_eq!(load(&path).attribute_choice, AttributeSetting::Int);
        assert_eq!(
            AttributeSetting::from_text("dex"),
            Some(AttributeSetting::Dex)
        );
        assert_eq!(AttributeSetting::from_text("luck"), None);
        assert_eq!(
            AttributeSetting::Str.choice(),
            AttributeChoice::Fixed(Attribute::Strength)
        );
    }

    #[test]
    fn a_settings_file_without_a_live_source_means_the_pob2_folder() {
        let dir = TempDir::new("old-file");
        fs::create_dir_all(&dir.0).expect("dir");
        let path = dir.0.join(SETTINGS_FILE);
        fs::write(&path, r#"{ "target": null }"#).expect("write");

        assert_eq!(load(&path).game_build, None);
    }

    #[test]
    fn the_trade_search_is_off_until_chosen_and_the_choice_is_remembered() {
        let dir = TempDir::new("prices");
        let path = dir.0.join(SETTINGS_FILE);
        let store = SettingsStore::open(path.clone()).0;
        assert_eq!(store.prices(), PriceOptions::default());
        assert!(!store.prices().trade_search);

        let chosen = PriceOptions {
            league: Some("Standard".to_owned()),
            trade_search: true,
            hover_search: true,
        };
        store.set_prices(chosen.clone()).expect("saved");

        let reloaded = SettingsStore::open(path.clone()).0;
        assert_eq!(reloaded.prices(), chosen);

        let off = PriceOptions {
            trade_search: false,
            ..chosen
        };
        store.set_prices(off).expect("saved");
        assert!(!store.all().hover_search, "off with the first one");
    }

    #[test]
    fn who_accepted_the_search_by_key_has_not_accepted_the_one_on_hover() {
        let dir = TempDir::new("hover");
        fs::create_dir_all(&dir.0).expect("dir");
        let path = dir.0.join(SETTINGS_FILE);
        let on_hover = |file: &str| {
            fs::write(&path, file).expect("write");
            SettingsStore::open(path.clone()).0.prices().on_hover()
        };
        assert!(!on_hover(r#"{ "trade_search": true }"#));
        assert!(!on_hover(r#"{ "hover_search": true }"#));
        assert!(on_hover(
            r#"{ "trade_search": true, "hover_search": true }"#
        ));
    }
}
