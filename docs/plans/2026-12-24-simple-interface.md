# A simple interface — 2026-12-24

The owner's words: the app is too confusing, it goes in every direction, there is too much text, and nobody should need a
degree to use it. Its reason to exist: compare the player's character with a build they follow. The decision is
[ADR-0021](../adr/0021-the-app-is-a-comparison-first.md); this page keeps the audit, the measures and what is left.

## Audit of version 0.1.0

Made on captures of the 14 pages (level 80 Witch, target level 92), then by a reader who had never seen the app and had three
tasks. Severity from 0 to 4.

| # | Finding | Effect on the player | Severity | Answer |
|---|---|---|---|---|
| 1 | *Price an item* says "about 35 exalted" above offers at 5 and 12 | does not know which one to believe | 3 | the range of the offers that match, first in the list |
| 2 | Nothing says how to price an item that is not worn | gives up, or prices the wrong one | 3 | one strip: worn items, the last one checked, a field to paste |
| 3 | "No price yet" without a button | dead end | 3 | the button that turns the price search on |
| 4 | "You already own something better" speaks of items only checked | looks for an item they do not have | 3 | the name of the item, its slot, its gain |
| 5 | Without a character, 10 pages out of 14 say only that they need one | cannot add a build | 3 | *Compare* opens without a character, the others show the way out |
| 6 | The list of differences gives no gain, and its order contradicts Home | two answers to one question | 3 | open: measure the items of the target (see below) |
| 7 | The build to follow is the third page of the third section | does not find the reason of the app | 3 | second word of the rail, and half of Home |
| 8 | A column of 30 numbers and 90 words on every page | reads the same thing 14 times | 2 | gone; the numbers that matter face the target's on Home |
| 9 | Live, engine, target, build I follow: four words for two characters | wonders who is who | 2 | *You* and *Target*, everywhere |
| 10 | Paragraphs of explanation on every page | reads none of them | 3 | gone; a "?" where something is still worth knowing |
| 11 | The campaign page is 330 words and 1900 pixels high | does not see what it is for | 3 | here, next, bonuses missed; a line on Home while in the campaign |

What worked and stays: "Replace this first" with a gain, the ranking of the slots, *Price it* on each item, the colours.

## Organisations compared

| | Keep 7 sections, cut the text | Rail around the comparison | Inventory with a drawer |
|---|---|---|---|
| Compare with a build in one click | no, third section | yes | yes for the gear, not for the tree or the skills |
| Useful without a character | hardly | yes | no |
| Words in the menu | 10 to 13 | 6 | 3 |
| Work | small | medium | large, five pages into one |

The rail won. It takes one idea from the third: from any item, one click to *Find better*, *Craft* or *Price*.

## Words shown

Words written by us, without the names of items, mods and areas; the frame is what surrounds every page. English, 1200 x 800,
same character, nothing opened.

| Page | Before | After | Less |
|---|---|---|---|
| Home | 220 | 57 | 74 % |
| Compare › Differences ¹ | 299 | 214 | 28 % |
| Compare › Passive tree | 150 | 24 | 84 % |
| Compare › Gear | 98 | 24 | 76 % |
| Compare › Skills | 128 | 24 | 81 % |
| Upgrade › Find better | 277 | 52 | 81 % |
| Upgrade › Craft | 512 | 42 | 92 % |
| Prices › Price check | 318 | 67 | 79 % |
| Prices › Checked in game | 255 | 59 | 77 % |
| More › Campaign | 419 | 65 | 84 % |
| More › Loot filter | 264 | 58 | 78 % |
| More › Army ¹ | 163 | 86 | 47 % |
| More › Ask AI | 189 | 33 | 83 % |
| Settings ¹ | 534 | 266 | 50 % |
| **The eleven pages done here** | **2830** | **505** | **82 %** |
| All fourteen | 3826 | 1071 | 72 % |

¹ The content of these pages, or most of it (keys, source of the character), was being rewritten on other branches on the same day:
only the frame around it changed here. Measure them again once everything is merged.

Before the first character is loaded, Home holds 34 words and two buttons.

## Left to do

- Rank the differences by what each item of the target would bring (finding 6): the engine can already measure an item
  from its text, and the branch that reworks the import of builds adds the command that gives it.
- Players other than the owner have not used it. Watch two of them do the three tasks: compare with a build, find what to
  replace first, find the price of an item.
- Translations had no native reader.
