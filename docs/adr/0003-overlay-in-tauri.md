# ADR-0003 — Build the overlay with Tauri

- Status: accepted on 2026-12-20, completed by ADR-0020 (how long the copy is awaited, how windows are shown)
- Date: 2026-12-20

## Context

PoE2 has no stash API. The only compliant way to read an item of the stash or the inventory without a screen capture is
the text the game puts in the clipboard on Ctrl+C. The user wants to see the result (price, delta, verdict) over the
game, without changing window. GGG's rules require: one action per manual key press, one reading of the clipboard per
key press, an informed user, and no interaction with the process or the files of the game.

This takes a transparent window that is always on top, a global hotkey, the sending of a key and the reading of the
clipboard, from a Rust application that reuses the crates of the workspace.

## Options considered

- **Tauri**: a light web window (WebView2 on Windows), a native Rust backend that calls the crates of the workspace
  directly; official plugins for the global hotkey and the clipboard.
- **egui/eframe**: all Rust, no web; transparency and "always on top" without focus take more work specific to each
  platform.
- **Electron**: refused. Embedded Node and Chromium runtimes, heavy, and it would impose a process boundary towards the
  Rust core.

## Decision

We build the overlay with Tauri, in a thin binary crate `poe2-overlay`. All the logic (parsing, prices, advice) stays in
the core crates; the overlay only orchestrates and displays.

The exact versions of Tauri and its plugins (global hotkey, clipboard) and the way to send a key are checked in their
documentation at phase 5, before any use.

## Consequences

- Interface in HTML/CSS: fast iteration on the display.
- An additional dependency on WebView2 on Windows (present on Windows 11).
- Two binaries to maintain (CLI/MCP and overlay); acceptable, since both stay thin.
- The game must run windowed or in windowed fullscreen: an overlay does not show over an exclusive fullscreen.

## Implementation details (2026-12-20, phase 5)

Versions checked in the locked source code: Tauri 2.13.1 (stable; 3.0 only exists as an alpha) and
`tauri-plugin-global-shortcut` 2.4.1. Sending a key: direct Win32 `SendInput` (`windows-sys`), without an automation
crate. Detecting the copy: the sequence number of the clipboard compared before and after a single fixed delay, never
clearing the user's content, never looping. Hotkey limited to "Ctrl+<key>" or "Shift+<key>" (the injected Ctrl+C assumes
that only one of these modifiers is held; with Shift, it is virtually released before sending). Window without focus
and transparent to clicks. Detail: plan `docs/plans/2026-12-20-overlay-tauri.md`.
