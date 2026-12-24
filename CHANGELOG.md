# Changelog

What changes for the player, the newest first. The format follows [Keep a Changelog](https://keepachangelog.com), the
versions [Semantic Versioning](https://semver.org).

## Unreleased

### The app

- **A simpler app.** Seven words in the menu instead of seven sections and a column of numbers. Home puts your character facing
  the build you follow, and says the one thing to do next.
- **Your stash in the app.** Your tabs as in the game, each item at its place with its picture, its stack and its price; the
  total of each tab and of all of them, and a filter that looks everywhere at once. It takes the place of *Items I checked*.
- Two thirds of the text is gone. A picture, a number or a word says it; what is still worth knowing is under a "?".
- Pages have shorter names: *Find better*, *Craft*, *Price check*. The campaign, the loot filter, the army
  and the AI are together under *More*.
- Settings show what matters; the rest is under *Advanced*. No key and no account is needed.
- Choose an item on a strip of pictures, always in view.
- Everything can be used with the keyboard, down to a window 900 pixels wide.

## 0.1.0 — 2026-12-23

First public version. Almost nothing was tried in the real game yet:
[what is left to check](docs/in-game-checks.md).

### The app

- Reads your character through Path of Building 2 and follows each new save, or the `.build` file of the game.
- Home page: what to do first, the keys to use, what is still missing.
- *My character*: gear, skills and passive tree.
- *What to replace*: slots ranked by what a decent rare would bring, the best rare you can wear, trade search ready to open.
- *Improve an item*: every way to craft it, with its chance and its average cost, and a workbench to try on paper.
- *Follow a build*: what separates you from a PoB2 code, a pobb.in or poe.ninja link, or a `.build` file.
- *Price an item*, *Items I checked* and *Loot filter* (a copy of your filter, with looks by price).
- *Campaign guide* that follows the log of the game, and *Army* for the battles of the Conquerors.
- *Ask AI*, optional, with your own access.
- 13 languages, those of the game.

### In the game

- One key checks the item under the cursor: better or worse for you, by how much, and its price.
- Keys of your choice to show the prices on the stash, read a battle, or go to your hideout.

### Setup and safety

- A setup without administrator rights, which finds Path of Building 2 by itself and can update the app once signed.
- Network folders are refused, a build made to freeze the app is refused, answers from outside have a maximum size.
- Every library is checked for known flaws at each change.
- The code is open, under the MIT licence.
