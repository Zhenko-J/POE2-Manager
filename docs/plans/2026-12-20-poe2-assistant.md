# Plan — Path of Exile 2 assistant (build, BIS, market)

- Status: **phases 1 to 7 executed on 2026-12-20; phase 8 (optional OAuth synchronisation) not started** (updated 2026-12-20). Decisions validated
  (Rust, embedded PoB2, Tauri; ADR-0001 to 0003 accepted). Phases 1 to 4, 6 and 7
  executed; reading of build codes added; phase 5 (overlay) executed and validated in game by the user (2026-12-20, card displayed),
  phase 8 not started. This plan traces an execution: the state of the code is authoritative
  (`ARCHITECTURE.md`).
- Date: 2026-12-20
- Reference research: `docs/research/2026-12-20-sources.md`

## 1. Goal

A local assistant which:

1. **reads the character**: gear, gems, passive tree, and computed stats
   (life, ES, resistances, str/dex/int attributes, spirit, DPS, EHP);
2. **advises on the build**: spots the gaps (uncapped resistances,
   insufficient attributes, missing spirit), ranks the upgrades by
   real gain, proposes an **absolute BIS** and a **budget BIS** per slot;
3. **manages the market**: estimates the price of an item or a currency, follows the
   rates, prepares weighted trade searches that **the user
   opens and runs themselves**.

### Targeted user journey

1. **One-time installation**: install PoB2 and the assistant, indicate the
   league, set the game to windowed fullscreen.
2. **Synchronise the character** (after each change of gear or
   passive tree): in PoB2, "Update" then save. The assistant reloads
   on its own; the overlay's character panel updates.
3. **Evaluate an item**: hover over an item (stash, inventory, ground,
   vendor, equipped), press the hotkey → window near the cursor:
   price, delta against the worn item, verdict, trade link.
4. **Ask for advice**: in Claude (via MCP) or on the CLI — "what should I
   upgrade?", "BIS ring at 50 exalts?", "why am I dying?".
5. **Buy / sell**: the user opens the proposed trade link,
   buys or sets their price in game themselves.

### Features

| Area | Feature | Phase |
|---|---|---|
| Character | Reading the PoB2 build (gear, passive tree, gems) | 2 |
| Character | Auto reload on each PoB2 save | 2 |
| Character | Computed stats: life, ES, mana, resistances, attributes, spirit, DPS, EHP | 2 |
| Diagnosis | Warnings: resistances below the cap, insufficient attributes, missing spirit, weak defences | 3 |
| Market | Currency rates (poe.ninja, GGG currency exchange), history | 4 |
| Market | Price estimate of a copied item, with the date of the source | 4 |
| Market | Weighted trade search ready to open | 4 |
| Overlay | "Evaluate the item" hotkey → price + trade link | 5 |
| Overlay | Character summary panel | 5 |
| Advice | Stat weights specific to the build | 6 |
| Advice | Ranking of upgrades by real gain | 6 |
| Advice | Absolute BIS and budget BIS per slot | 6 |
| Overlay | Delta against the worn item + keep / sell / equip verdict | 6 |
| AI | MCP tools: natural-language questions in Claude | 7 |
| Option | Direct account sync if GGG reopens OAuth | 8 |

## 2. Constraints that dictate the architecture

All come from the research of 2026-12-20.

| # | Finding | Design consequence |
|---|---|---|
| C1 | GGG does not accept new OAuth apps | No direct access to `/character/poe2` for now. **Ingestion through PoB2**: the user imports their character into PoB2 (which has its own OAuth client), the assistant reads the build file or a build code. The direct OAuth client (public, PKCE) remains an optional phase if GGG reopens. |
| C2 | No PoE2 stash API | Evaluation of stash and inventory items by an **overlay**: a global hotkey → the tool sends Ctrl+C to the game → reads the clipboard once → shows verdict, price and delta on top of the game. One action per press, nothing injected into the game. See ADR-0003. |
| C7 | The character panel cannot be copied (Ctrl+C only works on items) | The **character's stats** come from the PoB2 build: the user clicks "Update" in PoB2 then saves; the assistant **watches PoB2's builds folder** and reloads automatically. We read files written by PoB2, never the game's, and nothing is sent to the game. Reusing PoB2's OAuth client from our tool is excluded (impersonation of another application). |
| C3 | No official trade API; reverse engineering forbidden (ToU 7i) | No automatic buying, whisper or listing. The market module **estimates and prepares**; the user acts. See ADR-0002. |
| C4 | Prices: GGG currency exchange = hourly history; poe.ninja PoE2 = unofficial endpoint | Price client behind a trait, local cache, strict respect of the limits, prices shown with their date. |
| C5 | The reference calculation engine is PoB2 (Lua, MIT) | Never reimplement the formulas: **headless PoB2 is the only source of truth for stats**. See ADR-0001. |
| C6 | No commercial use allowed by GGG | Personal, non-commercial project. Non-affiliation notice in the README. |

## 3. How the BIS works

"Best in slot" only has a meaning relative to an objective and
constraints. Proposed algorithm:

1. **Base**: PoB2 computes the current build → `Stats` (DPS, EHP, resistances,
   attributes, spirit).
2. **Hard constraints**: elemental resistances at 75 %, attribute
   requirements of gems/items, enough spirit for the reservations.
   A candidate that breaks a constraint is penalised, not dismissed outright
   (it may be compensated elsewhere).
3. **Stat weights**: each relevant stat is perturbed (+10 life,
   +1 % resistance, +1 % increased damage…) and the delta of the
   objective is measured in PoB2 → a weight vector specific to this build.
4. **Candidates per slot**: uniques (PoB2 data) + "ideal" rares
   built from the real mod pool (tiers accessible at the item
   level) + items copied from the game.
5. **Quick score** with the weights, then **exact verification** of the
   best ones by a full PoB2 recalculation (swapping the item in the build).
6. **Price**: each candidate gets an estimate → gain/price Pareto
   frontier → budget BIS.
7. **Output**: before/after table per slot + weighted trade search
   ready to open.

## 4. Target architecture (if the Rust stack is chosen)

Cargo workspace created from the template `white-app-rust`. One crate per boundary:

| Crate | Role | Depends on |
|---|---|---|
| `poe2-model` | Domain types: `Item`, `Mod`, `Slot`, `Character`, `Stats`, newtypes (`Life`, `Resistance`…). No I/O. | — |
| `poe2-pob` | Bridge to PoB2: embedded LuaJIT (crate `mlua`), loads `HeadlessWrapper.lua`, imports a build, returns `Stats`, swaps an item and recalculates. | `poe2-model` |
| `poe2-build-io` | Parses PoB build file, build code, item text copied from the game → model types. Watches PoB2's builds folder and emits an event on each save. | `poe2-model` |
| `poe2-market` | Price clients (poe.ninja, GGG currency exchange) behind a `PriceSource` trait, SQLite cache, rate limiter which reads the headers. | `poe2-model` |
| `poe2-advisor` | Diagnosis, weights, candidates, score, BIS. Knows neither Lua nor HTTP: receives an `Evaluator` trait and a `PriceSource` trait. | `poe2-model` |
| `poe2-app` | Thin binary: CLI + MCP server (Claude Desktop/Code becomes the natural-language advice interface). | everything |
| `poe2-overlay` | Thin Tauri binary: transparent always-on-top window, global hotkey, clipboard reading, character summary panel reloaded on each PoB2 save. | everything except `poe2-app` |

Targeted invariants:
- `poe2-advisor` depends neither on `poe2-pob` nor on `poe2-market` — testable
  with doubles, verifiable in its `Cargo.toml`.
- `poe2-overlay` is the only place that sends a key to the game, and
  only in direct response to a press of the hotkey (one
  key sent, one clipboard read per press).

Planned MCP tools: `load_build`, `character_summary`, `diagnose`,
`evaluate_item` (copied text → stat delta), `rank_upgrades`, `bis`,
`price_item`, `currency_rates`, `trade_search` (returns a link/JSON, does not
run it).

## 5. Phases

Each phase ends with its tests green and a commit. A phase does not
start before the previous one is green.

**Phase 0 — Decisions (no code)**
- Decide: stack (Rust/mlua vs Python/lupa), ADR-0001 (standalone vs
  on top of PoB Redux), location of the repository (see § 7).
- Done when: ADR-0001 and ADR-0002 become "accepted".

**Phase 1 — Headless PoB2 spike (PROTOTYPE, throwaway)**
- Clone PoB2 v0.27.0 into `vendor/` (or submodule), read
  `HeadlessWrapper.lua`, run it under LuaJIT, load a real build,
  read DPS / life / resistances.
- Go/no-go criterion: the values come out identical to those shown
  by the PoB2 GUI on 3 reference builds. No-go → ADR-0001 restarts on
  the PoB Redux MCP option.

**Phase 2 — Foundations + reading the character**
- Instantiate the template, CI (fmt, clippy `-D warnings`, test, audit).
- `poe2-model`, `poe2-build-io` (build file + build code),
  `poe2-pob` industrialised from the spike.
- Command: `poe2 show <build>` → gear + stats.
- Auto reload: `poe2 watch` watches PoB2's builds folder
  (path to be checked on the machine, configurable) and redisplays the stats on
  each save.
- Tests: fixtures of real builds, stats snapshot, watcher test
  on a temporary folder.

**Phase 3 — Diagnosis**
- Resistances, attributes, spirit, damage sources; prioritised warnings.
- Command: `poe2 diagnose <build>`.

**Phase 4 — Market**
- `PriceSource` poe.ninja + GGG currency exchange, cache, rate limit,
  compliant User-Agent.
- Price of an item from its copied text; rate history.
- Tests: recorded HTTP responses (no network in tests).

**Phase 5 — Overlay v1 (price and character)**
- **Progress 2026-12-20**: the testable core of the overlay is written first as CLI
  (`poe2 item`), the Tauri shell next; see `docs/plans/2026-12-20-overlay.md`.
- Accept ADR-0003 (Tauri).
- `poe2-overlay`: global hotkey (configurable, e.g. Ctrl+D) → Ctrl+C
  sent to the game → single clipboard read → window near the
  cursor with the estimated price and the trade search link; Escape or
  a click outside closes it.
- Character summary panel (life, ES, resistances/cap, attributes vs
  requirements, free spirit, DPS), reloaded on each PoB2 save.
- Notice in the interface: data processed locally only.
- Game prerequisite: windowed or windowed fullscreen mode.
- Tests: parsing of the copied text on fixtures; "one press = one
  read" logic tested outside the interface.

**Phase 6 — Advisor and BIS**
- **Done**: `poe2 bis` (ranking of PoB2 uniques). Not done: weights by
  perturbation, ideal rares, `poe2 upgrades`, overlay v2 delta.
- Weights by perturbation, candidates (uniques + ideal rares), score,
  PoB2 verification, absolute and budget BIS.
- Commands: `poe2 upgrades`, `poe2 bis <slot>`.
- Overlay v2: the copied item also shows its delta against the worn item
  (DPS, EHP, resistances) and a keep / sell / equip verdict.

**Phase 7 — MCP server**
- **Done**: `poe2 mcp`, 7 tools. Not done: `evaluate_item`, `trade_search` (see
  ADR-0002: no search run by the tool).
- Expose the tools of § 4; plug into Claude Desktop/Code.

**Phase 8 — Optional**
- Direct public OAuth client ("Sync" button in the overlay) if GGG
  reopens registrations.
- poe.ninja fallback for public characters: existence and access
  conditions not verified.

## 6. Out of scope (decided)

- Automatic buying, selling, whisper or listing (ADR-0002).
- Screen reading (OCR), injection into the game's process, reading of the
  game's files.
- Any copy or read triggered without a manual press (timer, hover).
- Use of PoB2's OAuth client by our tool.
- Reimplementation of PoB2's formulas.

## 7. Open questions for the human

1. Stack: Rust (default of the baseline, `mlua` + LuaJIT) or Python (`lupa`,
   faster prototype, less compliant with the baseline)?
2. ADR-0001: standalone tool, or a market/BIS layer on top of PoB Redux
   (which already exposes an MCP server and an optimiser)?
3. Location: a `.git` synced by a cloud client risks corruption
   (locked files, conflicts). Move the code outside the sync
   (e.g. `C:\dev\poe2-manager`)?
4. League and platform played (PC assumed)?
