// Builds crates/poe2-army/data/troops.json from the game's own tables (ADR-0016).
// Usage: node build_troops.mjs <folder with pathofexile-dat and schema.min.json> <patch> <output>

import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const [folder, patch, output] = process.argv.slice(2);
const library = (file) =>
  import(pathToFileURL(path.resolve(folder, "node_modules/pathofexile-dat/dist", file)));
const loaders = await library("cli/bundle-loaders.js");
const { readDatFile } = await library("dat/dat-file.js");
const { readColumn } = await library("dat/reader.js");

const schema = JSON.parse(fs.readFileSync(path.join(folder, "schema.min.json"), "utf8"));
const cache = path.resolve(folder, ".cache");
const loader = await loaders.FileLoader.create(
  new loaders.CachingBundleLoader(await loaders.CdnBundleLoader.create(cache, patch)),
);

const SIZES = { bool: 1, i32: 4, u32: 4, f32: 4, i16: 2, u16: 2, string: 8, row: 8, foreignrow: 16, enumrow: 4, array: 16 };
const INTEGERS = { i32: [false, 4], enumrow: [false, 4], u32: [true, 4], i16: [false, 2], u16: [true, 2] };
const PATH_OF_EXILE_2 = 2;

/** Every row of a table; a column without a name is called `c<place in the row>`. */
async function rows(name) {
  const table = schema.tables.find((one) => one.name === name && one.validFor & PATH_OF_EXILE_2);
  const file = readDatFile(".datc64", await loader.getFileContents(`Data/Balance/${name}.datc64`));
  const columns = [];
  let offset = 0;
  for (const column of table.columns) {
    const integer = INTEGERS[column.type];
    const row = column.type === "row" || column.type === "foreignrow";
    const type = {
      array: column.array,
      interval: column.interval,
      integer: integer && { unsigned: integer[0], size: integer[1] },
      decimal: column.type === "f32" ? { size: 4 } : undefined,
      string: column.type === "string" ? {} : undefined,
      boolean: column.type === "bool" ? {} : undefined,
      key: row ? { foreign: column.type === "foreignrow" } : undefined,
    };
    const label = column.name ?? `c${offset}`;
    if (column.type !== "array") columns.push([label, readColumn({ name: label, offset, type }, file)]);
    offset += column.array ? SIZES.array : column.interval ? 2 * SIZES[column.type] : SIZES[column.type];
  }
  return Array.from({ length: file.rowCount }, (_, i) =>
    Object.fromEntries(columns.map(([label, values]) => [label, values[i]])));
}

const plain = (text) =>
  text.replace(/\[([^|\]]*)(?:\|([^\]]*))?\]/g, (_, id, shown) => shown ?? id).replace(/\s*\n\s*/g, " ").trim();

const types = await rows("ConquerorsTroopTypes");
const units = await rows("ConquerorsUnitTypes");
const properties = await rows("ConquerorsTroopProperties");
const tags = await rows("ConquerorsTroopTags");
const resistances = await rows("ConquerorsTroopResistances");
const missions = await rows("ConquerorsMissions");
const enemies = await rows("ConquerorsMissionEnemyTroops");
const recruits = await rows("ConquerorsRecruits");

const FACTIONS = ["", "Karui", "Ezomyte", "Maraketh", "Sanguar", ""];
// The three ranks of a troop are three rows with the same name: one troop here.
const idOf = (row) => types[row].Name;
const recruited = new Set(recruits.flatMap((one) => one.ConquerorsTroopTypes).map((row) => types[row].Name));
const troops = types.flatMap((type) => {
  if (type.c237 !== 0) return [];
  const unit = units[type.ConquerorsUnitType1];
  return [{
    name: type.Name,
    faction: FACTIONS[type.c8] ?? "",
    power: type.c77,
    life: unit.c28,
    damage: unit.c32,
    reach: unit.c62,
    traits: type.c45.map((one) => properties[one].Id),
    tags: type.ConquerorsTroopTags.map((one) => tags[one].Id),
    resistances: type.ConquerorsTroopResistances.map((one) => resistances[one].Id),
    from: type.c37 === null ? null : idOf(type.c37),
    ranks: types.some((other) => other.Name === type.Name && other.c237 > 0),
    hired: recruited.has(type.Name) || type.c37 !== null,
    portrait: type.c157,
  }];
});

/** Rows of a battle: the tables say front or back, centre or sides, and list column by column. */
function placed(groups) {
  const columns = [];
  return groups.map((group) => {
    const row = group.c16 ? "front" : "back";
    let column = columns.at(-1);
    if (!column || column[row] || column.sides !== group.c17) columns.push((column = { sides: group.c17 }));
    column[row] = true;
    return { troop: idOf(group.ConquerorsTroopType), count: group.c34, back: row === "back", column: columns.length - 1 };
  });
}

const battles = missions.flatMap((mission, row) => {
  const groups = placed(enemies.filter((one) => one.ConquerorsMission === row));
  if (!mission.Name || groups.length === 0) return [];
  const act = Number(/_G(\d)/.exec(mission.Id)?.[1]);
  return [{ name: mission.Name, act, needed: mission.c41, supplies: mission.c45, siege: mission.c40, enemies: groups }];
});

// Seen in the game: 12 Soldiers, 15 Cleavers, 18 Sharpshooters, 3 Thaumaturgists; 114, 55 and 234.
const seen = battles.find((one) => one.name === "Threatened Village");
const power = seen.enemies.reduce((sum, one) => sum + one.count * troops.find((t) => t.name === one.troop).power, 0);
if (seen.needed !== 114 || seen.supplies !== 55 || power !== 234) throw new Error("the tables have changed place");
for (const battle of battles)
  for (const group of battle.enemies)
    if (group.column > 3) throw new Error(`${battle.name}: more than four columns`);

const list = (rows) => `[\n${rows.map((one) => `    ${JSON.stringify(one)}`).join(",\n")}\n  ]`;
const traits = properties.map((one) => ({ id: one.Id, name: plain(one.Name), text: plain(one.Description) }));
fs.writeFileSync(output, `{\n  "troops": ${list(troops)},\n  "traits": ${list(traits)},\n  "battles": ${list(battles)}\n}\n`);
console.log(`${troops.length} troops, ${traits.length} traits, ${battles.length} battles`);
