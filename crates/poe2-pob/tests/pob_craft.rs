//! Affixes, tiers and crafting options come from PoB2's own data (ADR-0001).
//!
//! Separate file: only one PoB2 engine per process.

use std::path::PathBuf;

use poe2_model::{ExtraSource, Side, SureSource};
use poe2_pob::{PobEngine, PobError};

const RING: &str = "Item Class: Rings
Rarity: Rare
Doom Loop
Sapphire Ring
--------
Requires: Level 40
--------
Item Level: 60
--------
+25% to Cold Resistance (implicit)
--------
+55 to maximum Life
+38% to Fire Resistance
+25 to Intelligence";

/// The same ring as the detailed copy (Ctrl+Alt+C) shows it, with names PoB2 does not know.
const DETAILED: &str = "Item Class: Rings
Rarity: Rare
Doom Loop
Sapphire Ring
--------
Requires: Level 40
--------
Item Level: 60
--------
{ Implicit Modifier - Elemental, Cold, Resistance }
+25(20-30)% to Cold Resistance
--------
{ Prefix Modifier \"Robust\" (Tier: 5) - Life }
+55(55-69) to maximum Life
{ Suffix Modifier \"of the Magma\" (Tier: 3) - Elemental, Fire, Resistance }
+38(36-40)% to Fire Resistance";

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn pob2_tells_what_an_item_has_and_what_it_can_get() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/witch-infernalist-lvl80.xml");
    let xml = std::fs::read_to_string(fixture).expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 starts");
    engine.load_build_xml(&xml, "base").expect("build");
    let before = engine.stats().expect("stats");

    // Every affix of a real character is recognised, whatever the slot.
    for worn in engine.equipped_items().expect("items") {
        let found = engine.craft_item(&worn.raw, &worn.slot).expect("item");
        assert_eq!(found.unread, Vec::<String>::new(), "{}", worn.slot);
        assert!(found.affixes.iter().all(|a| a.tier.is_some()), "{found:?}");
        assert!(!found.options.is_empty(), "{}", worn.slot);
    }

    let ring = engine.craft_item(RING, "Ring 1").expect("ring");
    let sides: Vec<_> = ring.affixes.iter().map(|a| a.side).collect();
    assert_eq!(sides, [Side::Prefix, Side::Suffix, Side::Suffix]);
    assert_eq!((ring.item_level, ring.certain), (Some(60), true));
    let life = &ring.affixes[0];
    assert_eq!(life.gain.text, "+55 to maximum Life");
    assert!(
        life.gain.survival > 0.0 && life.tier < life.tiers,
        "{life:?}"
    );
    // Nothing the item level forbids, and nothing that is already on the ring.
    assert!(ring.options.iter().all(|o| o.level <= 60));
    assert!(
        ring.options
            .iter()
            .all(|o| !o.gain.text.ends_with("to maximum Life"))
    );
    let essence = |name: &str| ring.essences.iter().find(|e| e.name == name);
    assert!(!essence("Essence of Ruin").expect("ordinary").replaces);
    assert!(essence("Essence of Hysteria").expect("corruption").replaces);
    assert!(essence("Essence of the Body").is_none(), "life is taken");

    // Affixes of the Genesis Tree never come from an orb.
    let minions = |o: &poe2_model::CraftOption| o.gain.text.contains("Minions deal");
    assert!(!ring.options.iter().any(minions));

    // Every tier, only when asked for; those of the kinds already on the ring too.
    assert!(ring.rolls.is_empty());
    let started = std::time::Instant::now();
    let all = engine
        .craft_item_with_rolls(RING, "Ring 1")
        .expect("ring with rolls");
    println!("{} rolls in {:?}", all.rolls.len(), started.elapsed());
    assert_eq!((all.kind.as_str(), all.attributes.as_str()), ("Ring", ""));
    assert!(all.rolls.len() > ring.options.len() && all.rolls.iter().all(|r| r.level <= 60));
    let taken = all.affixes[0].group.as_ref().expect("known affix");
    assert!(
        all.rolls
            .iter()
            .any(|r| r.group == *taken && !r.name.is_empty())
    );
    for option in &all.options {
        let best = all.rolls.iter().filter(|r| r.family == option.family);
        assert_eq!(
            best.map(|r| r.level).max(),
            Some(option.level),
            "{option:?}"
        );
    }

    // The detailed copy names the affixes: same reading, and the ranges do not disturb.
    let detailed = engine.craft_item(DETAILED, "Ring 1").expect("detailed");
    assert!(
        detailed.certain && detailed.unread.is_empty(),
        "{detailed:?}"
    );
    assert_eq!(detailed.affixes.len(), 2);
    assert_eq!(detailed.affixes[0].tier, life.tier);

    // What no orb gives: marks and bones made for a ring, at the level they ask for.
    let marked = |e: &poe2_model::CraftExtra| e.source == ExtraSource::Bloodmark;
    assert!(!ring.extras.iter().any(marked), "they ask for level 65");
    let high_ring = RING.replace("Item Level: 60", "Item Level: 80");
    let high = engine.craft_item(&high_ring, "Ring 1").expect("high ring");
    let from = |source, giver: &str| {
        let fits = |e: &&poe2_model::CraftExtra| e.source == source && e.from == giver;
        high.extras.iter().filter(fits).count()
    };
    assert!(from(ExtraSource::Bloodmark, "maraketh") > 0);
    assert_eq!(from(ExtraSource::Bloodmark, "karui"), 0, "weapons only");
    assert!(from(ExtraSource::Abyss, "ulaman") > 0 && from(ExtraSource::Corruption, "") > 0);

    // Such an affix is recognised once it is on the item.
    let text = format!("{high_ring}\n+15% to Lightning and Chaos Resistances (desecrated)");
    let desecrated = engine.craft_item(&text, "Ring 1").expect("desecrated");
    assert!(
        desecrated.desecrated && desecrated.unread.is_empty(),
        "{desecrated:?}"
    );
    assert!(desecrated.affixes.iter().all(|a| a.group.is_some()));

    // Alloys, catalysts, and what each affix tells about itself.
    let alloy = high.essences.iter().find(|e| e.name == "Runic Alloy");
    assert!(alloy.is_some_and(|e| e.replaces && e.source == SureSource::Alloy));
    let catalyst = |name: &str| {
        let found = high.extras.iter().find(|e| e.from == name);
        found.map(|e| e.gain.text.clone())
    };
    assert_eq!(
        catalyst("Flesh Catalyst").as_deref(),
        Some("+66 to maximum Life")
    );
    assert_eq!(catalyst("Tul's Catalyst"), None, "no cold affix");
    let range = high.affixes[0].range.expect("life varies");
    assert!(range.low <= 55.0 && range.high >= 55.0 && range.value == 55.0);
    assert!(high.affixes[0].name.is_some() && !high.affixes[0].crafted);
    let abyssal = desecrated.affixes.iter().find(|a| a.origin.is_some());
    assert!(abyssal.is_some_and(|a| a.origin == Some(ExtraSource::Abyss)));

    // Runes: every worn item with a socket gets some.
    let started = std::time::Instant::now();
    for worn in engine.equipped_items().expect("items") {
        let found = engine.craft_item(&worn.raw, &worn.slot).expect("item");
        let of = |source| found.extras.iter().filter(|e| e.source == source).count();
        println!(
            "{}: sockets {}/{}, empty {}, runes {}, abyss {}, blood {}, corruption {}",
            worn.slot,
            found.sockets,
            found.socket_limit,
            found.empty_sockets,
            of(ExtraSource::Rune),
            of(ExtraSource::Abyss),
            of(ExtraSource::Bloodmark),
            of(ExtraSource::Corruption)
        );
        assert_eq!(
            found.sockets > 0,
            of(ExtraSource::Rune) > 0,
            "{}",
            worn.slot
        );
    }
    println!("all worn items in {:?}", started.elapsed());

    let unique = "Rarity: Unique\nHeadhunter\nHeavy Belt";
    assert!(matches!(
        engine.craft_item(unique, "Belt"),
        Err(PobError::ItemRejected(_))
    ));
    assert_eq!(engine.stats().expect("stats"), before, "build untouched");
}
