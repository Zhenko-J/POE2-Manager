//! The user's live character (a game `.build` file) as the evaluator's build: sheet,
//! warnings, and a refused text leaving the previous character in place.
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_assistant::{ItemEvaluator, pasted::read_build_file};
use poe2_model::{Attribute, AttributeChoice, ImportOptions};

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn the_game_build_file_is_the_live_character_and_a_bad_text_keeps_it() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../poe2-build-io/tests/fixtures/live-witch-infernalist.build");
    let game = read_build_file(&file).expect("read the .build file");

    let mut evaluator = ItemEvaluator::start(&src, &game).expect("start from the .build file");

    let sheet = evaluator.sheet().expect("sheet");
    assert_eq!(sheet.character.class_name, "Witch");
    assert_eq!(sheet.character.ascendancy.as_deref(), Some("Infernalist"));
    assert_eq!(sheet.items.len(), 14);
    assert!(sheet.defences.life > 0.0);
    let converted = evaluator.build_text().to_owned();
    assert!(converted.contains("<PathOfBuilding2"));
    // The file does not say which attribute its attribute passives give: a Witch gets
    // Intelligence (PoB2's own default would have given Strength 146 / Intelligence 34).
    assert_eq!(
        (sheet.attributes.strength, sheet.attributes.intelligence),
        (41.0, 145.0)
    );
    let lines = evaluator.notes();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("0 str / 0 dex / 21 int")),
        "{lines:?}"
    );

    // A text that is not a .build file is refused and the character stays.
    let error = evaluator
        .set_build("{ this is not json")
        .expect_err("refused");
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
        .set_build_with(&game, &strength)
        .expect("reload with strength");
    assert_eq!(evaluator.sheet().expect("sheet").attributes.strength, 146.0);
    assert_eq!(evaluator.attribute_choices().expect("choices").len(), 21);

    // The same file again reloads fine.
    evaluator.set_build(&game).expect("reload");
    assert_eq!(evaluator.build_text(), converted);
}
