# Languages of the game

Turns the game's own text files into the dictionaries of `crates/poe2-lang` (ADR-0009). To run again when a
patch adds items or mods.

1. In an empty folder outside the repository: copy `config.json`, set `patch` to the current version, then
   `npm install pathofexile-dat@16.1.1` and `node node_modules/pathofexile-dat/dist/cli/run.js`.
   It downloads the tables from Grinding Gear Games' patch server.
2. `python -I build_campaign.py <that folder> ../../crates/poe2-guide/data`: the areas, quests and permanent
   bonuses of the Guide tab (ADR-0013). It stops when a bonus has no known place: complete `BONUSES`.
   One bonus of the tables is left out, no player reported it: `DominusEstateLibraryBookUsed`.
3. `python -I build_dictionaries.py <that folder> ../../crates/poe2-lang/data`
4. `python -B -X utf8 build_samples.py <that folder> ../../crates/poe2-lang/tests/samples`
5. `python -I build_implicits.py <PoB2's src folder> ../../crates/poe2-lang/data`: the lines each item base has of its
   own (`implicits.tsv`). A panel read on the screen does not say which ones they are (ADR-0022).
6. `cargo test -p poe2-lang -p poe2-guide`: every wording is translated and read back.

## Format of `data/<code>.tsv.gz`

One text per line: kind, tab, text of the language, tab, English.

| Kind | Content |
|---|---|
| `L` `T` `R` `C` `F` | Labels, tier words, rarities, item classes, flags (Corrupted...) |
| `H` `W` `G` `X` | Affix headers, name patterns (Superior...), granted skills, fixed values |
| `B` | Base types, with item class and drop level (some names are shared by several bases) |
| `U` `K` `P` `S` | Uniques, skills, prefixes, suffixes |
| `N` | Classes, ascendancies, passives, texts of the campaign and of the army: only shown in the app |
| `M` | Lines of mods: `{0}` a number, `{0+}` with its sign, `{0-}` sign reversed |

Texts are paired by the game's identifiers, never by likeness. `zh-Hans` only has `M` lines, to show them:
the client of mainland China is another program, whose copied items are not read.

## Words of the app itself

They are in `crates/poe2-desktop/ui/languages`: `texts.txt` lists the English texts, `<code>.js` gives each one
in a language. `{0}` stands for any text, `{0#}` (in the English only) for a number. To add or change a text of
the interface, write it in English in the code, add it to `texts.txt` and to every `<code>.js`; a test of
`poe2-desktop` says what is missing. A text without translation is shown in English.
