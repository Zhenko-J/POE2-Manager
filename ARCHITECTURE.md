# Architecture — POE2 Manager

_Last full review: 2026-12-20; the desktop app, the non-goals and the services: 2026-12-23_

## 1. Overview

A Path of Exile 2 player wants to know what to improve in their
gear, at what price, and whether their defences hold (resistances,
attributes, spirit). The subject is not trivial: stats depend on
thousands of interacting mods, the formulas change with each patch, and
GGG currently offers neither new OAuth registration, nor a PoE2 stash
API, nor a trade API.

At the highest level, POE2 Manager takes a Path of Building 2 build, the
text of items copied from the game and market prices, and produces
computed stats, a diagnosis, a ranking of upgrades, a BIS per
slot and trade searches ready to open.

**Non-goals** — this system, deliberately:
- performs no trade action (buying, whispering, listing for sale) — ADR-0002;
- reimplements no game formula: that is PoB2's role — ADR-0001;
- does not read the memory of the game, and reads its screen, its log and the clipboard only as the player
  allows: one key press is one Ctrl+C and one reading (ADR-0003); the stash mode and the army mode look at its window
  while they are on (ADR-0022, ADR-0019); the log
  is read once the guide is on (ADR-0013); the `.build` file is one the player names (P10d);
- does not import the character from the account: stats come from the
  build PoB2 saves (GGG accepts no new OAuth apps).

## 2. Entry points

- `poe2-app::main` (binary `poe2`) — parses the command line, starts
  `PobEngine` and runs `show` (one build) or `watch` (reload on each
  PoB2 save). Commands: see `docs/development.md`.
- `poe2-desktop::main` (binary `poe2-desktop`) — the app of the players: main window, overlay and
  keys. Options: see `docs/development.md`.

First target architecture: plan `docs/plans/2026-12-20-poe2-assistant.md` § 4.

## 3. Code map

### `crates/poe2-model/`

Domain types without I/O: `Stats`, `Resistances`. Carries the values
computed by PoB2, computes nothing. Also the values of the character page: `CharacterInfo`,
`EquippedItem`, `SkillGroup` and `Gem` (module `character`), the passive tree (module `tree`:
`PassiveTree`, `TreeNode`, `NodeKind`) and `ConversionReport` / `UnparsedItem` (module `conversion`: what
was lost or guessed converting a game `.build` file; `warning_lines()` gives the text the UI shows).

**Invariant:** depends on no other crate of the workspace.
**Checked by:** the `[dependencies]` section of its `Cargo.toml` (empty).

### `crates/poe2-build-io/`

**Build codes** (`code`): `decode_build_code` reads the text exported by PoB2 (zlib + URL-safe
base64); `build_xml_from_text` accepts either an XML or a code. Limits: 2 M
characters as input, 16 MB decompressed (decompression bomb). Dependency: `flate2`
(MIT/Apache, already in the tree through `ureq`). Rejected: a base64 crate (20 local lines,
tolerant alphabet). PoE1 codes are recognised and refused with a dedicated message.

Locates PoB2's builds folder and spots new saves
(`BuildWatcher`, periodic polling in `std`, subfolders included).

P10d — **the game's `.build` file** (JSON written by the in-game build planner, the live character).
Module `game_build`: `parse_game_build(text) -> GameBuild` turns the JSON into typed values at the
boundary (serde): `name`, `ascendancy` (`"Witch1"`), `passives` (string node ids + weapon set 0 to 3 + the optional note PoB2's exporter uses for `Allocate <attribute>`),
`skills` (gem metadata id, `additional_text` read by `GemSettings::parse` into level and quality,
supports as bare ids or objects), `inventory_slots` (`inventory_id`, `slot_x`, item text). Refused with a
message: not JSON or wrong shape, empty ids, weapon set above 3, content over 1 MiB (`MAX_GAME_BUILD_BYTES`).
Unknown fields (`author`, `description`) are ignored. **Duplicate skill groups:** the game's own export
writes the groups twice (the live file has 21 entries for 12 groups: the first 9 repeated, byte for byte,
with no field such as a weapon set to tell the copy apart), so identical groups are kept once and
`GameBuild::dropped_duplicate_skills()` says how many; the report tells the user. Module `game_watch`:
`GameFileWatcher::poll()` is true when the file's modification time or size changed (same polling idea as
`BuildWatcher`, no file-watching dependency). The crate knows nothing about PoB2 data: resolving ids is
`poe2-pob`'s job. Dependencies: `flate2`, `serde`, `serde_json`, `thiserror` (all already in the tree).
Not handled: `level_interval` entries of guide builds (see § 7).

**Invariant:** has no internal dependency; reads `.xml` files (PoB2) and the `.build` the user names, never anything else from the game.
**Checked by:** `[dependencies]` of its `Cargo.toml` (external only); tests `ignores_files_that_are_not_builds`, `refuses_a_file_over_the_size_cap`.

### `crates/poe2-pob/`

Bridge to PoB2 run without its interface: embedded LuaJIT (`mlua`), loading
of `HeadlessWrapper.lua`, reading of stats, loading/export of a build,
equipping of an item. `PobEngine::character`, `equipped_items` and `skill_groups` expose the
character page data (Lua `poe2_character`, `poe2_equipped_items`, `poe2_skill_groups`;
conversion in `src/character.rs`). `PobEngine::passive_tree` (Lua `poe2_passive_tree`, conversion in
`src/tree.rs`, field names checked against PoB2's `PassiveSpec.lua` / `PassiveTree.lua`) returns the
tree version, allocated node ids, PoB2's own point counts (`CountAllocNodes`) and every node PoB2
draws for the spec (main tree plus the spec's own ascendancy; artwork-only nodes left out) with
kind, position and links. P10d: `PobEngine::import_game_build(&GameBuild) -> (xml, ConversionReport)` (module
`game_build`, Lua `poe2_import_game_build`): PoB2's own import code (`Modules/BuildExportPoE2.lua`:
passive `stringId` to node, ascendancy internal id to class + ascendancy, gem metadata id to gem, the
`buildFileInventorySlotMap` slot table, quest-reward nodes included) does the id resolution, so nothing is
guessed here; the helper adds the gem level and quality written in the file, the items (a `Rarity:` line
inferred: a name found in PoB2's unique data is UNIQUE, a name followed by a known base type is RARE, a lone
base type NORMAL, any other lone line MAGIC; the unique names come from `data.uniques` because
`main.uniqueDB` is filled in the background and is empty headless) and a report of every id it could not
resolve. PoB2 then serialises the build, so the XML is exactly what PoB2 would save. The converted build stays
loaded in the engine. **Attribute passives:** the game's file never says which attribute each one gives
(PoB2's importer would silently use Strength: a Witch showed Str 146 / Int 34). `import_game_build_with(game,
&ImportOptions)` settles them by an explicit rule the report names: a note in the file (`Allocate Intelligence`)
wins; else the caller's fixed choice; else the target build's choice for that node (read with
`PobEngine::attribute_choices`, the spec's `hashOverrides`); else the class's primary attribute, the highest
`base_str`/`base_dex`/`base_int` of the class in the tree data (a tie, e.g. Duelist, takes the first of
str/dex/int and the report says so). Witch fixture: 41 / 14 / 145. **Item parsing** runs under `pcall`: a Lua
error (a 380 KB mod line overflows the stack) becomes an `unparsed_items` entry and the rest of the character is
kept. The report also lists the names of items whose rarity was inferred (rare or magic), so a unique PoB2
does not know is visible. The file has no character level (PoB2's automatic level from the points is used and
named in the report) and no main skill (PoB2's first group). Depends on `poe2-build-io` (for `GameBuild`)
and `poe2-model`. Real-engine test: `tests/pob_game_build.rs`. The Lua adaptations live in `src/prelude.lua`
(before PoB2) and `src/helpers.lua` (after).

**Invariant:** is the only place that knows Lua and PoB2.
**Checked by:** `grep -rn "mlua" crates/*/Cargo.toml` returns only `poe2-pob` (and the workspace).
**API boundary:** `PobEngine` and `PobError`. All the Lua is internal and can change without notice. Only one engine per process (PoB2 works in the current directory); it is not `Send`.

### `crates/poe2-advisor/`

Diagnosis of a character from `Stats`: resistances below the base
cap, attributes too low for the gear, over-reserved spirit. Thresholds
named as constants; no game formula.

Ranking (`ranking`): `score`, `rank`, `Focus`/`Weights` combine PoB2's relative DPS and
EHP with penalties (resistances below the cap, unmet attributes and
spirit). A presentation heuristic, not a game formula.
With a budget, items with no known price are excluded.

Copied item (`item`): `parse_item_header` reads rarity, name and base type (the detail of
the mods is left to PoB2); `compare_item` judges a build with the item against the starting
build (verdict, deltas, new or resolved alerts, compared by message).

**Invariant:** depends only on `poe2-model` (neither `poe2-pob` nor the network).
**Checked by:** `[dependencies]` of its `Cargo.toml`; its tests run without PoB2.

### `crates/poe2-pob/` — uniques

Module `uniques`: reads PoB2's `Data/Uniques/<slot>.lua` (`[[ … ]]` blocks,
allow list `UNIQUE_SLOTS`); `PobEngine::stats_with_item` evaluates build + one
item. Range values at the median (PoB2).

### `crates/poe2-market/`

PoE2 market prices from poe.ninja's public economy API
(`/poe2/api/economy/*`, documented at poe.ninja/docs/api): leagues, currencies
(`exchange/current/overview`), unique items (`stash/current/item/overview`).
`parse` converts the JSON into domain types; `client` makes the requests
(descriptive User-Agent, 10 min in-memory cache, `If-None-Match`/304) behind
an injectable `Transport` trait; `model` carries currency conversion.
Values in the reference currency of the response (the divine).
Module `pobb` (P10b): `fetch_pobb_build` downloads the PoB2 code of one shared build,
`GET https://pobb.in/<id>/raw`, **once per link the player pastes** (ADR-0002, ADR-0018: never on a timer, never at startup).
Host fixed, id validated (`[A-Za-z0-9_-]{1,32}`) before it enters the URL; the request goes through
`UreqTransport::without_redirects` (ureq `max_redirects(0)`; a 3xx is refused, so the host cannot change
under the URL) and `Transport::get_capped`, which stops reading at 2 MiB with the real transport. The
trait has no read-all default: a transport that cannot cap refuses, and the test fakes enforce the cap
themselves. Same User-Agent as the poe.ninja client; `pobb_id_from_link` reads `https://(www.)pobb.in/<id>` and
`pob2://pobbin/<id>`. A 404 is `MarketError::NoSuchBuild`.
Module `ninja_build` (R4): the same for builds shared on poe.ninja (`/poe2/pob/<id>`, fetched from `/poe2/pob/raw/<id>`,
the address PoB2 uses). What each site allows: `docs/research/2026-12-22-build-links.md`.
Tested with fake transports and a loopback server (`tests/redirects.rs`), no internet.

**Invariants:** no internal dependency; tests without network (real fixtures
of 2026-12-20 in `tests/fixtures/`); never poe.ninja's profile API.
Module `trade` (ADR-0005, off by default): `TradeClient::check` does one search and one fetch of the ten
cheapest results; `rate` (`RateGuard`) keeps to half of the limits the site announces in `X-Rate-Limit-*`,
waits when told to, and a 403/429 stops searches for five minutes or more. No cookie, no account.
`listing` reads each listing whole (mods with their stat ids and tiers, totals, price, date), never its seller;
`TradeClient::more` reads the next ten of a search already made, with one request.
**Checked by:** `[dependencies]` of its `Cargo.toml`; `cargo test -p poe2-market`.
**Choice:** `ureq` (blocking HTTP, no async runtime) with the system's native TLS
(`native-tls-no-default` + `PlatformVerifier` roots). Rejected: ureq's default
TLS (`rustls` → `aws-lc-sys`, requires CMake/NASM on Windows); the
WebPki roots with schannel (certificates refused, observed for real).

### `crates/poe2-art/`

Reads the passive tree pictures from the player's own PoB2 folder: zstd, then DDS texture arrays (BC1, BC7, RGBA), one layer
and one size at a time. No picture is in this repository (ADR-0007).

**Invariant:** no internal dependency, no network. **Checked by:** its `Cargo.toml`.

### `crates/poe2-ai/`

One question to one AI provider, and its answer (ADR-0008): Claude, OpenAI and Gemini with an API key, or ChatGPT with
OpenAI's official sign-in (`chatgpt`: browser page, answer on a loopback port, PKCE, identity token checked with OpenAI's
public keys, renewal, sign-out). `providers` holds each request and answer shape. Nothing about the game is known here.

**Invariant:** no internal dependency; tests without network (`AiTransport` is a trait). **Checked by:** its `Cargo.toml`.

### `crates/poe2-lang/`

The languages of the game (ADR-0009). `to_english(text)` turns an item copied in any language into the English
text and says what it could not read; `from_english(code, texts)` gives the game's words for texts shown in the
app. Dictionaries in `data/`, made by `tools/languages/` from the game's files. No internal dependency, no
network, no disk.

`search` writes a text for the search box of the game's stash: the shortest piece of each mod line that matches no more
lines of the game than the whole wording does.

`read_panel` turns the lines a recogniser saw in the panel of an item into the text the game would copy (ADR-0022):
`data/implicits.tsv`, made from PoB2's bases, says which lines come from the base.

`base_class` and `find_bases` answer from the same dictionaries: the class of a base type, and base types by name.

### `crates/poe2-filter/`

Loot filters of the game (ADR-0012). `Filter::parse` finds the rules of a text, `Filter::edited` writes it back with some
rules shown, hidden or given another `Look`; `write_rule` and `base_types` write new ones. It knows the format, not the
items or their prices.

**Invariant:** no internal dependency, no disk, no network; what is not edited keeps every byte. **Checked by:** its
`Cargo.toml`; test `a_filter_nobody_changes_keeps_every_byte`; on a real file, the example `summary`.

### `crates/poe2-guide/`

The campaign guide (ADR-0013). `data/campaign.json` holds the areas, quests and permanent bonuses, written by
`tools/languages/build_campaign.py`. `read_line` keeps three kinds of lines of the game's log, `Progress::follow` turns
them into areas entered and bonuses taken, `GuideView` says what is next and what was left behind.

**Invariant:** no internal dependency, no disk, no network; no character name and no chat in `Progress`. **Checked by:**
its `Cargo.toml`; tests `a_player_cannot_write_a_line_of_the_game` and, in `guide_files.rs`, `no_line_and_no_name_is_kept`.

### `crates/poe2-army/`

The battles of Conquerors (ADR-0016). `book.rs` reads `data/troops.json`, made from the game's tables by `tools/army`:
troops, traits, battles. `battle.rs` plays a battle with random draws, `advice.rs` looks for the best placement, the
chance and the enemies to kill first. `watch.rs` (`Army`) turns what is seen under the mouse into the player's troops and
the battle to come (ADR-0019): when a troop counts, when a number changes, when it is another battle. No internal
dependency, no disk, no network. `examples/matrix.rs` sets every troop
against the others at the same power, to see what the model favours.

### `crates/poe2-screen/`

Known item pictures in one picture of the game (ADR-0015). `Finder::find` compares them at three sizes, `read_count`
reads the number of a stack, by the shape and the ink of its digits, and says so when one is unclear, `read_version` counts the strokes of the better orbs.
For the army mode (ADR-0019), `cards.rs` finds the cards of the troops and their sheet around the mouse, with the side and
the rank; `card_number.rs` reads their number; `field.rs` knows the battlefield and what place the mouse is on.
The example `read_screen` tries it on a BMP screenshot. `StashGrid` (ADR-0022) finds the grid of an open stash tab and says
what each cell holds: nothing, an item, the item under the mouse, or something that cannot be told; `look` is a small
drawing of an item, to know it again. `Slots` (`slots.rs`) says the same of a tab with a drawing of its own, once told where
its slots are.

**Invariant:** no internal dependency, no disk, no network, no capture; no picture of the game in the repository.
**Checked by:** its `Cargo.toml`; the tests draw their own pictures.

### `crates/poe2-mcp/`

MCP protocol (revision 2025-06-18) over stdio: `McpServer` decodes one
JSON-RPC line (`initialize`, `notifications/initialized`, `ping`, `tools/list`,
`tools/call`), `serve` loops on stdin/stdout, `ToolHandler` (trait) carries the
business logic. Tool error → `isError: true`; protocol error → JSON-RPC code.

**Invariants:** no internal dependency (protocol only); stdout carries
only MCP messages, logs go to stderr.
**Checked by:** `[dependencies]` of its `Cargo.toml`; dialogue tests.
**Choice:** protocol written by hand (5 methods, ~150 lines) rather than a recent
third-party SDK to audit. Rejected: HTTP transport (stdio is enough for local clients).

### `crates/poe2-assistant/`

Orchestration shared by the CLI and the desktop app (so that the binaries stay thin):
`sheet` (module `sheet`, `ItemEvaluator::sheet()`): `CharacterSheet`, a serialisable snapshot of the build
(character, defences, resistances, attributes, DPS, `diagnose` alerts, items, skill groups;
file name and date added by the caller). No armour/evasion: absent from `Stats`;
`ItemEvaluator` (one PoB2 engine + one build; `evaluate(item text)` returns an
`ItemReport`: header, slot replaced, gains of the other slots, judgement),
`best_placement` (evaluates **each** valid slot of the item — Ring 1 and 2, 5 flasks… —
reloads the build before each try and keeps the best gain; also used by `poe2 bis` and
the MCP `rank_slot`), `price_summary`, and the module `market` (`find_price`, `pick_league`).
Cost: time × number of slots (≈ 2× for a ring). Rejected alternative: slot
chosen by the user (to be added with an interface if needed). Depends on `poe2-pob`, `poe2-advisor`,
`poe2-market`, `poe2-build-io`, `poe2-model`; knows neither arguments nor interface.
Rejected alternative: keeping everything in `poe2-app` (the overlay cannot depend on a
binary).

Module `briefing` (R6): `INSTRUCTIONS` and `message(facts, earlier, question)`, the text an AI receives. Every number in it
comes from PoB2 or from the app's own lists; it holds no file or account name.

Module `pasted` (ADR-0018): the only place that decides what the player pasted. `read_pasted(text, transport) -> PastedBuild
{ kind, source, text }` takes a build code (also inside a message or cut in lines), a pobb.in or poe.ninja shared build link,
PoB2's XML, the content of a game `.build` file, or the path of a file (`read_build_file`, size checked first, network paths
refused). A text is a link only if it starts with a scheme or the name of a known site. For the pages the app must not read
(Maxroll, Mobalytics, poe.ninja characters) it says which button of the site to press, without any request. Every refusal is
a `Refusal`, one sentence for the player; `explain(&anyhow::Error)` finds the right one behind any error, the details are for
the log. `ItemEvaluator::start_with` and `set_build_with` take any of these texts; `notes()` gives what the conversion of a
`.build` file lost or guessed. Real-engine test: `tests/game_build_real.rs`.

P10b — live character against the followed build. Module `compare`: `compare_sheets(live, target)`
is a pure function over two `CharacterSheet`s (so it is unit-tested with hand-built sheets) giving gear
per slot (`same` / `same_name_different_mods` / `different` / `missing_in_live` / `empty_in_target`, by item
name, base type, then the item text without its `Unique ID:` line; rings and charms are paired whatever finger or place they
are in), with each line of the target's item set against the player's (`ModDiff`: `same`, `better`, `lower`, `missing`),
skill groups matched by main skill name (`matched` with supports to add / remove and gem level or
quality gaps, `target_only`, `live_only`; disabled groups and gems ignored) and stat deltas
(`target - live`). `ItemEvaluator::with_other_build` reads the target
with the single engine of the process: load the target, read, reload the live build. The live build is put
back on every failure: `set_build` reloads the previous build when PoB2 refuses a new one late (PoB2 is then
left without a build), and when even that fails the evaluator is **poisoned** (`sheet`, `evaluate`,
`passive_tree`, `set_build` answer `Refusal::Broken`) instead of answering from the
wrong build. A build with several loadouts has steps (`CharacterSheet::steps`, `ItemEvaluator::show_step`). Real-engine tests:
`tests/compare_real.rs`, `tests/other_build_real.rs` (late refusal), `tests/other_build_corrupt_real.rs`
(poisoning).
Module `tree_diff`: `compare_trees(live, target)` (pure, unit-tested) gives `to_allocate` (target only),
`to_refund` (live only) and `shared` as node ids, what each side changes by name (keystones, notables,
ascendancy nodes listed apart, count of small passives, points; the free start nodes are never listed
or counted), points spent on each side, a `version_mismatch` flag (node ids only mean something within
one tree version), and the union of both trees' nodes plus the links to draw (a link is drawn once; links
from a class start and between the main tree and an ascendancy are not, as in PoB2). It travels as
`Comparison::tree`. Real-engine test: `tests/tree_compare_real.rs` (fixture against a copy missing one
node). Straight lines stand in for PoB2's arcs between nodes of one orbit.

### `crates/poe2-desktop/`

Desktop app (renamed from `poe2-overlay`, plan P10): Tauri 2.13 (ADR-0003), **Windows only**, binary `poe2-desktop`.
Two windows share one process and one PoB2 engine thread. **`main`** (visible, 1200x800) shows the
character sheet: `ui/main/` (plain ES modules, no npm; PoB2-style layout, P10c, module map below; all text via
`textContent`). It calls the command `get_character_sheet` (answered by the engine thread through
`Request::Sheet`) and refreshes on the `sheet-updated` event emitted when `BuildWatcher` loads a new
build. Commands wait (15 s, condvar) on a `Slot` (module `slot`) because the page can load before `setup` ends. The sheet carries `stale_warning` (newest save failed to load: banner on every tab, status "Out of date") and `grid_slots` (`GRID_SLOTS`, checked against a real build). Capabilities: `main`
gets `core:event:default` + `allow-get-character-sheet` (commands are declared in `build.rs`);
`overlay` gets events only. Closing `main` exits the app. **`overlay`** (hidden) is described next.
Both windows are `create: false` in `tauri.conf.json` and built at the end of the settings part of `setup`: a page
that loads faster would call commands whose state is not managed yet.
**Prices (R1).** The engine thread sends the verdict at once; the price follows from its own thread (`prices.rs`,
one job per key press), so a slow network never delays the verdict. `Message` is structured (`VerdictView`, `Note`,
`PriceLine`): `overlay.js` only lays it out. poe.ninja prices uniques and exchange items; magic and rare items go to
`poe2_assistant::trade` (search built from PoB2's own trade tables, `poe2_trade_item` in `helpers.lua`) when the
option is on. The overlay lets clicks through, so a second press on the same item opens the search in the browser.
`price_commands.rs` serves the **Prices** settings (`ui/main/prices.js`): `trade_search`, and `hover_search`, which is nothing
without the first (`PriceOptions::on_hover`), also for a settings file written by hand.
**Market (ADR-0011, same option as the overlay's search).** `price_check_commands.rs` and `market.js`.
`poe2_assistant::price_check` turns the item PoB2 described (`Request::TradeItem`) into criteria, writes the search with
the same builder as the overlay (`trade::build_query`), and gives each listing its value for each criterion, so
`market-sort.js` sorts again without a request. `PriceRequest::Check` runs on the price thread: one queue, one pause
file for the overlay and the tab. `measure_listing` writes the listing as the game would copy it and compares it like
any item (`Request::Recheck`), one at a time. Unticked mods are kept in the settings by trade category
(`price_skips`); `Shared::as_the_player_prices` leaves them out of the overlay's search. Magic and rare items are
searched among non-uniques, uniques by name.
**Loot filter (ADR-0012).** `poe2_assistant::loot` turns prices and the player's `LootPlan` into rules, placed before
the source: chosen items, looks by price (stacks by total value), hidden ones. `loot_files.rs` lists the filters, reads
the chosen one, keeps the plan in `loot-filter.json` and is the only code that writes in the game's folder, never over a
file without our first line. `loot_commands.rs` keeps the prices 30 minutes, apart from the price thread so that an item
checked in game never waits. Pages: `loot.js`, `loot-look.js` (label sample and look editor).
**Keys (ADR-0014, ADR-0020).** `keys.rs` binds each key to an action and changes it while the app runs; `hotkey.rs` says
which keys are accepted and which one each action has until the player chooses (`usual_hotkey`). The settings keep nothing for
a usual key, and an empty text for a key taken away.

**Prices on the screen (ADR-0015, optional).** `screen.rs` prepares prices (`poe2_assistant::screen_prices`) and pictures
in the background at the first press of its key, then each time the game comes in front. One reading of a tab is one
`Finder::find` (where the open tab shows nothing, two more: half size for the largest tabs, and the
size of the cards of the unique tab), one `ScreenView` shown in the window `prices`.
**Stash mode (ADR-0022).** The same key starts and stops it. `stash_mode.rs` is the loop: a picture of the left part of the
window several times a second, and three jobs beside it (prices, name of the tab, panel of the item), so that none of them
slows the loop. `stash_look.rs` says what one picture shows, `tab_name.rs` and `read_text.rs` read words with Windows'
recogniser, `poe2_lang::read_panel` keeps only the lines the game can write. `stash_watch.rs` (pure) knows which prices
still hold when the tab changes, `tab_layouts.rs` the tabs with a drawing of their own (one file of `data/tabs` each, no code
per tab: a new one is a file, a line in `FILES` and its counts in the test), `stash_tabs.rs` (pure) what a tab seen again changes in the list: only a place seen
empty is emptied. `look.rs` holds what the modes over the game share. `ui/card-place.js` keeps the card away from the game's
own panel. While the mode is on, no window of the app is in a picture of the screen (`screen::leave_out`).
**Price on hover (ADR-0022, an option of its own, off).** `take_panel` reads free prices only. `Eyes::search_price` asks for
a rare item once `hover_search.rs` (pure) says that the mouse rested long enough on it, that it was read to the last line
and that its price is not known. `find_price` then asks PoB2 what to look for and sends `PriceRequest::Hover`, which has the
last word: both options on, not searched already, the mouse still there, and the limits of `TradeClient` shared with the key
and the clicks. `get_stash` says which item is `waiting` for its price.

**Guide (ADR-0013, optional).** `guide_files.rs` finds the log, reads it from where it was left (the last 64 MB the first
time) and keeps `guide.json`; it reads nothing while the guide is off. `guide_commands::follow` is a thread that looks at
the log every second and, more often, whether the game is in front (title and edges of its window), to show the third
window, `guide`, made only when wanted. The game gets the clicks on it, but those on a box to tick: the page gives their
places (`fit_guide_panel`). Pages: `guide.js`, `guide-parts.js` shared with the panel (`ui/guide.html`). They send English; the words of the campaign are in the dictionaries of `poe2-lang` (kind `N`).
**Ask AI (R6, optional).** `ai_commands.rs` gathers the facts (sheet, comparison, tree, upgrades of every slot measured
once per build, last checked item, stash list), then asks the chosen provider from a blocking task, never from the engine
thread. `secrets.rs` keeps keys and the ChatGPT session in `ai-secrets.bin`, encrypted by Windows for the account
(`win::protect`); the page only learns whether a key exists. Pages: `ask.js`, `ai-setting.js`.
**Stash (R3).** `stash.rs` keeps the player's list in `stash.json` (app data folder, atomic write, an unreadable file is
set aside as `stash.json.bad`). When the option `save_items` is on (off by default), `Shared::save` adds the item of each
key press with its verdict, and its price when it arrives, even if the player is already on the next item. The stash mode adds what it
sees and what the mouse goes over, with its tab and its place, and says for each item how it was read (`source`). Without a place, two identical
texts are one item and stacks go by name. Each entry carries the number of the build it was compared with
(`Request::BuildId`): when it differs from the live one, `stash.js` asks `recheck_stash_item` one item at a time, so the
overlay never waits. *Update prices* uses poe.ninja only (`PriceRequest::Reference`); no trade search is ever sent from
the list (ADR-0005), *Find similar items* only opens the player's browser.
`stash.js` draws the tabs of the answer of `get_stash`: an item with a `place` goes in the grid of its tab (`stash-grid.js`),
one without, or in a tab that is gone, under *Place unknown*. The `unknown` places of a tab are drawn as "not read yet".
A tab without a grid (`columns` 0) is drawn from the data alone, no tab is known by name in the page. Places are then
`x, y, w, h`, shares of the panel whose shape is `ratio`; `slots` are its empty frames, each with the `item` that goes there or
null, and an item whose middle is in a slot takes its place; `pages` (`id, name, read`) are the parts the game shows one at a
time, `page` saying which one a place is in. Everything is optional: an item without a place goes in a row under the drawing.
Many `stash-updated` in a row make one reading, and a node is made again only when its item changed. A list without any tab, as
saved before them, is drawn as one list. *Price on hover* (`hover_search`, ADR-0022) is an option of its own beside
`trade_search`: `prices.js` and `stash.js` show its notice before it is turned on, and an item whose price is being searched
is `waiting`.

**Upgrades (R2).** `upgrades.js` asks for one slot at a time (`get_slot_upgrades`, `Request::Upgrades`), so a copied
item never waits for the whole gear (under a second per slot). `poe2_slot_upgrades` in `helpers.lua` drives PoB2's own
`TradeQueryGenerator`: weight and effect of every mod, weighted query. It then builds an *example item* (worn base,
implicits and runes; six affixes at the middle tier and roll, chosen one at a time by PoB2's calculator) and
`poe2_assistant::upgrade` compares it like a copied item; slots are ranked by that gain. `open_upgrade_search` opens the
link in the browser through `win::open_trade_search` (trade site prefix enforced); the app sends nothing.
The *best item* is built the same way with the highest tiers the character can wear and best rolls, then improved by
swapping affixes; each affix of both items shows what it brings (`ExampleItem`).

**Item pictures.** `pictures.rs` keeps them in `pictures/` (app data folder): list of names read again after a week, one
try then a two-minute pause when offline. `pictures.js` draws them on canvases, so the CSP needs no image source. The *Gear* page
places the slots like the game's inventory (`PLACES`).

**Craft.** `poe2_craft` (`craft.lua` in `poe2-pob`) reads an item, tells its affixes, tiers and free places, and
measures with PoB2's calculator what can still come; `poe2_advisor::craft` (`plan_craft`, pure) turns that into ordered
steps; `poe2_assistant::craft` puts it in percent; `craft_commands.rs` and `craft.js` show it with poe.ninja prices of the
materials (`PriceRequest::Materials`). Advice only: nothing is done in the game.

**Other ways** (`poe2_advisor::ways`, pure). `craft.lua` also measures what no orb gives (`CraftExtra`: Bloodmarks, Abyss,
corruption, runes in place of the weakest one). `other_ways` applies the rules of the game's glossary (one desecration
per item, no mark beside a fractured affix, a full side gets nothing while the other is free) and names the materials.

**Workbench.** `poe2_advisor::change` (pure) lists what can go on an item (`choices`, `open_sides`) and the ways to a wished
change with their odds (`plan_change`); `recipe` tells how it was made and how to make one like it. `poe2_assistant::workbench`
writes the text of the changed item, which PoB2 reads like any other; `endgame_item` reads waystones and tablets, which PoB2 does
not know. `workbench_commands.rs` keeps the last measured item, so that a wish needs no new measurement; `workbench.js` shows it.

**Estimated chances** (ADR-0010, off by default). `chances.rs` asks the engine for a `CraftPool` (every tier measured,
`craft_item_with_rolls`), reads the PoE2DB page of that kind of item (`poe2_market::affix_odds`, kept a week in
`affix-estimates/`), and `poe2_assistant::chances` matches both by side, name and level. `poe2_advisor::orb_odds` (pure)
draws every outcome of each orb. PoB2 tags rings, amulets and belts for the Genesis Tree: `orb_can_add` leaves those out.
**The two builds** (ADR-0018). The page `compare` holds two cards, the character and the target, each with one field for
anything (`builds.js`, `build-slot.js`). Commands `set_live_source` and `set_target` read the text with `pasted` (the app, not
the page, does the download; the content of a chosen file is a build or nothing, `read_chosen`), give it to the engine thread, and on success only remember it in `settings.json` (Tauri path
API, atomic write; `BuildSetting` keeps the text a link led to, so a restart does not touch the network) and emit
`sheet-updated` with the number of the change, which the card waits for before it says it is done. If only the writing fails, the build stays for this run and the page shows a warning (`SettingsStore::adopt`).
`Engine` keeps the character (`Live`) and the target (`Target`, read once) apart: either can be there alone, and a build that
fails to load leaves the previous one in place. Without a character PoB2 may be on the target, so every answer about the
character goes through `Engine::on_live`. The character is the last save of PoB2 (`BuildWatcher`), a file read again when it
changes (`GameFileWatcher`, any build file given by its path), or a pasted text. `--build` and `--game-build` win over the
saved choice for one run. With both, `get_comparison` gives gear, gems, numbers and trees, and `get_target_gain` tries one
item of the target on the character: `compare-gear.js` asks one slot at a time, then sorts them in three groups: change first,
little effect, not now (weaker today, or a level the character does not have). The measures of the other pages wait while this page is open (`afterBuilds` in
`main.js`). A target with steps
shows a list (`set_target_step`). A build alone is shown by `build-look.js`. Real-engine tests, in `engine.rs`: every pasted
form in either slot and in both orders, the start with both, the steps, a file that changes then breaks.
The **Passive tree** page (`tree.js`, `tree-view.js`) lists the changes and draws the
tree on a canvas with the pictures of the player's PoB2 folder (`pictures.rs`, `poe2-art`, ADR-0007; dots when there are
none): one path per link state so the thousands of links are four strokes, frames and icons as PoB2 places them
(`NodeArt`, `Backdrop`), rings to allocate / to refund, wheel zoom and drag pan. Hovering a node shows a card next to the cursor (name, kind,
its PoB2 stat lines from `node.sd` via `TreeNode.stats`, state); a click pins it, a click on empty space
releases it. One listener per event on the canvas; the hit test is the closest node. A notable,
keystone or ascendancy node in the lists above centres the view on it, rings it and pins its card.
An unreadable `settings.json` is renamed
`settings.json.bad` and the page shows a banner (`get_settings_warning`). A remembered target that fails at
startup shows its error in its card.
**UI module map** (`ui/main/`, plain ES modules, no bundler; ADR-0021): `index.html` (rail, row of pages, notices,
content), `main.js` (state, engine calls, request-order guards, routing; the only file that calls the `get_*` of the
sheets), `tabs.js` (`SECTIONS`: the seven words of the rail, and the pages of each), `dom.js` (the pieces every page is made of:
buttons, tooltips, gains, forms, the three states), `icons.js` (our own icons, as SVG paths), `notices.js` (what is wrong with the
app itself), `home.js` + `versus.js` (the two characters face to face, the next thing to do), `more.js`, then one file per
page: `builds.js` (+ `build-slot.js`, `build-look.js`, `compare.js`, `compare-gear.js`, `tiles.js`), `items.js`, `skills.js`,
`tree.js` + `tree-view.js`, `upgrades.js`, `craft.js` + `workbench.js`,
`market.js` + `market-sort.js`, `stash.js` + `stash-grid.js` + `search-text.js`, `loot.js` + `loot-look.js`, `guide.js` + `guide-parts.js`, `army.js` +
`army-parts.js`, `ask.js`, `settings.js` (which places `prices.js`, `keys-setting.js`, `setup.js` and the
other `*-setting.js`). `item-picker.js` is shared by *Craft* and *Price check*. Styles: `main.css` is the common ground (colours,
spaces, shared pieces), then one sheet per group of pages; all are loaded at once, so a class has one meaning in the whole
window. **A page is redrawn while the
player types** (each save in PoB2, each slot measured): `dom.js::swap` puts back only what changed and keeps the focus; use it,
not `replaceChildren`, for anything drawn again by itself. `renew` goes further when the controls themselves are new ones:
the keyboard goes back to the one at the same place. Colours are PoB2's
`colorCodes` (`Data/Global.lua`) as CSS variables in `main.css`; no image. Without a target the Tree tab calls
the new command `get_live_tree` (`Request::LiveTree`): the live tree compared with itself, so every allocated
node is `shared` and the drawing code is unchanged. Capability `allow-get-live-tree` on `main`. The commands
`get_live_source` and `get_settings_warning` can run before `setup` has managed their state: every sheet refresh (success or failure)
retries them until they answer; a late answer never overwrites what the user typed.
The tree drawing is kept (zoom, pan, pin) when a re-save leaves the allocated nodes unchanged (`sameTree` in `tree.js`). `single_tree` (`poe2-assistant::tree_diff`) is the pure mapping behind `get_live_tree`. Rejected: a separate "plain tree" payload (a second drawing path for no gain),
keeping Overview/Gear tabs next to the new ones (two UIs to maintain).
P10d: a **live character read from the game's `.build` file** also shows its conversion report under the character on *Home*
(`sheet.conversion_warnings`), and its attribute rule is
a setting (`attribute_choice`: `auto`, `str`, `dex`, `int`, under *Advanced* in Settings, command
`set_attribute_choice`). With `auto` the live character depends on the target: the engine keeps the target's
attribute choices (`target_attributes`) and converts the `.build` file again whenever a target is set, cleared or
read at startup and they changed (a second conversion at startup when a target is remembered). The page never
reads the file: the path goes to the app (`std::path::absolute`, size cap in the parser).
**Overlay** (ADR-0003, ADR-0020). One press of the key that checks an item: `capture` lets go of Shift, sends one Ctrl+C
to the game, waits until the sequence number of the clipboard changes (half a second at most) and reads the text **once**; the
`engine` thread (Lua is not `Send`) measures it with `poe2-assistant`; `overlay.rs` shows the card in a transparent window that
takes neither the focus nor the clicks, and hides it when the player moves on. The page gives its height (`fit_card`);
`place.rs` (pure) says where the card stands and how large it is. Windows over the game are shown by `win::show_over_game`,
never by Tauri's `show`, which asks for the front. `full_screen.rs` warns in the main window when nothing can be shown over the
game. What fails goes to `report.txt` in the data folder (`win::report_to`): every `eprintln!` ends there. `win` is the only
`unsafe` module. The key accepts Ctrl or Shift alone, or a function key, because of that Ctrl+C. Every key is bound only while the game is in front (`keys.rs`), so the other programs keep
theirs. Pages are static HTML, CSS and JS, text goes through `textContent`, the CSP starts at `default-src 'none'`, and each window
has its own capability file with the commands it may call.
**Files the player would miss** (`kept.rs`). Settings, stash list, loot plan, guide and army are each a `KeptFile`: written
beside, then renamed; an unreadable file is kept as `*.bad` and said on screen; one that could not be read at all is never
written over. A file of a newer version keeps what this one understands.
**Setup and updates** (ADR-0017, `setup.rs`). The folder of PoB2 comes from the command line, the settings, the registry entry of
its installer, then its usual place; without it the app starts and Home says what to do. The updater exists only in a copy
built with `POE2_UPDATE_KEY`. A second start brings the first window back (`tauri-plugin-single-instance`).
**Army** (ADR-0016, ADR-0019). `army.rs` keeps the troops and the battle, the last advice, and the portraits to compare
with. `army_overlay.rs` is the mode: a thread that, while it is on and the game in front, takes a small picture around the
mouse (`win::picture_of`), has `poe2-screen` read it and gives the result to `poe2_army::Army`; it also makes the window
`army` over the game (`ui/army.html`). `army.js` and `army-parts.js` are the page, `army-parts.js` shared with the window.
`--demo-item <file>` measures an item without the game (no key,
no clipboard). CI: built by a Windows job, left out of the Linux one.

### `crates/poe2-app/`

Binary `poe2`, thin: arguments, orchestration, display. No business
logic.

### `docs/`

`plans/`: dated execution plans (historical). `adr/`: decisions.
`research/`: dated records of sources (historical, like the plans).

## 5. Cross-cutting concerns

**AI providers** (optional, ADR-0008): called only when the player asks a question.

**Services** — each with its own transport, pauses and cache, none needed to start: poe.ninja (prices, shared builds), pobb.in
(shared builds), the trade site (price search, optional, ADR-0005), PoE2DB (chances, on demand, ADR-0010), RePoE (names and
pictures of items), the AI providers. `Retry-After` and `X-Rate-Limit-*` are obeyed; when a service is silent, the last known
value stays with its age. Only `poe2-market` and `poe2-ai` do HTTP; the updater is the one exception (ADR-0017).

## 6. Constraints and quality goals

Quality goals, in order of priority:
1. Accuracy of stats: we accept embedding a Lua runtime and PoB2's
   code rather than writing our own formulas (ADR-0001).
2. Safety of the player's account: we give up all trade automation
   (ADR-0002).

Imposed constraints (GGG developer documentation, recorded on 2026-12-20):
- public OAuth client only for a desktop app, no embedded secret;
- clipboard read once per manual key press, user informed;
- no commercial use;
- notice of non-affiliation with GGG.

What comes from outside is never trusted:
- a build code, a build or an item is refused when it is too large or written to freeze PoB2 (`poe2-build-io::code`,
  `poe2-assistant::item`), and a command gives up on the engine after 3 minutes;
- a typed or pasted path on a network folder is refused before it is opened (`poe2_assistant::reject_network_path`):
  Windows would send the player's password proof to that machine, and a PoB2 folder is code the app runs;
- answers of websites and AI services have a maximum size and are shown as text, never as HTML.

## 7. Risks and accepted debt

| Area | Nature of the risk / debt | Impact if ignored | Way out |
|---|---|---|---|
| PoB2 bridge | Equality with the PoB2 interface checked on **one** real build (Witch/Infernalist lvl 80 provided by the user): 13 identical stats (life, ES, mana, spirit, attributes, resistances, EHP), test `pob_reference`. Not covered: a build with a damage skill (the reference DPS is 0, minion build), several classes, items with variants | Differences could exist on DPS or other classes | Add 2 reference builds (a direct-damage build, another ascendancy) |
| `poe2-pob` | PoB2 internals without a stable API; a release can break the integration | Wrong stats or crash after an update | Tested version v0.27.0 (`docs/development.md`), `--include-ignored` integration tests to replay at each version upgrade |
| `poe2-pob` (`prelude.lua`) | Module `lua-utf8` replaced by a copy of `string`: exact in ASCII only. `TODO(2026-12-20)` | Non-ASCII item or gem names mishandled (length, slicing) | Compile the real C module `luautf8` before displaying non-ASCII names |
| `poe2-pob` | PoB2's `Inflate`/`Deflate` are stubs that return `""`: PoB2 itself cannot read a build code. Ours are decoded before, by `poe2-build-io` | A part of PoB2 that needs them gets an empty text | Provide `Inflate`/`Deflate` from Rust if one is ever used |
| `poe2-pob` | `combined_dps` is the main skill only (player + minions), like PoB2's own comparisons. `FullDPS` (several skills added up, chosen by the player in PoB2) is not read | A build that relies on several damage skills is judged on one | Read `FullDPS` when the build defines it |
| `poe2-pob` | A build that PoB2 refuses half-way leaves it in an unknown state. The helper goes back to an empty build; if that fails, `PobError::EngineCorrupted` is returned and the app asks to be started again. Invalid XML, a missing root and a passive tree newer than this PoB2 are refused before anything is touched | Engine unusable until the next start | Two such builds are covered (`awkward_builds_real`, `other_build_corrupt_real`); add any other one as a test |
| `poe2-pob` | The process's current directory is changed for the life of the engine (restored when it is destroyed): any other code of the process that uses relative paths is affected | Files read from the wrong place (already happened in `poe2-app`, fixed by making paths absolute) | Always pass absolute paths; consider a child process dedicated to PoB2 if a case appears |
| `poe2-army` | The way a battle goes is a model of ours, never compared with a real result; its unknown constants are named in `battle.rs`. A siege weapon only takes a place. `TODO(2026-12-23)` | A wrong chance, or a placement that is not the best | Write down the result of real battles beside the estimate (`docs/in-game-checks.md`, 13 and 14) |
| Stash mode (ADR-0022) | Measured on public screenshots and on the bench, never in the game. Two items with the same drawing that change places are not told apart; runes that look alike neither. Two tabs with the same name, the same colour and nothing in common in them are told by what they hold. Not measured: HDR, a window shape other than 16:9 and 16:10, a search that lights items up. Tabs with a drawing of their own: currency known from 35 pictures, ritual and maps from one each, nine others from none (their items are where they were seen). `TODO(2026-12-24)` | An item at the wrong place in the list, or left out | `docs/in-game-checks.md`, 2, 3 and 21; measure a tab on the first picture somebody sends |
| `poe2-screen` | Measured on public screenshots only. The cards of the unique tab are read at the size the game gives them first, not at the one the player may choose there. Items darkened by a filter and lists of rewards written in words are not read. `TODO(2026-12-23)` Troops: no public screenshot above 1080p; the names of the ranks, the rank of an enemy and the time a sheet takes to open are not confirmed. `TODO(2026-12-24)` | Items without a price on the screen; a troop not recognised, or with a wrong rank | Try in the real game (`docs/in-game-checks.md`, 2, 13 and 14) |
| `poe2-guide` | The wording of the log comes from public reports, and the messages in other languages from the mod texts of the game: never seen in a real log. The places of the 28 permanent bonuses are written by hand. `TODO(2026-12-23)` | A bonus not ticked by itself, or shown in the wrong area | Check with a real campaign (`docs/in-game-checks.md`, 5 and 12) |
| `poe2-app` (`watch`) | Polling every second. A build is never reloaded if its file stayed locked or partial when read and its date no longer changes (rare case: the write that finishes updates the date). If the most recent build is deleted, the previous one is shown as new (not tested). A non-UTF-8 file is refused on reading (not reproduced) | Stats not refreshed, or old build shown | Acceptable as long as no real case gets in the way; otherwise record `seen` only after a successful load |
| P10d (`.build` import) | Validated on **one** real file (the user's Witch/Infernalist: 90 passives, 12 skill groups, 14 items, every id known to PoB2 0.27.0). Level is PoB2's automatic estimate from the points (55 for that file) and the main skill is PoB2's first group: the file holds neither, so Life/ES/DPS shown depend on those guesses. Gem levels come from the file's text (`Level N`); support gem levels are not in the file (PoB2 default 1). Item text lacks implicit markers and rolls: PoB2 parses mod lines as written. Guide builds in the planner folder carry `level_interval` entries (several versions of a skill by character level): they are all imported, not filtered by level (PoB2's own importer filters them; the parser ignores the field). The skill-group duplicate rule drops a genuine second identical group (never seen). Where the game writes the live file is not verified: PoB2 exports/reads `Documents\My Games\Path of Exile 2\BuildPlanner` | A character that differs from the game in level or main skill; guide builds with several intervals show too many gems | Add a level field in Settings; map `level_interval` like PoB2 does; confirm the live file's folder with the user |
| P10d (dedup) | The duplicate-skill rule is an **assumption drawn from one file**: the game's export repeats the first 9 of 12 groups with nothing to tell the copy apart, so identical groups are counted once. If the game's format actually uses the copy for something (a second weapon set, a swap loadout), that information is lost without notice beyond the report line | A second skill loadout silently ignored | Check with a second real file, ideally one with weapon-set skills |
| P10d (attributes) | The attribute rule is a convention, not the game's data: the class's primary attribute (or the target's choice) stands in for the player's real choices. Totals depend on it (Witch fixture 41/14/145 against PoB2's default 146/14/34), and the report says so | Attributes, requirements and any stat scaling on them differ from the game's | Ask GGG's export for the choice, or let the player set it per node |
| Tooling | `cargo deny` and `cargo llvm-cov` are not installed; no coverage threshold set. `cargo audit` is run by the CI | Licences not checked, coverage not measured | Install `cargo-deny` and `cargo-llvm-cov`, set a threshold |
| Dev machine | Variable `NoDefaultCurrentDirectoryInExePath=1` defined in the assistant's session: breaks the LuaJIT compilation | Build that fails without a clear message | Documented in `docs/development.md` and CLAUDE.md |
| `poe2 mcp` | Tool arguments come from an LLM: `load_build` reads any local `.xml` under 10 MB (free path, network/UNC excluded and refused; symbolic links not resolved); PoB2 error messages (Lua trace, local paths) are returned as they are to the client; `rank_slot` blocks the loop ~13 s (one client, sequential, neither cancellation nor progress); the server accepts `tools/call` before `initialize` | Reading of an XML outside the builds folder; client that times out during a ranking | Restrict to PoB2's builds folders (`canonicalize`); truncate errors; long tools outside the read loop if a client asks for it |
| Builds made on an older passive tree | PoB2 computes them with today's game data: damage, Spirit and resistances differ from what the author saw, and quest rewards (nodes of the tree since 1.0) are missing. The bridge itself is exact: with the PoB2 release of the time it gives the saved numbers (`docs/research/2026-12-22-damage-validation.md`) | Comparing the live character with an old guide misleads | `outdated_tree_alert` warns in the CLI, the MCP server and the sheet; ask for an up-to-date build |
| `poe2-desktop` | The card of an item was tried in the game on 2026-12-20 (one try); prices, keys, guide, army and screen reading never were (`docs/in-game-checks.md`). `tools/overlay-bench` tries them on a window that behaves like the game, which proves what Windows does and not what the game does. The sequence number proves that the clipboard changed, not that the game copied: a clipboard manager that writes at that moment would have its text measured. The setup was never run on a PC without the tools of a developer. A folder is typed or pasted: no dialog to pick it | A key without effect, a card about another text | The list of checks of `docs/in-game-checks.md`, then what the first players report |
| `poe2-pob` / `poe2 bis` | PoB2 only equips by itself into an **empty** slot (bug found on 2026-12-20: zero deltas on a complete build, fixed in `poe2_equip_item`, test `pob_equip_occupied`). The best slot is chosen by trying each one (`best_placement`, test `placement_real` on the real PoB2); the report shows the slot replaced and the gain of the others. The slots of an inactive weapon set and inactive slots are excluded (not checked on a build with weapon set 2 or 3 active); a two-handed weapon or dual wielding are not checked. Tree jewel sockets not handled (explicit error). One-handed weapon: PoB2 may place it in a free Weapon 2 (dual wielding, not checked). Name and base of an item shown without filtering control characters; a NaN from PoB2 gives "equivalent". Uniques with `Variant:`/`Version:` evaluated with PoB2's default variant, price matched by name only. Range values at the median. `best_placement` leaves the engine on the build even on failure; partial `SendInput`: C and Ctrl are released on a best-effort basis. Only one PoB2 test binary per process (one integration test per file) | Advice skewed for these slots; wrong variant price | Check on real builds; choose variant and slot explicitly |
| `poe2-market` (data) | Duplicate currency identifiers: the last one overwrites the others; `ItemOverview::find` returns the first namesake (variants of the same unique not distinguished) | Price of a wrong variant shown | Distinguish by `variant` when a real case appears |
| `poe2-market` | Unversioned poe.ninja API, no SLA ("breaking changes without notice", their doc); the old endpoint `currencyexchange/overview` already answers 404. The client only caches in memory: a new process makes the requests again (`poe2 price`: up to 10). The ETag is only read on a 200. No SQLite and no GGG fallback (planned, not done). User-Agent without contact (poe.ninja asks for one) | Prices unavailable or client blocked for too many requests | Disk cache and a project contact before a public release; GGG currency exchange fallback if poe.ninja closes |
| poe.ninja (distribution) | Their documentation (read 2026-12-22) asks desktop apps to go through a backend of their own instead of calling the API from each player's machine, and asks for a contact in the User-Agent. Fine for one user, not for a public release | Client blocked once the app is shared | Before R5/R7: small caching relay, or ask poe.ninja; project contact (never a personal address) in the User-Agent |
| Trade price search (ADR-0005) | Undocumented endpoint: it can change or close at any time. Prices are asking prices, median of the ten cheapest similar items; one mod may be missing and values are within 20%, so a rare whose value comes from one exact combination is underestimated. Two `count` groups in one search returned no result on 2026-12-22, hence a single group. | A wrong idea of the price of a very good rare | Second press opens the search on the site; refine with R2's weights |
| Languages (ADR-0009) | The localized samples are rebuilt from the game's files, never copied from a running client. Dictionaries are those of patch 1.0.0.5.3. A few wordings are shared by two mods, or two bases by one name: the item class and level decide, and the card says so. Rare error messages stay in English. Translations of the interface had no native reader | A line not read (said on the card), an odd wording | Copy real items in each language; run `tools/languages` at each patch |
| Stash search (`poe2_lang::search`) | Written from players' guides, never tried in the game: quotes, `!`, digit classes and the 250 characters are theirs. A piece is checked against the game's mods, names and labels, not against flavour texts | The game lights up too much, or nothing | Try it in game and fix the rules in one place |
| Upgrades (R2) | Flasks, charms, tree jewels and empty weapon slots are not covered. The example item ignores what PoB2 does not turn into damage or effective hit points (movement speed, item rarity) and a unique's effects PoB2 does not model. The weighted search is refused by the site to visitors who are not signed in (checked 2026-12-22); signed in, it relies on PoB2's own use of it and was not tried. Checked on one build (minion Witch) | Advice incomplete for some builds | Try a direct-damage build; add jewels, flasks and charms |
| Craft | Rules of orbs, essences and omens are written in `poe2_advisor::craft`: a patch can change them. Recombination, flasks and relics are not covered. The anvil is measured as if it kept the affixes, a catalyst at 20% quality: neither was checked in game. Average tries rest on the community estimates. Which side a Forgemark gives is not told by the game. The ordinary Ctrl+C text can fit two readings of prefixes and suffixes (the page says so; Ctrl+Alt+C settles it). The detailed text was tested on reconstructed samples, not on a real copy | Wrong advice, wasted currency | Check on real items in game after each league start |
| Pictures (ADR-0007) | Item pictures come from RePoE, a volunteer site without guarantee; PoB2 can change its texture files at any version | Names or dots instead of pictures | None needed: the app works without |
| Estimated chances (ADR-0010) | Community weights, partly from before 1.0; the page is not an API. Not covered: essences, Erasure omens, desecration. That a dearer orb keeps the top tier of a low kind of affix comes from the wiki, not from a test in game | A chance off by a few points, or no estimate | Compare with PoE2DB after each patch; count real orbs in game |
| Ask AI (R6) | No answer from a real account was received during development: only refusals of a false key. The ChatGPT sign-in is a preview. Claude, OpenAI and Gemini model names are written in `providers.rs` and will age. Measuring every slot takes about 20 s for the first question on a character | An error instead of an answer; a wrong advice followed blindly | Try each provider with a real account; the page says that an AI can be wrong |
| Stash list (R3) | Up to date for the tabs seen with the stash mode since the last change; an item added by a key press alone has no place, and the app does not know when it is sold, moved or modified (a modified item becomes a second entry). Prices of magic and rare items age until the player checks the item again; their date is shown. The whole file is rewritten at each change (limit 2,000 items). Items already worn are recognised by name and base | A stale list misleads | Watch the first players' use; add a last-seen date if the list goes stale |
| Overlay | The text copied by Ctrl+C depends on the game's format, which can change with a patch | Parsing failure: the overlay no longer shows anything useful | Text fixtures per patch, explicit "format not recognised" error |
| Automatic reload | PoB2's builds folder is assumed to be `Documents/Path of Building (PoE2)/Builds`: a redirected Documents folder (OneDrive) is not detected | The character never appears | `--builds-dir`, or read the redirected folder from Windows |

## 8. Architecture decisions (ADR)

Decisions that are costly to reverse are in `docs/adr/`, one decision per file, named `NNNN-imperative-title.md`. No hand-kept index: `ls docs/adr/` is authoritative.

**Filter** — an ADR if the decision has at least two of: wide scope, lasting effect, significant risk, high cost of reversal. Trivial decisions have none.

**Life cycle** — append only: a decision that was taken is never rewritten; it is replaced by a new one (status `replaced by ADR-NNNN`), and the historical why stays intact.

**Format**: see `docs/adr/0001-pob2-does-the-calculations.md` (Status, Date, Context, Options considered, Decision, Consequences).

## 9. Glossary

| Term | Meaning in this project |
|---|---|
| BIS | "Best in slot": best item for a slot, according to a goal (DPS, EHP) and constraints (capped resistances, attributes, spirit). "Budget BIS": best gain/price ratio. |
| PoB2 | Path of Building 2, an open source build planner whose calculation engine we reuse. |
| Spirit | PoE2 resource reserved by auras and companions. |
| Resistance cap | 75% by default for elemental resistances. |

## Maintaining this document

1. Write only what rarely changes: roles, boundaries, invariants. No line-by-line synchronisation with the code — freshness comes from the level of abstraction, not from discipline.
2. A map of the country, not an atlas of the regions: the inner workings of a module belong in the doc comments in the code.
3. Name symbols in full, without hyperlinks to files or lines: links rot, names are found by searching.
4. Any change that moves a boundary, creates a top-level folder or breaks an invariant stated here updates this document **in the same commit**.
5. Full reread twice a year — look for what has become **false**, not what is missing — then update the date at the top.
6. `docs/plans/` and `docs/research/` hold dated documents: historical, never changed afterwards (except the status at the top of the plans). The current truth is here and in `docs/adr/`.

