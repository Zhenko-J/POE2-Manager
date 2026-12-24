# Changelog

What changes for the player, the newest first. The format follows [Keep a Changelog](https://keepachangelog.com), the
versions [Semantic Versioning](https://semver.org).

## Unreleased

- Your character and the build you want are side by side on one page. Paste anything in either: a Path of Building code, a
  pobb.in or poe.ninja link, or choose a file. No folder to find, no order to follow.
- The target can be opened without a character.
- The comparison says what to change first: each item of the target is tried on your character. The ones that would make you
  weaker today, or that you cannot wear yet, are set apart.
- Each item of the target shows which of its mods you already have, and your resistances before and after.
- A guide with several steps lets you choose the one to compare with.
- When a code or a link cannot be read, one sentence says what to do.
- *Army* is done in the game: a key starts the mode, the mouse goes over your troops, then over the enemy's, and each one
  is recognised with its number and its rank. The advice comes by itself over the game. The page has no list to fill in
  any more: it shows what was recognised, and corrects a number, a rank, or a troop in excess.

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
