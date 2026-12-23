//! Paths typed or pasted by the player, or given by another program.

use anyhow::{Result, bail};

/// Refuses network paths (`\\server\share`, `//host/…`, `\\?\UNC\…`, `\??\UNC\…`) before any
/// disk access: opening a share sends the user's Windows authentication to the machine it names,
/// and a "folder of `PoB2`" on it would be code run from there.
///
/// # Errors
///
/// `raw` is a network path or a device path.
pub fn reject_network_path(raw: &str) -> Result<()> {
    let path = raw
        .trim_matches(|c: char| c.is_whitespace() || c == '"')
        .replace('/', r"\");
    if path.starts_with(r"\\") || path.starts_with(r"\??\") {
        bail!(
            "Network folders are refused: copy it to this PC, or give the folder a drive letter in Windows"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_of_this_pc_are_accepted() {
        for path in [
            r"\\server\share\a.build",
            "//server/share/a.build",
            r"\/server/share",
            r"\\?\UNC\server\share",
            r"\??\UNC\server\share",
            r"\\.\pipe\x",
            r#"" \\server\share""#,
        ] {
            assert!(reject_network_path(path).is_err(), "{path}");
        }
        for path in [
            "",
            r"C:\builds\a.xml",
            "builds/a.xml",
            r"\builds\a.xml",
            "Z:/pob",
        ] {
            assert!(reject_network_path(path).is_ok(), "{path}");
        }
    }
}
