# ADR-0015 — Prices on the screen from one picture of the game

- Status: accepted on 2026-12-23, completed by ADR-0019 (the army mode takes pictures while it is on) and ADR-0020 (ready
  from the first press, large and unique tabs)
- Date: 2026-12-23

## Context

The stash list is filled one item per key press. Players want what a tab is worth at a glance. Grinding Gear Games
offers no stash API for PoE 2, and reading the game's memory or files is out of the question.

## Options considered

- **The game's memory or network**: refused, forbidden by the terms of use.
- **Copying each item in turn with the keyboard and mouse**: refused, this is automation.
- **A picture of what the player sees, on a key press**: chosen. ADR-0013 left the screen aside for the campaign guide,
  where the log says more and better; here nothing else exists.
- **Text recognition of Windows**: not needed, items are pictures and the only text is a number.
- **A trained model**: refused, heavy, and it would have to be trained on the game's pictures.

## Decision

- Off until the player chooses a key (ADR-0014). One press: one picture of the game's window, read in memory in about
  0.2 s, then dropped. It is never written, nor sent. The app acts on nothing: it writes prices over the game in a
  window clicks go through.
- `poe2-screen` compares the picture with those of the priced items, at three sizes, and reads the number of the stack
  and the strokes (II, III) of the better orbs. It knows neither disk nor network. The size of an item depends only on
  the height of the window.
- The pictures come from the same place as the others (ADR-0007): downloaded once on the player's computer, never
  committed. The shapes of the ten digits, measured on public screenshots, are in `data/digits.txt`: they are the
  outline of a font, not a picture of the game.
- A wrong number is worse than none. A number with an unclear digit gives the price of one, marked `×?`. Names nothing
  tells apart give a span. A unique's price has `~`, for its rolls are not seen, and so has a total it is in. A total with
  something uncounted has `≥`. What the character wears has a price but is not in the total: it is not for sale.
- The prices leave at the next click, at Escape, when the game is no longer in front, or after 20 s.

## Consequences

- Measured on public screenshots, 1080p to 4K. About 440 items are kept; looked over side by side, a handful are
  drawings of the game's panels taken for a unique, no currency for another. ADR-0020 gives the numbers of today.
- Not seen: rare and magic items, items darkened by a filter, texts of a list of rewards.
- A patch that changes the size of the cases or the font needs new measures. Screenshots of other players are never
  committed.
- Exclusive full screen gives a black picture: the app says to choose Windowed Fullscreen.
