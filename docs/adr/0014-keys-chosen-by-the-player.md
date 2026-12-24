# ADR-0014 — Keys chosen by the player, and one written command

- Status: accepted on 2026-12-23, completed by ADR-0020 (every action has a key from the start)
- Date: 2026-12-23

## Context

The overlay had one key, changed only on the command line. Three more features need one: the prices on the screen, the
battle on the screen, the way to the hideout. The game has no key of its own for the hideout: the player types
`/hideout` in the chat.

## Options considered

- **Fixed keys**: refused, each player and each keyboard already uses some of them.
- **Keys chosen in the settings, changed while the app runs**: chosen.
- **A free list of chat commands**, as other tools have: refused. It would make the app a macro tool, and a wrong line
  goes to other players.

## Decision

- Only the item check has a key from the start: Shift and the key left of 1, whatever the keyboard. The others have none
  until the player chooses one: having a key is what turns the feature on.
- The key is named by what is printed on it. A key every program uses (typing, copy, paste, switching windows) is
  refused, as is a key used twice in the app. A key another program took is reported in the settings; the app starts.
- The item check accepts Ctrl or Shift alone, or a function key, because Ctrl+C is sent to the game after it. The other
  keys can combine Ctrl, Shift and Alt.
- The hideout key writes Enter, `/hideout`, Enter, when the game is in front and every key is released. The text is a
  constant of the program. One key press gives one command, on the player's request: nothing is repeated or chained.

## Consequences

- A message being typed when the hideout key is pressed is sent: the settings say so.
- Never tried in the real game yet: see `docs/in-game-checks.md`.
