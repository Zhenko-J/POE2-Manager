# POE2 Manager

[![CI](https://github.com/Zhenko-J/POE2-Manager/actions/workflows/ci.yml/badge.svg)](https://github.com/Zhenko-J/POE2-Manager/actions/workflows/ci.yml)

**Know what to improve on your Path of Exile 2 character, what it costs, and whether the item you just found is better.**

A Windows companion for players of every level. It reads your character through
[Path of Building 2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) and answers in plain words. It never
buys, sells, whispers or moves anything for you.

![Home: a level 80 Witch facing the build it follows, and the first item to replace](docs/images/home.png)

## What it does

- **What to replace first.** Your slots ranked by what a decent rare would bring you, the mods to look for, and a search
  ready to open on the trade site.
- **Is this item better?** Hover it in the game, press a key: better or worse for *your* character, by how much, what it
  breaks, and its price.
- **How to improve an item.** Every way to craft it, with its chance and its average cost, on paper before you spend.
- **What separates me from this build?** Paste your character on one side and the build on the other: a Path of Building
  code, a pobb.in or poe.ninja link, or a file. You see what to change first.
- **What is it worth?** Prices on your stash tabs and on the item under the mouse, your stash in the app, tab by tab, a loot
  filter with looks by price.
- **Where do I go next?** A campaign guide that follows you, and your chance to win a battle of the Conquerors.
- **Ask AI**, only if you want it, with your own ChatGPT plan or API key.

13 languages, and the items of every client of the game.

## Install

Windows 10 or 11.

1. Install [Path of Building 2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/latest): it does
   all the calculations. The app finds it by itself and never changes it.
2. Run the setup of the [latest release](https://github.com/Zhenko-J/POE2-Manager/releases/latest). It needs no administrator
   rights. Windows shows a warning, because the setup is not signed with a paid certificate: *More info*, then *Run anyway*.
3. Open your character once in Path of Building 2 and save it: it appears by itself, and follows each new save. Or paste its
   code in the app, in *Compare*.

This first version does not update itself: come back to that page for the next one. You can also
[run it from the sources](docs/development.md#run-from-the-sources).

## In the game

Play windowed or in *Windowed Fullscreen*. These keys work only while the game is in front. Change or remove them in
**Settings > Keys in the game**.

| Key | What it does |
|---|---|
| **Check an item**: `Shift` + the key left of `1` (`F6` on the keyboards that do not have it) | A card beside the item: better or worse for your character, by how much, what it breaks (resistances, attributes, spirit), and its price. Press again on a magic or rare item to open its search on the trade site |
| **Your stash**: `F2`, once to start, once to stop | The price on every item of the open tab and of your inventory. What the mouse goes over is kept in the app, at its place, with its usual price if it was checked before. A dot marks what was not looked at yet |
| **Army mode**: `F3` | Move the mouse over your troops, then over the enemy's: each one is recognised at once, then your chance to win, whom to kill first and where to place your troops. Nothing to type |
| **Go to your hideout**: `F5` | Writes `/hideout` in the chat, nothing else. A message you were typing would be sent |

One key press is one copy of an item. While the stash mode or the army mode is on, the app looks at the game's window; it sends
nothing to it. In the stash mode its own windows are not on your stream or screenshots. On an unidentified unique, the card lists every unique it
could be, with its effect and its price. [What each page does](docs/pages.md).

## Known limits

- The card of an item was tried once in the real game. Your stash, the other keys, the campaign guide and the
  Army page were tested on samples only: [what is left to check](docs/in-game-checks.md).
- An item under the mouse is read by Windows. It needs Windows' language pack when the game is in Russian, Japanese,
  Korean, Chinese or Thai; the key that checks an item works in every language.
- *Find better* does not cover jewels, flasks and charms.
- Crafting chances are community estimates. The chance to win a battle is an estimate of ours, not Path of Building's.
- Translations had no native reader yet: corrections are welcome in `crates/poe2-desktop/ui/languages/`.

## Privacy

- **On this computer only**: your character, the list of items, the game's log, the pictures of the screen (read in memory,
  then dropped: one per press of the prices key, several a second of the troops near the mouse while the army mode is on
  and the game in front), and the keys of the AI providers, encrypted by Windows for your account. Everything the app keeps is in
  `%APPDATA%\dev.poe2manager.desktop`.
- **No telemetry**, no account, no access to the memory of the game.
- **Prices** come from [poe.ninja](https://poe.ninja). *Price search on the trade site*, for magic and rare items, is off
  until you turn it on: the site has no official price service and Grinding Gear Games has not approved this access. One
  search per key press or click. *Price on hover, in the stash mode* is a second option, off too: it searches by itself when
  the mouse rests on an item, and could get an account sanctioned. Neither uses your account.
- **AI**: nothing is sent before you press *Ask*.

## Develop

[Build, test and release](docs/development.md) · [Map of the code](ARCHITECTURE.md) · [Decisions and their reasons](docs/adr) ·
[Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

Two rules hold the rest: no formula of the game is written here, Path of Building 2 computes (ADR-0001); no automated
trade, ever (ADR-0002).

## Credits and licence

Calculations by [Path of Building 2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2). Prices from
[poe.ninja](https://poe.ninja), item pictures from [RePoE](https://github.com/repoe-fork), crafting estimates from
[PoE2DB](https://poe2db.tw). The pictures of the game belong to Grinding Gear Games; none is in this repository.

The code is under the [MIT licence](LICENSE); the libraries inside the app keep theirs, listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The names and texts of the game (in `crates/poe2-lang/data`,
`crates/poe2-guide/data`, `crates/poe2-army/data` and the test samples) belong to Grinding Gear Games and are not covered by
it: they are here so that the app can read the game in each language. Free and non-commercial project.

*This product isn't affiliated with or endorsed by Grinding Gear Games in any way.*
