# Plan — "POE2 Manager" desktop app (Luxthos style)

- Status: **approved on 2026-12-20**: D1 everything in English (ADR-0004; this plan was written
  in French before the decision, translated on 2026-12-23), D2–D5 as recommended; start with P9 then P10,
  DPS marked "unverified" until P8.
- Request: an app which, on opening, shows the character (gear, build, stats) up to date; a
  stash inventory filled by the overlay; prices (poe.ninja) and the best selling price; the
  equipped / stash / market comparison to say what to wear and what to buy; shareable with
  friends; all in English.
- Visual reference: the "My character" page of luxthos.com (dark theme, green accent,
  character sheet, stat tiles, gear grid, skill cards, tabs).
- Starting point: phases 1 to 7 of the plan `2026-12-20-poe2-assistant.md` (PoB2 bridge, BIS,
  MCP, overlay validated in game, choice of the slot).

## 1. What the game's rules allow (and do not allow)

These limits come from GGG and from ADR-0001/0002; the plan is built around them.

| Need | Possible? | How |
|---|---|---|
| Character up to date on opening | Yes, indirectly | GGG no longer accepts new OAuth applications and has no open PoE2 character API: we read the build **that PoB2 imported and saved** (account import in PoB2, already followed by `BuildWatcher`). Complement: each equipped item copied by the overlay updates the sheet. |
| Read all stash tabs at once | **No** | No PoE2 stash API. Third-party tool rule: one action per key press. The overlay records **one item per press** (hover + hotkey). No automatic scan. |
| Price of uniques, currencies, gems, runes… | Yes | poe.ninja economy API (documented public surface), local cache, compliant User-Agent. |
| Price of a **rare** item | Estimate only | No official feed. "Open on trade site" button which opens the trade site in the browser with a prefilled search (the user clicks, no automatic request, ADR-0002). A price can be typed in by hand. |
| Sell / buy automatically | **No** (ADR-0002) | The app prepares: sorted sell list, buy search to open. |
| poe2scout and other price sites | To be checked | Terms of use not found on 2026-12-20: not used until they have been read. |

## 2. Decisions for the user to make

- **D1 — Language.** Interface in English (settled). Question: move **also** the code, the
  comments, the commits and the project docs to English? Recommended: yes for everything that
  is new, and gradual translation of what exists; otherwise the repository mixes two languages.
  The project's `CLAUDE.md` (rule 5) would be changed accordingly.
- **D2 — Form of the app.** Recommended: **a single Windows Tauri application** (main
  window + overlay in the same process, a single PoB2 engine, one installer for
  friends). Rejected: localhost server + browser (two programs to start, a local port to
  secure, no overlay without a second program).
- **D3 — Interface.** Recommended: HTML/CSS/JS **without npm or a framework** (native ES modules),
  like the current overlay: no build chain, nothing to audit on the JavaScript side, readable by
  a successor. Rejected: Svelte/React + Vite (development comfort, but npm dependencies
  and extra tooling for a few screens).
- **D4 — Local storage.** Recommended: SQLite via `rusqlite` (feature `bundled`, very widely
  used crate) for the inventory, the price history and the evaluations. Rejected: JSON files
  (simple, but searching/sorting and concurrent writes by hand).
- **D5 — PoB2 on friends' PCs.** Recommended: at first launch, the app offers to
  **download the published version of PoB2** (GitHub, MIT licence) into its data
  folder, with explicit agreement; or to point to an existing PoB2 folder. Rejected: bundling
  PoB2 in the installer (heavy installer, PoB2 updates tied to the app's).

## 3. Screens (English, Luxthos style)

Tabs at the top, like Luxthos: **Overview · Gear · Skills · Stash · Upgrades · Market ·
Settings**.

1. **Overview** — character card (class, ascendancy, level, main skill, "last updated" =
   date of the PoB2 build read), tiles **Defences** (Life, Energy Shield, Mana, Spirit, Armour,
   Evasion, Movement speed), **Resistances** (coloured border fire/cold/lightning/chaos),
   **Attributes**, **Offence** (DPS with an "unverified" badge as long as §6 is not lifted),
   **Warnings** (existing diagnosis). "Copy PoB code" button.
2. **Gear** — grid like an inventory screen (helmet, weapons, body armour, gloves, boots, amulet,
   rings, belt, flasks, charms); tile = name + base + rarity colour; hover =
   full item text. No item images in v1 (artwork owned by GGG:
   no embedding; later option to be studied).
3. **Skills** — cards per gem group: main gem, level, supports (read from PoB2).
4. **Stash** — inventory captured by the overlay: filter by slot, rarity, stash
   tab (label chosen in the overlay), "upgrade for my build" (gain), "value"
   (price). Actions: delete, mark as sold, open on the trade site.
5. **Upgrades** — three lists: (a) **From your stash**: best stash items per
   slot against the equipped one (`best_placement`); (b) **Buy on market**: unique BIS
   ranked by gain and by price (existing `poe2 bis`), budget filter; (c) **Best value**:
   gain per divine.
6. **Market** — currency rates, league, **Sell list**: stash items ranked by value
   (uniques estimated by poe.ninja, rares at the typed price or "check on trade site").
7. **Settings** — PoB2 folder, followed build, league, hotkeys, priority (damage / defence /
   balanced), prices enabled, future language, about + GGG non-affiliation notice.

**Overlay** (unchanged in spirit): one press = one copy = one read. Two modes:
- `Shift+²` (default) — **Compare**: verdict card (existing) + the item is added to the
  virtual stash;
- a second hotkey — silent **Add to stash** (small confirmation "Added · Tab 3"),
  to fill the inventory quickly, still one item per press.
The current stash tab label is changed in the main window.

## 3b. Amendment 2026-12-20 — live character and followed build (in English, ADR-0004)

Requested by the user after P10: the player has **two characters to look at**:

- **Live character** — the character actually played. Source: the PoB2 build imported from
  the game account and saved by PoB2 (auto-reloaded), refreshed by items captured with the
  overlay. The stash belongs to this character.
- **Target build** — the build being followed (e.g. a Luxthos guide). Source: a PoB2 code,
  a pobb.in link pasted by the user, or a PoB2 build file. Read-only reference.

UI: a **character switcher** in the header (Live · Target) changes what Overview, Gear and
Skills show, and a **mode** selector drives the Upgrades tab:

1. **Follow build** — goal: make the live character match the target.
   - *Gap view*: per slot, live item vs target item side by side; stat deltas (life, ES,
     resistances, attributes, spirit, EHP, DPS-unverified); skill gems and supports the
     target uses that the live character lacks.
   - *Upgrades toward target*: stash items and market uniques ranked by how much they
     **reduce the distance** to the target's stats when equipped on the live character
     (distance = weighted sum of normalised gaps on the target's key stats; the weights and
     stats list are named constants, documented in poe2-advisor — no game formula, PoB2
     still computes every stat). Uniques the target uses are listed first with their
     poe.ninja price ("buy list to match the build").
2. **Live optimisation** — goal: best gear for the live character as it is.
   - Stash vs equipped and market BIS with the existing scoring (`best_placement`,
     Focus damage / defence / balanced), as in P12.

Design consequences: `poe2-assistant` holds two builds (live, target) but **one** PoB2
engine (one per process): the target's stats/sheet are computed once per change and cached;
evaluations reload the live build. New advisor function `distance_to_target(stats, target,
weights)` with unit tests. Settings: choose the target source and the live build file.


**Compare tab** (added 2026-12-20, user request) — the "picture of my live character next to
the picture of the build", with everything that differs, in three sections:

- **Gear** — slot by slot, live item vs target item (name, base, rarity, full text on hover);
  each slot tagged *same unique*, *different item*, *missing in live*, *empty in target*.
- **Skills & supports** — skill groups matched by main skill name: skills the target has that
  live lacks, skills live has that the target does not, and per matched skill the supports to
  add / remove, gem level and quality gaps.
- **Passive tree** — allocated nodes compared: *to allocate* (target only), *to refund* (live
  only), *shared*; keystones and notables listed by name, ascendancy nodes separately, points
  spent and points still needed. Visual: the tree drawn as SVG from PoB2's tree data (node
  positions and connections in `TreeData/<version>`), nodes coloured by those three states,
  zoom and pan. No GGG tree artwork is embedded (copyright): dots and lines only.

Needs from poe2-pob (P10b): the allocated node ids of the active spec with name, type
(normal, notable, keystone, ascendancy, jewel socket) and position, and the tree version.

New phase **P10b — Live and target characters** (before P11): target source (code, pobb.in
link — fetched only when the user pastes it —, file), switcher, cached target sheet, Gap
view. P12 implements both upgrade modes.


## 3c. Amendment 2026-12-20 — Path of Building layout instead of Luxthos (user request)

The user prefers Path of Building 2's interface. The data, commands and engine stay; the
layout and style follow PoB2:

- **Left sidebar, always visible**: character (class, ascendancy, level), main skill selector,
  the stat list grouped like PoB2's sidebar (offence, defences, resistances, attributes,
  spirit/reservation, EHP), and the Live · Target switcher.
- **Top tab bar** like PoB2: **Tree** (passive tree view, with the Compare diff overlay),
  **Skills** (socket groups list on the left, gems of the selected group on the right),
  **Items** (equipment slot list with the equipped item per slot, item text panel; stash
  items listed below as PoB2 lists unequipped items), then the app's own tabs **Compare**,
  **Stash**, **Upgrades**, **Market**, **Settings**.
- PoB2 look: dark grey panels, thin borders, compact rows, PoB2 colour codes for rarity and
  stats (normal white-grey, magic blue, rare yellow, unique orange, positive/negative stat
  changes green/red). Plain CSS, no GGG or PoB2 assets copied (PoB2 is MIT, but its images
  are not needed: text, lines and our own SVG).

New phase **P10c — PoB2-style layout**, right after P10b and before P11, so that Stash,
Upgrades and Market are built once in the final layout.


## 3d. Amendment 2026-12-20 — Better Trading features in the Market tab (user request)

The user wants "PoB and Better Trading in one app, doing much more". Better Trading
(github.com/exile-center/better-trading, MIT) is a browser extension for the official trade
site with: a bookmarks manager for trade searches, an equivalent pricing calculator (poe.ninja)
and highlighting of the searched mods. What the desktop app takes over, within ADR-0002 (no
call to trade-site endpoints, the user always performs the search in the browser):

- **Trade bookmarks** — folders of saved trade searches (title, league, URL, notes), archive,
  reorder, open in the default browser. Stored in poe2-store.
- **Search from an item or a target slot** — build a trade search URL prefilled from an item's
  mods (stash item, live item, target build item) and open it in the browser; one click, no
  request from the app. The URL format must be verified on the trade site before use.
- **Equivalent pricing** — currency converter (exalted ↔ divine ↔ chaos…) from poe.ninja
  rates already used by poe2-market; shown next to every price in the app.
- **Mods highlighting** — needs to run inside the trade-site page (a browser extension). Out of
  scope for the desktop app; a companion extension can be studied later.

Delivered with P13 (Market).


## 3e. Amendment 2026-12-20 — import the game's `.build` file as the live character

The user provided their live character as a `.build` file (JSON exported from the game):
`name`, `ascendancy` (e.g. "Witch1"), `passives` (string node ids such as
"minion_offence41", "AscendancyWitch1Notable7", quest reward flags, each with a weapon set),
`skills` (gem metadata ids such as "Metadata/Items/Gems/SkillGemSkeletalStormMage", level and
quality in free text, support gem ids) and `inventory_slots` (slot id such as "Helm1",
"Flask1" + slot_x, and item text: name, base, mods; no "Rarity:" header).

PoB2 can resolve every part: tree nodes carry a `stringId` (TreeData/<version>/tree.lua),
gems are keyed by their metadata id (Data/Gems.lua). Plan: a converter
`.build` → PoB2 build XML (rarity inferred: unique by name lookup, rare = two name lines,
magic/normal otherwise; quest flags ignored or mapped if PoB2 knows them; unknown ids
reported, never silently dropped), in `poe2-build-io` for the JSON parsing and `poe2-pob`
for the id resolution against PoB2 data. The app watches the folder where the game writes
`.build` files (path chosen in Settings) and reloads the live character on change. This
replaces "import the account in PoB2" as the primary live source.

New phase **P10d — Live character from the game's .build file**, after the translation pass
and before P10c. Test fixture: a copy of the user's file only with their agreement (it holds
their character), otherwise a hand-written minimal `.build`.

## 4. Architecture

One crate per boundary, existing invariants kept.

| Crate | Role | Depends on |
|---|---|---|
| `poe2-model` | + `Item` (raw text, header, slot), `Character` (class, level, skills) | — |
| `poe2-pob` | + `character()` (class, ascendancy, level, main skill), `equipped_items()` (raw text per slot), `skill_groups()` — new Lua functions in `helpers.lua` | model |
| **`poe2-store`** (new) | SQLite: `items` (text, hash, tab, date, status), `evaluations` (build, slot, gain, stats), `prices` (source, value, date); versioned migrations | model, rusqlite |
| `poe2-market` | + persistent price cache (via the caller), "open on trade site" search (URL construction only, no request) | — |
| `poe2-assistant` | + `Session`: one engine, the followed build, the inventory; `upgrades_from_stash`, `market_bis`, `sell_list` | pob, advisor, market, store |
| **`poe2-desktop`** (replaces `poe2-overlay`) | Tauri: `main` window + `overlay` window, Tauri commands (`get_character`, `list_stash`, `upgrades`, `sell_list`…), hotkeys, `win` module unchanged | assistant |
| `poe2-app` | CLI and MCP unchanged (dev tools) | assistant |

The PoB2 engine stays on a dedicated thread (Lua is not `Send`); the interface talks to it by
messages, like the overlay today. Long evaluations (BIS, whole inventory) are
queued and show progress.

## 5. Phases (each one: failing test → code → review → commit)

- **P8 — Prerequisite: validated damage.** Compare `poe2 show` with PoB2's interface on 2 codes
  (ARCHITECTURE.md § 7). As long as this is not done: "unverified" badge on every DPS.
- **P9 — Character data.** *Executed 2026-12-20 (fixture has 12 skill groups, not 13).* Lua `poe2_character`, `poe2_equipped_items`,
  `poe2_skill_groups`; types in `poe2-model`; real tests on the Witch fixture (class
  Witch, Infernalist, level 80, 15 items, 12 groups — like Luxthos).
- **P10 — `poe2-desktop`: shell + Overview/Gear/Skills.** *Executed 2026-12-20.* The main window reads the
  followed build and updates on each PoB2 save; overlay integrated into the same process.
- **P10b — Live and target characters.** See § 3b: target source, switcher, Compare tab
  (gear, skills & supports, passive tree with SVG diff). *Part 1 executed 2026-12-20:
  target source (PoB2 code or pobb.in link, fetched only on Load, remembered in the app data
  folder), Live·Target switcher, cached target sheet, Compare tab with gear, skills & supports
  and stat deltas. Part 2 executed 2026-12-20: `PobEngine::passive_tree`, tree diff in `poe2-assistant`, SVG drawing with zoom and pan in the Compare tab. Review fixes executed 2026-12-20: live build restored (or evaluator poisoned) after a refused target, a failed Load keeps the previous target, pobb.in fetched without redirects, `same_name_different_mods`, `settings.json.bad`, and a node hover card with PoB2 stat lines (pinned on click, centred from the lists). Rejected: a read-all default for `get_capped` (not a cap); making `settings.json` write failure an error (the engine already holds the target, so the page would disagree with it).*
- **P10d — Live character from the game's .build file.** See § 3e. *Executed 2026-12-20.* `.build` JSON parsed in `poe2-build-io`
  (typed, size-capped, exact duplicate skill groups kept once and counted: the real file lists
  its 12 groups plus a copy of the first 9); ids resolved by PoB2's own import code
  (`Modules/BuildExportPoE2.lua`) in `poe2-pob`, which returns the PoB2 XML and a `ConversionReport`;
  `poe2-assistant` loads it as a live source; Settings bar + `--game-build`, live reload by size/mtime,
  report shown as a banner. On the user's file every id is known to PoB2 0.27.0 (quest-reward flags
  included). Rejected: rewriting the id resolution in Rust (PoB2 already does it and gets patched with the
  game; ADR-0001); a file-dialog plugin (a new dependency and capability for a text field's job); watching a
  folder of `.build` files (the user picks one file; a folder would pick the wrong character); guessing a
  character level or main skill (the file has neither: PoB2's automatic level and first group are used and
  named in the report). Fixture: the user agreed to a copy of their file
  (`crates/poe2-build-io/tests/fixtures/live-witch-infernalist.build`).
- **P10c — PoB2-style layout.** See § 3c. *Executed 2026-12-20.* Sidebar (switcher, character, stats grouped like
  PoB2's, notices), tabs Tree / Skills / Items / Compare / Settings and placeholders Stash / Upgrades / Market;
  the tree moved from Compare to its own tab (new command `get_live_tree` for the no-target case); the live
  source and target bars moved into Settings. Plain CSS with PoB2's colour codes, no asset copied. Not done: the
  main skill selector of § 3c (the sheet has no setter; the sidebar shows the main skill), unequipped items under
  Items (arrive with the stash, P11).
- **P11 — `poe2-store` + Stash.** Overlay capture → database; deduplication by hash of the text;
  Stash tab with filters; "Add to stash" mode.
- **P12 — Upgrades.** Evaluation of the inventory against the build (queue, progress),
  lists "From your stash", "Buy on market", "Best value".
- **P13 — Market** (+ § 3d: trade bookmarks, search from item, equivalent pricing). poe.ninja price cache, Sell list, "Open on trade site" (URL).
- **P14 — Sharing with friends.** Tauri installer (NSIS), first launch (D5), complete
  Settings screen, local error logs, non-affiliation notice, user README
  in English. Announced limits: unsigned installer (SmartScreen warning), Windows only.

Recommended order: P8 and P9 first (without them the interface would show wrong or empty
figures), then P10, P11, P12, P13, P14.

## 6. Risks

- Unvalidated DPS (§ P8): the "damage" recommendations could be wrong.
- Evaluating a large inventory is slow (≈ 0.5 s per slot tried): queue + cache of
  evaluations by (item hash, build).
- PoB2 changes format with each game update: PoB2 version shown and tested at
  startup; builds from another version are converted (fixed 2026-12-20).
- Sharing: each friend must import their character into PoB2; to be explained in the app.
- Item artwork: not embedded (GGG rights).

## 7. Out of scope

Automatic reading of the stash, calls to the trade site's endpoints, automatic
buying/selling, OAuth account synchronisation, macOS/Linux for the desktop app.
