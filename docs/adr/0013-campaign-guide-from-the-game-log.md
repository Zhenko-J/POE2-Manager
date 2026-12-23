# ADR-0013 — Follow the campaign with the game's own log, once the player agrees

- Status: accepted on 2026-12-23
- Date: 2026-12-23

## Context

The Guide tab shows where the character is in the campaign, what is left to do and which permanent bonuses were missed.
The game writes a text log on the player's computer, `logs/Client.txt`. It says which area is made, in English and with
the area's identifier whatever the language of the game, and which bonuses are received. The same file holds the chat
and the names of characters.

## Options considered

- **The player ticks everything**: nothing to read, but nobody does it for six acts.
- **Read the game's memory or the screen**: refused, outside of what tools may do.
- **Read the log**: used by other tools for years; chosen, with the player's agreement.
- **Steps written by hand, or taken from a fan guide**: ages at each patch, and the guides disagree with each other.
- **The game's own tables** (areas, links between them, quests, rewards): chosen, exact and in every language.

## Decision

The guide is off until the player turns it on, after reading what is read. Then the app reads, and never writes, the log.
It keeps three kinds of lines: an area is made, a connection to the login server, and a system message that names a
permanent bonus or weapon set passive points. Every other line is dropped at once; a chat line is never a system
message. No character name is kept, nothing is sent. `guide.json` holds the areas entered, the bonuses taken and the
place reached in the log; turning the guide off stops the reading, and a button erases what was remembered.

The areas, their order (by level) and the quest steps come from `tools/languages/build_campaign.py`. An area is
optional when no main quest needs it and no main area is behind it. The place of each permanent bonus is the only thing
written by hand: the tables give the bonus, not where it is. The script stops when a bonus is not in the tables or when
their total changes.

As the log names no character without its name, a new campaign starts a new character in the guide; after a login, the
character that has already been in the area entered is chosen. The player can always choose another one.

The panel shown over the game is a second option, off. It takes no focus and sends nothing to the game.

## Consequences

- A bonus is ticked by itself when the message is recognised, by the wording of the game's own tables. Otherwise the
  player ticks it.
- Two characters in the same areas can be mixed up; the player corrects it.
- A patch that changes the campaign needs the two scripts to be run again.
- The log's wording was read in public reports, not in a real game of ours: see `docs/in-game-checks.md`.
