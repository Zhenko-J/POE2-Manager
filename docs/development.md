# Development

How to build, test and release POE2 Manager, and how the repository works. The map of the code is in
[`ARCHITECTURE.md`](../ARCHITECTURE.md), the decisions and their reasons in [`docs/adr/`](adr).

## Run from the sources

```powershell
git clone https://github.com/Zhenko-J/POE2-Manager.git C:\dev\POE2-Manager; cd C:\dev\POE2-Manager
```

```powershell
powershell -ExecutionPolicy Bypass -File start.ps1
```

`start.ps1` says what is missing on the PC, downloads Path of Building 2, builds the app and starts it. The
first build takes several minutes. By hand, you need:

- Rust, through [rustup](https://rustup.rs): the version is pinned in `rust-toolchain.toml`.
- The **Visual Studio Build Tools** with C++: LuaJIT is compiled during the build.
- The variable `NoDefaultCurrentDirectoryInExePath` must **not** be set during `cargo build`, or LuaJIT does not compile
  (`'minilua' is not recognized`).
- Path of Building 2, installed, or its sources (tested version: v0.27.0):

```powershell
git clone --depth 1 --branch v0.27.0 https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git C:\dev\pob2
```

```powershell
cargo run -p poe2-desktop -- --pob-src C:\dev\pob2\src
```

`--pob-src`, or the variable `POB2_SRC`, takes the place of the installed Path of Building 2. Other options, each for one run:

| Option | Effect |
|---|---|
| `--build <file>` | this build instead of the last one saved |
| `--builds-dir <folder>` | where Path of Building 2 saves its builds |
| `--game-build <file>` | the game's `.build` file |
| `--hotkey <key>` | the key that checks an item: `f6`, `shift+f4`, `ctrl+d` |
| `--league <name>` | the league of the prices |
| `--no-prices` | no price at all |
| `--focus damage`, `defence` or `balanced` | what matters most in a verdict |
| `--demo-item <file>` | shows the card of an item without the game |

To keep the build files out of a synchronised folder: `$env:CARGO_TARGET_DIR = "C:\dev\target-poe2"`.

## Tests

The same commands as the CI:

```powershell
cargo fmt --all --check
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo test --workspace
```

Those that run the real Path of Building 2 are ignored by default:

```powershell
$env:POB2_SRC = "C:\dev\pob2\src"; cargo test --workspace -- --include-ignored
```

The CI also checks every library for known flaws (`cargo audit`).

## Branches

`main` always builds and only moves by pull request, once the three checks of the CI pass. A branch has one subject
and is deleted once merged. Turn on the guards of the repository once after each clone:

```powershell
powershell -ExecutionPolicy Bypass -File tools\Install-GitHooks.ps1
```

They refuse a commit or a push on `main`, a commit signed with a personal address, and an added line that looks like a key.
They live on the PC and `--no-verify` skips them: a first net, not a lock.

On [github.com/settings/emails](https://github.com/settings/emails), tick *Keep my email addresses private*: otherwise GitHub
writes your real address in the commit of each merge. Then use the address the same page gives you:

```powershell
git config user.email "<id>+<login>@users.noreply.github.com"
```

Everything in the repository is written in English (ADR-0004). A change the player sees gets a line in
[`CHANGELOG.md`](../CHANGELOG.md).

## Installer and releases

```powershell
cd crates\poe2-desktop; npx --yes "@tauri-apps/cli@2.13.1" build
```

This one is for your own tests: the program keeps the path of your user folder, so your name. Share only the one GitHub
builds.

A tag `v1.2.3` builds it on GitHub and leaves it in a draft release. For the installed app to update itself, the owner of
the repository creates a signing key once (`npx "@tauri-apps/cli@2.13.1" signer generate`), then sets in GitHub the variable
`POE2_UPDATE_KEY` (the public key) and the secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
Updates also need releases anyone can reach, so a public repository. See [ADR-0017](adr/0017-an-installer-that-updates-itself.md).

After a change of `Cargo.lock`, write the licences of the libraries again; the setup installs that file beside the app:

```powershell
python tools\notices\build_notices.py C:\dev\pob2
```

## Command line and MCP server

`poe2` does without a window what the app does on a build. A build is a `.xml` saved by Path of Building 2, or a text file
with a build code.

```powershell
cargo run -p poe2-app -- show "C:\path\my-build.xml" --pob-src C:\dev\pob2\src
```

| Command | What it shows |
|---|---|
| `show <build>` | stats and diagnosis |
| `watch` | the same, at each save in Path of Building 2 |
| `item <build> <item.txt>` | what an item copied from the game changes (`-` reads the standard input) |
| `bis <build> <slot>` | the uniques of a slot by gain (`--budget` in divines, `--top`, `--focus`) |
| `rates`, `price <exact name>` | prices from poe.ninja (`--league`) |
| `mcp` | an MCP server (stdio) for Claude Desktop, Claude Code and others: `load_build`, `load_build_code`, `character_summary`, `diagnose`, `rank_slot`, `currency_rates`, `price_item`. Read only |
