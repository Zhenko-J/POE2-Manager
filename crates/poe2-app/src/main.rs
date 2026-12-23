//! `poe2` — CLI of the POE2 Manager. Thin binary: parses the arguments and
//! orchestrates `poe2-pob` and `poe2-build-io`, nothing else.
//!
//! ```text
//! poe2 show  <build.xml>        prints the stats of a PoB2 build
//! poe2 watch [--builds-dir D]   reloads and prints on each save in PoB2
//! options: --pob-src <PoB2 src folder>   (or the POB2_SRC variable)
//! ```

mod bis;
mod item_cmd;
mod mcp_tools;

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use poe2_advisor::{Alert, Severity, diagnose, outdated_tree_alert};
use poe2_assistant::market::{find_price, pick_league};
use poe2_build_io::{BuildWatcher, build_xml_from_text, default_builds_dir};
use poe2_market::{CurrencyOverview, ItemPrice, NinjaClient, UreqTransport};
use poe2_model::Stats;
use poe2_pob::{PobEngine, PobError};

/// Pause between two checks of the builds folder.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

const USAGE: &str = "usage:\n  poe2 show <build.xml> [--pob-src <folder>]\n  \
                     poe2 watch [--builds-dir <folder>] [--pob-src <folder>]\n  \
                     poe2 item <build.xml|code.txt> <item.txt|-> [--focus damage|defence|balanced] [--league <league>] [--no-prices] [--pob-src <folder>]\n  \
                     poe2 bis <build.xml> <slot> [--focus damage|defence|balanced] [--budget <divines>]\n    [--top N] [--league <league>] [--no-prices] [--pob-src <folder>]\n  poe2 rates [--league <league>]\n  poe2 price <exact name> [--league <league>]\n\
                     --pob-src can be replaced by the POB2_SRC environment variable";

/// Requested command.
#[derive(Debug, PartialEq)]
enum Command {
    Show { build: PathBuf },
    Watch { builds_dir: Option<PathBuf> },
}

/// Validated arguments.
#[derive(Debug, PartialEq)]
struct Cli {
    pob_src: PathBuf,
    command: Command,
}

/// Parses the command line (without the program name).
fn parse_args(args: &[String], env_pob_src: Option<OsString>) -> Result<Cli> {
    let mut positional = Vec::new();
    let mut pob_src = env_pob_src.map(PathBuf::from);
    let mut builds_dir = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--pob-src" => pob_src = Some(PathBuf::from(value_of("--pob-src", iter.next())?)),
            "--builds-dir" => {
                builds_dir = Some(PathBuf::from(value_of("--builds-dir", iter.next())?));
            }
            flag if flag.starts_with("--") => bail!("unknown option: {flag}\n{USAGE}"),
            _ => positional.push(arg.as_str()),
        }
    }
    let pob_src = pob_src.with_context(|| format!("PoB2 src folder not given\n{USAGE}"))?;
    // PoB2 changes the process working directory at startup: any relative
    // path given by the user is therefore made absolute right now.
    let command = match positional.as_slice() {
        ["show", build] => {
            if builds_dir.is_some() {
                bail!("--builds-dir only makes sense with `watch`\n{USAGE}");
            }
            Command::Show {
                build: absolute(Path::new(build))?,
            }
        }
        ["watch"] => Command::Watch {
            builds_dir: builds_dir.map(|dir| absolute(&dir)).transpose()?,
        },
        _ => bail!("{USAGE}"),
    };
    Ok(Cli {
        pob_src: absolute(&pob_src)?,
        command,
    })
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).with_context(|| format!("invalid path: {}", path.display()))
}

fn value_of<'a>(flag: &str, value: Option<&'a String>) -> Result<&'a str> {
    if let Some(v) = value.filter(|v| v.starts_with("--")) {
        bail!("{flag} expects a value, not the option \"{v}\"\n{USAGE}");
    }
    value
        .map(String::as_str)
        .with_context(|| format!("{flag} expects a value\n{USAGE}"))
}

/// Readable formatting of the stats.
fn format_stats(stats: &Stats) -> String {
    let r = &stats.resistances;
    format!(
        "Life {:.0}   Energy Shield {:.0}   Mana {:.0}   Spirit {:.0}\n\
         Str {:.0}   Dex {:.0}   Int {:.0}   DPS {:.0}   EHP {:.0}\n\
         Resistances  Fire {:.0}%   Cold {:.0}%   Lightning {:.0}%   Chaos {:.0}%",
        stats.life,
        stats.energy_shield,
        stats.mana,
        stats.spirit,
        stats.attributes.strength,
        stats.attributes.dexterity,
        stats.attributes.intelligence,
        stats.combined_dps,
        stats.total_ehp,
        r.fire,
        r.cold,
        r.lightning,
        r.chaos,
    )
}

/// Formatting of the diagnostic alerts (one line per alert).
fn format_alerts(alerts: &[Alert]) -> String {
    if alerts.is_empty() {
        return "Diagnosis: no problem detected.".to_owned();
    }
    let lines: Vec<String> = alerts
        .iter()
        .map(|alert| {
            let tag = match alert.severity {
                Severity::Critical => "CRITICAL",
                Severity::Warning => "WARNING",
            };
            format!("  [{tag}] {}", alert.message)
        })
        .collect();
    format!("Diagnosis:\n{}", lines.join("\n"))
}

/// Alerts of the loaded build: an outdated passive tree first (it says how far the other
/// numbers can be trusted), then the diagnosis of its stats.
fn build_alerts(engine: &PobEngine, stats: &Stats) -> Result<Vec<Alert>> {
    let info = engine.character().context("reading the character")?;
    let mut alerts: Vec<Alert> = outdated_tree_alert(&info).into_iter().collect();
    alerts.extend(diagnose(stats));
    Ok(alerts)
}

/// Loads a build file into PoB2 and prints its stats.
fn show_build(engine: &PobEngine, path: &Path) -> Result<()> {
    let xml =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let xml = build_xml_from_text(&xml)
        .with_context(|| format!("unreadable build code in {}", path.display()))?;
    let name = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    engine
        .load_build_xml(&xml, &name)
        .with_context(|| format!("loading {}", path.display()))?;
    let stats = engine.stats().context("reading the stats")?;
    println!(
        "== {name}\n{}\n{}",
        format_stats(&stats),
        format_alerts(&build_alerts(engine, &stats)?)
    );
    Ok(())
}

/// Market command: does not need PoB2.
#[derive(Debug, PartialEq)]
enum MarketCommand {
    Rates {
        league: Option<String>,
    },
    Price {
        name: String,
        league: Option<String>,
    },
}

/// Recognises `rates` / `price`. `Ok(None)`: not a market command.
fn parse_market_args(args: &[String]) -> Result<Option<MarketCommand>> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(None);
    };
    if first != "rates" && first != "price" {
        return Ok(None);
    }
    let mut league = None;
    let mut positional = Vec::new();
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--league" => league = Some(value_of("--league", iter.next())?.to_owned()),
            flag if flag.starts_with("--") => bail!("unknown option: {flag}\n{USAGE}"),
            other => positional.push(other),
        }
    }
    match (first, positional.as_slice()) {
        ("rates", []) => Ok(Some(MarketCommand::Rates { league })),
        ("price", [name]) => Ok(Some(MarketCommand::Price {
            name: (*name).to_owned(),
            league,
        })),
        _ => bail!("{USAGE}"),
    }
}

/// "1 Divine Orb = 308.4 Exalted Orb = 23.1 Chaos Orb".
fn format_rates(overview: &CurrencyOverview, league: &str) -> Result<String> {
    let primary = overview
        .price(&overview.primary)
        .context("reference currency missing")?;
    let mut parts = vec![format!("1 {}", primary.name)];
    for id in ["exalted", "chaos"] {
        let price = overview
            .price(id)
            .with_context(|| format!("currency \"{id}\" missing"))?;
        let amount = overview.convert(1.0, &overview.primary, id)?;
        parts.push(format!("{amount:.1} {}", price.name));
    }
    Ok(format!("{} (league {league})", parts.join(" = ")))
}

/// Price of an item expressed in the reference currency and in exalted.
fn format_price(item: &ItemPrice, item_unit: &str, overview: &CurrencyOverview) -> Result<String> {
    if item_unit != overview.primary {
        bail!(
            "poe.ninja expresses items in \"{item_unit}\" and currencies in \"{}\": conversion refused rather than showing a wrong price",
            overview.primary
        );
    }
    let exalted = overview.convert(item.value, &overview.primary, "exalted")?;
    let listings = item
        .listing_count
        .map_or_else(String::new, |n| format!(", {n} listings"));
    Ok(format!(
        "{} ({}): {:.2} {} ≈ {:.0} exalted{listings}",
        item.name, item.base_type, item.value, overview.primary, exalted
    ))
}

fn run_market(command: MarketCommand) -> Result<()> {
    println!("{}", market_report(command)?);
    Ok(())
}

/// Response text of a market command (CLI and MCP tools).
fn market_report(command: MarketCommand) -> Result<String> {
    let mut client = NinjaClient::new(UreqTransport::default());
    match command {
        MarketCommand::Rates { league } => {
            let league = pick_league(&mut client, league)?;
            let overview = client
                .currency(&league, "Currency")
                .context("currency prices")?;
            format_rates(&overview, &league)
        }
        MarketCommand::Price { name, league } => {
            let league = pick_league(&mut client, league)?;
            let currency = client
                .currency(&league, "Currency")
                .context("currency prices")?;
            let found = find_price(&mut client, &league, &name)?;
            format_price(&found.0, &found.1, &currency)
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(pob_src) = mcp_tools::parse(&args, env::var_os("POB2_SRC"))? {
        let mut server = poe2_mcp::McpServer::new(
            mcp_tools::Poe2Tools::new(pob_src),
            "poe2-manager",
            env!("CARGO_PKG_VERSION"),
        );
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        return poe2_mcp::serve(&mut server, stdin.lock(), stdout.lock())
            .context("MCP read or write on stdin/stdout");
    }
    if let Some(options) = item_cmd::parse(&args, env::var_os("POB2_SRC"))? {
        return item_cmd::run(&options);
    }
    if let Some(options) = bis::parse(&args, env::var_os("POB2_SRC"))? {
        return bis::run(options);
    }
    if let Some(command) = parse_market_args(&args)? {
        return run_market(command);
    }
    let cli = parse_args(&args, env::var_os("POB2_SRC"))?;
    let engine = PobEngine::start(&cli.pob_src).context("starting PoB2")?;
    match cli.command {
        Command::Show { build } => show_build(&engine, &build),
        Command::Watch { builds_dir } => {
            let dir = builds_dir
                .or_else(default_builds_dir)
                .context("builds folder not found: pass --builds-dir")?;
            eprintln!("Watching {} (Ctrl+C to quit)", dir.display());
            let mut watcher = BuildWatcher::new(dir);
            // First poll: an error here (missing folder) is fatal and the
            // message says what to do.
            let mut changed = watcher.poll()?;
            loop {
                if let Some(path) = changed {
                    // An error on one build (file being written, invalid XML)
                    // must not stop the watching, unless PoB2 itself is
                    // unusable.
                    if let Err(error) = show_build(&engine, &path) {
                        if matches!(
                            error.downcast_ref::<PobError>(),
                            Some(PobError::EngineCorrupted(_))
                        ) {
                            return Err(error);
                        }
                        eprintln!("{error:#}");
                    }
                }
                thread::sleep(WATCH_INTERVAL);
                // A later failed poll (file renamed during the scan, folder
                // briefly unavailable) is transient.
                changed = watcher.poll().unwrap_or_else(|error| {
                    eprintln!("watching: {error}");
                    None
                });
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::Resistances;

    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn show_takes_the_build_path_and_pob_src_as_an_option() {
        let cli = parse_args(&args(&["show", "b.xml", "--pob-src", "C:/pob"]), None)
            .expect("valid arguments");

        // Paths are made absolute (see the dedicated test): we expect
        // their absolute form, not the raw input.
        assert_eq!(
            cli,
            Cli {
                pob_src: std::path::absolute("C:/pob").expect("absolute path"),
                command: Command::Show {
                    build: std::path::absolute("b.xml").expect("absolute path")
                },
            }
        );
    }

    #[test]
    fn relative_paths_are_made_absolute_before_pob2_starts() {
        // PoB2 changes the process working directory: a relative path
        // would then be resolved in the wrong place.
        let show = parse_args(&args(&["show", "b.xml", "--pob-src", "pob"]), None)
            .expect("valid arguments");
        let watch = parse_args(
            &args(&["watch", "--builds-dir", "builds", "--pob-src", "pob"]),
            None,
        )
        .expect("valid arguments");

        assert!(show.pob_src.is_absolute());
        assert!(matches!(show.command, Command::Show { build } if build.is_absolute()));
        assert!(matches!(
            watch.command,
            Command::Watch { builds_dir: Some(dir) } if dir.is_absolute()
        ));
    }

    #[test]
    fn refuses_builds_dir_with_show_instead_of_ignoring_it() {
        let message = parse_args(
            &args(&["show", "b.xml", "--builds-dir", "d"]),
            Some("x".into()),
        )
        .expect_err("must fail")
        .to_string();

        assert!(message.contains("--builds-dir"), "message : {message}");
    }

    #[test]
    fn pob_src_comes_from_the_environment_without_the_option() {
        // Absolute paths on every platform: "C:/env" is not one on Linux.
        let env_dir = std::env::temp_dir().join("env");
        let cli = parse_args(&args(&["watch"]), Some(env_dir.clone().into_os_string()))
            .expect("valid arguments");

        assert_eq!(cli.pob_src, env_dir);
    }

    #[test]
    fn the_option_wins_over_the_environment() {
        let opt_dir = std::env::temp_dir().join("opt");
        let cli = parse_args(
            &args(&["watch", "--pob-src", opt_dir.to_str().expect("UTF-8 path")]),
            Some(std::env::temp_dir().join("env").into_os_string()),
        )
        .expect("valid arguments");

        assert_eq!(cli.pob_src, opt_dir);
    }

    #[test]
    fn refuses_a_missing_pob_src_folder_with_a_usage_message() {
        let message = parse_args(&args(&["watch"]), None)
            .expect_err("must fail")
            .to_string();

        assert!(message.contains("--pob-src"), "message : {message}");
    }

    #[test]
    fn refuses_an_unknown_option_and_a_missing_value() {
        assert!(parse_args(&args(&["watch", "--nope"]), Some("x".into())).is_err());
        assert!(parse_args(&args(&["watch", "--builds-dir"]), Some("x".into())).is_err());
    }

    #[test]
    fn shows_alerts_with_their_severity_or_that_there_is_no_problem() {
        assert!(format_alerts(&[]).contains("no problem"));

        let alerts = [
            Alert {
                severity: Severity::Critical,
                message: "spirit".into(),
            },
            Alert {
                severity: Severity::Warning,
                message: "fire".into(),
            },
        ];
        let text = format_alerts(&alerts);

        assert!(text.contains("[CRITICAL] spirit"), "{text}");
        assert!(text.contains("[WARNING] fire"), "{text}");
    }

    #[test]
    fn shows_the_stats_in_plain_words() {
        let stats = Stats {
            life: 137.0,
            resistances: Resistances {
                fire: -60.0,
                ..Resistances::default()
            },
            ..Stats::default()
        };
        let text = format_stats(&stats);

        assert!(text.contains("Life 137"), "{text}");
        assert!(text.contains("Fire -60%"), "{text}");
    }

    #[test]
    fn recognises_market_commands_and_lets_others_through() {
        assert_eq!(
            parse_market_args(&args(&["show", "b.xml"])).expect("ok"),
            None
        );
        assert_eq!(
            parse_market_args(&args(&["rates", "--league", "Standard"])).expect("ok"),
            Some(MarketCommand::Rates {
                league: Some("Standard".into())
            })
        );
        assert_eq!(
            parse_market_args(&args(&["price", "Mageblood"])).expect("ok"),
            Some(MarketCommand::Price {
                name: "Mageblood".into(),
                league: None
            })
        );
        assert!(parse_market_args(&args(&["price"])).is_err());
        assert!(parse_market_args(&args(&["rates", "--x"])).is_err());
    }

    #[test]
    fn shows_rates_and_the_price_of_a_unique_from_the_fixtures() {
        let currency = poe2_market::parse_currency_overview(include_str!(
            "../../poe2-market/tests/fixtures/currency.json"
        ))
        .expect("currencies");
        let items = poe2_market::parse_item_overview(include_str!(
            "../../poe2-market/tests/fixtures/unique_accessories.json"
        ))
        .expect("items");

        let rates = format_rates(&currency, "Standard").expect("rates");
        assert!(rates.starts_with("1 Divine Orb = 308."), "{rates}");
        assert!(rates.ends_with("(league Standard)"), "{rates}");

        let price = format_price(items.find("Mageblood").expect("item"), "divine", &currency)
            .expect("price");
        assert!(
            price.starts_with("Mageblood (Utility Belt): 417.00 divine"),
            "{price}"
        );
    }

    #[test]
    fn refuses_to_convert_when_item_and_currency_units_differ() {
        let currency = poe2_market::parse_currency_overview(include_str!(
            "../../poe2-market/tests/fixtures/currency.json"
        ))
        .expect("currencies");
        let item = ItemPrice {
            name: "X".into(),
            base_type: "Y".into(),
            value: 1.0,
            listing_count: None,
        };

        let error = format_price(&item, "chaos", &currency).expect_err("different units");

        assert!(error.to_string().contains("conversion refused"), "{error}");
    }
}
