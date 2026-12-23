//! `poe2 bis` command: ranks the PoB2 uniques of a slot by their gain on a
//! build, with their poe.ninja price when available.
//!
//! Each unique is evaluated by PoB2 (median values of the mod ranges);
//! the ranking comes from `poe2-advisor`, the prices from `poe2-market`.

use std::{ffi::OsString, fs, path::PathBuf};

use anyhow::{Context, Result, bail};
use poe2_advisor::{Candidate, Focus, Ranked, Weights, rank};
use poe2_build_io::build_xml_from_text;
use poe2_market::{NinjaClient, UreqTransport};
use poe2_pob::{PobEngine, PobError, UNIQUE_SLOTS, read_uniques};

use poe2_assistant::{best_placement, market::pick_league};

use crate::{absolute, value_of};

/// Number of results shown by default.
const DEFAULT_TOP: usize = 10;

/// Options of `poe2 bis`.
#[derive(Debug, PartialEq)]
pub struct BisOptions {
    build: PathBuf,
    slot: String,
    pob_src: PathBuf,
    focus: Focus,
    budget: Option<f64>,
    top: usize,
    league: Option<String>,
    prices: bool,
}

/// Recognises `bis <build.xml> <slot> [options]`. `Ok(None)`: another command.
/// # Errors
///
/// Unknown option, invalid value (`--top 0`, negative `--budget`…), slot
/// outside [`UNIQUE_SLOTS`], or PoB2 folder not given.
pub fn parse(args: &[String], env_pob_src: Option<OsString>) -> Result<Option<BisOptions>> {
    if args.first().map(String::as_str) != Some("bis") {
        return Ok(None);
    }
    let mut pob_src = env_pob_src.map(PathBuf::from);
    let (mut focus, mut budget, mut top) = (Focus::Balanced, None, DEFAULT_TOP);
    let (mut league, mut prices) = (None, true);
    let mut positional = Vec::new();
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--pob-src" => pob_src = Some(PathBuf::from(value_of("--pob-src", iter.next())?)),
            "--league" => league = Some(value_of("--league", iter.next())?.to_owned()),
            "--no-prices" => prices = false,
            "--focus" => {
                focus = match value_of("--focus", iter.next())? {
                    "damage" => Focus::Damage,
                    "defence" => Focus::Defence,
                    "balanced" => Focus::Balanced,
                    other => bail!("--focus expects damage, defence or balanced (got \"{other}\")"),
                };
            }
            "--budget" => {
                let raw = value_of("--budget", iter.next())?;
                let value: f64 = raw.parse().with_context(|| {
                    format!("--budget expects a number of divines (got \"{raw}\")")
                })?;
                if !value.is_finite() || value < 0.0 {
                    bail!("--budget must be a positive number (got \"{raw}\")");
                }
                budget = Some(value);
            }
            "--top" => {
                let raw = value_of("--top", iter.next())?;
                top = raw
                    .parse()
                    .with_context(|| format!("--top expects an integer (got \"{raw}\")"))?;
                if top == 0 {
                    bail!("--top must be at least 1");
                }
            }
            flag if flag.starts_with("--") => bail!("unknown option: {flag}"),
            other => positional.push(other),
        }
    }
    let [build, slot] = positional.as_slice() else {
        bail!(
            "usage: poe2 bis <build.xml> <slot> [--focus damage|defence|balanced] [--budget <divines>] [--top N] [--league L] [--no-prices] [--pob-src D]"
        );
    };
    if budget.is_some() && !prices {
        bail!("--budget needs the prices: remove --no-prices");
    }
    if !UNIQUE_SLOTS.contains(slot) {
        bail!(
            "unknown slot \"{slot}\": possible values {}",
            UNIQUE_SLOTS.join(", ")
        );
    }
    let pob_src = pob_src.context("PoB2 src folder not given (--pob-src or POB2_SRC)")?;
    Ok(Some(BisOptions {
        build: absolute(std::path::Path::new(build))?,
        slot: (*slot).to_owned(),
        pob_src: absolute(&pob_src)?,
        focus,
        budget,
        top,
        league,
        prices,
    }))
}

/// poe.ninja category of the uniques of a PoB2 slot, if known.
fn price_category(slot: &str) -> Option<&'static str> {
    match slot {
        "ring" | "amulet" | "belt" => Some("UniqueAccessories"),
        "body" | "boots" | "gloves" | "helmet" | "shield" | "focus" | "quiver" => {
            Some("UniqueArmours")
        }
        "axe" | "bow" | "claw" | "crossbow" | "dagger" | "flail" | "mace" | "sceptre" | "spear"
        | "wand" | "staff" | "sword" | "talisman" => Some("UniqueWeapons"),
        "flask" => Some("UniqueFlasks"),
        "jewel" => Some("UniqueJewels"),
        _ => None,
    }
}

/// One line per ranked item.
fn format_ranked(position: usize, item: &Ranked) -> String {
    let price = item
        .price
        .map_or_else(|| "price unknown".to_owned(), |p| format!("{p:.2} divine"));
    format!(
        "{position:>2}. {:<28} gain {:+.2}   DPS {:+.1}   EHP {:+.0}   {price}",
        item.name, item.gain, item.damage_delta, item.defence_delta
    )
}

/// Runs the command and prints the ranking.
///
/// # Errors
///
/// PoB2 failure (startup, unreadable build, engine become unusable), failure to read
/// the uniques, or prices unavailable while `--budget` requires them.
pub fn run(options: BisOptions) -> Result<()> {
    let engine = PobEngine::start(&options.pob_src).context("starting PoB2")?;
    let xml = fs::read_to_string(&options.build)
        .with_context(|| format!("cannot read {}", options.build.display()))?;
    let xml = build_xml_from_text(&xml)
        .with_context(|| format!("unreadable build code in {}", options.build.display()))?;
    for line in report(&engine, &options, &xml)? {
        println!("{line}");
    }
    Ok(())
}

/// Ranks the uniques of `options.slot` on the build `options.build` with an engine
/// already started (`xml`: build content, already read and validated by the caller),
/// and returns the lines to display. On exit, the original build
/// is reloaded: the engine does not keep the last equipped candidate.
///
/// # Errors
///
/// Same errors as [`run`].
pub(crate) fn report(engine: &PobEngine, options: &BisOptions, xml: &str) -> Result<Vec<String>> {
    engine
        .load_build_xml(xml, "base")
        .with_context(|| format!("loading {}", options.build.display()))?;
    let base = engine.stats().context("stats of the starting build")?;

    let uniques = read_uniques(&options.pob_src, &options.slot)?;
    eprintln!(
        "Evaluating {} uniques ({}) with PoB2…",
        uniques.len(),
        options.slot
    );
    let prices = if options.prices {
        load_prices(options)?
    } else {
        None
    };
    let weights = Weights::for_focus(options.focus);
    let mut candidates = Vec::new();
    let mut refused = 0;
    for unique in &uniques {
        match best_placement(engine, xml, &unique.raw, &base, &weights) {
            Ok(placement) => candidates.push(Candidate {
                price: prices
                    .as_ref()
                    .and_then(|p| p.find(&unique.name))
                    .map(|i| i.value),
                name: unique.name.clone(),
                stats: placement.stats,
            }),
            Err(PobError::EngineCorrupted(reason)) => bail!(
                "PoB2 became unusable while evaluating \"{}\" ({reason}): run the command again",
                unique.name
            ),
            Err(error) => {
                refused += 1;
                eprintln!("  {} refused by PoB2: {error}", unique.name);
            }
        }
    }
    engine
        .load_build_xml(xml, "base")
        .context("reloading the original build")?;
    if refused > 0 {
        eprintln!("{refused} unique(s) refused by PoB2, ignored");
    }
    let ranked = rank(&base, candidates, &weights, options.budget);
    if ranked.is_empty() {
        bail!("no candidate to show (budget too low, or no known price with --budget)");
    }
    Ok(ranked
        .iter()
        .take(options.top)
        .enumerate()
        .map(|(index, item)| format_ranked(index + 1, item))
        .collect())
}

/// Prices of the uniques of the slot's category. Without `--budget`, a price
/// outage is only a warning; with it, it is an error (the filter would be wrong).
fn load_prices(options: &BisOptions) -> Result<Option<poe2_market::ItemOverview>> {
    let Some(category) = price_category(&options.slot) else {
        let reason = format!("no poe.ninja price for slot \"{}\"", options.slot);
        if options.budget.is_some() {
            bail!("{reason}: --budget cannot be used");
        }
        eprintln!("{reason}");
        return Ok(None);
    };
    let fetched = (|| {
        let mut client = NinjaClient::new(UreqTransport::default());
        let league = pick_league(&mut client, options.league.clone())?;
        client.items(&league, category).context("item prices")
    })();
    match fetched {
        // The ranking writes divines.
        Ok(items) if items.primary != "divine" => {
            bail!(
                "poe.ninja expresses prices in \"{}\", not in divines",
                items.primary
            )
        }
        Ok(items) => Ok(Some(items)),
        Err(error) if options.budget.is_none() => {
            eprintln!("prices unavailable: {error:#}");
            Ok(None)
        }
        Err(error) => Err(error.context("--budget requires the prices")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn reads_the_bis_options() {
        let options = parse(
            &args(&[
                "bis",
                "b.xml",
                "amulet",
                "--focus",
                "damage",
                "--budget",
                "5.5",
                "--top",
                "3",
                "--pob-src",
                "pob",
            ]),
            None,
        )
        .expect("valid")
        .expect("bis command");

        assert_eq!(options.slot, "amulet");
        assert_eq!(options.focus, Focus::Damage);
        assert_eq!(options.budget, Some(5.5));
        assert_eq!(options.top, 3);
        assert!(options.build.is_absolute() && options.pob_src.is_absolute());
    }

    #[test]
    fn lets_other_commands_through_and_refuses_absurd_values() {
        assert_eq!(parse(&args(&["show", "b.xml"]), None).expect("ok"), None);
        for bad in [
            vec!["bis", "b.xml"],
            vec!["bis", "b.xml", "ring", "--budget", "-1", "--pob-src", "p"],
            vec!["bis", "b.xml", "ring", "--budget", "abc", "--pob-src", "p"],
            vec!["bis", "b.xml", "ring", "--focus", "x", "--pob-src", "p"],
            vec![
                "bis",
                "b.xml",
                "ring",
                "--budget",
                "2",
                "--no-prices",
                "--pob-src",
                "p",
            ],
            vec!["bis", "b.xml", "ring"],
        ] {
            assert!(
                parse(&args(&bad), None).is_err(),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn maps_slots_to_price_categories() {
        assert_eq!(price_category("ring"), Some("UniqueAccessories"));
        assert_eq!(price_category("body"), Some("UniqueArmours"));
        assert_eq!(price_category("sword"), Some("UniqueWeapons"));
        assert_eq!(price_category("tincture"), None);
    }

    #[test]
    fn formats_a_line_with_or_without_price() {
        let item = Ranked {
            name: "Mageblood".into(),
            gain: 1.234,
            damage_delta: 12.0,
            defence_delta: -30.0,
            price: Some(417.0),
        };
        let line = format_ranked(1, &item);

        assert!(
            line.contains("Mageblood") && line.contains("+1.23"),
            "{line}"
        );
        assert!(
            line.contains("417.00 divine") && line.contains("EHP -30"),
            "{line}"
        );
        let without = format_ranked(
            2,
            &Ranked {
                price: None,
                ..item
            },
        );
        assert!(without.contains("price unknown"), "{without}");
    }
}
