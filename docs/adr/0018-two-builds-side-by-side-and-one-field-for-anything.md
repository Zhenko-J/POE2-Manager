# ADR-0018 — Two builds side by side, and one field that takes anything

- Status: accepted on 2026-12-24
- Date: 2026-12-24

## Context

The app exists to compare the player's character with the build they want to reach. In version 0.1.0 the two came from two
places: a path or a folder in Settings, a code in a page. The target could not be read before a character was loaded, and
errors spoke of folders, engines and JSON. The first player to try it did not find where to put the target.

## Options considered

- **An assistant in steps** (character, then target): refused. It forces an order, and must be gone through again to change
  one of the two.
- **One button per source** (code, link, file, folder): refused. The player must know what they copied.
- **Two cards side by side, each with one field that recognises what is pasted**: chosen.
- **Reading Maxroll and Mobalytics pages**: refused, both forbid it. The app says which button of the site to press
  (`docs/research/2026-12-24-build-pages.md`).

## Decision

- One page, `compare`, holds the card of the character and the card of the target. Each works without the other: a build
  alone is shown with its numbers, gear, gems and tree; the comparison appears as soon as there are two.
- `poe2_assistant::pasted` alone decides what a text is: a build code (also inside a message, or cut in lines), a link of
  pobb.in or poe.ninja, PoB2's XML, the content of a `.build` file, or a path. Both cards and every command go through it.
- **A paste in one of these two fields is the player asking for it**: the build loads at once, and a link is downloaded
  without another click. This replaces the rule "only when the player clicks Load". Nothing is
  downloaded again: not at startup, not on a timer.
- A refusal is one sentence that says what to do (`Refusal`). The details go to the log.
- What the player pasted is kept in `settings.json` with the build it led to. A file given by its path is the exception for
  the character: it is read again each time it changes, because it is how the game and PoB2 save.
- The order of what to change comes from PoB2: each item of the target is tried on the character. An item that would make
  the character weaker today, or that needs a higher level, is set apart, not numbered. No order is shown before every item
  is measured.

## Consequences

- PoB2 holds one build at a time in the process. Without a character it stays on the target; with one it goes back to the
  character after each reading. `Engine::on_live` is the only way to the engine for an answer about the character.
- Trying each item takes about half a second: the page shows the comparison first and the order a few seconds later. The
  measures of the other pages wait while this page is open.
- A file chosen with the button is read once: a page only gets its content and its name, not its place.
- Maxroll guides only give a file. The player has to download it and choose it here.
