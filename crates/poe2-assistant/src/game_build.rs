//! The game's `.build` file as a live build source.
//!
//! [`build_from_game_file`] reads the file, resolves it against PoB2's data and returns
//! the PoB2 build XML plus what could not be resolved. The parsing is `poe2-build-io`'s,
//! the resolution `poe2-pob`'s; this layer only adds reading the file safely.

use std::{fs::File, io::Read, path::Path};

use anyhow::{Context, Result, bail};
use poe2_build_io::{GameBuild, MAX_GAME_BUILD_BYTES, parse_game_build};
use poe2_model::{ConversionReport, ImportOptions};
use poe2_pob::PobEngine;

/// A `.build` file converted to a PoB2 build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameImport {
    /// PoB2 build XML, ready for `PobEngine::load_build_xml`.
    pub xml: String,
    /// What PoB2 could not resolve, and what was guessed.
    pub report: ConversionReport,
}

/// Reads and parses a `.build` file. The size is checked before the content is read.
///
/// # Errors
///
/// The file cannot be opened or read, is over [`MAX_GAME_BUILD_BYTES`], is not UTF-8, or is
/// not a `.build` file (the cause says which).
pub fn read_game_build(path: &Path) -> Result<GameBuild> {
    parse_game_build(&read_game_text(path)?).with_context(|| path.display().to_string())
}

/// The text of a `.build` file, not parsed yet.
///
/// # Errors
///
/// The file cannot be opened or read, is empty or is not UTF-8.
pub fn read_game_text(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut text = String::new();
    // One byte over the cap is enough for the parser to refuse the file as too large.
    file.take(MAX_GAME_BUILD_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .with_context(|| format!("cannot read {} as UTF-8 text", path.display()))?;
    if text.is_empty() {
        bail!("{} is empty: is it a .build file?", path.display());
    }
    Ok(text)
}

/// Whether `text` is the content of a `.build` file (JSON) and not a PoB2 build.
#[must_use]
pub fn is_game_text(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('{')
}

/// Converts the `.build` file at `path` into a PoB2 build, using `engine` to resolve ids.
///
/// The converted build is left loaded in `engine` (the previous one is replaced).
///
/// # Errors
///
/// Anything [`read_game_build`] reports, or PoB2 refusing the converted build.
pub fn build_from_game_file(engine: &PobEngine, path: &Path) -> Result<GameImport> {
    build_from_game_file_with(engine, path, &ImportOptions::default())
}

/// [`build_from_game_file`] with the attribute rule and the target build's attribute
/// choices (see [`PobEngine::import_game_build_with`]).
///
/// # Errors
///
/// Same as [`build_from_game_file`].
pub fn build_from_game_file_with(
    engine: &PobEngine,
    path: &Path,
    options: &ImportOptions,
) -> Result<GameImport> {
    let game = read_game_build(path)?;
    let (xml, report) = engine
        .import_game_build_with(&game, options)
        .with_context(|| format!("converting {}", path.display()))?;
    Ok(GameImport { xml, report })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf};

    use super::*;

    fn temp_file(name: &str, content: &str) -> PathBuf {
        let path = env::temp_dir().join(format!("poe2-assistant-{}-{name}", std::process::id()));
        fs::write(&path, content).expect("write temp file");
        path
    }

    #[test]
    fn a_missing_file_is_refused_naming_the_path() {
        let error = read_game_build(Path::new("no/such/file.build")).expect_err("missing");

        assert!(
            format!("{error:#}").contains("no/such/file.build"),
            "{error:#}"
        );
    }

    #[test]
    fn an_empty_file_is_refused_as_not_a_build_file() {
        let path = temp_file("empty.build", "");

        let error = read_game_build(&path).expect_err("empty");
        fs::remove_file(&path).expect("remove");

        assert!(error.to_string().contains("is empty"), "{error:#}");
    }

    #[test]
    fn a_huge_file_is_refused_without_reading_it_all() {
        let path = temp_file("huge.build", &"x".repeat(MAX_GAME_BUILD_BYTES + 10));

        let error = read_game_build(&path).expect_err("too large");
        fs::remove_file(&path).expect("remove");

        assert!(format!("{error:#}").contains("limit"), "{error:#}");
    }

    #[test]
    fn a_valid_file_is_parsed() {
        let path = temp_file("ok.build", r#"{ "name": "x", "ascendancy": "Witch1" }"#);

        let build = read_game_build(&path).expect("parses");
        fs::remove_file(&path).expect("remove");

        assert_eq!(build.ascendancy.as_deref(), Some("Witch1"));
    }
}
