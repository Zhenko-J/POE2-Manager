# Changelog

What changes for the player, the newest first. The format follows [Keep a Changelog](https://keepachangelog.com), the
versions [Semantic Versioning](https://semver.org).

## 0.2.0 — 2026-12-24

Run its setup over the first version: your settings, your list of items and your army are kept. What is new was not tried in
the real game yet: [what is left to check](docs/in-game-checks.md).

### The app

- **A simpler app.** Seven words in the menu instead of seven sections and a column of numbers. Home puts your character facing
  the build you follow, and says the one thing to do next.
- **Your stash in the app.** Your tabs as in the game, each item at its place with its picture, its stack and its price; the
  total of each tab and of all of them, and a filter that looks everywhere at once. The tabs the game draws in their own way,
  as the one for currency, are drawn that way. It takes the place of *Items I checked*.
- Two thirds of the text is gone. A picture, a number or a word says it; what is still worth knowing is under a "?".
- Your character and the build you want are side by side on one page, *Compare*. Paste anything in either: a Path of Building
  code, a pobb.in or poe.ninja link, or choose a file. No folder to find, no order to follow.
- The target can be opened without a character.
- The comparison says what to change first: each item of the target is tried on your character. The ones that would make you
  weaker today, or that you cannot wear yet, are set apart.
- Each item of the target shows which of its mods you already have, and your resistances before and after.
- A guide with several steps lets you choose the one to compare with.
- When a code or a link cannot be read, one sentence says what to do.
- Pages have shorter names: *Find better*, *Craft*, *Price check*. The campaign, the loot filter, the army
  and the AI are together under *More*.
- Settings show what matters; the rest is under *Advanced*. No key and no account is needed.
- Choose an item on a strip of pictures, always in view.
- Everything can be used with the keyboard, down to a window 900 pixels wide.

### In the game

- **Your stash.** F2 starts it, F2 stops it. The price is written on each item of the open tab, and follows when you change tab.
  Move the mouse over an item: a small card says what similar ones are usually asked for, and the item goes in the list of
  the app, at its place in its tab. Orange dots show what you did not look at yet. A magic or rare item needs one press of the
  key that checks it before it has a price; the app remembers it.
- The tabs with a drawing of their own are kept as they are in the game: the currency and the ritual with all their slots,
  empty ones too; the maps by tier; any other with its items where they were seen.
- *Price on hover*, an option of its own, off until you accept its notice: in the stash mode, resting the mouse one second on a
  magic or rare item searches its price, once per item. Grinding Gear Games has not approved it.
- The price of a magic or rare item is now the middle of what is asked, the absurd offers left out, not the cheapest one.
- *Army* is done in the game: a key starts the mode, the mouse goes over your troops, then over the enemy's, and each one
  is recognised with its number and its rank. The advice comes by itself over the game. The page has no list to fill in
  any more: it shows what was recognised, and corrects a number, a rank, or a troop in excess.
- Every key works from the start: F2 shows the prices, F3 starts the army mode, F5 goes to your hideout, and Shift with the
  key left of 1 still checks an item. Change or remove them in the settings.
- The card of an item stands beside the panel instead of over it, shows the name at once, and leaves when you move on.
  It is shorter, says a resistance once with its change, and is larger on a large screen.
- The same key pressed twice without letting Shift go now opens the search. A slow game no longer loses the copy.
- Prices on the largest stash tabs and on the unique tab too, larger on a large screen. Almost every stack is counted now
  (one in five was not), and fewer orbs are missed. A rare ring no longer gets the price of a plain one,
  what you wear is no longer in the total, and an item worth a Divine Orb stands out.
- The prices come in a league where a whole kind of unique item has nothing for sale: the app gave none at all.
- Prices of the leagues that count in exalted orbs, Standard among them: large ones are said in divine orbs, and the total of the
  stash is right. It was given as many divine orbs as there were exalted ones.
- Nothing is downloaded before you press the key of the prices, and one missing picture no longer stops everything.
- The small panel of the guide lets the clicks go to the game, except on a box to tick.
- The app says what to do when the game hides it (exclusive full screen) or runs as administrator.
- What goes wrong is written in `report.txt`, in the app's data folder.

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
