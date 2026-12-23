// Gear page: the gear laid out as in the game's inventory, with the item pictures, and the
// text of the hovered or selected item on the right, coloured by rarity. Lines and markers PoB2 keeps for itself are left out.

import { button, el } from "./dom.js";
import { itemNames, picture } from "./pictures.js";

let selectedSlot = null; // slot name kept across re-renders

/** Slots in display order: the gear grid, then flasks, charms and anything else. */
function slotOrder(sheet) {
  const known = new Set(sheet.grid_slots);
  const rest = sheet.items.map((item) => item.slot).filter((slot) => !known.has(slot));
  rest.sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
  return [...sheet.grid_slots, ...rest];
}

// Slots with a place of their own, laid out as in the game's inventory (main.css).
const PLACES = {
  "Weapon 1": "weapon-1",
  "Weapon 2": "weapon-2",
  Helmet: "helmet",
  "Body Armour": "body",
  Gloves: "gloves",
  Boots: "boots",
  Belt: "belt",
  Amulet: "amulet",
  "Ring 1": "ring-1",
  "Ring 2": "ring-2",
  "Flask 1": "flask-1",
  "Flask 2": "flask-2",
  "Charm 1": "charm-1",
  "Charm 2": "charm-2",
  "Charm 3": "charm-3",
};

// Too narrow for the name of an item.
const SMALL = /^(Flask|Charm|Ring|Amulet)/;

/** One slot: the item's picture on the colour of its rarity, or the slot's name. */
function slotTile(slot, item, isSelected, actions) {
  const place = PLACES[slot] ? `at-${PLACES[slot]}` : "elsewhere";
  const tile = button(`gear-slot ${place} ${item ? item.rarity : "empty"}${isSelected ? " selected" : ""}`, null, () => actions.pick(slot));
  tile.setAttribute("aria-label", item ? `${slot}: ${item.name}` : `${slot}: nothing`);
  tile.title = slot;
  if (item) tile.append(picture(itemNames(item), "gear-picture"));
  // Under the picture: what shows when there is none.
  tile.append(el("span", "gear-name", item && !SMALL.test(slot) ? item.name.split(",")[0] : slot));
  tile.addEventListener("pointerenter", () => actions.peek(slot));
  tile.addEventListener("focus", () => actions.peek(slot));
  return tile;
}

// A "Key: value" line (Rarity, Quality, Implicits…) is a property, not a modifier.
const PROPERTY_LINE = /^[A-Za-z][A-Za-z ]*: /;

// Lines PoB2 keeps for itself: they say nothing to a player.
const INTERNAL_LINE = /^(Unique ID|Implicits|LevelReq: 0$|Quality: 0$)/;
// PoB2's markers at the start of a modifier: `{crafted}`, `{fractured}`, `{range:0.5}`…
const MARKER = /^(\{[^}]*\})+/;

/** The item text for a player, under a header that already has its name, one element per line. */
export function rawText(item) {
  let header = true; // still in the "Rarity / name / base type" lines at the top
  const lines = item.raw.split("\n").filter((line) => !INTERNAL_LINE.test(line)).map((line, index) => {
    if (/^Rarity: /.test(line)) return null;
    const isName = header && index > 0 && line !== "" && (item.name.includes(line) || line === item.base_name);
    if (index > 0 && !isName) header = false;
    if (isName) return null;
    const level = /^LevelReq: ([0-9]+)$/.exec(line);
    if (level) return el("div", "raw-line prop", `Requires level ${level[1]}`);
    const kind = index === 0 || PROPERTY_LINE.test(line) ? "prop" : "mod";
    return el("div", `raw-line ${kind}`, line.replace(MARKER, "") || " ");
  });
  return el("div", "item-raw", null, ...lines.filter(Boolean));
}

/** What the player can do with the item of `slot`. */
function itemActions(item, slot, actions) {
  if (!actions) return [];
  const nodes = [];
  if (actions.canReplace(slot)) nodes.push(button("action primary", "Find better", () => actions.go("upgrades", { slot })));
  if (item && item.rarity !== "unique") nodes.push(button("action", "Improve it", () => actions.go("craft", { slot })));
  if (item) nodes.push(button("action", "Price it", () => actions.go("market", { slot })));
  return nodes.length ? [el("div", "setting-row item-actions", ...nodes)] : [];
}

function itemPanel(item, slot, does) {
  if (!item) return el("section", "panel item-panel", null, el("h2", "panel-title", slot), el("div", "muted", "Nothing equipped."), ...itemActions(null, slot, does));
  const header = el("div", `item-header ${item.rarity}`, null, el("div", "muted small", slot), el("div", "item-name", item.name));
  if (!item.name.includes(item.base_name)) header.append(el("div", "item-base", item.base_name));
  return el("section", "panel item-panel", null, header, ...itemActions(item, slot, does), rawText(item));
}

/**
 * Builds the page for `sheet`. `does`: `{ go(page, source), canReplace(slot) }` for the player's own
 * character, null for the build they follow.
 */
export function renderItems(sheet, does) {
  const bySlot = new Map(sheet.items.map((item) => [item.slot, item]));
  const slots = slotOrder(sheet);
  const firstFilled = slots.find((slot) => bySlot.has(slot)) ?? slots[0];
  const chosen = slots.includes(selectedSlot) ? selectedSlot : firstFilled;
  const gear = el("div", "gear");
  const others = el("div", "gear-others");
  const detail = el("div", "item-detail");
  const show = (slot) => detail.replaceChildren(itemPanel(bySlot.get(slot), slot, does));
  // Hovering reads an item, as in the game; leaving comes back to the one clicked.
  const actions = {
    peek: show,
    pick(slot) {
      selectedSlot = slot;
      draw(slot);
    },
  };
  const draw = (chosenSlot) => {
    const tile = (slot) => slotTile(slot, bySlot.get(slot), slot === chosenSlot, actions);
    gear.replaceChildren(...slots.filter((slot) => PLACES[slot]).map(tile));
    others.replaceChildren(...slots.filter((slot) => !PLACES[slot]).map(tile));
    show(chosenSlot);
  };
  gear.addEventListener("pointerleave", () => show(selectedSlot ?? chosen));
  draw(chosen);
  return el("div", "split items-tab", null, el("section", "panel gear-panel", null, gear, others), detail);
}
