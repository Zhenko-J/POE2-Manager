//! MCP tools of the POE2 Manager (`poe2 mcp`): adapts `poe2-pob`, `poe2-advisor` and
//! `poe2-market` to the `poe2-mcp` protocol.
//!
//! The arguments come from a language model: they are **untrusted**.
//! Paths: existing `.xml` file, bounded size. Slots and options of
//! `rank_slot`: revalidated by `bis::parse`, the same gate as the CLI.
//! No tool writes to disk or acts on the trade site (ADR-0002).

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use poe2_assistant::reject_network_path;
use poe2_build_io::{build_xml_from_text, decode_build_code};
use poe2_mcp::{ToolHandler, ToolSpec};
use poe2_pob::{PobEngine, PobError};
use serde_json::{Value, json};

use crate::{
    MarketCommand, absolute, bis, build_alerts, format_alerts, format_stats, market_report,
    value_of,
};

/// Maximum size of a build loaded by a tool (a PoB2 build is a few tens of KB).
const MAX_BUILD_BYTES: u64 = 10 * 1024 * 1024;

/// Recognises `mcp [--pob-src D]`; returns the PoB2 `src` folder.
///
/// # Errors
///
/// Unknown option, or PoB2 folder not given.
pub fn parse(args: &[String], env_pob_src: Option<OsString>) -> Result<Option<PathBuf>> {
    if args.first().map(String::as_str) != Some("mcp") {
        return Ok(None);
    }
    let mut pob_src = env_pob_src.map(PathBuf::from);
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--pob-src" => pob_src = Some(PathBuf::from(value_of("--pob-src", iter.next())?)),
            other => bail!("poe2 mcp only accepts --pob-src (got \"{other}\")"),
        }
    }
    let pob_src = pob_src.context("PoB2 src folder not given (--pob-src or POB2_SRC)")?;
    Ok(Some(absolute(&pob_src)?))
}

/// Build loaded by `load_build`.
struct LoadedBuild {
    path: PathBuf,
    name: String,
    xml: String,
}

/// Tool state: PoB2 is started on demand (≈ 4 s) and kept.
pub struct Poe2Tools {
    pob_src: PathBuf,
    /// Folder used to resolve relative paths, frozen at creation: PoB2 changes
    /// the process working directory at startup.
    base_dir: PathBuf,
    engine: Option<PobEngine>,
    build: Option<LoadedBuild>,
}

impl Poe2Tools {
    /// Creates the tools; PoB2 only starts at the first `load_build`.
    #[must_use]
    pub fn new(pob_src: PathBuf) -> Self {
        let base_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self::with_base_dir(pob_src, base_dir)
    }

    /// Like [`Poe2Tools::new`], with an explicit base folder for relative paths.
    #[must_use]
    pub fn with_base_dir(pob_src: PathBuf, base_dir: PathBuf) -> Self {
        Self {
            pob_src,
            base_dir,
            engine: None,
            build: None,
        }
    }

    fn engine(&mut self) -> Result<&PobEngine> {
        if self.engine.is_none() {
            self.engine = Some(PobEngine::start(&self.pob_src).context("starting PoB2")?);
        }
        self.engine.as_ref().context("PoB2 engine missing")
    }

    fn load_build(&mut self, raw_path: &str) -> Result<String> {
        reject_network_path(raw_path)?;
        let given = Path::new(raw_path);
        let path = if given.is_absolute() {
            given.to_path_buf()
        } else {
            self.base_dir.join(given)
        };
        check_build_file(&path)?;
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let xml = build_xml_from_text(&text)
            .with_context(|| format!("unreadable build code in {}", path.display()))?;
        let name = path
            .file_stem()
            .map_or_else(|| "build".to_owned(), |s| s.to_string_lossy().into_owned());
        self.install_build(path, name, xml)
    }

    /// Loads a pasted build code as is (no file).
    fn load_build_code(&mut self, code: &str) -> Result<String> {
        let xml = decode_build_code(code).context("unreadable build code")?;
        let path = self.base_dir.join("build-code.xml");
        self.install_build(path, "build-code".to_owned(), xml)
    }

    fn install_build(&mut self, path: PathBuf, name: String, xml: String) -> Result<String> {
        self.engine()?
            .load_build_xml(&xml, &name)
            .with_context(|| format!("loading {name}"))?;
        self.build = Some(LoadedBuild { path, name, xml });
        self.describe()
    }

    /// Stats and diagnosis of the build already loaded in the engine (without reloading).
    fn describe(&mut self) -> Result<String> {
        let name = self.current()?.0;
        let engine = self.engine()?;
        let stats = engine.stats().context("reading the stats")?;
        Ok(format!(
            "== {name}\n{}\n{}",
            format_stats(&stats),
            format_alerts(&build_alerts(engine, &stats)?)
        ))
    }

    /// Reloads the current build (clean state) and returns stats + diagnosis.
    fn summary(&mut self) -> Result<String> {
        let (name, xml) = self.current()?;
        let engine = self.engine()?;
        engine.load_build_xml(&xml, &name)?;
        self.describe()
    }

    fn diagnostic(&mut self) -> Result<String> {
        let (name, xml) = self.current()?;
        let engine = self.engine()?;
        engine.load_build_xml(&xml, &name)?;
        let stats = engine.stats().context("reading the stats")?;
        Ok(format_alerts(&build_alerts(engine, &stats)?))
    }

    fn current(&self) -> Result<(String, String)> {
        let build = self
            .build
            .as_ref()
            .context("no build loaded: call load_build first")?;
        Ok((build.name.clone(), build.xml.clone()))
    }

    fn rank_slot(&mut self, arguments: &Value) -> Result<String> {
        let slot = required_str(arguments, "slot")?;
        let build = self
            .build
            .as_ref()
            .context("no build loaded: call load_build first")?;
        let path = build.path.display().to_string();
        let xml = build.xml.clone();
        let mut args = vec!["bis".to_owned(), path, slot.to_owned()];
        for (key, flag) in [("focus", "--focus"), ("league", "--league")] {
            if let Some(value) = optional_str(arguments, key)? {
                args.extend([flag.to_owned(), value.to_owned()]);
            }
        }
        for (key, flag) in [("budget", "--budget"), ("top", "--top")] {
            if let Some(value) = arguments.get(key).filter(|v| !v.is_null()) {
                let number = value
                    .as_f64()
                    .with_context(|| format!("\"{key}\" must be a number"))?;
                args.extend([flag.to_owned(), number.to_string()]);
            }
        }
        args.extend(["--pob-src".to_owned(), self.pob_src.display().to_string()]);
        let options = bis::parse(&args, None)?.context("invalid ranking arguments")?;
        let engine = self.engine()?;
        Ok(bis::report(engine, &options, &xml)?.join("\n"))
    }
}

/// Checks that a path supplied by a client is an `.xml` file of reasonable size.
fn check_build_file(path: &Path) -> Result<()> {
    let is_xml = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"));
    if !is_xml {
        bail!(
            "{} is not a PoB2 build .xml file (for a code, use load_build_code)",
            path.display()
        );
    }
    let meta = fs::metadata(path).with_context(|| format!("file not found: {}", path.display()))?;
    if !meta.is_file() {
        bail!("{} is not a file", path.display());
    }
    if meta.len() > MAX_BUILD_BYTES {
        bail!(
            "{} exceeds {} MB: refused",
            path.display(),
            MAX_BUILD_BYTES / (1024 * 1024)
        );
    }
    Ok(())
}

fn optional_str<'a>(arguments: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => bail!("\"{key}\" must be a string"),
    }
}

fn required_str<'a>(arguments: &'a Value, key: &str) -> Result<&'a str> {
    optional_str(arguments, key)?.with_context(|| format!("\"{key}\" is required"))
}

impl ToolHandler for Poe2Tools {
    fn tools(&self) -> Vec<ToolSpec> {
        let no_args = json!({"type": "object", "properties": {}});
        let league =
            json!({"type": "string", "description": "League; defaults to the current league"});
        vec![
            ToolSpec {
                name: "load_build",
                description: "Loads a PoB2 build (.xml) and returns its stats (Life, Energy Shield, Mana, Spirit, attributes, resistances) and the diagnosis. First call: ~4 s (PoB2 startup).",
                input_schema: json!({"type": "object", "required": ["path"],
                    "properties": {"path": {"type": "string", "description": "Path of the .xml file saved by PoB2"}}}),
            },
            ToolSpec {
                name: "load_build_code",
                description: "Loads a PoB2 build from its code (text exported by PoB2: Import/Export, Generate), pasted as is. Returns the stats and the diagnosis.",
                input_schema: json!({"type": "object", "required": ["code"],
                    "properties": {"code": {"type": "string", "description": "Full PoB2 build code"}}}),
            },
            ToolSpec {
                name: "character_summary",
                description: "Stats and diagnosis of the loaded build.",
                input_schema: no_args.clone(),
            },
            ToolSpec {
                name: "diagnose",
                description: "Alerts of the loaded build: resistances below the cap, insufficient attributes, over-reserved Spirit.",
                input_schema: no_args,
            },
            ToolSpec {
                name: "rank_slot",
                description: "Ranks the unique items of a slot by their gain on the loaded build (PoB2 calculation) with their poe.ninja price. Slow: ~0.4 s per unique.",
                input_schema: json!({"type": "object", "required": ["slot"], "properties": {
                    "slot": {"type": "string", "description": "ring, amulet, belt, body, boots, gloves, helmet, shield, sword…"},
                    "focus": {"type": "string", "enum": ["damage", "defence", "balanced"]},
                    "budget": {"type": "number", "description": "Maximum budget in divines (excludes items without a price)"},
                    "top": {"type": "integer", "minimum": 1},
                    "league": league.clone()}}),
            },
            ToolSpec {
                name: "currency_rates",
                description: "Divine Orb rate in Exalted Orbs and Chaos Orbs (poe.ninja).",
                input_schema: json!({"type": "object", "properties": {"league": league.clone()}}),
            },
            ToolSpec {
                name: "price_item",
                description: "Price of a unique item by its exact English name (poe.ninja).",
                input_schema: json!({"type": "object", "required": ["name"],
                    "properties": {"name": {"type": "string"}, "league": league}}),
            },
        ]
    }

    fn call(&mut self, name: &str, arguments: &Value) -> Result<String, String> {
        let result = match name {
            "load_build" => required_str(arguments, "path").and_then(|p| self.load_build(p)),
            "load_build_code" => {
                required_str(arguments, "code").and_then(|c| self.load_build_code(c))
            }
            "character_summary" => self.summary(),
            "diagnose" => self.diagnostic(),
            "rank_slot" => self.rank_slot(arguments),
            "currency_rates" => optional_str(arguments, "league")
                .map(|l| MarketCommand::Rates {
                    league: l.map(str::to_owned),
                })
                .and_then(market_report),
            "price_item" => required_str(arguments, "name").and_then(|n| {
                let league = optional_str(arguments, "league")?.map(str::to_owned);
                market_report(MarketCommand::Price {
                    name: n.to_owned(),
                    league,
                })
            }),
            other => bail_unknown(other),
        };
        if let Err(error) = &result
            && is_engine_corrupted(error)
        {
            // Unusable engine: drop it; the next `load_build` starts a new one.
            self.engine = None;
            self.build = None;
        }
        result.map_err(|error| format!("{error:#}"))
    }
}

/// True if the error chain contains `PobError::EngineCorrupted`.
fn is_engine_corrupted(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<PobError>(),
            Some(PobError::EngineCorrupted(_))
        )
    })
}

fn bail_unknown(name: &str) -> Result<String> {
    bail!("unknown tool: {name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    fn tools() -> Poe2Tools {
        Poe2Tools::new(PathBuf::from("C:/missing"))
    }

    #[test]
    fn recognises_mcp_with_pob_src_and_refuses_the_rest() {
        assert_eq!(parse(&args(&["show", "b.xml"]), None).expect("ok"), None);
        let src = parse(&args(&["mcp", "--pob-src", "pob"]), None)
            .expect("ok")
            .expect("mcp");
        assert!(src.is_absolute());
        assert!(
            parse(&args(&["mcp"]), None).is_err(),
            "without a PoB2 folder"
        );
        assert!(parse(&args(&["mcp", "--x"]), Some("p".into())).is_err());
    }

    #[test]
    fn exposes_the_seven_tools_with_an_object_schema() {
        let specs = tools().tools();
        let names: Vec<_> = specs.iter().map(|s| s.name).collect();

        assert_eq!(
            names,
            [
                "load_build",
                "load_build_code",
                "character_summary",
                "diagnose",
                "rank_slot",
                "currency_rates",
                "price_item"
            ]
        );
        assert!(specs.iter().all(|s| s.input_schema["type"] == "object"));
    }

    #[test]
    fn refuses_a_path_that_is_not_an_existing_bounded_xml() {
        let dir = std::env::temp_dir().join("poe2-mcp-test");
        fs::create_dir_all(&dir).expect("folder");
        let txt = dir.join("secret.txt");
        fs::write(&txt, "x").expect("file");
        let xml = dir.join("ok.xml");
        fs::write(&xml, "<a/>").expect("file");

        assert!(check_build_file(&txt).is_err(), "extension refused");
        assert!(check_build_file(&dir.join("absent.xml")).is_err());
        assert!(check_build_file(&dir).is_err(), "a folder is not a build");
        assert!(check_build_file(&xml).is_ok());
    }

    #[test]
    fn tools_without_a_build_answer_a_clear_error_without_starting_pob2() {
        let mut t = tools();

        for name in ["character_summary", "diagnose"] {
            let error = t.call(name, &json!({})).expect_err("no build");
            assert!(error.contains("load_build"), "{name} : {error}");
        }
        let error = t
            .call("rank_slot", &json!({"slot": "ring"}))
            .expect_err("no build");
        assert!(error.contains("load_build"), "{error}");
        assert!(t.engine.is_none(), "PoB2 must not start for nothing");
    }

    #[test]
    fn validates_argument_types() {
        let mut t = tools();

        let error = t.call("load_build", &json!({"path": 5})).expect_err("type");
        assert!(error.contains("string"), "{error}");
        let error = t.call("load_build", &json!({})).expect_err("missing");
        assert!(error.contains("required"), "{error}");
        let error = t
            .call("price_item", &json!({"name": ["x"]}))
            .expect_err("type");
        assert!(error.contains("string"), "{error}");
    }

    #[test]
    fn refuses_network_paths_before_any_disk_access() {
        for path in [
            r"\\server\share\a.xml",
            "//server/share/a.xml",
            r"\\?\UNC\server\share\a.xml",
            r"\\.\pipe\x.xml",
        ] {
            let mut t = tools();
            let error = t
                .call("load_build", &json!({ "path": path }))
                .expect_err("refused");
            assert!(error.contains("Network"), "{path} : {error}");
        }
    }

    #[test]
    fn resolves_relative_paths_against_the_fixed_base_folder() {
        let dir = std::env::temp_dir().join("poe2-mcp-base");
        fs::create_dir_all(&dir).expect("folder");
        // `.txt`: refused by the extension, which proves the path was resolved
        // in `dir` (the message quotes the full path) without starting PoB2.
        let mut t = Poe2Tools::with_base_dir(PathBuf::from("C:/missing"), dir.clone());

        let error = t
            .call("load_build", &json!({"path": "build.txt"}))
            .expect_err("refused");

        assert!(error.contains("poe2-mcp-base"), "{error}");
        assert!(t.engine.is_none());
    }

    #[test]
    fn recognises_a_corrupted_engine_in_the_error_chain() {
        let corrupted =
            anyhow::Error::new(PobError::EngineCorrupted("x".into())).context("loading b.xml");
        let other = anyhow::Error::new(PobError::NoBuild).context("reading the stats");

        assert!(is_engine_corrupted(&corrupted));
        assert!(!is_engine_corrupted(&other));
    }

    #[test]
    fn load_build_code_explains_an_invalid_code_without_starting_pob2() {
        let mut t = tools();

        let empty = t
            .call("load_build_code", &json!({"code": "  "}))
            .expect_err("empty");
        assert!(empty.contains("empty"), "{empty}");
        let bad = t
            .call("load_build_code", &json!({"code": "ab$d"}))
            .expect_err("invalid");
        assert!(bad.contains("invalid character"), "{bad}");
        let missing = t.call("load_build_code", &json!({})).expect_err("missing");
        assert!(missing.contains("required"), "{missing}");
        assert!(
            t.engine.is_none(),
            "PoB2 must not start for an invalid code"
        );
    }
}
