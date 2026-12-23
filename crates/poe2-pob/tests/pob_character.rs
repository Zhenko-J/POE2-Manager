//! Character page data read from the loaded PoB2 build: class, equipped items
//! and skill groups. Fixture: the Witch/Infernalist level 80 build, whose
//! facts are checked against the XML itself.
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_pob::PobEngine;

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn reads_character_items_and_skill_groups_of_the_loaded_build() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let xml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/witch-infernalist-lvl80.xml"),
    )
    .expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 start");

    // NoBuild is not testable here: real PoB2 boots with an empty default build.
    // The marker path is shared with `stats()` (tests/lifecycle.rs).

    engine.load_build_xml(&xml, "character").expect("build");

    let character = engine.character().expect("character");
    assert_eq!(character.class_name, "Witch");
    assert_eq!(character.ascendancy.as_deref(), Some("Infernalist"));
    assert_eq!(character.level, 80);
    // `mainSocketGroup="7"` in the XML is the Skeletal Storm Mage group.
    assert_eq!(character.main_skill.as_deref(), Some("Skeletal Storm Mage"));

    // The XML holds 15 items, all equipped in the active set (weapons, armour,
    // jewellery, 3 charms, 2 flasks); the swap-weapon slots are empty.
    let items = engine.equipped_items().expect("items");
    let mut slots: Vec<&str> = items.iter().map(|i| i.slot.as_str()).collect();
    slots.sort_unstable();
    let mut expected = vec![
        "Amulet",
        "Belt",
        "Body Armour",
        "Boots",
        "Charm 1",
        "Charm 2",
        "Charm 3",
        "Flask 1",
        "Flask 2",
        "Gloves",
        "Helmet",
        "Ring 1",
        "Ring 2",
        "Weapon 1",
        "Weapon 2",
    ];
    expected.sort_unstable();
    assert_eq!(slots, expected);
    let weapon = items.iter().find(|i| i.slot == "Weapon 1").expect("weapon");
    assert_eq!(weapon.name, "Ghoul Gnarl, Rattling Sceptre");
    assert!(
        weapon.raw.contains("Rarity:"),
        "raw item text: {}",
        weapon.raw
    );
    assert_eq!(weapon.base_name, "Rattling Sceptre");
    assert_eq!(weapon.rarity, "RARE");
    let charm = items.iter().find(|i| i.slot == "Charm 1").expect("charm");
    assert_eq!(charm.rarity, "MAGIC");
    assert_eq!(charm.base_name, "Stone Charm");
    assert!(
        items
            .iter()
            .all(|i| !i.base_name.is_empty() && !i.rarity.is_empty())
    );

    let groups = engine.skill_groups().expect("skill groups");
    // The XML has 13 `<Skill>` entries but PoB2 holds 12: CalcSetup reconciles
    // source-tagged groups against what is still granted and moves the others
    // to `removedSocketGroupList` (not traced here which one it moved). The last is "Thorns",
    // whose single gem has no name).
    assert_eq!(groups.len(), 12);
    let mains: Vec<_> = groups.iter().filter(|g| g.is_main).collect();
    assert_eq!(mains.len(), 1);
    assert_eq!(mains[0].gems[0].name, "Skeletal Storm Mage");
    assert!(!mains[0].gems[0].is_support);
    assert!(mains[0].gems.iter().any(|g| g.is_support));
    assert_eq!(mains[0].gems[0].level, 17);
    let weapon_group = groups
        .iter()
        .find(|g| g.slot.as_deref() == Some("Weapon 1"))
        .expect("group granted by the weapon");
    assert_eq!(weapon_group.gems[0].name, "Skeletal Warrior");
    let thorns = groups
        .iter()
        .find(|g| g.label.as_deref() == Some("Thorns"))
        .expect("Thorns group");
    assert!(thorns.enabled);
    // Thorns' single gem has no `nameSpec`: the granted effect's name is used.
    assert_eq!(thorns.gems[0].name, "Thorns");
    // Active weapon set 1: the Ghoul Gnarl group is flagged set1 only in the XML.
    assert!(weapon_group.active_in_current_set);
    assert!(mains[0].active_in_current_set);

    // Same build with weapon set 2 active and the weapons in the swap slots.
    let swapped = xml
        .replace(
            "<Items activeItemSet=\"1\" showStatDifferences=\"true\" weaponSet=\"1\">",
            "<Items activeItemSet=\"1\" showStatDifferences=\"true\" weaponSet=\"2\">",
        )
        .replace(
            "<ItemSet id=\"1\" title=\"Default\" weaponSet=\"1\">",
            "<ItemSet id=\"1\" title=\"Default\" weaponSet=\"2\">",
        )
        .replace(
            "itemId=\"1\" itemPbURL=\"\" name=\"Weapon 1\"",
            "itemId=\"0\" itemPbURL=\"\" name=\"Weapon 1\"",
        )
        .replace(
            "itemId=\"0\" itemPbURL=\"\" name=\"Weapon 1 Swap\"",
            "itemId=\"1\" itemPbURL=\"\" name=\"Weapon 1 Swap\"",
        )
        .replace(
            "itemId=\"11\" itemPbURL=\"\" name=\"Weapon 2\"",
            "itemId=\"0\" itemPbURL=\"\" name=\"Weapon 2\"",
        )
        .replace(
            "itemId=\"0\" itemPbURL=\"\" name=\"Weapon 2 Swap\"",
            "itemId=\"11\" itemPbURL=\"\" name=\"Weapon 2 Swap\"",
        );
    // Make the (unsourced) Pain Offering group usable in sets 1 and 3 only.
    let pain = "set1=\"true\" set2=\"true\" set3=\"true\">\n\t\t\t\t<Gem corruptLevel=\"0\" corrupted=\"nil\" count=\"1\" enableGlobal1=\"true\" enableGlobal2=\"true\" enabled=\"true\" gemId=\"Metadata/Items/Gems/SkillGemPainOffering\"";
    assert!(swapped.contains(pain), "Pain Offering block not found");
    let swapped = swapped.replace(pain, &pain.replace("set2=\"true\"", "set2=\"false\""));
    assert_ne!(swapped, xml);
    engine
        .load_build_xml(&swapped, "swapped")
        .expect("swapped build");
    let items = engine.equipped_items().expect("items in set 2");
    let weapon = items
        .iter()
        .find(|i| i.slot == "Weapon 1")
        .expect("Weapon 1 in set 2");
    assert_eq!(weapon.name, "Ghoul Gnarl, Rattling Sceptre");
    assert!(items.iter().any(|i| i.slot == "Weapon 2"));
    assert!(
        items
            .iter()
            .all(|i| !i.slot.contains("Swap") && !i.slot.contains("Set 3"))
    );
    assert_eq!(items.len(), 15);
    let groups = engine.skill_groups().expect("groups in set 2");
    // PoB2 regenerates item-granted groups for the slot the item now sits in,
    // so the Ghoul Gnarl group follows it into set 2 (observed, not asserted
    // as a rule); the explicit flag is what `active_in_current_set` reports.
    let weapon_group = groups
        .iter()
        .find(|g| g.gems[0].name == "Skeletal Warrior")
        .expect("weapon group");
    assert_eq!(weapon_group.slot.as_deref(), Some("Weapon 1"));
    let pain = groups
        .iter()
        .find(|g| g.gems[0].name == "Pain Offering")
        .expect("Pain Offering group");
    assert!(!pain.active_in_current_set);
    assert!(groups.iter().any(|g| g.is_main && g.active_in_current_set));
}
