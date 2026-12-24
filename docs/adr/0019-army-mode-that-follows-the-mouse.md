# ADR-0019 — The army mode follows the mouse

- Status: accepted on 2026-12-24
- Date: 2026-12-24
- Replaces "one press, one picture" (ADR-0015, ADR-0016) for the army only

## Context

The first version read a battle from one picture per key press, and the rest was typed: the ranks, the troops in reserve,
what was misread, from lists of 77 names. Nobody fills in an army while playing. The player asked for one gesture: start
a mode, move the mouse over the troops as over an inventory, see them recorded, then read the advice.

## Options considered

- **One picture per press, read better**: refused. A page never shows everything: the reserve scrolls, the battlefield
  only names the troops under the mouse, and a press per page is the chore to remove.
- **Copying the text of each troop (Ctrl+C)**: refused. The game was not seen to copy a troop, and it would send a key.
- **Pictures of the whole window all the time**: refused, for the load, and more than what is needed.
- **Pictures of what is around the mouse, while a mode is on**: chosen.

## Decision

**What is looked at**

- A key starts the mode and stops it. Nothing is looked at outside it. It also stops by itself after ten minutes
  without a troop, and looks at nothing while another program is in front. A panel over the game shows that it is on, and
  the key that stops it.
- While it is on, about nine pictures a second of what surrounds the mouse: 0.74 by 0.58 of the window's height, enough
  for the card and for the sheet the game opens beside it, plus the bar that tells the battlefield and, when the same
  troop is found at a second place, the first one: the player can have it in two groups. They stay in memory, are dropped
  once read, never written nor sent. The same picture is not read twice.
- The app only looks. No key, no click, no move of the mouse is sent to the game. Its memory and its network are not read.

**What is recognised**

- Portraits and digits, so nothing depends on the language of the game. A troop is its portrait; its rank, the chevrons
  over the corner; its number, the digits of the card, then those of the sheet, larger and surer.
- One card of the enemy under the mouse is enough: the others of its page are read with it, so that no advice is given
  about half of an army. The whole page is looked at three times, then once from each card while a number is unclear.
  The map of the battlefield names them one by one: until a page or the tables show them all, the chance has no colour
  and the app asks for the others.
- The enemy's cards have a red line around them, the player's a bronze one. Between the two the app does not choose, and
  leaves the card out. The bar at the bottom of the window is always the player's.
- On the battlefield the troops stand on the map: the sheet says which they are, the place of the mouse says whose.

**What is kept (`poe2_army::Army`)**

- A troop counts once it was at the same place in two pictures in a row. Its number then changes only under the mouse, and
  only when the same new one is read two or three times in a row; ten times, against the number of a sheet or of the
  player. A card beside the mouse can be half under a sheet: it adds what is not known and changes nothing. An unclear
  number changes nothing. A sheet counts once it said the same in three pictures: it may be the one of the card before.
- The player's troops stay from one battle to the next. When most of them were seen again, the others are marked as
  missing and no longer count; they come back when they are seen.
- The enemy is forgotten when the mode starts, or when a card under the mouse that does not go with the others is seen
  twice in a row, or when the page of a mission comes after a battlefield: it is another battle. A number that changes
  is not another battle: the other enemies stay. A battle of the campaign is recognised once half of it was read, and
  the game's tables complete it.
- The page of the app corrects a number or a rank, which then holds against the same misreading, and takes a troop out.
  It has no list to choose from. One button takes all the player's troops out: another character, another league.

## Consequences

- Measured on 23 public screenshots, 720p to 1080p, seven languages: of the 198 cards that can be seen whole, 194 are
  found, all with the right troop, side and rank. With the mouse at three places of each card, and the screenshots at
  three sizes, 80 to 84 % of the numbers are right, those of one card are wrong, and the others are not read. The
  numbers that fail are those of small cards in blurred videos; the sheet corrects them where it opens.
- Measured with a window that shows these screenshots while the mouse moves over them, at 1920x1080, 1600x900 (with
  its title bar) and 1280x720: a troop is recorded and framed a quarter of a second after the mouse is on it, about
  half a core is used while the mouse moves, at most 5 % of one when it rests, and the window receives neither a key
  nor a click.
- The portraits (78 cards, 78 sheets, two marks, about 3 MB) are downloaded at the first press, under ADR-0007.
- Not confirmed: which rank one and two chevrons are called, whether an enemy's card can have a rank, how long a sheet
  takes to open, how the page looks above 1080p, with a gamepad or on an HDR screen. See `docs/in-game-checks.md`.
- What the panel covers cannot be read: it steps to the other side when the mouse comes near.
- A patch that changes the size of the cards, the portraits or the line around them needs new measures.
