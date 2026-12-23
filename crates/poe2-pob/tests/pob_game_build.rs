//! The game's `.build` file of the user's live Witch/Infernalist, converted into a PoB2
//! build and loaded back. Facts are checked against the file itself.
//!
//! One test function: only one PoB2 engine per process, and the second conversion
//! (ids PoB2 does not know) reuses the engine of the first.

use std::path::PathBuf;

use poe2_build_io::{GameBuild, parse_game_build};
use poe2_model::{Attribute, AttributeChoice, ImportOptions};
use poe2_pob::PobEngine;

fn fixture() -> GameBuild {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../poe2-build-io/tests/fixtures/live-witch-infernalist.build"),
    )
    .expect("fixture");
    parse_game_build(&text).expect("parse")
}

fn assert_live_character(engine: &PobEngine, game: &GameBuild, xml: &str) {
    engine
        .load_build_xml(xml, "live")
        .expect("PoB2 loads the converted build");

    let character = engine.character().expect("character");
    assert_eq!(character.class_name, "Witch");
    assert_eq!(character.ascendancy.as_deref(), Some("Infernalist"));
    // The file has no level: PoB2's automatic level from the points is shown.
    assert!(character.level > 1, "level {}", character.level);

    let tree = engine.passive_tree().expect("tree");
    assert_eq!(tree.allocated.len(), game.passives.len());

    let groups = engine.skill_groups().expect("groups");
    let group_of = |skill: &str| {
        groups
            .iter()
            .find(|g| g.gems.first().is_some_and(|gem| gem.name == skill))
            .unwrap_or_else(|| panic!("no group for {skill}"))
    };
    let storm = group_of("Skeletal Storm Mage");
    assert_eq!((storm.gems[0].level, storm.gems.len()), (12, 4));
    assert!(
        storm
            .gems
            .iter()
            .any(|g| g.name == "Elemental Penetration" && g.is_support)
    );
    let spirits = group_of("Raging Spirits");
    assert_eq!(spirits.gems[0].level, 12);
    let flame_wall = group_of("Flame Wall");
    assert_eq!(
        (flame_wall.gems[0].level, flame_wall.gems[0].quality),
        (11, 5)
    );
    // 12 groups of the file (copies counted once) + 2 skills granted by items.
    assert!(
        game.skills.len() == 12 && groups.len() == 14,
        "{}",
        groups.len()
    );

    let items = engine.equipped_items().expect("items");
    let at = |slot: &str| {
        items
            .iter()
            .find(|i| i.slot == slot)
            .unwrap_or_else(|| panic!("nothing in {slot}"))
    };
    assert_eq!(at("Helmet").name, "Ghoul Cowl, Martyr Crown");
    assert_eq!(at("Body Armour").name, "Mind Guardian, Altar Robe");
    assert_eq!(at("Weapon 1").name, "Vortex Gnarl, Rattling Sceptre");
    assert_eq!(at("Weapon 1").rarity, "RARE");
    assert_eq!(at("Weapon 2").name, "The Eternal Spark, Crystal Focus");
    assert_eq!(at("Weapon 2").rarity, "UNIQUE");
    assert_eq!(at("Flask 1").base_name, "Gargantuan Life Flask");
    assert_eq!(at("Flask 2").base_name, "Gargantuan Mana Flask");
    assert_eq!(at("Charm 1").base_name, "Antidote Charm");
    assert_eq!(at("Charm 2").base_name, "Topaz Charm");
    assert_eq!(items.len(), 14);
    // The file carries no rarity: three items are uniques PoB2 knows, the flasks and charms
    // are magic, the rest are rare.
    let rarity = |slot: &str| at(slot).rarity.as_str();
    for slot in ["Weapon 2", "Gloves", "Ring 2"] {
        assert_eq!(rarity(slot), "UNIQUE", "{slot}");
    }
    for slot in ["Flask 1", "Flask 2", "Charm 1", "Charm 2"] {
        assert_eq!(rarity(slot), "MAGIC", "{slot}");
    }
    for slot in [
        "Weapon 1",
        "Helmet",
        "Body Armour",
        "Boots",
        "Amulet",
        "Ring 1",
        "Belt",
    ] {
        assert_eq!(rarity(slot), "RARE", "{slot}");
    }

    let stats = engine.stats().expect("stats");
    for value in [stats.life, stats.energy_shield, stats.mana, stats.total_ehp] {
        assert!(value.is_finite(), "{stats:?}");
    }
    assert!(stats.life > 0.0, "{stats:?}");
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn converts_the_live_character_file_into_a_build_pob2_loads() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let game = fixture();
    let engine = PobEngine::start(&src).expect("PoB2 start");

    // 1. The real file: PoB2 knows every id of it.
    let (xml, report) = engine.import_game_build(&game).expect("import");
    assert!(report.unknown_passives.is_empty(), "{report:?}");
    assert!(report.unknown_gems.is_empty(), "{report:?}");
    assert!(report.unparsed_items.is_empty(), "{report:?}");
    assert!(
        report
            .notes
            .iter()
            .any(|n| n.contains("no character level")),
        "{report:?}"
    );
    assert!(
        report
            .notes
            .iter()
            .any(|n| n.contains("9 skill group(s) listed twice")),
        "{report:?}"
    );
    assert_live_character(&engine, &game, &xml);

    // The game's file does not say which attribute its 21 attribute passives give: the
    // class's primary attribute (Intelligence for a Witch) is used, not PoB2's silent
    // Strength. PoB2's own default gave 146 / 14 / 34.
    let stats = engine.stats().expect("stats");
    assert_eq!(
        (
            stats.attributes.strength,
            stats.attributes.dexterity,
            stats.attributes.intelligence
        ),
        (41.0, 14.0, 145.0)
    );
    assert_eq!(engine.attribute_choices().expect("choices").len(), 21);
    let note = |report: &poe2_model::ConversionReport, start: &str| {
        report
            .notes
            .iter()
            .find(|n| n.contains(start))
            .unwrap_or_else(|| panic!("no note {start}: {:?}", report.notes))
            .clone()
    };
    assert!(
        note(&report, "attribute passive(s)").contains("21 attribute passive(s)")
            && note(&report, "attribute passive(s)").contains("0 str / 0 dex / 21 int")
    );
    // Rarity is inferred and said so, with the names of the rares.
    assert!(note(&report, "rarity is not in the file").contains("Mind Guardian"));

    // An explicit choice wins: Strength reproduces what PoB2's importer does by itself.
    let by_setting = |attribute| ImportOptions {
        attribute_choice: AttributeChoice::Fixed(attribute),
        ..ImportOptions::default()
    };
    let (xml_str, report_str) = engine
        .import_game_build_with(&game, &by_setting(Attribute::Strength))
        .expect("import strength");
    assert!(note(&report_str, "attribute passive(s)").contains("21 str / 0 dex / 0 int"));
    engine.load_build_xml(&xml_str, "live").expect("load");
    assert_eq!(engine.stats().expect("stats").attributes.strength, 146.0);

    // The target build's choice for a node beats the class rule, for that node only.
    let (xml_auto, _) = engine.import_game_build(&game).expect("import auto");
    engine.load_build_xml(&xml_auto, "live").expect("load");
    let node = *engine
        .attribute_choices()
        .expect("choices")
        .keys()
        .next()
        .expect("an attribute node");
    let with_target = ImportOptions {
        target_attributes: [(node, Attribute::Dexterity)].into(),
        ..ImportOptions::default()
    };
    let (xml_t, report_t) = engine
        .import_game_build_with(&game, &with_target)
        .expect("import with target");
    assert!(note(&report_t, "attribute passive(s)").contains("0 str / 1 dex / 20 int"));
    engine.load_build_xml(&xml_t, "live").expect("load");
    assert_eq!(
        engine.attribute_choices().expect("choices")[&node],
        Attribute::Dexterity
    );

    // A note in the file ("Allocate Strength", as PoB2's exporter writes) is the file's choice:
    // that node is not counted among the ones settled by rule.
    let mut noted = game.clone();
    let attribute_ids: Vec<String> = noted.passives.iter().map(|p| p.id.clone()).collect();
    let mut found = None;
    for id in attribute_ids {
        let mut trial = noted.clone();
        if let Some(p) = trial.passives.iter_mut().find(|p| p.id == id) {
            p.additional_text = Some("Allocate Strength".to_owned());
        }
        let (_, r) = engine.import_game_build(&trial).expect("trial");
        if r.notes
            .iter()
            .any(|n| n.contains("20 attribute passive(s)"))
        {
            found = Some(trial);
            break;
        }
    }
    noted = found.expect("one attribute passive among the file's passives");
    let (xml_n, _) = engine.import_game_build(&noted).expect("noted");
    engine.load_build_xml(&xml_n, "live").expect("load");
    assert_eq!(engine.stats().expect("stats").attributes.strength, 46.0);

    // 2. The same file with ids PoB2 cannot know: each one is reported, none dropped silently.
    let tampered = parse_game_build(
        &std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../poe2-build-io/tests/fixtures/live-witch-infernalist.build"),
        )
        .expect("fixture")
        .replacen("minion_offence41", "not_a_real_node", 1)
        .replacen("SkillGemRagingSpirits", "SkillGemNoSuchGem", 1)
        .replacen("SupportGemMobility", "SupportGemNoSuchSupport", 1)
        .replacen("Martyr Crown", "Not A Base Type", 1),
    )
    .expect("parse tampered");
    let (_, report) = engine
        .import_game_build(&tampered)
        .expect("import tampered");
    assert_eq!(report.unknown_passives, ["not_a_real_node"]);
    assert_eq!(
        report.unknown_gems,
        [
            "Metadata/Items/Gems/SupportGemNoSuchSupport",
            "Metadata/Items/Gem/SkillGemNoSuchGem"
        ]
    );
    assert_eq!(report.unparsed_items.len(), 1, "{report:?}");
    assert_eq!(report.unparsed_items[0].slot, "Helmet");
    assert!(report.unparsed_items[0].name.starts_with("Ghoul Cowl"));

    // 3. An item PoB2's parser chokes on (a 380 KB line overflows Lua's stack) is reported
    // with the reason; the rest of the character is kept.
    let mut bomb = game.clone();
    let amulet = bomb
        .inventory_slots
        .iter_mut()
        .find(|slot| slot.inventory_id == "Amulet1")
        .expect("amulet");
    amulet.additional_text.push('\n');
    amulet
        .additional_text
        .push_str(&"+1 to maximum Life ".repeat(20_000));
    let (xml_b, report_b) = engine.import_game_build(&bomb).expect("import bomb");
    assert_eq!(report_b.unparsed_items.len(), 1, "{report_b:?}");
    assert_eq!(report_b.unparsed_items[0].slot, "Amulet");
    assert!(
        report_b.unparsed_items[0]
            .reason
            .starts_with("PoB2 failed on this item"),
        "{report_b:?}"
    );
    engine.load_build_xml(&xml_b, "live").expect("load");
    assert_eq!(engine.equipped_items().expect("items").len(), 13);
}
