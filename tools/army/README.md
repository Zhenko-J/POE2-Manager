# The army of Conquerors

Turns the game's tables into `crates/poe2-army/data/troops.json` (ADR-0016): the troops, their traits and the enemies
of the campaign's battles. To run again when a patch changes them.

1. In an empty folder outside the repository: `npm install pathofexile-dat@16.1.1`, and save
   `https://github.com/poe-tool-dev/dat-schema/releases/download/latest/schema.min.json` there.
2. `node build_troops.mjs <that folder> <patch> ../../crates/poe2-army/data/troops.json`
   It downloads the tables from Grinding Gear Games' patch server. Columns the public schema has no name for are read by
   their place in the row; the script stops when a battle seen in the game no longer matches.
3. Run the dictionaries again (`../languages/README.md`): they give the names in every language.
4. `cargo test -p poe2-army -p poe2-lang`
