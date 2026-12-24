# ADR-0022 — The stash, filled and priced while the mouse goes over it

- Status: accepted on 2026-12-24
- Date: 2026-12-24
- Completes ADR-0003 (one press, one copy), ADR-0015 and ADR-0020 (prices from a picture). Amends ADR-0005 and ADR-0011: a
  second option lets the mouse start a price search. ADR-0002 stands as it is.

## Context

The player wants to see in the app exactly what the stash holds, to fill it by moving the mouse over the items, to read
the usual price of an item given its mods while hovering it, and the price of every item over the open tab. There is no
stash API for PoE 2. Until now a press gave the prices once, for 20 s, and the list of the app took one press per item.

## Options considered

**How an item is read when the mouse is on it**

- **Ctrl+C at each item hovered**: refused. One press is one copy (ADR-0003): keys sent without a press are automation.
- **The memory or the files of the game**: refused, always.
- **The panel the game draws, read in a picture**: chosen, with the recogniser of Windows, which works without a network.
  Another recogniser would be a download of its own: none was compared.

**What is done with a line that is not sure**

- **Keep the likeliest reading**: refused, a wrong mod is worse than an unread one.
- **Keep a line only when it is one of the game's own texts**: chosen.

**Which price is called usual**

- **The cheapest offer**: refused, it is often a mistake, a trap or a poor item.
- **The average**: refused, one absurd price moves it.
- **The middle of the similar offers, the absurd ones left out**: chosen.

**A tab with a drawing of its own (currency, ritual, maps…)**

- **Its items in a list, without a place**: refused, the player asked for the tab as it is in the game.
- **A drawing written in code for each tab**: refused, the game has about a dozen of them and changes them: the tab of the
  currency already had another drawing in the first version of the game.
- **Each item where it was seen, and one data file for each tab somebody measured**: chosen.

**The price of a rare item hovered**

- **A key press on each**: what ADR-0005 and ADR-0011 allow, and what stays without the option below. It makes the player
  press a key for each item of a tab.
- **A search for every item of the tab**: refused. The site allows few searches, and nobody looked at those items.
- **A search when the mouse rests on an item, as an option of its own**: chosen by the owner of the project on 2026-12-24,
  once told that the site limits the searches and can block the player for a while, that Grinding Gear Games has not
  approved this access and asks for no automatic trigger, and that an account could be sanctioned.

## Decision

- **One key** (F2, that of the prices) starts the mode and stops it. A mark at the bottom says it is on and which key
  stops it. It also stops by itself after ten minutes without a stash.
- While the mode is on and the game in front, the app looks at the left part of the window about eight times a second,
  three times when no stash is open. Pictures stay in memory and are dropped. Nothing is sent to the game.
- **Which tab, and what changed.** The tab is told by its name and colour, the grid by its lines. A cell is empty, holds an
  item, is lit by the mouse, or is unknown when something stands over it. **Only a cell seen empty empties a place in the
  list**; an unclear one keeps what was known. Around an item the player holds, nothing is told. Nothing is recorded
  while the names of the tabs are not those of the tab the app knows: an item read then waits, and goes in the tab
  where its drawing is found again at its place. It is dropped at the next click: another tab can have the same drawing there.
- **Prices over the tab.** Currency and uniques as in ADR-0015. A magic or rare item shows the price remembered from an
  earlier check of the same item, at its place, when its drawing is still the same. Otherwise a mark: a dot for an item
  never looked at, a ring for one without a known price. Never a guess. After a click or a turn of the wheel, a price
  leaves as soon as its place changes, and the tab is read again.
- **A tab with a drawing of its own.** An item is kept where it was seen, as shares of the square of the tab: a tab the app
  does not know is drawn right too, with what was recognised in it. Three tabs are known: `data/tabs/currency.json` (52 slots,
  37 for one item alone), `ritual.json` (33 and 29) and `map.json`. Each is a file with the place of its slots and the name of
  what goes there; none has code of its own. Then:
  - the tab is told by its slots, never by its name: the game draws a light outline around each one, taken or not. Three slots
    in four must be seen; with less, it is a tab the app does not know, never a wrong drawing;
  - the ground of a slot says whether it is empty (grey, with a faint drawing of what goes there), taken (dark blue) or under
    the mouse (green). Behind a panel it is unknown, and keeps what was known;
  - in a slot for one item alone, the slot says which one it is, even without a price for it, and a picture that says
    otherwise is not believed. Its number is taken when it is read twice the same, or the place stays to look at;
  - the rest is as in a grid: the mark on what is not known, the card, the place kept.

  In the tab of the maps, one picture does not say which tier and which small tab are open. Its slots are not drawn: a
  waystone the mouse goes over is kept with its tier, and a tier without any is said never opened. In a tab nobody measured,
  what stands on grey is the drawing of an empty slot, not an item, and an item only its panel names is kept with its tab,
  without a place.
- **The item under the mouse.** Its place is the lit cells; its panel stands right above, or right beside near the top
  of the window. The text is read several times at different sizes. A line counts only when it is one of the texts of
  the game, but for a letter or two, and its numbers only when two readings agree. The item is kept with its tab and its
  place, in English, and says how many lines could not be read, wherever it is shown. The panel does not say which lines
  come from the base or from a rune: a list of the lines of each base, taken from PoB2, does. The key that checks an
  item stays the sure way: pressed on the same item, it replaces what was read.
- **The card** of a hovered item is small, stands away from the game's own panel, and says its price, how many similar
  items are for sale, what is asked for them, how long ago, and that these are asking prices. Without a price it gives
  the key that finds one.
- **The usual price** is the middle of ten offers taken here and there among the hundred the site names, once those three
  times cheaper or dearer than the middle are left out; the lower one of two. Under five offers the card says that they
  are too few to be sure.
- **A price searched by the mouse** (`hover_search`), off by default. The consent given to the search by key does not count:
  the option has its own notice, *"In the stash mode, resting the mouse on an item searches its price on the trade site by
  itself, never with your account. Grinding Gear Games has not approved it: the site can block you for a while, and your
  account could be sanctioned."* It needs the other option too, and goes off with it.
  - Only in this mode, with the game in front, for a magic or rare item **read to the last line**: a search with a mod
    missing would give the price of another item.
  - **The mouse rests one second** on the item. Crossing a tab sends nothing, and the search is dropped if the mouse, the
    mode or the game has left before it goes. One at a time: no queue is ever emptied behind the player's back.
  - **One search per item.** A price younger than twelve hours is shown with its age and not searched again: what is asked
    for a rare item moves slowly, an evening of play is about that long, and the allowance is about fifteen searches in
    five minutes. The same goes for "no similar item for sale". A search that failed waits five minutes. The key asks
    again at once.
  - **The same limits as the key and the clicks**: half of what the site announces, all counted together, and a refusal
    stops every search. Then the card says that the price will come later, and the item stays marked as not priced. The
    mouse has to come back to it: a mouse left on an item never asks twice.
  - Nothing else becomes automatic: no copy (ADR-0003), no purchase, whisper or listing (ADR-0002), no session cookie.
- **The windows of the app are left out of every picture of the screen while the mode is on**
  (`SetWindowDisplayAffinity`): the app would read its own prices. So they are not on a screenshot nor on a stream then.

## Consequences

- Only the languages Windows can read: one written with Latin letters is enough for all of those. Russian, Japanese,
  Korean, Chinese and Thai need the language pack of Windows; the app says so, and the key stays.
- Measured on public screenshots, never in the game:
  - grid: 37,240 cells in sight right, 1,115 left unknown, none wrong, under a panel either; the lit item found on 59 of
    59. One large item in three is given cell by cell until the mouse goes over it, so the mark counts places, not items;
  - name of the tab: 21 right of 26, 5 not read, none wrong; a tab with a symbol in its name is known by its colour and
    what it holds;
  - panel: 94 of 114 lines right on 18 in English, **no wrong mod**, and every line said to come from the base or a rune
    did; six in French and one in Spanish right but for one line. The item is found and read in 21 pictures of 22.
- On the bench, with pictures of a real stash: the tab recorded in about 1 s, the card 0.5 to 1.2 s after the mouse is
  on the item, at once the second time; 0.2 % of the processor (32 threads) at rest, 1 to 7 % while hovering.
- With the stash open, what is between it and the inventory is not looked at: a light of the scenery was taken for an orb
  worth 13 Divine Orbs.
- Not read: items with an old name ("Advanced Forlorn Crossbow"), a line the dictionaries do not have.
- The lines of the bases follow PoB2: a base newer than `implicits.tsv` has its own line taken for a rune, which no search
  asks for, until the list is made again.
- Tabs with the same name and colour are told apart by what they hold. One emptied while the mode was off, then filled with
  other things, is added as a new tab: the old one is taken away in the app.
- Two items with the same drawing that change places keep the wrong price until the mouse goes over them.
- Tabs with a drawing of their own, on 115 public pictures from 900 to 2160 pixels high: the 35 of the tab of the currency are
  known, its one picture for the ritual and for the maps too, and nothing else is taken for them (old drawing of the currency,
  uniques, grids, scenery). Of 1,258 taken slots, 1,184 had their item recognised, and the 919 of them in a named slot were
  all what its file says. The number read at the place of the slot was the one read on the picture of the item 1,158 times in
  1,190, unclear in most of the others. The slot under the mouse is found on the 9 pictures that show one; no stack in plain
  sight is taken for an empty slot. Of 285 items recognised in tabs the app does not know, two stood on grey: both were the
  drawing of an empty slot.
- Never seen, for want of a picture: the tabs of the augments, essences, fragments, breach, expedition, delirium, abyss, gems
  and flasks. Their items are where they were seen, without the empty slots, until somebody sends a picture. The drawings of
  the ritual and of the maps come from one picture each.
- An item kept without its place (a waystone, or in a tab nobody measured) leaves the list only when the player takes it away:
  nothing shows that it left. The tab of the uniques scrolls: its items have no place.
- The search by the mouse was tried with fake sites in the tests, and on the bench with a proxy that refuses everything
  and counts: one request asked for one rest, none in passing. The real site was never asked by it.
- What only the game can say is in `docs/in-game-checks.md`.
