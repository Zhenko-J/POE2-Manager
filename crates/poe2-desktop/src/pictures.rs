//! Pictures: the passive tree's, read in the player's own PoB2 folder, and the items', each
//! downloaded once and kept in the app's data folder. They belong to Grinding Gear Games and
//! are never part of this repository or of the app (docs/adr/0007).

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result};
use poe2_art::{Wanted, read_pictures, tree_folder};
use poe2_market::{
    PictureTransport, Transport, UreqTransport, fetch_picture, fetch_picture_index, fetch_portrait,
};
use serde::Deserialize;
use tauri::ipc::Response;

use crate::{kept::write_whole, settings::SettingsStore};

/// Folder of the downloaded pictures, in the app's data folder.
pub const PICTURES_FOLDER: &str = "pictures";
const INDEX_FILE: &str = "index.json";
/// New items come with the game's patches: the list is read again after this long.
const INDEX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Pause after a failed download, so that being offline does not mean one try per item.
pub const RETRY_AFTER: Duration = Duration::from_secs(120);
/// Most pictures one request may ask: the whole tree uses fewer than a thousand.
const MAX_WANTED: usize = 3000;
const MAX_SIZE: u32 = 2048;

/// Finds and keeps item pictures.
pub struct ItemPictures<T> {
    folder: PathBuf,
    transport: T,
    index: Option<BTreeMap<String, String>>,
    missing: HashSet<String>,
    paused_until: Option<Instant>,
}

/// The item pictures the commands share.
pub type SharedPictures = Arc<Mutex<ItemPictures<UreqTransport>>>;

impl<T: Transport + PictureTransport> ItemPictures<T> {
    /// Keeps pictures in `folder`. Nothing is read or downloaded yet.
    pub fn new(folder: PathBuf, transport: T) -> Self {
        Self {
            folder,
            transport,
            index: None,
            missing: HashSet::new(),
            paused_until: None,
        }
    }

    /// Path of the picture of `name` in the game's files: several names can share one.
    ///
    /// # Errors
    ///
    /// The list of pictures is not on disk and cannot be downloaded now.
    pub fn path_of(&mut self, name: &str) -> Result<Option<String>> {
        self.load_index()?;
        Ok(self
            .index
            .as_ref()
            .and_then(|index| index.get(name))
            .cloned())
    }

    /// Picture of the first of `names` that has one (WebP); `None` when none does.
    ///
    /// # Errors
    ///
    /// The picture is not on disk and cannot be downloaded now.
    pub fn picture(&mut self, names: &[String]) -> Result<Option<Vec<u8>>> {
        self.load_index()?;
        let index = self.index.as_ref().context("no list of pictures")?;
        let Some(path) = names.iter().find_map(|name| index.get(name)).cloned() else {
            return Ok(None);
        };
        self.kept(path, fetch_picture)
    }

    /// Portrait of a troop, by its path in the game's files.
    ///
    /// # Errors
    ///
    /// The portrait is not on disk and cannot be downloaded now.
    pub fn portrait(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        self.kept(path.to_owned(), fetch_portrait)
    }

    /// The picture at `path`: on disk, else downloaded once.
    fn kept(
        &mut self,
        path: String,
        fetch: impl FnOnce(&T, &str) -> Result<Option<Vec<u8>>, poe2_market::MarketError>,
    ) -> Result<Option<Vec<u8>>> {
        if self.missing.contains(&path) {
            return Ok(None);
        }
        let file = self
            .folder
            .join(path.replace('/', "~"))
            .with_extension("webp");
        if let Ok(picture) = fs::read(&file) {
            return Ok(Some(picture));
        }
        let picture = self.download(|transport| fetch(transport, &path))?;
        match &picture {
            Some(bytes) => write_whole(&file, bytes)?,
            None => {
                self.missing.insert(path);
            }
        }
        Ok(picture)
    }

    /// Reads the list of pictures: on disk if recent, else downloaded, else the old one.
    fn load_index(&mut self) -> Result<()> {
        if self.index.is_some() {
            return Ok(());
        }
        let file = self.folder.join(INDEX_FILE);
        let kept: Option<BTreeMap<String, String>> = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        let recent = fs::metadata(&file)
            .and_then(|data| data.modified())
            .is_ok_and(|date| {
                SystemTime::now()
                    .duration_since(date)
                    .is_ok_and(|age| age < INDEX_AGE)
            });
        if let (true, Some(_)) = (recent, &kept) {
            self.index = kept;
            return Ok(());
        }
        match self.download(|transport| fetch_picture_index(transport)) {
            Ok(index) => {
                let written = serde_json::to_vec(&index);
                self.index = Some(index); // even when the disk is full
                write_whole(&file, &written?)?;
            }
            Err(error) if kept.is_none() => return Err(error),
            Err(_) => self.index = kept,
        }
        Ok(())
    }

    /// Forgets the last failure: the next picture is asked for at once.
    pub fn try_again(&mut self) {
        self.paused_until = None;
    }

    fn download<V>(
        &mut self,
        fetch: impl FnOnce(&T) -> Result<V, poe2_market::MarketError>,
    ) -> Result<V> {
        if self
            .paused_until
            .is_some_and(|until| Instant::now() < until)
        {
            anyhow::bail!("item pictures cannot be downloaded for now");
        }
        let result = fetch(&self.transport);
        self.paused_until = result.is_err().then(|| Instant::now() + RETRY_AFTER);
        Ok(result?)
    }
}

/// Picture of an item, by the names it may be listed under (unique name, then base type).
/// Empty: no picture, or pictures are turned off.
#[tauri::command]
pub async fn get_item_picture(
    names: Vec<String>,
    pictures: tauri::State<'_, SharedPictures>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<Response, String> {
    if !store.item_pictures() {
        return Ok(Response::new(Vec::new()));
    }
    let pictures = Arc::clone(&pictures);
    tauri::async_runtime::spawn_blocking(move || {
        pictures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .picture(&names)
            .map(|picture| Response::new(picture.unwrap_or_default()))
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("picture request failed: {error}"))?
}

/// Whether item pictures are downloaded.
#[tauri::command]
pub fn get_item_pictures_setting(store: tauri::State<'_, Arc<SettingsStore>>) -> bool {
    store.item_pictures()
}

/// Turns item pictures on or off.
#[tauri::command]
pub fn set_item_pictures_setting(
    on: bool,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    store
        .set_item_pictures(on)
        .map_err(|error| format!("{error:#}"))
}

/// PoB2's `src` folder, absolute: the engine changes the current folder.
pub struct PobFolder(pub PathBuf);

/// One picture of the tree, as the page names it.
#[derive(Debug, Deserialize)]
pub struct TreePictureRequest {
    file: String,
    layer: u32,
    width: u32,
    height: u32,
}

/// Pictures of tree `version`, no larger than `max_size` pixels. Answer: for each one in
/// order, its width and height (4 bytes each, little endian), then all their pixels. A
/// picture that cannot be read is 0 x 0.
#[tauri::command]
pub async fn get_tree_pictures(
    version: String,
    pictures: Vec<TreePictureRequest>,
    max_size: u32,
    pob: tauri::State<'_, PobFolder>,
) -> Result<Response, String> {
    if pictures.len() > MAX_WANTED {
        return Err("too many pictures".to_owned());
    }
    let folder = tree_folder(&pob.0, &version).ok_or("not a tree version")?;
    let wanted: Vec<_> = pictures
        .into_iter()
        .map(|p| Wanted {
            file: p.file,
            layer: p.layer,
            width: p.width,
            height: p.height,
        })
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        Response::new(pack(&read_pictures(
            &folder,
            &wanted,
            max_size.min(MAX_SIZE),
        )))
    })
    .await
    .map_err(|error| format!("picture request failed: {error}"))
}

fn pack(pictures: &[Result<poe2_art::Picture, poe2_art::ArtError>]) -> Vec<u8> {
    let mut packed = Vec::new();
    for picture in pictures {
        let (width, height) = match picture {
            Ok(picture) => (picture.width, picture.height),
            Err(error) => {
                eprintln!("tree picture: {error}");
                (0, 0)
            }
        };
        packed.extend(width.to_le_bytes());
        packed.extend(height.to_le_bytes());
    }
    for picture in pictures.iter().flatten() {
        packed.extend_from_slice(&picture.rgba);
    }
    packed
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use poe2_market::{HttpResponse, MarketError};

    use super::*;

    /// A source with one ring; counts what is asked. `online: false` fails everything.
    #[derive(Default)]
    struct Source {
        online: Cell<bool>,
        asked: Cell<usize>,
    }

    impl Source {
        fn ask(&self, url: &str) -> Result<(), MarketError> {
            self.asked.set(self.asked.get() + 1);
            self.online.get().then_some(()).ok_or(MarketError::Http {
                url: url.to_owned(),
                reason: "offline".to_owned(),
            })
        }
    }

    impl Transport for Source {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            unreachable!()
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            self.ask(url)?;
            let body =
                r#"{"a":{"name":"Ring","visual_identity":{"dds_file":"Art/2DItems/Rings/R.dds"}}}"#;
            Ok(HttpResponse {
                status: 200,
                etag: None,
                body: body.to_owned(),
            })
        }
    }

    impl PictureTransport for Source {
        fn get_bytes(&self, url: &str, _: u64) -> Result<(u16, Vec<u8>), MarketError> {
            self.ask(url)?;
            Ok((200, b"RIFF0000WEBPxx".to_vec()))
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("poe2-pictures-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn a_picture_is_downloaded_once_and_found_again_after_a_restart() {
        let folder = folder("once");
        let source = Source {
            online: Cell::new(true),
            ..Source::default()
        };
        let mut pictures = ItemPictures::new(folder.clone(), source);

        let first = pictures
            .picture(&names(&["Doom Loop", "Ring"]))
            .expect("picture");
        assert!(first.is_some());
        assert_eq!(pictures.transport.asked.get(), 3, "two lists, one picture");
        assert!(
            pictures
                .picture(&names(&["Unknown"]))
                .expect("none")
                .is_none()
        );

        // Offline: everything is on disk.
        let mut later = ItemPictures::new(folder.clone(), Source::default());
        assert_eq!(later.picture(&names(&["Ring"])).expect("kept"), first);
        assert_eq!(later.transport.asked.get(), 0);
        fs::remove_dir_all(folder).expect("clean up");
    }

    #[test]
    fn being_offline_is_one_try_not_one_per_item() {
        let mut pictures = ItemPictures::new(folder("offline"), Source::default());

        for _ in 0..5 {
            assert!(pictures.picture(&names(&["Ring"])).is_err());
        }
        assert_eq!(pictures.transport.asked.get(), 1);
    }

    #[test]
    fn packs_sizes_first_then_pixels() {
        let packed = pack(&[
            Ok(poe2_art::Picture {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 4],
            }),
            Err(poe2_art::ArtError::Unsupported("x".to_owned())),
        ]);
        assert_eq!(packed.len(), 16 + 4);
        assert_eq!(packed[..5], [1, 0, 0, 0, 1]);
        assert_eq!(packed[16..], [1, 2, 3, 4]);
    }
}
