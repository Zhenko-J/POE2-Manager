# Crafting and best-in-slot tools reviewed — 2026-12-23

Six repositories were read, none was run. Ideas only: no code or data was copied.

| Repository | Licence | Verdict | What we took |
|---|---|---|---|
| affixsmith | MIT; craft data CC BY-NC-SA 3.0 (from PoE2DB) | Take ideas | Reading affixes and tiers, rules of orbs and omens |
| LazyPoe2 | GPL-3.0 | Take ideas | Free places, essences, what each step risks |
| poe2-affix-engine | None stated | Take ideas | One next step at a time, saying what is uncertain |
| poe2-affix-optimizer | None stated | Take ideas | Best item per slot, share of each affix |
| Ponomics | None stated | Reject | Reads the game's memory and automates clicks, both out of scope here |
| poe2_gear_analysis | MIT, dormant | Reject | Needs market data collected in bulk |

## No odds

PoB2 only says whether an affix can come (weights of 0 or 1). Real weights are published by PoE2DB under a
non-commercial, share-alike licence, which an MIT release could not include. The app therefore says how many kinds of
affixes can come and how many help, never a probability.

Since ADR-0010 the player can ask for estimates: the app then reads them from PoE2DB itself, and none is shipped.

## Other game languages

The app reads English item text only. LazyPoe2 shows that other languages can work: translate the copied text to
English with the data files of Exiled Exchange 2 (MIT), then go on as today. Not built.
