//! `poe2 item` command: effect of an item copied from the game on a build.
//!
//! The item text (Ctrl+C in the game, saved to a file or passed on standard
//! input with `-`) is equipped in PoB2, which computes the stats;
//! `poe2-advisor` judges the difference. This is the core of the overlay (plan
//! `docs/plans/2026-12-20-overlay.md`): the interface only calls it.

use std::{
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use poe2_advisor::{Focus, parse_item_header};
use poe2_assistant::{ItemEvaluator, MAX_ITEM_BYTES, price_summary};

use crate::{absolute, value_of};

/// Argument designating standard input.
const STDIN_MARKER: &str = "-";

/// Options of `poe2 item`.
#[derive(Debug, PartialEq)]
pub struct ItemOptions {
    build: PathBuf,
    /// `None`: standard input.
    item: Option<PathBuf>,
    pob_src: PathBuf,
    focus: Focus,
    league: Option<String>,
    prices: bool,
}

/// Recognises `item <build> <item.txt|-> [options]`. `Ok(None)`: another command.
///
/// # Errors
///
/// Unknown option, missing arguments or PoB2 folder not given.
pub fn parse(args: &[String], env_pob_src: Option<OsString>) -> Result<Option<ItemOptions>> {
    if args.first().map(String::as_str) != Some("item") {
        return Ok(None);
    }
    let mut pob_src = env_pob_src.map(PathBuf::from);
    let (mut focus, mut league, mut prices) = (Focus::Balanced, None, true);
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
            flag if flag.starts_with("--") => bail!("unknown option: {flag}"),
            other => positional.push(other),
        }
    }
    let [build, item] = positional.as_slice() else {
        bail!(
            "usage: poe2 item <build.xml|code.txt> <item.txt|-> [--focus damage|defence|balanced] [--league L] [--no-prices] [--pob-src D]"
        );
    };
    let pob_src = pob_src.context("PoB2 src folder not given (--pob-src or POB2_SRC)")?;
    Ok(Some(ItemOptions {
        build: absolute(Path::new(build))?,
        item: if *item == STDIN_MARKER {
            None
        } else {
            Some(absolute(Path::new(item))?)
        },
        pob_src: absolute(&pob_src)?,
        focus,
        league,
        prices,
    }))
}

/// Reads the item text, bounded to [`MAX_ITEM_BYTES`].
fn read_item_text(source: Option<&Path>) -> Result<String> {
    // Read as bytes: a cut in the middle of a multi-byte character must not
    // turn "too long" into "not UTF-8".
    let mut bytes = Vec::new();
    match source {
        Some(path) => fs::File::open(path)
            .with_context(|| format!("cannot read {}", path.display()))?
            .take(MAX_ITEM_BYTES + 1)
            .read_to_end(&mut bytes),
        None => std::io::stdin()
            .lock()
            .take(MAX_ITEM_BYTES + 1)
            .read_to_end(&mut bytes),
    }
    .context("cannot read the item text")?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_ITEM_BYTES {
        bail!(
            "item text too long (more than {} KB): this is not an item copied from the game",
            MAX_ITEM_BYTES / 1024
        );
    }
    String::from_utf8(bytes).context("item text unreadable (UTF-8 expected)")
}

/// Runs the command and prints the report.
///
/// # Errors
///
/// Unreadable build or item, PoB2 refusal, or unusable engine.
pub fn run(options: &ItemOptions) -> Result<()> {
    let read = poe2_lang::to_english(&read_item_text(options.item.as_deref())?);
    if let Some(language) = read.language {
        eprintln!("item copied from the {language} client");
    }
    for line in &read.unread {
        eprintln!("line not read, left out of the calculation: {line}");
    }
    if !read.same_name.is_empty() {
        eprintln!("bases with this same name: {}", read.same_name.join(", "));
    }
    let item_text = read.text;
    let header = parse_item_header(&item_text)?;
    let build = fs::read_to_string(&options.build)
        .with_context(|| format!("cannot read {}", options.build.display()))?;
    let evaluator = ItemEvaluator::start(&options.pob_src, &build)
        .with_context(|| format!("build {}", options.build.display()))?;
    let report = evaluator.evaluate(&item_text, options.focus)?;
    let price = options
        .prices
        .then(|| price_summary(&item_text, &header, options.league.clone()));
    for line in report.lines(price.as_deref()) {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn lets_other_commands_through_and_validates_arguments() {
        assert_eq!(parse(&args(&["show", "a"]), None).expect("ok"), None);
        assert!(parse(&args(&["item", "a.xml"]), Some("C:\\p".into())).is_err());
        assert!(parse(&args(&["item", "a", "b", "--zzz"]), Some("C:\\p".into())).is_err());
        assert!(parse(&args(&["item", "a", "b"]), None).is_err());
        let ok = parse(&args(&["item", "a.xml", "-"]), Some("C:\\p".into()))
            .expect("ok")
            .expect("item");
        assert_eq!(ok.item, None, "\"-\" designates standard input");
    }

    #[test]
    fn an_overflow_in_multi_byte_characters_says_too_long() {
        let dir = std::env::temp_dir().join(format!("poe2-item-mb-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("accents.txt");
        fs::write(
            &path,
            "é".repeat(usize::try_from(MAX_ITEM_BYTES).expect("u64")),
        )
        .expect("file");

        let result = read_item_text(Some(&path));
        fs::remove_dir_all(&dir).expect("cleanup");

        assert!(
            result
                .expect_err("too long")
                .to_string()
                .contains("too long")
        );
    }

    #[test]
    fn refuses_an_oversized_item_text() {
        let dir = std::env::temp_dir().join(format!("poe2-item-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("huge.txt");
        fs::write(
            &path,
            "x".repeat(usize::try_from(MAX_ITEM_BYTES).expect("u64") + 10),
        )
        .expect("file");

        let error = read_item_text(Some(&path)).expect_err("too long");
        fs::remove_dir_all(&dir).expect("cleanup");

        assert!(error.to_string().contains("too long"), "{error}");
    }
}
