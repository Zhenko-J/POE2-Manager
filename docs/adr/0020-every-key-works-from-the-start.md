# ADR-0020 — Every key works from the start, and what is shown over the game never gets in its way

- Status: accepted on 2026-12-24
- Date: 2026-12-24
- Completes ADR-0003 (one copy, one reading), ADR-0014 (keys) and ADR-0015 (prices from a picture)

## Context

Prices, battles and the way to the hideout had no key until the player found the settings: most would never know they
exist. Tried on a window that behaves like the game (`tools/overlay-bench`), the rest had defects too: a card over the
item it was about, a second press that did nothing while Shift stayed held, a copy missed when the game was slow, a
guide panel that took the clicks of the fight, a message about full screen shown where nobody can see it.

## Options considered

**Keys from the start**

- **None but the item's (ADR-0014)**: refused. A feature nobody finds does not exist, and choosing three keys is work.
- **One key, the one left of 1, with Shift, Ctrl or Alt**: refused. The game uses that key, Ctrl holds its second bar of
  skills, Alt its labels, and Ctrl with that key opens the overlay of Discord.
- **Function keys the game and the usual tools leave free**: chosen. Three configuration files published by players bind
  only F1 and F8; F4 and F9 leave the group or the game in other tools, F10 and F12 belong to recorders and Steam.

**Waiting for the copy**

- **A fixed delay (ADR-0003)**: refused. 150 ms is long for a fast game and too short during a stutter.
- **Reading the clipboard until something changes**: refused, one key press is one reading.
- **Looking at Windows' count of copies, which says nothing of what they hold**: chosen.

**Clicks on the guide panel**

- **All of them**: refused, the panel stands where the player walks and aims.
- **None**: refused, a bonus could only be ticked in the main window.
- **Only those on a box to tick**: chosen.

## Decision

- F2 shows the prices, F3 reads the battle, F5 goes to the hideout as in other tools of the community. Shift and the key
  left of 1 still checks an item: it was tried in the game. F6 does it where that key has no name Windows shares, or
  where Shift with it writes the quotation mark the game's searches need (Brazilian keyboard).
- Each key can be changed, taken away, or put back. A key the player chose goes before one the app gives.
- While a card or prices are being made, another press does nothing.
- Having a key no longer means using the feature: prices and pictures are downloaded at the first press, not at the
  start. Afterwards they are prepared when the game comes in front, so that the next press answers at once.
- After Ctrl+C, the app looks every 25 ms, for half a second at most, at the number Windows raises at each copy, then
  reads the clipboard once. Shift is released for the copy and never pressed again by the app: Windows could not tell
  that press from the player's, and Shift would stay down. While the card is shown, the same key without Shift is the
  app's too: pressed twice without letting Shift go, it works twice, and held down it does not reach the game.
- The card stands beside the panel the item is in, never over the cursor, and shows the item's name at once. It leaves
  at the next click, step or Escape, or after 12 s. Pressing again before its answer does nothing.
- Windows over the game are shown without asking for the front, let the clicks through, and grow with the game: on a
  4K screen at 100 % they are as easy to read as on a 1080p one.
- The number of a stack is judged by its ink too: the art under it can have the shape of a digit, but it is neither as
  white as the digits nor as well apart from what is around it. A 1 has to be clear, for the art is full of upright
  strokes, and a unique is always one item. Items are placed to a part of a pixel, and a drawing of
  the game no longer hides the item beside it.
- The largest tabs (24 columns) draw items at half their size and their numbers at three quarters. An orb there gives the
  span of its versions: II and III are too small to be told. In the unique tab, items on cards are read too.
- Words are few: a resistance is said once, as it would be and by how much it changes (`Fire Resistance: 61% (-14%)`),
  a price with the number of similar items for sale. An item worth a Divine Orb is filled with gold, the others are not.
- An item with the picture of a plain base has no price: a rare one looks the same and is not worth the same.
- Where nothing can be shown over the game (exclusive full screen), the main window says so and its button blinks. When
  the game runs as administrator, Windows drops the keys the app sends: the card says to start the app the same way.
- What goes wrong is written in `report.txt`, in the app's data folder: no item text, no key pressed.

## Consequences

- A player who already used F5 or one of these keys in the game loses it while the game is in front, until they change it
  here. A key another program holds is said once over the game.
- `is_moving_on` asks Windows about ten keys and the mouse buttons, only while something is shown. No keyboard hook.
- The player may not see the prices leave when they change tab with the mouse wheel: they stay up to 20 s.
- The rights of the game's process are asked (one call, no reading of its memory).
- On 14 public screenshots, 385 of 386 stacks are read right and none wrong (309 before, 7 not seen); on a large tab, 51 of
  51 (16 before, 25 wrong). One picture takes 0.4 s at 1080p and about 1 s at 4K, on half of the processor.
- The bench proves what Windows does, not what the game does: see `docs/in-game-checks.md`.
