//! A listing of the trade site can be tried on the character by the real PoB2.
//!
//! Separate file: only one PoB2 engine per process.

use std::{collections::BTreeSet, path::PathBuf};

use poe2_advisor::Focus;
use poe2_assistant::{ItemEvaluator, price_check::PricedItem};
use poe2_market::{ListedMod, Listing, ModSource};

fn line(source: ModSource, stat: &str, text: &str) -> ListedMod {
    ListedMod {
        source,
        text: text.to_owned(),
        stat: Some(stat.to_owned()),
        tiers: Vec::new(),
    }
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn a_listing_is_tried_on_the_character() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| std::fs::read_to_string(root.join(path)).expect("fixture");
    let evaluator = ItemEvaluator::start(
        &src,
        &read("../poe2-build-io/tests/fixtures/witch-infernalist-lvl80.xml"),
    )
    .expect("PoB2 starts");
    let mine = read("../poe2-pob/tests/fixtures/rare-ring.txt");
    let item = PricedItem::new(&mine, evaluator.trade_item(&mine).expect("described"))
        .expect("can be priced");
    let life = item
        .card(&BTreeSet::new())
        .criteria
        .iter()
        .position(|one| one.text == "+55 to maximum Life")
        .expect("life");
    let with_life = |amount: u32| Listing {
        rarity: "Rare".to_owned(),
        name: "Test Loop".to_owned(),
        type_line: "Sapphire Ring".to_owned(),
        item_level: Some(80),
        corrupted: true,
        mods: vec![
            line(
                ModSource::Implicit,
                "implicit.stat_4220027924",
                "+25% to Cold Resistance",
            ),
            line(
                ModSource::Explicit,
                "explicit.stat_3299347043",
                &format!("+{amount} to maximum Life"),
            ),
        ],
        ..Listing::default()
    };
    let survival = |listing: &Listing| {
        evaluator
            .evaluate(&item.text_of(listing), Focus::Balanced)
            .expect("PoB2 reads the listing")
            .comparison
            .defence_delta
    };

    let (low, high) = (with_life(10), with_life(150));
    assert_eq!(item.offer(&high, None).values[life], Some(150.0));
    assert!(survival(&high) > survival(&low));
}
