# CLAUDE.md — POE2 Manager

What an AI assistant, or anyone new to the code, must know before changing it. The map is in
[ARCHITECTURE.md](ARCHITECTURE.md).

## Project contract

1. **Stack**: Rust, version pinned in `rust-toolchain.toml` (authoritative);
   cargo workspace, committed lockfile. PoB2 embedded through LuaJIT (`mlua`),
   desktop app `poe2-desktop` (Tauri, ADR-0003): main window
   (character sheet) + overlay (hotkey, item verdict), Windows only.
2. **Commands** (source of truth: [docs/development.md](docs/development.md)):
   - build: `cargo build --workspace`
   - test: `cargo test --workspace`; with PoB2: `POB2_SRC=<src folder> cargo test --workspace -- --include-ignored`
   - lint: `cargo clippy --workspace --all-targets -- -D warnings`
   - format: `cargo fmt --all` (check: `--check`)
   - coverage: `cargo llvm-cov --workspace --fail-under-lines <threshold to set>` (tool not installed, threshold to set)
   - run: `cargo run -p poe2-app -- show <build.xml>`
   - dependency audit: `cargo audit`, run by the CI (not installed on every PC)
   - desktop app (Windows): `cargo run -p poe2-desktop -- [--pob-src <src folder>] [--game-build <live.build>]`; lint/tests: `cargo clippy -p poe2-desktop --all-targets -- -D warnings`, `cargo test -p poe2-desktop`
   - market: `cargo run -p poe2-app -- rates` / `-- price <exact name>` (network)
3. **Layout**: one crate per boundary, target in plan § 4. Every new
   crate is added to the workspace members **and** to the map in ARCHITECTURE.md
   in the same commit.
4. **Naming**: standard Rust conventions (RFC 430).
5. **Project language**: English for everything written from 2026-12-20 on (UI,
   comments, rustdoc, commits, docs, plans, ADRs) — ADR-0004. There is no French text left in
   the repository, outside the language catalogues and the texts of the game.
6. **Tracker**: none — `TODO(YYYY-MM-DD)` + entry in ARCHITECTURE.md § 7.

## Golden rules of the project

- The code is under MIT: nothing copied from a project whose licence does not allow it. After a change of `Cargo.lock`, run
  `tools/notices/build_notices.py`.
- No game formula in the code: stats come from PoB2 (ADR-0001).
- No automated trade action, ever (ADR-0002). The trade site's undocumented price search is
  allowed only as an option, off by default, one search per key press or click (ADR-0005, ADR-0011), or one per item the
  mouse rests on in the stash mode, as a second option of its own, off by default too (ADR-0022).
- Never commit or package a game picture (ADR-0007): PoB2's folder or a download at run time only.
- Affix chances: community estimates read from PoE2DB on demand, off by default; never commit one, even in a test (ADR-0010).
- AI: optional, official access only; never read, store or relay a Claude or Gemini subscription login, never run another AI program (ADR-0008).
- Every call to a GGG API: compliant `User-Agent`, `X-Rate-Limit-*` headers
  obeyed, no embedded secret.
- Tests without network: HTTP responses recorded as fixtures.
- Windows environment: remove `NoDefaultCurrentDirectoryInExePath` before
  `cargo build` (see docs/development.md).

## Invariants never to break

- `poe2-model` and `poe2-build-io` depend on no other crate of the
  workspace — checked by their `Cargo.toml`.
- `poe2-pob` is the only crate that knows Lua and PoB2.
- `poe2-advisor` depends on no other crate of the workspace than `poe2-model` (and only on `thiserror` externally): no Lua, no network, no disk.
- Only `poe2-market` and `poe2-ai` do HTTP; neither has an internal dependency. `poe2-ai` talks to AI providers only. One exception: the updater of `poe2-desktop` (ADR-0017).
- `poe2-desktop` (`main` window + overlay) is the only crate with Tauri and Win32 `unsafe` (module `win`); one capture = one Ctrl+C = one clipboard read (`capture`). Windows only, excluded from the Linux CI.
- `poe2-assistant` is the only layer that assembles pob + advisor + market; it reads neither arguments nor interface (shared by `poe2` and the desktop app); `sheet` is only a serialisable snapshot.
- `poe2-art` reads the tree pictures in PoB2's folder; no internal dependency, no network.
- `poe2-lang` has no internal dependency, no network, no disk; every item text goes through `to_english` before being read (ADR-0009). A text added to the UI, or a Rust sentence shown to the player, goes in `ui/languages/texts.txt` and every catalogue.
- A path typed or pasted by the player goes through `reject_network_path` before any disk access.
- UI drawn again by itself (each save, each slot measured) goes through `dom.js::swap`, never `replaceChildren`: a field being typed in must survive.
- Every file the app keeps is a `KeptFile` (`kept.rs`): never written over when it could not be read.
- `poe2-filter` has no internal dependency, no network, no disk; the player's loot filter is only read, the app writes its own copy (ADR-0012).
- `poe2-guide` has no internal dependency, no network, no disk; the game's log is only read, once the player agreed, and no name or chat is kept (ADR-0013).
- `poe2-screen` has no internal dependency, no network, no disk; the app takes several pictures of the game a second while the stash mode or the army mode is on, none otherwise, and never writes or sends one (ADR-0015, ADR-0019, ADR-0022).
- `poe2-army` has no internal dependency, no network, no disk; its model is an estimate of ours, the one exception to ADR-0001 (ADR-0016).
- `poe2-mcp` does only the protocol (no internal dependency); in `poe2 mcp` mode, stdout carries only MCP messages.
- The binary stays thin: a function of `poe2-app` that can be tested on its own moves
  down into a core crate.
- `-D warnings` lives in the CI and the commands, never as `#![deny(warnings)]`.

