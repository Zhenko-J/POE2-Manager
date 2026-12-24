# ADR-0021 — The app is a comparison first: six words, two characters, almost no text

- Status: accepted on 2026-12-24
- Date: 2026-12-24

## Context

The app began as one question: my character, the build I follow, what separates them? It grew to 14 pages in 7 sections,
beside a column of 30 numbers shown on every page. The build to follow was the third page of the third section. Each page
explained itself in paragraphs: 447 words on the settings, 416 on the craft of an item. The player it was made for said so:
too much text everywhere, no idea what half of it is for.

A reading by someone who had never seen the app confirmed it. They found what to replace first, had trouble finding the price
of an item, and could not find where to add a build.

## Options considered

- **Keep the seven sections and cut the text**: refused. The column and the comparison in the third section stay the problem.
- **One page around the inventory, with a drawer for each slot**: refused. The passive tree and the skills have no slot, an
  item not worn has none either, and without a character the page is empty.
- **A short rail around the comparison**: chosen. It keeps the pages, and takes from the second option the way from an item to
  *Find better*, *Craft* and *Price*.

## Decision

- **Six words**: Home, Compare, Upgrade, Prices, More, Settings, each with an icon. *More* holds what serves now and then:
  the campaign, the loot filter, the army, the AI.
- **Home is the answer.** The two characters face to face with the numbers that decide a fight, then one thing to do next. A
  line can come under it, only when it serves now: something better already checked in the game, the campaign while the player
  is in it.
- **No column of numbers.** Those that matter are on Home, face to face.
- **No paragraph.** A page shows a picture, a number with its sign, a word. One short line when it would be a riddle; what is
  still worth knowing is in a tooltip, reachable with the keyboard. A sentence that protects the player (the consent for the
  price search, for the log of the game, for the AI) stays readable before the click.
- **Same pieces everywhere** (`dom.js`): three buttons, one grid of spaces, and the same three states, waiting, empty with
  the button that fills it, failed with the reason.
- **Nothing is asked of the player** for normal use: no key, no account. What is optional is in *More* or under *Advanced*.
- **Nothing was removed.** A feature that serves less is folded or moved; only the owner of the project removes one.

## Consequences

- The pages of the old names moved: *What to replace* is *Find better*, *Improve an item* is *Craft*, *Follow a build* is
  *Compare*, *Price an item* is *Price check*, *Items I checked* is *Stash*.
- Attributes, mana and unreserved spirit are one click away, under the numbers of Home.
- A new page has to earn its place: a word in the rail, or a tile in *More*.
- A new text is suspect: it costs a line in 13 languages and the attention of the reader. The words shown on each page before
  and after are in [the plan](../plans/2026-12-24-simple-interface.md).
- **A seventh word, Stash**, added on 2026-12-24. The list of checked items was the second page of *Prices*. The owner
  of the project wants to see there what is in the stash of the game, tab by tab, and to find it without searching; the page
  draws the tabs as soon as the app reads them. The word is the one of the game
  in each language. It stands beside *Prices*, which keeps one page: what an item is worth, whoever owns it.
- Judged on captures by readers who did not know the app. No player other than the owner has used it yet.
