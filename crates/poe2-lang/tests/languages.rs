//! The same items in every language must give the same English text.
//!
//! The samples are rebuilt from the game's text files (`tools/languages/build_samples.py`),
//! not copied from a running game.

use std::path::PathBuf;

fn samples(code: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/samples")
        .join(format!("{code}.txt"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    text.split("\n=====\n")
        .map(|item| item.trim_end().to_owned())
        .collect()
}

#[test]
fn affix_names_are_translated_when_they_are_not_shared() {
    // "Kaleidoscope" names one suffix only, in every language.
    for code in poe2_lang::item_languages().into_iter().skip(1) {
        let read = poe2_lang::to_english(&samples(code)[0]);
        assert!(
            read.text.contains("\"of the Kaleidoscope\" (Tier: 4)"),
            "{code}"
        );
    }
}

/// `{ Prefix Modifier "Robust" (Tier: 5) }` without the name, which stays in the language of
/// the game when several affixes share it.
fn without_affix_name(line: &str) -> String {
    match (line.starts_with('{'), line.find('"'), line.rfind('"')) {
        (true, Some(open), Some(close)) => format!("{}{}", &line[..open], &line[close + 1..]),
        _ => line.to_owned(),
    }
}

#[test]
fn every_language_reads_the_same_items() {
    let english = samples("en");
    let mut wrong = Vec::new();
    for code in poe2_lang::item_languages().into_iter().skip(1) {
        for (item, expected) in samples(code).iter().zip(&english) {
            let read = poe2_lang::to_english(item);
            assert!(read.language.is_some(), "{code}: language not seen\n{item}");
            if !read.unread.is_empty() {
                wrong.push(format!("{code}: not read {:?}", read.unread));
            }
            for (line, wanted) in read.text.lines().zip(expected.lines()) {
                let (line, wanted) = (without_affix_name(line), without_affix_name(wanted));
                if line != wanted && !read.same_name.contains(&wanted) {
                    wrong.push(format!("{code}: {line:?} instead of {wanted:?}"));
                }
            }
            assert_eq!(
                read.text.lines().count(),
                expected.lines().count(),
                "{code}"
            );
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_line_the_game_files_do_not_have_is_kept_and_reported() {
    let item = samples("fr")[1].replace("Vie maximale", "Vie imaginaire");
    let read = poe2_lang::to_english(&item);
    assert_eq!(read.unread.len(), 1);
    assert!(read.text.contains(&read.unread[0]));
}
