//! Reads the passive tree pictures from the player's own PoB2 folder.
//!
//! The pictures belong to Grinding Gear Games: they are read where PoB2 already put them
//! and never copied into this repository. They are DDS texture arrays (one layer per
//! picture, several sizes of each) compressed with zstd.

mod dds;

use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    thread,
};

pub use dds::Picture;

/// Largest texture file accepted once decompressed.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Errors of the art module.
#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    /// The file cannot be read or decompressed.
    #[error("cannot read {file}: {reason}")]
    Read {
        /// Name of the file.
        file: String,
        /// Readable cause.
        reason: String,
    },
    /// The file is not a texture array this crate knows.
    #[error("unsupported texture: {0}")]
    Unsupported(String),
}

/// One picture to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// File name inside the tree folder.
    pub file: String,
    /// Layer, from 1.
    pub layer: u32,
    /// Part of the layer in use, from its top left corner; 0: all of it.
    pub width: u32,
    /// See `width`.
    pub height: u32,
}

/// Folder of the pictures of tree `version` (`1_0`) in PoB2's `src` folder; `None` when the
/// version is not a plain version number.
#[must_use]
pub fn tree_folder(pob_src: &Path, version: &str) -> Option<PathBuf> {
    let plain = !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'_');
    plain.then(|| pob_src.join("TreeData").join(version))
}

/// Reads `wanted` in `folder`, each no larger than `max_size` pixels when the file holds a
/// smaller copy. A picture that cannot be read is an error in its place, so that one missing file
/// does not lose the others.
#[must_use]
pub fn read_pictures(
    folder: &Path,
    wanted: &[Wanted],
    max_size: u32,
) -> Vec<Result<Picture, ArtError>> {
    let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, item) in wanted.iter().enumerate() {
        by_file.entry(&item.file).or_default().push(index);
    }
    let mut found: Vec<_> = thread::scope(|scope| {
        let readers: Vec<_> = by_file
            .into_iter()
            .map(|(file, indexes)| {
                scope.spawn(move || {
                    let texture = decompress(folder, file);
                    indexes
                        .into_iter()
                        .map(|index| {
                            let picture = match &texture {
                                Ok(bytes) => dds::picture(bytes, &wanted[index], max_size),
                                Err(reason) => Err(ArtError::Read {
                                    file: file.to_owned(),
                                    reason: reason.clone(),
                                }),
                            };
                            (index, picture)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        readers
            .into_iter()
            .flat_map(|reader| {
                reader
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    found.sort_by_key(|(index, _)| *index);
    found.into_iter().map(|(_, picture)| picture).collect()
}

fn decompress(folder: &Path, file: &str) -> Result<Vec<u8>, String> {
    // The name comes from the page: only a file of this folder is ever opened.
    let plain = file
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if !plain || !file.ends_with(".dds.zst") {
        return Err("not a texture file name".to_owned());
    }
    let source = File::open(folder.join(file)).map_err(|error| error.to_string())?;
    let decoder = ruzstd::decoding::StreamingDecoder::new(std::io::BufReader::new(source))
        .map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    decoder
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_folder_is_only_named_by_a_version() {
        let src = Path::new("src");
        assert_eq!(
            tree_folder(src, "1_0"),
            Some(src.join("TreeData").join("1_0"))
        );
        assert_eq!(tree_folder(src, "../secret"), None);
        assert_eq!(tree_folder(src, ""), None);
    }

    #[test]
    fn a_name_that_leaves_the_folder_is_refused() {
        for file in ["../a.dds.zst", "a/b.dds.zst", "settings.json"] {
            let error = decompress(Path::new("."), file).expect_err("refused");
            assert!(error.contains("not a texture"), "{file}: {error}");
        }
    }

    #[test]
    #[ignore = "needs POB2_SRC (PoB2 src folder)"]
    fn reads_real_pictures_at_the_asked_size() {
        let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
        let folder = tree_folder(&src, "1_0").expect("version");
        let wanted = |file: &str, layer, width, height| Wanted {
            file: file.to_owned(),
            layer,
            width,
            height,
        };
        let pictures = read_pictures(
            &folder,
            &[
                wanted("skills_128_128_BC1.dds.zst", 1, 0, 0),
                wanted("missing.dds.zst", 1, 0, 0),
                wanted("group-background_228_232_BC7.dds.zst", 1, 217, 221),
            ],
            128,
        );

        let icon = pictures[0].as_ref().expect("icon");
        assert_eq!((icon.width, icon.height), (128, 128));
        assert!(icon.rgba.chunks(4).any(|p| p[0] > 40), "not a black square");
        assert!(pictures[1].is_err());
        let frame = pictures[2].as_ref().expect("frame");
        assert_eq!((frame.width, frame.height), (108, 110));
        let centre = (frame.height / 2 * frame.width + frame.width / 2) as usize * 4;
        assert!(frame.rgba[centre + 3] < 40, "a frame is hollow");
    }
}
