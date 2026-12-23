//! The trade filters of an item come from PoB2's own data (ADR-0001, ADR-0005).
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_model::{TradeItem, TradeMod};
use poe2_pob::PobEngine;

fn find<'a>(item: &'a TradeItem, id: &str) -> &'a TradeMod {
    item.mods
        .iter()
        .find(|m| m.ids.iter().any(|known| known == id))
        .unwrap_or_else(|| panic!("{id} missing from {item:?}"))
}

fn property(item: &TradeItem, id: &str) -> Option<f64> {
    item.properties
        .iter()
        .find(|(known, _)| known == id)
        .map(|(_, value)| *value)
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn pob2_gives_the_trade_filters_of_a_copied_item() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 starts");
    engine
        .load_build_xml(&read("witch-infernalist-lvl80.xml"), "base")
        .expect("build");
    let before = engine.stats().expect("stats");

    let ring = engine.trade_item(&read("rare-ring.txt")).expect("ring");
    assert_eq!(ring.category.as_deref(), Some("accessory.ring"));
    assert_eq!(find(&ring, "explicit.stat_3299347043").value, Some(55.0));
    assert_eq!(find(&ring, "explicit.stat_3372524247").value, Some(38.0));
    assert_eq!(find(&ring, "implicit.stat_4220027924").value, Some(7.0));
    assert_eq!(
        find(&ring, "explicit.stat_3299347043").text,
        "+55 to maximum Life"
    );
    assert_eq!(ring.unmatched, 0, "{ring:?}");
    assert!(ring.properties.is_empty(), "{ring:?}");

    let jewel = engine.trade_item(&read("rare-jewel.txt")).expect("jewel");
    assert_eq!(jewel.category.as_deref(), Some("jewel"));
    assert_eq!(jewel.mods.len(), 1);

    let bow = engine
        .trade_item(
            "Item Class: Bows\nRarity: Rare\nDoom Song\nCrude Bow\n--------\nItem Level: 60\n--------\nAdds 10 to 20 Physical Damage\n100% increased Physical Damage\n15% increased Attack Speed",
        )
        .expect("bow");
    assert_eq!(bow.category.as_deref(), Some("weapon.bow"));
    assert_eq!(
        find(&bow, "explicit.stat_1940865751").value,
        Some(15.0),
        "a damage range counts for its middle, as on the trade site"
    );
    assert!(property(&bow, "dps").is_some_and(|v| v > 50.0), "{bow:?}");

    let armour = engine
        .trade_item(
            "Item Class: Body Armours\nRarity: Rare\nDoom Shell\nTattered Robe\n--------\nItem Level: 60\n--------\n+50 to maximum Energy Shield\n+60 to maximum Life",
        )
        .expect("armour");
    assert_eq!(armour.category.as_deref(), Some("armour.chest"));
    assert!(
        property(&armour, "es").is_some_and(|v| v > 50.0),
        "{armour:?}"
    );

    assert_eq!(
        engine.stats().expect("stats"),
        before,
        "describing an item does not touch the build"
    );
}
