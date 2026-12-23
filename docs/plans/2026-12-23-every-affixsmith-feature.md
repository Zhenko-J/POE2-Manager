# Every feature of affixsmith, our own way — 2026-12-23

The user asked for all of them, improved, without its code. Source: its public documentation (version 0.30.3), not its
code. Rules of the game come from the game's own texts. What we add everywhere: gains measured by PoB2 on the
player's character, and 13 languages.

| # | Feature | Ours today | Lot |
|---|---|---|---|
| 1 | Ways to craft: orbs, essences | Craft tab, with gain, chances and price | done |
| 2 | Abyss, Forgemarks, Bloodmarks, runes, fracture, corruption | Craft tab, "Other ways to improve it" | 1, done |
| 3 | Text for the search box of the stash | Stash tab, in the language of the game, filled from the advice for a slot | 2, done |
| 4 | Uniques an unidentified item could be | overlay card, with the effect on the build and the price | 2, done |
| 5 | Change an item on its card, see if and how it can be done | Craft tab, workbench: ways, chance, average cost, then go on from the changed copy | 3, done |
| 6 | How an item was made | workbench, with a recipe to make one like it | 3, done |
| 7 | Verisium Anvil, alloys, liquid emotions, catalysts; jewels, tablets, waystones, relics | Craft tab; waystones and tablets are not measured (PoB2 does not); relics are refused, no source says how they are crafted | 3, done but relics |
| 8 | Cheapest listings next to your item, mods to tick | Market tab, each listing measured on the build; same option, off by default (ADR-0011) | 4, done |
| 9 | Loot filter: colours, sounds, hide by price, on a copy | Loot filter tab: looks by price, chosen items, rules of the player's filter (ADR-0012) | 5, done |
| 10 | Campaign guide from the game's log | Guide tab and panel over the game: next stops, bonuses ticked by themselves, those left behind, in every language (ADR-0013) | 6, done |
| 11 | Prices drawn on a stash tab, an inventory, rewards | a key writes the prices over the open tab and the inventory (ADR-0015) | 7, done |
| 12 | Army of Conquerors: chance to win, places (a prototype there too) | Army page, and a key that reads the mission or the battlefield (ADR-0016) | 8, done |
| 13 | Key for the hideout, keys to choose | Settings, *Keys in the game* (ADR-0014) | 7, done |
| 14 | Setup that updates itself | installer made by a tag on GitHub (ADR-0017); it updates itself once the owner has created the signing key | 9, done but the key |

Lots 7 and 8 read a picture of the screen, once per key press, and lot 6 reads the game's log: each one is an option,
off by default, and gets its own ADR before the code. Both need real screenshots of the game to be tested.

**Last step, done 2026-12-23** (asked the same day): rework how the interface is used, tabs, navigation and the path
of each task. The colours stay. Start with a cold review of screenshots of the real app by the `ergonome-relecteur`
agent, then redesign, then a second review.

What came out of it: a Home page that says what to do first; sections named after what the player wants (*My character*, *Get
stronger*, *Prices and loot*, *Campaign*) in place of thirteen tabs; the app starts without Path of Building 2 and says how to
get it. Then two reviews by agents looked for bugs, on the calculations with the real PoB2 and on the pages: what they found
is fixed, or written in `ARCHITECTURE.md` § 7.
