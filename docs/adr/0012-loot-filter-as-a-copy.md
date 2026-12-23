# ADR-0012 — Write the loot filter as a copy, our rules in front

- Status: accepted on 2026-12-23
- Date: 2026-12-23

## Context

The game reads loot filters from `Documents/My Games/Path of Exile 2`: text files whose format is
[documented by Grinding Gear Games](https://www.pathofexile.com/item-filter/about). The first rule that fits an item
decides its look. Players mostly use a filter made by someone else, updated often. The Loot filter tab adds looks by
price, items chosen by the player, and changes to single rules.

## Options considered

- **Change the player's file**: one file, but lost at the next update of the filter, and a mistake costs the player theirs.
- **A small file that imports the player's** (`Import`): short, but a single rule of the imported file cannot be changed.
- **A whole copy, our rules first**: chosen.

## Decision

The app only reads the player's filters. It writes one file beside them, `<name> + POE2 Manager.filter`, whose first line
says who made it, and refuses to write over a file without that line. Every byte of the source it was not asked to
change is kept. The choices live in `loot-filter.json`, apart from the copy, so that writing again starts from the
newest version of the source; a changed rule is found by its author's note, otherwise by its conditions.

One unknown base type makes the game refuse a whole filter: a name is written only when the game's own tables
(`poe2-lang`) have it. Values out of the documented limits are never written.

Nothing priced is hidden by default. Uniques and quest items are never hidden by price: an unidentified unique may be a
dear one. Prices come from poe.ninja alone, when the player asks to see or to write; nothing is rewritten in the
background.

## Consequences

- After an update of the source, or when prices move, the player presses *Write my filter* again.
- The player chooses the copy in the game's options once.
- No filter made by someone else is packaged with the app.
- Not verified in the real game yet: see `docs/in-game-checks.md`, points 15 and 16.
