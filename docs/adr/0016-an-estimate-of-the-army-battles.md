# ADR-0016 — An estimate of the battles of Conquerors, by a model of our own

- Status: accepted on 2026-12-23; how troops are read is replaced by ADR-0019
- Date: 2026-12-23

## Context

In the campaign the player hires troops and sends them to battles. The game shows a power for each side and says nothing
of how a battle is decided. Players want to know whether they win, how to place the troops and whom to kill first.
ADR-0001 leaves every formula of the game to PoB2, but PoB2 knows nothing of these battles, and no other source
publishes their rules.

## Options considered

- **Compare the two powers**: refused as the only answer. It ignores the traits, which is what a placement is about.
- **Take another tool's model**: refused, we do not copy code, and nothing says it is right.
- **A model of ours over the game's own tables**: chosen, shown as an estimate.

## Decision

- `poe2-army` holds the facts: 77 troops (power, life, damage, reach, traits, resistances), 45 traits, 22 battles with
  their enemies and places. They come from the game's tables through `tools/army`, not from a site.
- It plays each battle a few hundred times with random draws and tries placements. What the tables do not say is a named
  constant with its reason in `battle.rs`. One of them, the advantage of striking from afar, is set so that two sides
  of the same power are even, since the game's own power is the only measure it publishes.
- The answer is in words, with a chance rounded to 5 % and never 0 or 100. The page says what is not in it: the
  player's own fighting. This is the one exception to ADR-0001, and it stays inside this crate.
- A key, off until chosen (ADR-0014), reads the cards of a mission or of the battlefield from one picture of the game,
  under the rules of ADR-0015: the mission gives the enemies and their places, the battlefield the player's troops.
- The portraits needed to recognise the cards are not in the export the other pictures come from. They are downloaded
  once from `cdn.poe2db.tw`, on the player's computer, under ADR-0007: never committed nor packaged.

## Consequences

- Never compared with the result of a real battle. The order of two placements is more reliable than the chance itself.
- Reading was measured on two public screenshots: 10 cards and 10 numbers right, and nothing found on 23 screenshots
  without cards. Ranks (veteran, elite) and siege weapons are not read: the player sets the ranks on the page.
- A patch that changes the troops needs `tools/army` to run again.
