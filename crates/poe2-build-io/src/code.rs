//! Reading of PoB2 **build codes** (the text that is shared or pasted).
//!
//! Format: build XML, zlib-compressed, encoded in "URL-safe" base64
//! (`-` and `_` instead of `+` and `/`). Decoding is size-bounded before
//! and after decompression: the code comes from a clipboard, a website or a
//! language model, not from a trusted source.

use std::io::Read;

use flate2::read::ZlibDecoder;

/// Maximum size of a code (characters). A real build is ~10,000 characters.
const MAX_CODE_CHARS: usize = 2 * 1024 * 1024;
/// Maximum size of the decompressed XML. A real build is a few tens of KB;
/// the bound protects against a decompression bomb (a few KB → several GB).
const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;
/// PoB2's XML reader tries every way to share a run of white space between three patterns: 1,000
/// spaces take it 0.4 s, 10,000 take minutes. A real build indents by a few tabs.
const MAX_WHITE_RUN: usize = 500;
/// It also reads to the end of the text for every comment left open.
const MAX_OPEN_COMMENTS: usize = 100;
/// Root of a PoB2 build XML.
const POB2_ROOT: &str = "<PathOfBuilding2";
/// Root of a PoB1 build XML (other game: refused with a dedicated message).
const POB1_ROOT: &str = "<PathOfBuilding>";

/// Failure to read a build code.
#[derive(Debug, thiserror::Error)]
pub enum BuildCodeError {
    /// Nothing to read.
    #[error(
        "the build code is empty: paste the code exported from PoB2 (Import/Export → Generate)"
    )]
    Empty,
    /// Code larger than the bound.
    #[error("build code too long ({0} characters): this is not a PoB2 code")]
    TooLong(usize),
    /// Character outside the base64 alphabet.
    #[error(
        "invalid character \"{0}\" in the code: copy it whole, without quotes or surrounding text"
    )]
    BadCharacter(char),
    /// Impossible base64 length: truncated code.
    #[error("incomplete code (impossible length): it was probably truncated when copied")]
    Truncated,
    /// Invalid zlib stream.
    #[error("the code is not a valid compressed build: {0}")]
    NotCompressed(#[source] std::io::Error),
    /// Decompressed XML too large.
    #[error("the decompressed build exceeds {} MB: refused", MAX_XML_BYTES / (1024 * 1024))]
    TooLarge,
    /// Written so that PoB2 would take minutes, or days, to read it.
    #[error("this build cannot be read: its text is not one PoB2 writes")]
    Unreadable,
    /// Decompressed content not UTF-8.
    #[error("the decompressed build is not UTF-8 text")]
    NotUtf8,
    /// Build of another game.
    #[error("this is a Path of Building code for Path of Exile 1, not PoB2 (Path of Exile 2)")]
    Poe1Build,
    /// XML without a `PathOfBuilding2` root.
    #[error("the decompressed content is not a PoB2 build (<PathOfBuilding2> root missing)")]
    NotPob2,
}

/// Returns the XML of a build from a **text**: either already XML
/// (starts with `<`), or a build code to decode.
///
/// # Errors
///
/// See [`decode_build_code`]; of an XML, only its size and what would freeze PoB2 are
/// checked here (PoB2 checks the rest at load time).
///
/// # Example
///
/// ```
/// let xml = poe2_build_io::build_xml_from_text("<PathOfBuilding2/>")?;
/// assert_eq!(xml, "<PathOfBuilding2/>");
/// # Ok::<(), poe2_build_io::BuildCodeError>(())
/// ```
pub fn build_xml_from_text(text: &str) -> Result<String, BuildCodeError> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('<') {
        check_xml(text)?;
        Ok(text.to_owned())
    } else {
        decode_build_code(trimmed)
    }
}

/// Decodes a PoB2 build code into XML.
///
/// Spaces and line breaks (copy over several lines), the `=` padding and both
/// base64 alphabets (URL-safe and standard) are accepted.
///
/// # Errors
///
/// A [`BuildCodeError`] gives the cause: empty code, too long, invalid
/// character, truncated, not compressed, too large once decompressed, not UTF-8,
/// or XML that is not a PoB2 build.
pub fn decode_build_code(code: &str) -> Result<String, BuildCodeError> {
    let bytes = base64_decode(code)?;
    let mut xml = String::new();
    ZlibDecoder::new(bytes.as_slice())
        .take(MAX_XML_BYTES + 1)
        .read_to_string(&mut xml)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidData if error.to_string().contains("UTF-8") => {
                BuildCodeError::NotUtf8
            }
            _ => BuildCodeError::NotCompressed(error),
        })?;
    check_xml(&xml)?;
    if xml.contains(POB1_ROOT) {
        return Err(BuildCodeError::Poe1Build);
    }
    if !xml.contains(POB2_ROOT) {
        return Err(BuildCodeError::NotPob2);
    }
    Ok(xml)
}

/// Refuses what PoB2 could not read in a reasonable time.
fn check_xml(xml: &str) -> Result<(), BuildCodeError> {
    if u64::try_from(xml.len()).unwrap_or(u64::MAX) > MAX_XML_BYTES {
        return Err(BuildCodeError::TooLarge);
    }
    let white_run = xml
        .split(|c: char| !(c.is_ascii_whitespace() || c == '\u{b}'))
        .any(|run| run.len() > MAX_WHITE_RUN);
    let after_comments = xml.rfind("-->").map_or(xml, |end| &xml[end..]);
    if white_run || after_comments.matches("<!--").count() > MAX_OPEN_COMMENTS {
        return Err(BuildCodeError::Unreadable);
    }
    Ok(())
}

fn base64_value(c: char) -> Option<u8> {
    match c {
        'A'..='Z' => Some(c as u8 - b'A'),
        'a'..='z' => Some(c as u8 - b'a' + 26),
        '0'..='9' => Some(c as u8 - b'0' + 52),
        '-' | '+' => Some(62),
        '_' | '/' => Some(63),
        _ => None,
    }
}

/// Tolerant base64 decoding (see [`decode_build_code`]).
fn base64_decode(input: &str) -> Result<Vec<u8>, BuildCodeError> {
    if input.chars().count() > MAX_CODE_CHARS {
        return Err(BuildCodeError::TooLong(input.chars().count()));
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut buffer, mut bits, mut count) = (0_u32, 0_u32, 0_usize);
    for c in input.chars().filter(|c| !c.is_whitespace() && *c != '=') {
        let value = base64_value(c).ok_or(BuildCodeError::BadCharacter(c))?;
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        count += 1;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    if count == 0 {
        return Err(BuildCodeError::Empty);
    }
    // A remainder of 6 bits (1 character out of 4) encodes no byte: truncated code.
    if count % 4 == 1 {
        return Err(BuildCodeError::Truncated);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::*;

    const CODE: &str = include_str!("../tests/fixtures/witch-infernalist-lvl80.code.txt");
    const XML: &str = include_str!("../tests/fixtures/witch-infernalist-lvl80.xml");

    /// Encodes like PoB2 (zlib + URL-safe base64): used for round trips.
    fn encode(xml: &str) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(xml.as_bytes()).expect("compression");
        let bytes = encoder.finish().expect("end of stream");
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0_u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            }
        }
        out
    }

    #[test]
    fn decodes_a_real_pob2_code_into_the_same_xml_as_the_interface() {
        let xml = decode_build_code(CODE).expect("real code");

        assert_eq!(xml, XML);
    }

    #[test]
    fn tolerates_spaces_line_breaks_and_padding() {
        let code = encode("<PathOfBuilding2><Build/></PathOfBuilding2>");
        let cut = code
            .as_bytes()
            .chunks(10)
            .map(|c| std::str::from_utf8(c).expect("ascii"))
            .collect::<Vec<_>>()
            .join("\r\n  ");

        let xml = decode_build_code(&format!("{cut}==")).expect("decoded");

        assert_eq!(xml, "<PathOfBuilding2><Build/></PathOfBuilding2>");
    }

    #[test]
    fn build_xml_from_text_lets_xml_through_and_decodes_the_rest() {
        assert_eq!(
            build_xml_from_text("\u{feff}  <PathOfBuilding2/> ").expect("xml"),
            "\u{feff}  <PathOfBuilding2/> "
        );
        assert_eq!(
            build_xml_from_text(&format!("\n{CODE}\n")).expect("code"),
            XML
        );
    }

    #[test]
    fn explains_each_failure_instead_of_a_generic_message() {
        assert!(matches!(
            decode_build_code("  \n"),
            Err(BuildCodeError::Empty)
        ));
        assert!(matches!(
            decode_build_code("ab$d"),
            Err(BuildCodeError::BadCharacter('$'))
        ));
        assert!(matches!(
            decode_build_code("abcde"),
            Err(BuildCodeError::Truncated)
        ));
        assert!(matches!(
            decode_build_code("AAAAAAAA"),
            Err(BuildCodeError::NotCompressed(_))
        ));
        assert!(matches!(
            decode_build_code(&encode("<html>not a build</html>")),
            Err(BuildCodeError::NotPob2)
        ));
        assert!(matches!(
            decode_build_code(&encode("<PathOfBuilding><Build/></PathOfBuilding>")),
            Err(BuildCodeError::Poe1Build)
        ));
        let truncated = &CODE.trim()[..CODE.trim().len() / 2];
        assert!(
            decode_build_code(truncated).is_err(),
            "a code cut in half fails"
        );
    }

    #[test]
    fn refuses_a_decompression_bomb_without_materialising_it() {
        let huge = format!(
            "<PathOfBuilding2>{}</PathOfBuilding2>",
            " ".repeat(20 * 1024 * 1024)
        );
        let code = encode(&huge);
        assert!(
            code.len() < 100_000,
            "the bomb fits in a small code: {}",
            code.len()
        );

        assert!(matches!(
            decode_build_code(&code),
            Err(BuildCodeError::TooLarge)
        ));
    }

    #[test]
    fn a_build_made_to_freeze_pob2_is_refused() {
        let build = |inside: &str| format!("<PathOfBuilding2>{inside}</PathOfBuilding2>");
        for inside in [" ".repeat(2_000), "\u{b}\t".repeat(400), "<!--".repeat(200)] {
            let xml = build(&inside);
            assert!(matches!(
                build_xml_from_text(&xml),
                Err(BuildCodeError::Unreadable)
            ));
            assert!(matches!(
                decode_build_code(&encode(&xml)),
                Err(BuildCodeError::Unreadable)
            ));
        }
        let usual = build(&format!(
            "<!-- a -->{}<Notes>a</Notes>",
            "\n\t\t".repeat(50)
        ));
        assert!(build_xml_from_text(&usual).is_ok());
    }

    #[test]
    fn refuses_an_oversized_code() {
        let long = "A".repeat(MAX_CODE_CHARS + 1);

        assert!(matches!(
            decode_build_code(&long),
            Err(BuildCodeError::TooLong(_))
        ));
    }
}
