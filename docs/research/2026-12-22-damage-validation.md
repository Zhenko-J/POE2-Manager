# Damage validation of the PoB2 bridge (plan P8)

_Measured on 2026-12-22. Historical document._

Question: `poe2 show` gave other damage numbers than those saved by PoB2's interface in two public
builds. Defect of our bridge, or newer game data?

Method: run the same bridge with the PoB2 releases of the time the builds were made (2025).
Releases up to v0.15.0 need one more line at the end of their `HeadlessWrapper.lua`:
`__mainObject__ = mainObject`.

| Build | Saved by the interface | Bridge, matching release | Bridge, v0.27.0 |
|---|---|---|---|
| pobb.in/djU9v4DTRxOE | DPS 126 043, EHP 20 619, Spirit 150 | **v0.11.0: 126 043, 20 619, 150** | 47 538, 20 720, 38 |
| pobb.in/6cGBnHcqEhAZ | DPS 94 823, EHP 16 763, Spirit 100 | **v0.10.0: 94 823, 16 763, 100** | 161 428, 15 327, 0 |

Conclusion: the bridge is exact. The gaps come from the game's changes between tree 0.3 and 1.0.
Permanent quest rewards are nodes of the 1.0 tree, which older builds do not have; this fits the
missing Spirit and resistances, but was not isolated.

Second finding: the Witch fixture is a minion build and showed 0 DPS. PoB2 saves 4 194.89 under
`<MinionStat stat="CombinedDPS">`. The bridge now adds the minions' damage to the player's, as
PoB2 does in `CalcsTab.lua`; `pob_reference` checks it.

Not covered: `FullDPS`, attack builds, classes other than Witch and Sorceress.
