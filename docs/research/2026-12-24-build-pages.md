# Build pages: what a player can copy, and how they show a build

Checked 2026-12-24 as a signed-out visitor, a few pages per site, in an ordinary browser window. Nothing was
downloaded. Completes [2026-12-22-build-links.md](2026-12-22-build-links.md).

## What a player can copy

"Code" means a PoB2 code: URL-safe base64 text that starts with `eNrt`, 9,000 to 19,000 characters on the pages seen.

| Page | Button, and where | What it gives |
|---|---|---|
| Maxroll, build guide (2 seen) | **Download Build File**, section "Build File Export" near the end, marked beta | A file for the game's Build Planner. **No code, no PoB link** |
| Maxroll, planner page of a guide (1 seen) | **In-game Build Planner** > **Export a build file**, in the bar under the title | The same kind of file. **No code** |
| Maxroll, blank planner | **Import / Export** lists imports only (PoE2 account, Path of Building); **In-game Build Planner** imports and exports a build file | No code |
| Maxroll, `/poe2/pob/<id>` | **Copy**, under the box "PoB Link", right-hand column | **The code**, not a link, despite the title (18,920 characters) |
| | **Open in PoB**, **Export Build File (GGG)**, **Open in Planner** | Not clicked |
| Mobalytics, build guide (2 seen) | **Copy Code**, card "Path of Building Code", right-hand column | **The code** (11,344 and 9,228 characters) |
| | **Download Build File**, card "Build Planner Export", just above | A file with every variant, says the page |
| poe.ninja, character page | Clipboard icon beside "Import code for Path of Building", top right | **The code** (12,312 characters) |
| | **Build Planner** (file); **Copy** on each item, on hover | A file; that item as PoB text, says its label |
| poe.ninja, `/poe2/pob/<id>` | Same field and icon; a second field holds the page's link | **The code** (13,028 characters), or the link |
| pobb.in | **Copy**, under the code box, top right | **The code** (9,128 characters) |
| | **Open** (`pob2://` link), **Web** (another site) | Opens the build elsewhere |

All these buttons are shown without signing in, and the Copy buttons clicked did not ask for an account. The file
buttons were not clicked.

### What this changes for the app

- Telling the player to "copy the PoB2 code" on Maxroll only works on a `/poe2/pob/<id>` page. For a guide or planner
  link, the message should say to use **Download Build File** and give us that file.
- Mobalytics now shows a code on the page: the simplest advice there is **Copy Code**, then paste.
- One code can hold several steps. The Maxroll PoB page seen had tabs for levelling, each act and later. The target
  needs a step selector, or the app may compare with the wrong set.

## How they show a build

| | At a glance | On hover or click |
|---|---|---|
| Maxroll guide and planner | Gear laid out as in the game, pictures only, border in the rarity colour | Full item, then its numbered stat priority; a Trade button |
| Maxroll "Stat Priority" tab (its best-in-slot list) | One card per slot: picture, slot, item name, 1 to 6 numbered stats without values. Required and optional differ by colour. **Compact** switch | Definitions of game words |
| Maxroll PoB page | Three stat blocks (damage, defence, misc), then skills, gear and code | Full item |
| Mobalytics guide | Same gear layout, with a priority number on every slot; the same order repeated as a strip | Item with value ranges and affix tiers |
| poe.ninja character | Gear on the left, stats on the right in named groups; an empty slot stays visible | Item with a bar showing how good each roll is; Trade and Copy |

Order of information: name, class and level; then steps; then gear, skills, passive tree, ascendancy; long text last.

Steps: a row of buttons with a count. One Maxroll guide adds the starting level to each name. On the planner page,
choosing a step in one section changed the others too. Long step names are cut off on Mobalytics, which hides the later
steps behind arrows.

No page seen compares two builds: that part has no model to follow here.

## Principles worth reusing

1. Keep the game's own gear layout. Players find a slot by its place, without reading.
2. Show picture, slot and name first; keep the full item for hover.
3. Number what matters. A small 1, 2, 3 on the slots says what to change first.
4. For each slot, list a few stats in order, not the whole item.
5. Keep empty slots visible: a gap is information.
6. One step selector for the whole screen, with levels in the names, and no hidden steps.
7. Use colour for one meaning at a time (rarity on the border), and always with a word or a number.
8. Put class, level and main stats above the gear, so a wrong paste is seen at once.
9. One field that takes a code, with a file button beside it, as on Maxroll's import window.

## Not verified

- **The exported files**: none was downloaded, so their extension, content and fit with our reader are unknown.
- **The clipboard on Mobalytics, poe.ninja and pobb.in**: the code was seen in the field beside the button. On
  Mobalytics and poe.ninja the test browser's clipboard did not change after a click; on pobb.in the button was not
  clicked. Only Maxroll's Copy was confirmed in the clipboard.
- **Every guide**: two per site were opened. An author may be able to leave the code out.
- **Signed-in pages**: a Maxroll account may offer more exports.
- **Maxroll and Mobalytics terms**: not read. The rule stays: the app never requests their pages.
