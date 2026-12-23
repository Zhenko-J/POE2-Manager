//! The user's live character (a game `.build` file) as the evaluator's build: sheet,
//! warnings, and a refused file leaving the previous character in place.
//!
//! Separate file: only one PoB2 engine per process.

use std::{fs, path::PathBuf};

use poe2_assistant::ItemEvaluator;
use poe2_model::{Attribute, AttributeChoice, ImportOptions};

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn the_game_build_file_is_the_live_character_and_a_bad_file_keeps_it() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../poe2-build-io/tests/fixtures/live-witch-infernalist.build");

    let (mut evaluator, import) =
        ItemEvaluator::start_from_game_file(&src, &file).expect("start from the .build file");

    let sheet = evaluator.sheet().expect("sheet");
    assert_eq!(sheet.character.class_name, "Witch");
    assert_eq!(sheet.character.ascendancy.as_deref(), Some("Infernalist"));
    assert_eq!(sheet.items.len(), 14);
    assert!(sheet.defences.life > 0.0);
    assert!(
        !import.report.warning_lines().is_empty(),
        "level note expected"
    );
    assert!(import.xml.contains("<PathOfBuilding2"));
    // The file does not say which attribute its attribute passives give: a Witch gets
    // Intelligence (PoB2's own default would have given Strength 146 / Intelligence 34).
    assert_eq!(
        (sheet.attributes.strength, sheet.attributes.intelligence),
        (41.0, 145.0)
    );
    let lines = import.report.warning_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("0 str / 0 dex / 21 int")),
        "{lines:?}"
    );

    // A file that is not a .build file is refused and the character stays.
    let bad = std::env::temp_dir().join(format!("poe2-bad-{}.build", std::process::id()));
    fs::write(&bad, "this is not json").expect("write");
    let error = evaluator.set_game_build(&bad).expect_err("refused");
    fs::remove_file(&bad).expect("remove");
    assert!(
        format!("{error:#}").contains("not a readable .build file"),
        "{error:#}"
    );
    assert_eq!(evaluator.sheet().expect("sheet").items.len(), 14);

    // A fixed attribute choice reloads the character with it.
    let strength = ImportOptions {
        attribute_choice: AttributeChoice::Fixed(Attribute::Strength),
        ..ImportOptions::default()
    };
    evaluator
        .set_game_build_with(&file, &strength)
        .expect("reload with strength");
    assert_eq!(evaluator.sheet().expect("sheet").attributes.strength, 146.0);
    assert_eq!(evaluator.attribute_choices().expect("choices").len(), 21);

    // The same file again reloads fine.
    let again = evaluator.set_game_build(&file).expect("reload");
    assert_eq!(again.xml, import.xml);
}
