//! Command-line options of the desktop app.

use std::{ffi::OsString, path::PathBuf};

use anyhow::{Context, Result, bail};
use poe2_advisor::Focus;

const USAGE: &str = "usage: poe2-desktop [--pob-src <PoB2 folder>] [--build <build.xml|code.txt>]\n  \
    [--builds-dir <folder>] [--game-build <live.build>] [--hotkey ctrl+<key>] [--focus damage|defence|balanced]\n  \
    [--league <league>] [--no-prices] [--demo-item <item.txt>]\n\
    --pob-src can be replaced by the POB2_SRC environment variable. Without either, the folder\n\
    of the settings is used, then the one PoB2 was installed in.\n\
    Without --build, the most recent PoB2 build is used and reloaded each time PoB2 saves it.\n\
    --game-build uses the game's own .build file as the live character (reloaded when it\n\
    changes) and overrides the choice remembered in the settings.";

/// Validated command-line options.
#[derive(Debug, PartialEq)]
pub struct Options {
    /// PoB2's folder; `None`: the one of the settings, or the installed one.
    pub pob_src: Option<PathBuf>,
    /// Fixed build; `None`: follow the PoB2 saves.
    pub build: Option<PathBuf>,
    pub builds_dir: Option<PathBuf>,
    /// The game's `.build` file used as the live character; overrides the saved choice.
    pub game_build: Option<PathBuf>,
    /// Key that checks an item, for this run; `None`: the one of the settings.
    pub hotkey: Option<String>,
    pub focus: Focus,
    pub league: Option<String>,
    pub prices: bool,
    /// Item read from a file instead of the game (no Ctrl+C nor clipboard).
    pub demo_item: Option<PathBuf>,
}

fn value<'a>(flag: &str, next: Option<&'a String>) -> Result<&'a str> {
    match next {
        Some(v) if !v.starts_with("--") => Ok(v),
        _ => bail!("{flag} needs a value\n{USAGE}"),
    }
}

impl Options {
    /// Parses `args` (without the program name).
    ///
    /// # Errors
    ///
    /// Unknown option or missing value.
    pub fn parse(args: &[String], env_pob_src: Option<OsString>) -> Result<Self> {
        let mut options = Self {
            pob_src: env_pob_src.map(PathBuf::from),
            build: None,
            builds_dir: None,
            game_build: None,
            hotkey: None,
            focus: Focus::Balanced,
            league: None,
            prices: true,
            demo_item: None,
        };
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--pob-src" => {
                    options.pob_src = Some(PathBuf::from(value("--pob-src", iter.next())?));
                }
                "--build" => options.build = Some(PathBuf::from(value("--build", iter.next())?)),
                "--builds-dir" => {
                    options.builds_dir = Some(PathBuf::from(value("--builds-dir", iter.next())?));
                }
                "--game-build" => {
                    options.game_build = Some(PathBuf::from(value("--game-build", iter.next())?));
                }
                "--hotkey" => options.hotkey = Some(value("--hotkey", iter.next())?.to_owned()),
                "--league" => options.league = Some(value("--league", iter.next())?.to_owned()),
                "--demo-item" => {
                    options.demo_item = Some(PathBuf::from(value("--demo-item", iter.next())?));
                }
                "--no-prices" => options.prices = false,
                "--focus" => {
                    options.focus = match value("--focus", iter.next())? {
                        "damage" => Focus::Damage,
                        "defence" => Focus::Defence,
                        "balanced" => Focus::Balanced,
                        other => {
                            bail!("--focus expects damage, defence or balanced (got `{other}`)")
                        }
                    };
                }
                other => bail!("unknown argument: {other}\n{USAGE}"),
            }
        }
        for path in [
            &mut options.pob_src,
            &mut options.build,
            &mut options.builds_dir,
            &mut options.game_build,
            &mut options.demo_item,
        ]
        .into_iter()
        .flatten()
        {
            *path = std::path::absolute(&*path)
                .with_context(|| format!("invalid path: {}", path.display()))?;
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn default_values_with_pob_src_from_the_environment() {
        let options = Options::parse(&[], Some("C:\\pob\\src".into())).expect("ok");

        assert_eq!(options.hotkey, None);
        assert!(options.prices && options.build.is_none() && options.demo_item.is_none());
    }

    #[test]
    fn the_option_wins_and_paths_become_absolute() {
        let options = Options::parse(
            &args(&[
                "--pob-src",
                "pob",
                "--build",
                "b.xml",
                "--no-prices",
                "--focus",
                "damage",
            ]),
            Some("C:\\env".into()),
        )
        .expect("ok");

        let pob = options.pob_src.expect("given");
        assert!(pob.is_absolute() && pob.ends_with("pob"));
        assert!(
            options
                .build
                .as_deref()
                .is_some_and(std::path::Path::is_absolute)
        );
        assert!(!options.prices);
        assert_eq!(options.focus, Focus::Damage);
    }

    #[test]
    fn game_build_is_an_absolute_path_and_needs_a_value() {
        let options = Options::parse(
            &args(&["--game-build", "live.build"]),
            Some("C:\\pob\\src".into()),
        )
        .expect("ok");

        assert!(
            options
                .game_build
                .as_deref()
                .is_some_and(std::path::Path::is_absolute)
        );
        assert!(Options::parse(&args(&["--game-build"]), Some("p".into())).is_err());
        assert_eq!(
            Options::parse(&[], Some("p".into()))
                .expect("ok")
                .game_build,
            None
        );
    }

    #[test]
    fn refuses_unknown_option_and_missing_value() {
        assert!(Options::parse(&args(&["--zzz"]), Some("p".into())).is_err());
        assert!(Options::parse(&args(&["--hotkey"]), Some("p".into())).is_err());
        assert!(Options::parse(&args(&["--hotkey", "--no-prices"]), Some("p".into())).is_err());
        assert_eq!(Options::parse(&[], None).expect("ok").pob_src, None);
        assert!(Options::parse(&args(&["--focus", "x"]), Some("p".into())).is_err());
    }
}
