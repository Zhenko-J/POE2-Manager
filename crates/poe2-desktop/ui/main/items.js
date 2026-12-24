// Gear page: the gear laid out as in the game's inventory, and beside it the item under the pointer
// facing the one the other character wears there: the lines about the same thing side by side, what
// both have greyed.

import { button, el } from "./dom.js";
import { icon } from "./icons.js";
import { itemNames, picture } from "./pictures.js";

let selectedSlot = null; // slot name kept across re-renders

// Slots with a place of their own (character.css), in reading order.
const PLACES = {
  "Weapon 1": "weapon-1",
  Helmet: "helmet",
  "Weapon 2": "weapon-2",
  Amulet: "amulet",
  "Body Armour": "body",
  "Ring 1": "ring-1",
  "Ring 2": "ring-2",
  Gloves: "gloves",
  Boots: "boots",
  Belt: "belt",
  "Flask 1": "flask-1",
  "Flask 2": "flask-2",
  "Charm 1": "charm-1",
  "Charm 2": "charm-2",
  "Charm 3": "charm-3",
};

// Too narrow for the name of an item.
const SMALL = /^(Flask|Charm|Ring|Amulet)/;

/** The slots of both characters: those of the inventory, then anything else (weapon swap, jewels). */
function slotOrder(sheet, other) {
  const used = new Set([...sheet.grid_slots, ...sheet.items.map((item) => item.slot), ...(other?.items ?? []).map((item) => item.slot)]);
  const rest = [...used].filter((slot) => !PLACES[slot]).sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
  return [...Object.keys(PLACES).filter((slot) => used.has(slot)), ...rest];
}

// --- The text of an item ---

// A "Key: value" line (Rarity, Quality, Implicits…) is a property, not a modifier.
const PROPERTY_LINE = /^[A-Za-z][A-Za-z ]*: /;
// Lines PoB2 keeps for itself: they say nothing to a player.
const INTERNAL_LINE = /^(Unique ID|Implicits|LevelReq: 0$|Quality: 0$)/;
// Says how the item was found, not what it does: never marked as a difference.
const ORIGIN_LINE = /^(Item Level: |Requires level )/;
// PoB2's markers at the start of a modifier: `{crafted}`, `{fractured}`, `{range:0.5}`…
const MARKER = /^(\{[^}]*\})+/;

/** The lines of `item` that say something to a player, without its name: `{ text, kind }`. */
function itemLines(item) {
  let header = true; // still in the "Rarity / name / base type" lines at the top
  const lines = item.raw.split("\n").filter((line) => !INTERNAL_LINE.test(line)).map((line, index) => {
    if (/^Rarity: /.test(line)) return null;
    const isName = header && index > 0 && line !== "" && (item.name.includes(line) || line === item.base_name);
    if (index > 0 && !isName) header = false;
    if (isName) return null;
    const level = /^LevelReq: ([0-9]+)$/.exec(line);
    if (level) return { text: `Requires level ${level[1]}`, kind: "prop" };
    const kind = index === 0 || PROPERTY_LINE.test(line) ? "prop" : "mod";
    return { text: line.replace(MARKER, "") || " ", kind };
  });
  return lines.filter(Boolean);
}

/** The item text for a player, under a header that already has its name, one element per line. */
export function rawText(item) {
  return el("div", "item-raw", null, ...itemLines(item).map(({ text, kind }) => el("div", `raw-line ${kind}`, text)));
}

// --- Two characters ---

/** What PoB2 writes about an item; its `Unique ID` only names one copy of it. */
const said = (item) => item.raw.split("\n").map((line) => line.trim()).filter((line) => line && !line.startsWith("Unique ID:")).join("\n");

/** Whether two items are the same, down to their numbers. */
export const isSame = (one, other) => one.name === other.name && one.base_name === other.base_name && said(one) === said(other);

/** What the player still has to do in a slot, as on the page of the differences (compare.rs). */
function markOf({ mine, theirs }) {
  if (!theirs || (mine && isSame(mine, theirs))) return null;
  return mine ? "≠" : "+";
}

/** What a line is about, whatever its numbers. */
const subject = ({ text, kind }) => (kind === "prop" && PROPERTY_LINE.exec(text)?.[0]) || text.replace(/\d+(\.\d+)?/g, "#");

/**
 * The lines of two items in rows `{ mine, theirs, group }`: the properties, then the modifiers, and in
 * each the lines about the same thing before what an item has alone.
 */
function facingLines(mine, theirs) {
  const rows = [];
  const [own, left] = [mine, theirs].map((item) => (item ? itemLines(item) : []));
  for (const kind of ["prop", "mod"]) {
    const [ones, others] = [own, left].map((lines) => lines.filter((line) => line.kind === kind));
    const found = new Map();
    // The same words first: an item can have two lines about the same thing.
    for (const key of [(line) => line.text, subject]) {
      for (const line of ones) {
        const place = found.has(line) ? -1 : others.findIndex((other) => key(other) === key(line));
        if (place >= 0) found.set(line, others.splice(place, 1)[0]);
      }
    }
    const alone = ones.filter((line) => !found.has(line));
    for (const line of ones) if (found.has(line)) rows.push({ mine: line, theirs: found.get(line), group: kind });
    for (let i = 0; i < Math.max(alone.length, others.length); i++) rows.push({ mine: alone[i], theirs: others[i], group: `${kind} alone` });
  }
  return rows;
}

// --- The page ---

/** One slot: the item's picture on the colour of its rarity, or the slot's name. */
function slotTile(slot, item, mark) {
  const place = PLACES[slot] ? `at-${PLACES[slot]}` : "elsewhere";
  const tile = button(`gear-slot ${place} ${item?.rarity ?? "empty"}`, null);
  tile.append(el("span", "sr-only", item ? `${slot}: ${item.name}` : `${slot}: nothing`));
  if (item) tile.append(picture(itemNames(item), "gear-picture"));
  // Under the picture: what shows when there is none.
  const name = el("span", "gear-name", item && !SMALL.test(slot) ? item.name.split(",")[0] : slot);
  name.setAttribute("aria-hidden", "true");
  tile.append(name);
  if (mark) tile.append(el("span", "gear-mark", mark), el("span", "sr-only", "different"));
  return tile;
}

/** What the player can do with the item they wear in `slot`. */
function itemActions(item, slot, does) {
  const nodes = [];
  if (does.canReplace(slot)) nodes.push(button("action primary", "Find better", () => does.go("upgrades", { slot })));
  if (item && item.rarity !== "unique") nodes.push(button("action", "Craft", () => does.go("craft", { slot })));
  if (item) nodes.push(button("action", "Price", () => does.go("market", { slot })));
  return nodes;
}

/** Picture and name of an item. */
function itemHead(item) {
  if (!item) return el("div", "item-head muted", el("span", "", "Nothing equipped"));
  const base = `, ${item.base_name}`;
  const name = item.name.endsWith(base) ? item.name.slice(0, -base.length) : item.name;
  const title = el("div", `item-title ${item.rarity}`, el("div", "item-name", name));
  if (!name.includes(item.base_name)) title.append(el("div", "item-base", item.base_name));
  return el("div", `item-head ${item.rarity}`, picture(itemNames(item), "item-picture"), title);
}

const whose = (name, text) => el("div", `item-whose ${name}`, icon(name), el("span", "", text));

/** Two items face to face; one of them can be missing. */
function facing(mine, theirs) {
  const cell = (line, other) => {
    if (!line) return el("td");
    const text = el("div", `raw-line ${line.kind}`, line.text);
    if (mine && theirs) text.classList.add(line.text === other?.text || ORIGIN_LINE.test(line.text) ? "shared" : "own");
    return el("td", "", text);
  };
  const head = el("tr", "", el("th", "", whose("character", "You"), itemHead(mine)), el("th", "", whose("target", "Target"), itemHead(theirs)));
  const rows = facingLines(mine, theirs).map(({ mine: one, theirs: other, group }) => el("tr", group, cell(one, other), cell(other, one)));
  return el("table", "item-facing", el("thead", "", head), el("tbody", "item-raw", ...rows));
}

/** `two`: there are two characters. */
function itemPanel(slot, { mine, theirs }, two, does) {
  const top = el("div", "item-top", el("h2", "panel-title", slot), el("div", "row", ...(does ? itemActions(mine, slot, does) : [])));
  const node = el("section", "panel item-panel", top);
  const item = mine ?? theirs;
  const same = Boolean(two && mine && theirs) && isSame(mine, theirs);
  if (two && item && !same) node.append(facing(mine, theirs));
  else node.append(...(same ? [whose("check", "You and the target")] : []), itemHead(item), ...(item ? [rawText(item)] : []));
  return node;
}

/**
 * Builds the page for `sheet`. `does`: `{ go(page, source), canReplace(slot) }` for the player's own
 * character, null for the build they follow. `other`: the sheet of the other one, when there is one.
 */
export function renderItems(sheet, does, other = null) {
  const wornIn = (from) => new Map((from?.items ?? []).map((item) => [item.slot, item]));
  const [shown, others] = [wornIn(sheet), wornIn(other)];
  // The player's own is always on the left, whoever the inventory shows.
  const pair = (slot) => (does ? { mine: shown.get(slot), theirs: others.get(slot) } : { mine: others.get(slot), theirs: shown.get(slot) });
  const slots = slotOrder(sheet, other);
  const marks = new Map(other ? slots.map((slot) => [slot, markOf(pair(slot))]) : []);
  const toChange = [...marks.values()].filter(Boolean).length;
  if (!slots.includes(selectedSlot)) selectedSlot = slots.find((slot) => marks.get(slot)) ?? slots.find((slot) => shown.has(slot)) ?? slots[0];

  const tiles = new Map(slots.map((slot) => [slot, slotTile(slot, shown.get(slot), marks.get(slot))]));
  const detail = el("div", "item-detail");
  let read = null; // the slot whose item is shown
  const show = (slot) => {
    if (slot === read) return;
    read = slot;
    detail.replaceChildren(itemPanel(slot, pair(slot), Boolean(other), does));
  };
  const pick = (slot) => {
    selectedSlot = slot;
    for (const [name, tile] of tiles) {
      tile.classList.toggle("selected", name === slot);
      tile.setAttribute("aria-pressed", String(name === slot));
    }
    show(slot);
  };
  // Hovering reads an item, as in the game; leaving comes back to the one clicked, so that the
  // buttons are about it whatever the pointer crossed on its way.
  for (const [slot, tile] of tiles) {
    tile.addEventListener("click", () => pick(slot));
    tile.addEventListener("pointerenter", () => show(slot));
  }

  const gear = el("div", "gear", ...slots.filter((slot) => PLACES[slot]).map((slot) => tiles.get(slot)));
  if (toChange) gear.append(el("div", "gear-legend", el("span", "gear-mark", "≠"), el("span", "", `Not like the target: ${toChange}`)));
  const elsewhere = el("div", "gear-others", ...slots.filter((slot) => !PLACES[slot]).map((slot) => tiles.get(slot)));
  const panel = el("section", "panel gear-panel", gear, elsewhere);
  panel.addEventListener("pointerleave", () => show(selectedSlot));
  pick(selectedSlot);
  return el("div", "items-tab", panel, detail);
}
