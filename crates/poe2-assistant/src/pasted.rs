//! What the player pasted as their character or as the build they follow: one field takes
//! everything, and this module works out what it is (ADR-0018).
//!
//! A Path of Building code (alone, on several lines, or inside a message), its XML, the content of
//! a game `.build` file, the path of a file of this PC, or a link to a build shared on a site that
//! hands its code out. For the other pages, the answer says what to do there.
//!
//! A link is downloaded here, through `poe2-market`, and only because the player pasted it into
//! the field made for it: nothing in this module runs on its own.

use std::{
    fmt,
    fs::File,
    io::{self, Read},
    path::Path,
};

use anyhow::{Error, Result, bail};
use poe2_build_io::{
    BuildCodeError, BuildDirError, GameBuildError, GameFileError, MAX_GAME_BUILD_BYTES,
    build_xml_from_text, parse_game_build,
};
use poe2_market::{
    DEFAULT_USER_AGENT, MarketError, Transport, UreqTransport, fetch_ninja_build, fetch_pobb_build,
    ninja_build_id_from_link, pobb_id_from_link,
};
use poe2_pob::PobError;

use crate::local_path::reject_network_path;

/// Largest file read. The XML of a real build is a few hundred KB.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// A text this long without a space can only be a build code, whole or cut.
const CODE_LENGTH: usize = 60;
/// What a build file is called.
const FILE_ENDINGS: [&str; 4] = [".build", ".xml", ".txt", ".zip"];

/// What the player gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PastedKind {
    /// The build itself: a code, an XML or the content of a file.
    Code,
    /// A link to a shared build.
    Link,
    /// The path of a file of this PC.
    File,
}

/// A build ready to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedBuild {
    /// What it was.
    pub kind: PastedKind,
    /// What is remembered: the text itself, the address of the link, or the full path.
    pub source: String,
    /// The build: a code, an XML or the content of a `.build` file.
    pub text: String,
}

/// Why a build is refused, in one sentence that says what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing was pasted.
    Empty,
    /// Path of Building 2 has no saved build, and nothing else was given.
    NoCharacter,
    /// The player asked for the last save of Path of Building 2, and there is none.
    NoSave,
    /// Not a build at all.
    NotABuild,
    /// A code cut when it was copied.
    CutCode,
    /// A build of the first game.
    OtherGame,
    /// The content of a `.build` file that cannot be read.
    BadGameFile,
    /// The link leads to nothing.
    DeadLink,
    /// The site did not answer.
    NoAnswer,
    /// A guide or a planner of Maxroll: it hands out a file only.
    Maxroll,
    /// A build code shared on Maxroll.
    MaxrollCode,
    /// A page of Mobalytics.
    Mobalytics,
    /// A character of poe.ninja.
    NinjaCharacter,
    /// Any other page.
    OtherSite,
    /// A file that is not there.
    NoFile,
    /// The file of the live character is gone.
    LostFile,
    /// The folder of the live character's saves can no longer be read.
    LostFolder,
    /// A file that cannot be opened.
    LockedFile,
    /// A file that is not a build.
    NotABuildFile,
    /// An archive.
    Archive,
    /// Path of Building 2 is not on this PC.
    NoPathOfBuilding,
    /// The build was made with a newer Path of Building 2.
    NewerPathOfBuilding,
    /// Path of Building 2 refuses the build.
    Unreadable,
    /// Path of Building 2 is in an unknown state.
    Broken,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "Paste a build code or a build link",
            Self::NoCharacter => "No character yet",
            Self::NoSave => "Path of Building 2 has no saved character on this PC",
            Self::NotABuild => "This is not a build: paste a build code or a build link",
            Self::CutCode => "This code is cut: copy it again, whole",
            Self::OtherGame => "This build is for Path of Exile 1",
            Self::BadGameFile => "This build file is damaged: download it again",
            Self::DeadLink => "This link leads to no build: check it",
            Self::NoAnswer => "The site does not answer: try again, or paste the build code",
            Self::Maxroll => "On Maxroll, press “Download Build File”, then choose that file here",
            Self::MaxrollCode => "On this Maxroll page, press “Copy”, then paste the code here",
            Self::Mobalytics => "On Mobalytics, press “Copy Code”, then paste it here",
            Self::NinjaCharacter => {
                "On poe.ninja, copy the Path of Building code, then paste it here"
            }
            Self::OtherSite => "This page cannot be read: copy the build code there, then paste it",
            Self::NoFile => "This file is not on this PC: check its path",
            Self::LostFile => "The file of your character is gone: paste or choose it again",
            Self::LostFolder => "The folder of your Path of Building saves cannot be read",
            Self::LockedFile => "This file cannot be opened",
            Self::NotABuildFile => "This file is not a build",
            Self::Archive => "Open this .zip first, then choose the build file inside",
            Self::NoPathOfBuilding => {
                "Path of Building 2 was not found: choose its folder in Settings"
            }
            Self::NewerPathOfBuilding => {
                "This build needs a newer Path of Building 2: update it, then try again"
            }
            Self::Unreadable => "Path of Building 2 cannot read this build: try another one",
            Self::Broken => "Something broke: restart the app",
        })
    }
}

impl std::error::Error for Refusal {}

/// The one sentence to show for a build that could not be read or loaded. The details are for the
/// log only.
#[must_use]
pub fn explain(error: &Error) -> String {
    // A sentence made for the player says it best.
    if let Some(refusal) = error.downcast_ref::<Refusal>() {
        return refusal.to_string();
    }
    let known = error.chain().find_map(|cause| {
        if let Some(pob) = cause.downcast_ref::<PobError>() {
            return Some(match pob {
                PobError::NotPobSource(_) => Refusal::NoPathOfBuilding,
                PobError::BuildRejected(why) if why.contains("newer") => {
                    Refusal::NewerPathOfBuilding
                }
                PobError::EngineCorrupted(_) => Refusal::Broken,
                _ => Refusal::Unreadable,
            });
        }
        if let Some(code) = cause.downcast_ref::<BuildCodeError>() {
            return Some(refused_code(code));
        }
        if cause.downcast_ref::<GameBuildError>().is_some() {
            return Some(Refusal::BadGameFile);
        }
        if cause.downcast_ref::<BuildDirError>().is_some() {
            return Some(Refusal::NoCharacter);
        }
        let file = cause.downcast_ref::<GameFileError>()?;
        Some(if file.source.kind() == io::ErrorKind::NotFound {
            Refusal::LostFile
        } else {
            Refusal::LockedFile
        })
    });
    known.unwrap_or(Refusal::Unreadable).to_string()
}

/// Works out what `pasted` is and reads it. A link is downloaded with `transport`.
///
/// # Errors
///
/// A [`Refusal`], with its cause when there is one: the text of the error is the sentence to show.
pub fn read_pasted<T: Transport>(pasted: &str, transport: &T) -> Result<PastedBuild> {
    let text = without_wrapping(pasted);
    if text.is_empty() {
        bail!(Refusal::Empty);
    }
    if is_document(text) {
        return Ok(PastedBuild {
            kind: PastedKind::Code,
            source: text.to_owned(),
            text: checked(text)?,
        });
    }
    if let Some(path) = as_path(text) {
        return read_path(path);
    }
    if let Some(link) = shared_link(text) {
        return Ok(PastedBuild {
            kind: PastedKind::Link,
            text: link.download(transport)?,
            source: link.address(),
        });
    }
    match code_in(text) {
        Ok(code) => Ok(PastedBuild {
            kind: PastedKind::Code,
            source: code.to_owned(),
            text: code.to_owned(),
        }),
        // A page of a known site says what to do there; else the code says what is wrong.
        Err(refusal) => bail!(page_advice(text).unwrap_or(refusal)),
    }
}

/// [`read_pasted`] over the real network. Call it only when the player asked for it: they pasted
/// this text into a field made to read it.
///
/// # Errors
///
/// Those of [`read_pasted`].
pub fn read_pasted_online(pasted: &str) -> Result<PastedBuild> {
    read_pasted(
        pasted,
        &UreqTransport::without_redirects(DEFAULT_USER_AGENT),
    )
}

/// The build in the `content` of a file the player chose, called `name`. Such a file is a build or
/// nothing: a link or a path in it is not followed.
///
/// # Errors
///
/// A [`Refusal`], as [`read_pasted`].
pub fn read_chosen(name: &str, content: &str) -> Result<PastedBuild> {
    if is_archive(name) {
        bail!(Refusal::Archive);
    }
    let text = checked_file(content)?;
    Ok(PastedBuild {
        kind: PastedKind::Code,
        source: text.clone(),
        text,
    })
}

fn is_archive(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// Reads the file whose path was pasted.
fn read_path(path: &str) -> Result<PastedBuild> {
    if is_archive(path) {
        bail!(Refusal::Archive);
    }
    reject_network_path(path)?;
    let path = std::path::absolute(path).map_err(|e| Error::new(e).context(Refusal::NoFile))?;
    Ok(PastedBuild {
        kind: PastedKind::File,
        text: read_build_file(&path)?,
        source: path.to_string_lossy().into_owned(),
    })
}

/// The build of a file already known to be on this PC: the content of a game `.build` file, the
/// XML of Path of Building 2, or a code.
///
/// # Errors
///
/// Those of [`read_pasted`].
pub fn read_build_file(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| {
            let refusal = match error.kind() {
                io::ErrorKind::NotFound => Refusal::NoFile,
                _ => Refusal::LockedFile,
            };
            Error::new(error).context(refusal)
        })?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        bail!(Refusal::NotABuildFile);
    }
    let text =
        String::from_utf8(bytes).map_err(|e| Error::new(e).context(Refusal::NotABuildFile))?;
    checked_file(&text)
}

/// [`checked`] on the content of a file: what to do is about a file, not about something pasted.
fn checked_file(content: &str) -> Result<String> {
    checked(without_wrapping(content)).map_err(|error| match error.downcast_ref::<Refusal>() {
        Some(Refusal::NotABuild | Refusal::CutCode) => error.context(Refusal::NotABuildFile),
        _ => error,
    })
}

/// What a remembered source was. A code holds neither a dot nor a colon.
#[must_use]
pub fn kind_of(source: &str) -> PastedKind {
    if source.starts_with(['<', '{']) {
        PastedKind::Code
    } else if as_path(source).is_some() {
        PastedKind::File
    } else if shared_link(source).is_some() {
        PastedKind::Link
    } else {
        PastedKind::Code
    }
}

/// What to call it on screen: `pobb.in/abc`, `live.build`, or nothing for a code.
#[must_use]
pub fn name_of(source: &str) -> Option<String> {
    match kind_of(source) {
        PastedKind::Code => None,
        PastedKind::Link => shared_link(source).map(|link| link.name()),
        PastedKind::File => Path::new(source)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
    }
}

/// Whether `text` is the content of a game `.build` file (JSON) and not a build of Path of
/// Building 2.
#[must_use]
pub fn is_game_text(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('{')
}

/// Whether `text` starts as the XML of a build or as the content of a `.build` file. A message can
/// start with `<` too: `<Exile> https://pobb.in/abc`.
fn is_document(text: &str) -> bool {
    ["{", "<?xml", "<PathOfBuilding"]
        .iter()
        .any(|start| text.starts_with(start))
}

/// The text without what surrounds it in a chat or an editor: white space, quotes, back quotes,
/// the brackets of `<https://…>`.
fn without_wrapping(text: &str) -> &str {
    let text = text.trim_matches(|c: char| c.is_whitespace() || "\u{feff}\"`".contains(c));
    let bracketed = text.strip_prefix('<').and_then(|t| t.strip_suffix('>'));
    match bracketed {
        Some(inside) if inside.contains("://") && !inside.contains(['<', '\n']) => inside,
        _ => text,
    }
}

/// Checks that `text` is a build, without loading it.
fn checked(text: &str) -> Result<String> {
    if is_game_text(text) {
        if text.len() > MAX_GAME_BUILD_BYTES {
            bail!(Refusal::NotABuild);
        }
        parse_game_build(text).map_err(|e| Error::new(e).context(Refusal::BadGameFile))?;
        return Ok(text.to_owned());
    }
    if text.starts_with('<') && !text.contains("<PathOfBuilding2") {
        bail!(if text.contains("<PathOfBuilding>") {
            Refusal::OtherGame
        } else {
            Refusal::NotABuild
        });
    }
    build_xml_from_text(text).map_err(|error| {
        let refusal = refused_code(&error);
        Error::new(error).context(refusal)
    })?;
    Ok(text.to_owned())
}

fn refused_code(error: &BuildCodeError) -> Refusal {
    match error {
        BuildCodeError::Truncated | BuildCodeError::NotCompressed(_) => Refusal::CutCode,
        BuildCodeError::Poe1Build => Refusal::OtherGame,
        BuildCodeError::Unreadable | BuildCodeError::TooLarge => Refusal::Unreadable,
        _ => Refusal::NotABuild,
    }
}

/// The path of a file, when that is what `text` is. A code never looks like one.
fn as_path(text: &str) -> Option<&str> {
    let text = text.strip_prefix("file:///").unwrap_or(text);
    if text.contains(['\n', '<', '{']) || text.contains("://") {
        return None;
    }
    let mut letters = text.chars();
    let drive =
        letters.next().is_some_and(|c| c.is_ascii_alphabetic()) && letters.next() == Some(':');
    let network = text.starts_with(r"\\") || text.starts_with("//");
    let lower = text.to_ascii_lowercase();
    let named = FILE_ENDINGS.iter().any(|ending| lower.ends_with(ending));
    (drive || network || named).then_some(text)
}

/// A build the app may download: its site hands the code out at a fixed address.
enum SharedLink {
    Pobb(String),
    Ninja(String),
}

impl SharedLink {
    fn name(&self) -> String {
        match self {
            Self::Pobb(id) => format!("pobb.in/{id}"),
            Self::Ninja(id) => format!("poe.ninja/poe2/pob/{id}"),
        }
    }

    fn address(&self) -> String {
        format!("https://{}", self.name())
    }

    fn download<T: Transport>(&self, transport: &T) -> Result<String> {
        let code = match self {
            Self::Pobb(id) => fetch_pobb_build(transport, id),
            Self::Ninja(id) => fetch_ninja_build(transport, id),
        }
        .map_err(|error| {
            let refusal = match &error {
                MarketError::NoSuchBuild { .. } => Refusal::DeadLink,
                _ => Refusal::NoAnswer,
            };
            Error::new(error).context(refusal)
        })?;
        checked(&code)
    }
}

/// The first link to a shared build in `text`, alone or in the middle of a message.
fn shared_link(text: &str) -> Option<SharedLink> {
    // A video site wraps its links: `https://…/redirect?q=https%3A%2F%2Fpobb.in%2Fabc`.
    let text = text
        .replace("%3A", ":")
        .replace("%2F", "/")
        .replace("%3a", ":")
        .replace("%2f", "/");
    words(&text).find_map(|word| {
        pobb_id_from_link(word)
            .map(SharedLink::Pobb)
            .or_else(|| ninja_build_id_from_link(word).map(SharedLink::Ninja))
    })
}

/// The pieces of a message a link or a code can be.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || "<>()[]\"'`=&|,;!".contains(c))
        .map(|word| word.trim_end_matches(['.', ':', '?']))
        .filter(|word| !word.is_empty())
}

/// The build code in `text`: the whole of it, or the longest word of a message.
fn code_in(text: &str) -> Result<&str, Refusal> {
    let whole = if text.starts_with('<') {
        Err(Refusal::NotABuild)
    } else {
        build_xml_from_text(text).map_err(|error| refused_code(&error))
    };
    let Err(refusal) = whole else {
        return Ok(text);
    };
    let longest = words(text)
        .max_by_key(|word| word.len())
        .unwrap_or_default();
    // A short word reads like a cut code: it is only not a build.
    if longest.len() < CODE_LENGTH {
        return Err(match refusal {
            Refusal::CutCode => Refusal::NotABuild,
            refusal => refusal,
        });
    }
    match build_xml_from_text(longest) {
        Ok(_) => Ok(longest),
        Err(error) => Err(refused_code(&error)),
    }
}

/// What to do on a page the app does not read. `None`: `text` holds no link.
fn page_advice(text: &str) -> Option<Refusal> {
    words(text).find_map(|word| {
        let lower = word.to_ascii_lowercase();
        let address = lower.split_once("://").map(|(_, address)| address);
        let page = address.unwrap_or(&lower);
        let page = page.strip_prefix("www.").unwrap_or(page);
        match page.split(['/', '?', '#']).next().unwrap_or_default() {
            "maxroll.gg" if page.starts_with("maxroll.gg/poe2/pob/") => Some(Refusal::MaxrollCode),
            "maxroll.gg" => Some(Refusal::Maxroll),
            "mobalytics.gg" => Some(Refusal::Mobalytics),
            "poe.ninja" => Some(Refusal::NinjaCharacter),
            "pobb.in" => Some(Refusal::DeadLink),
            _ => address.map(|_| Refusal::OtherSite),
        }
    })
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, env, fs, path::PathBuf};

    use anyhow::Context;
    use poe2_market::HttpResponse;

    use super::*;

    const CODE: &str =
        include_str!("../../poe2-build-io/tests/fixtures/witch-infernalist-lvl80.code.txt");
    const XML: &str = "<?xml version=\"1.0\"?>\n<PathOfBuilding2><Build/></PathOfBuilding2>";
    const GAME: &str = r#"{ "name": "x", "ascendancy": "Witch1" }"#;

    struct Fake {
        body: String,
        status: u16,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn answering(status: u16, body: &str) -> Self {
            Self {
                body: body.to_owned(),
                status,
                calls: RefCell::default(),
            }
        }
    }

    impl Transport for Fake {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, MarketError> {
            self.calls.borrow_mut().push(url.to_owned());
            Ok(HttpResponse {
                status: self.status,
                etag: None,
                body: self.body.clone(),
            })
        }

        fn get_capped(&self, url: &str, _: usize) -> Result<HttpResponse, MarketError> {
            self.get(url, None)
        }
    }

    /// Reads a text that must not reach the network.
    fn read(text: &str) -> Result<PastedBuild> {
        let fake = Fake::answering(500, "");
        let build = read_pasted(text, &fake);
        assert!(fake.calls.borrow().is_empty(), "no request for {text:.60}");
        build
    }

    fn refusal(text: &str) -> Refusal {
        let error = read(text).expect_err(text);
        *error
            .downcast_ref::<Refusal>()
            .unwrap_or_else(|| panic!("{text:.60}: {error:#}"))
    }

    fn temp_file(name: &str, content: &[u8]) -> PathBuf {
        let path = env::temp_dir().join(format!("poe2-pasted-{}-{name}", std::process::id()));
        fs::write(&path, content).expect("write temp file");
        path
    }

    #[test]
    fn a_code_is_found_alone_wrapped_on_several_lines_or_in_a_message() {
        let code = CODE.trim();
        let lines: Vec<&str> = code
            .as_bytes()
            .chunks(76)
            .map(|line| std::str::from_utf8(line).expect("ascii"))
            .collect();

        for text in [
            code.to_owned(),
            format!("  \n{code}\n\n"),
            format!("```\n{code}\n```"),
            format!("\"{code}\""),
            format!("My build, enjoy: {code} (made on Monday)"),
        ] {
            let build = read(&text).expect("code");
            assert_eq!(build.kind, PastedKind::Code);
            // The `=` that fill the end of a code mean nothing.
            assert!(build.text.trim_end_matches('=') == code.trim_end_matches('='));
            assert!(build.source == build.text);
        }
        let several = read(&lines.join("\r\n")).expect("several lines");
        let xml = |code: &str| build_xml_from_text(code).expect("xml");
        assert!(xml(&several.text) == xml(code));
    }

    #[test]
    fn the_xml_and_the_content_of_a_game_file_are_builds_too() {
        for text in [XML, GAME, &format!("\u{feff}{XML}\n")] {
            let build = read(text).expect("build");
            assert_eq!(build.kind, PastedKind::Code);
            assert_eq!(build.source, build.text);
        }
    }

    #[test]
    fn a_link_to_a_shared_build_is_downloaded_once_wherever_it_is_in_the_text() {
        for (text, url, address) in [
            (
                " https://pobb.in/abc123\n",
                "https://pobb.in/abc123/raw",
                "https://pobb.in/abc123",
            ),
            (
                "WWW.pobb.in/abc",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "http://pobb.in/abc",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "pob2://pobbin/abc",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "<https://pobb.in/abc>",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "Try [my build](https://pobb.in/abc), it is good.",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "https://www.youtube.com/redirect?event=x&q=https%3A%2F%2Fpobb.in%2Fabc&v=y",
                "https://pobb.in/abc/raw",
                "https://pobb.in/abc",
            ),
            (
                "https://poe.ninja/poe2/pob/1a2b3",
                "https://poe.ninja/poe2/pob/raw/1a2b3",
                "https://poe.ninja/poe2/pob/1a2b3",
            ),
        ] {
            let fake = Fake::answering(200, CODE);

            let build = read_pasted(text, &fake).expect(text);

            assert_eq!(*fake.calls.borrow(), [url], "{text}");
            assert_eq!(build.kind, PastedKind::Link, "{text}");
            assert_eq!(build.source, address, "{text}");
            assert!(build.text == CODE.trim(), "{text}");
        }
    }

    #[test]
    fn a_link_inside_a_build_is_not_followed() {
        let text = "<PathOfBuilding2><Notes>see https://pobb.in/abc</Notes></PathOfBuilding2>";

        assert_eq!(read(text).expect("xml").kind, PastedKind::Code);
    }

    #[test]
    fn a_link_that_gives_no_build_says_why() {
        for (status, body, expected) in [
            (404, "", Refusal::DeadLink),
            (503, "", Refusal::NoAnswer),
            (200, "<html>hello</html>", Refusal::NotABuild),
        ] {
            let error = read_pasted("https://pobb.in/abc", &Fake::answering(status, body))
                .expect_err("no build");
            assert_eq!(error.downcast_ref::<Refusal>(), Some(&expected), "{status}");
        }
    }

    #[test]
    fn a_page_that_is_not_read_says_what_to_do_there() {
        for (text, expected) in [
            (
                "https://maxroll.gg/poe2/build-guides/some-titan",
                Refusal::Maxroll,
            ),
            ("maxroll.gg/poe2/planner/abc", Refusal::Maxroll),
            ("https://maxroll.gg/poe2/pob/abc", Refusal::MaxrollCode),
            (
                "https://mobalytics.gg/poe-2/builds/some-build",
                Refusal::Mobalytics,
            ),
            (
                "https://poe.ninja/poe2/builds/league/character/a/b",
                Refusal::NinjaCharacter,
            ),
            ("https://pobb.in/a/b/c", Refusal::DeadLink),
            ("https://example.com/build", Refusal::OtherSite),
        ] {
            assert_eq!(refusal(text), expected, "{text}");
        }
    }

    #[test]
    fn a_text_that_is_not_a_build_says_what_is_wrong_with_it() {
        let cut = &CODE.trim()[..CODE.trim().len() / 2];
        for (text, expected) in [
            ("   ", Refusal::Empty),
            ("hello", Refusal::NotABuild),
            ("my witch, level 80", Refusal::NotABuild),
            ("<html><body>no</body></html>", Refusal::NotABuild),
            (
                "<PathOfBuilding><Build/></PathOfBuilding>",
                Refusal::OtherGame,
            ),
            ("{\"name\":", Refusal::BadGameFile),
            (cut, Refusal::CutCode),
        ] {
            assert_eq!(refusal(text), expected, "{text:.60}");
        }
    }

    #[test]
    fn a_file_is_read_by_its_path_whatever_it_holds() {
        for (name, content) in [
            ("a.build", GAME.as_bytes()),
            ("a.xml", XML.as_bytes()),
            ("a.txt", CODE.as_bytes()),
        ] {
            let path = temp_file(name, content);
            for text in [
                path.to_string_lossy().into_owned(),
                format!("\"{}\"", path.display()),
                format!("file:///{}", path.display()),
            ] {
                let build = read(&text).expect(name);
                assert_eq!(build.kind, PastedKind::File);
                assert_eq!(build.text.as_bytes(), content.trim_ascii());
                assert_eq!(kind_of(&build.source), PastedKind::File);
                assert!(name_of(&build.source).expect("name").ends_with(name));
            }
            fs::remove_file(&path).expect("remove");
        }
    }

    #[test]
    fn a_file_that_cannot_be_used_says_why() {
        let picture = temp_file("picture.xml", &[0xff, 0xd8, 0xff]);
        let letter = temp_file("letter.txt", b"Dear exile");
        let game = temp_file("damaged.build", b"{ \"name\": 3");

        for (text, expected) in [
            ("C:/no/such/file.build".to_owned(), Refusal::NoFile),
            ("builds.zip".to_owned(), Refusal::Archive),
            (picture.display().to_string(), Refusal::NotABuildFile),
            (letter.display().to_string(), Refusal::NotABuildFile),
            (game.display().to_string(), Refusal::BadGameFile),
        ] {
            assert_eq!(refusal(&text), expected, "{text}");
        }
        for path in [picture, letter, game] {
            fs::remove_file(path).expect("remove");
        }
        let network = read("//server/share/live.build").expect_err("network");
        assert!(network.to_string().contains("Network"), "{network}");
    }

    #[test]
    fn a_remembered_source_says_what_it_was() {
        assert_eq!(kind_of(CODE.trim()), PastedKind::Code);
        assert_eq!(kind_of(GAME), PastedKind::Code);
        assert_eq!(name_of(CODE.trim()), None);
        assert_eq!(
            name_of("https://pobb.in/abc").as_deref(),
            Some("pobb.in/abc")
        );
        assert_eq!(
            name_of("https://poe.ninja/poe2/pob/1a").as_deref(),
            Some("poe.ninja/poe2/pob/1a")
        );
        assert_eq!(
            name_of("C:/Users/me/live.build").as_deref(),
            Some("live.build")
        );
    }

    #[test]
    fn any_failure_is_explained_in_one_short_sentence() {
        let pob = |error: PobError| explain(&Error::new(error).context("loading the build"));

        assert_eq!(
            pob(PobError::NotPobSource(PathBuf::from("x"))),
            Refusal::NoPathOfBuilding.to_string()
        );
        assert_eq!(
            pob(PobError::BuildRejected(
                "this build was made with a newer Path of Building 2".to_owned()
            )),
            Refusal::NewerPathOfBuilding.to_string()
        );
        assert_eq!(
            pob(PobError::BuildRejected("bad root".to_owned())),
            Refusal::Unreadable.to_string()
        );
        let gone = GameFileError {
            path: PathBuf::from("live.build"),
            source: io::Error::from(io::ErrorKind::NotFound),
        };
        assert_eq!(explain(&Error::new(gone)), Refusal::LostFile.to_string());
        assert_eq!(
            explain(&anyhow::anyhow!("a stack trace")),
            Refusal::Unreadable.to_string()
        );
        let wrapped = Err::<(), _>(Error::new(Refusal::CutCode))
            .context("reading the target")
            .expect_err("wrapped");
        assert_eq!(explain(&wrapped), Refusal::CutCode.to_string());
    }

    #[test]
    fn a_message_that_starts_with_a_name_in_brackets_is_still_read() {
        let fake = Fake::answering(200, CODE);
        let link = read_pasted("<Exile> https://pobb.in/abc", &fake).expect("link");
        assert_eq!(link.kind, PastedKind::Link);
        assert_eq!(*fake.calls.borrow(), ["https://pobb.in/abc/raw"]);

        let code = read(&format!("<Exile> {}", CODE.trim())).expect("code");
        assert_eq!(code.text, CODE.trim().trim_end_matches('='));

        for text in ["<Exile> hello", "<html><body>Hello</body></html>"] {
            let refused = read(text).expect_err(text);
            assert_eq!(
                refused.to_string(),
                Refusal::NotABuild.to_string(),
                "{text}"
            );
        }
    }

    #[test]
    fn a_chosen_file_is_a_build_or_nothing() {
        for content in [CODE, XML, GAME] {
            let build = read_chosen("mine.txt", content).expect("a build");
            assert_eq!(build.kind, PastedKind::Code);
            assert_eq!(build.text, content.trim());
        }
        // Neither a link nor a path written in a file is followed.
        for content in ["https://pobb.in/abc", "C:/builds/mine.xml", "my notes"] {
            let refused = read_chosen("notes.txt", content).expect_err(content);
            assert_eq!(
                refused.to_string(),
                Refusal::NotABuildFile.to_string(),
                "{content}"
            );
        }
        let archive = read_chosen("Builds.ZIP", "PK").expect_err("archive");
        assert_eq!(archive.to_string(), Refusal::Archive.to_string());
    }
}
