# ADR-0010 — Estimated affix chances, read from PoE2DB when the player asks

- Status: accepted on 2026-12-23
- Date: 2026-12-23

## Context

The Craft tab said what can come on an item, never how likely it is: the game does not publish
the weights of its affixes, and PoB2 only knows 0 or 1. Players want to know what an orb brings
on average. The community has measured many weights; PoE2DB publishes them, and shares its
content under CC BY-NC-SA 3.0 (non-commercial, same licence).

## Options considered

- **Ship the weights**: works offline, but the licence of the data would weigh on the project,
  whose own licence is not chosen yet, and the file would age with each patch.
- **Copy poe2brain's file**: same data, and GPL-3.0 on top.
- **Assume every affix is equally likely**: free of rights, and wrong (from 100 to 1200).
- **Each player's app reads the page it needs, when asked**: chosen.

## Decision

- Off by default. A button in the Craft tab turns it on and says which site is read.
- One page per kind of item, at most once a week, kept in the app's data folder, with our own
  `User-Agent`. A failure is not retried for two minutes. No weight is in this repository, tests
  included: their values are invented.
- PoB2 gives the gain of every tier; `poe2-advisor` (`orb_odds`) multiplies it by the chance. The
  code holds the rules of the orbs, no damage formula (ADR-0001).
- Honest or silent: no answer when less than 80% of the affixes that can come are measured, or
  when the affixes of the item are not certain. Unmeasured ones count as average, and their
  number is shown. The page says these are community estimates and names PoE2DB.

## Consequences

- No estimate today for swords, axes, claws, flails, traps, wands, staves, shields other than
  bucklers, armours for three attributes, jewels, flasks and charms.
- The page is not an API: if it changes, the tab says so and the rest of the advice still works.
- Assumption, from the wiki and not tested in game: a Greater or Perfect orb never shuts out a
  whole kind of affix; when no tier is high enough, the highest one can still come.
- Gains are added and subtracted one affix at a time: two affixes that multiply each other are
  slightly underestimated.
