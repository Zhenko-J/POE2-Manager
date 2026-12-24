# Overlay bench

Tries what POE2 Manager draws over the game, without the game. `fake_game.py` shows a window with the
title of the game; `bench.py` starts the real app in front of it, uses the keyboard and the mouse as a
player does, reads the pages of the app, and writes what happened.

Python 3.13, `pip install pillow numpy`, Windows. Build the app with an identifier of its own, so that
the settings of the installed one are never opened:

    $env:TAURI_CONFIG = '{"identifier":"dev.poe2manager.overlaycheck"}'
    $env:POE2_BENCH_TITLE = 'Overlay bench'    # with --game-title 'Overlay bench'
    cargo build --release -p poe2-desktop
    python bench.py --list
    python bench.py --app <poe2-desktop.exe> --out <folder outside the repository> [--case card prices/labels]

`POE2_BENCH_TITLE` is optional: that build looks for a game with this title instead of the real one, and writes the
pages it would open in the browser in its report.

`<out>` receives `results.jsonl` (one line per case), `results.md` and one picture per case. Useful too:
`--pob-src` (unidentified uniques), `--pictures <folder>` (screenshots of yours), `--lock <file>`.

`--stash <file>` runs the cases of the stash mode: a file `stash.json` beside screenshots of yours, 16:9 or 16:10, not larger than
the screen. A click at `next` shows the next tab, and the mouse on `rect` shows the picture where the item is lit
with its `panel`. Rectangles are left, top, width, height. `text` is what the game copies.

    {"next": [0, 0, 650, 122],
     "tabs": [{"name": "Gear", "columns": 12, "picture": "gear.png",
               "hovered": [{"rect": [172, 547, 105, 211], "picture": "gear-bow.png",
                            "place": {"column": 3, "row": 8, "width": 2, "height": 4},
                            "panel": [23, 131, 404, 416], "title": "Mind Breeze", "base": "Warden Bow", "mods": ["+72 to Accuracy Rating"], "text": "..."}]},
              {"name": "C", "columns": 0, "picture": "currency.png", "hovered": []},
              {"name": null, "columns": 0, "picture": "closed.png", "hovered": []}]}

`columns` is 0 for a tab without a grid, `name` is null for a picture without a stash, `place` is null outside the grid.
In a tab without a grid that the app knows, `slots` is how many places it has (`pages`, how many parts), and `column` is the
number of one of them in its file of `crates/poe2-desktop/data/tabs`; without `slots`, it is a tab the app does not know.
`absent` names the items the game only draws in an empty slot. The case `stash/own-drawing` needs such a tab.
While this mode is on, the windows of the app are on no picture of the screen: the pictures of these cases are put together
from the game and from what the page draws.

It takes the PC once nobody has touched it for 45 seconds (`--min-idle`), waits five minutes for that
(`--patience`), and stops at the first key, click or move of a person. Clipboard, cursor and front window are put back after each case. It waits
while another copy of the app runs, and never stops it; with a title of its own it has no need to.

The app is started again for the groups of cases that need it: without a character, without a network, at the very
first press. One case takes the whole screen for itself, as a game in exclusive full screen does, for a few seconds.

To add a case: a function under `@case` in `cases.py`; what it can do is in `stage.py`.

It never touches the game, its files or its memory, and sends nothing itself; the app it starts reads
poe.ninja and downloads pictures of items, as always. Never commit those nor the results (ADR-0007).
