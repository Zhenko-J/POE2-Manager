// The stash drawn as in the game: its tabs, then the open one, each item at its place with its
// picture, its stack and its price. Nothing here asks the app for anything: see stash.js.

import { el, tip } from "./dom.js";
import { icon } from "./icons.js";
import { picture } from "./pictures.js";

/** The entry before the tabs, and the one of the items no tab holds. */
export const ALL = "all";
export const NOWHERE = "nowhere";

/** Above this many columns the cells are half the size, as in the large tabs of the game. */
const NORMAL_COLUMNS = 12;

const few = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
const many = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

/** At most four signs: a cell has no room for more. */
function short(value) {
  if (value >= 10_000) return `${many.format(value / 1000)}k`;
  if (value >= 1000) return `${few.format(value / 1000)}k`;
  return (value >= 10 ? many : few).format(value);
}

/** What `items` are worth together, `{ value, unit }`: in divine orbs when it makes one, null for nothing. */
export function worthOf(items) {
  const sum = (currency) => items.reduce((all, item) => all + (item.price?.[currency] ?? 0), 0);
  const [divine, exalted] = [sum("divine"), sum("exalted")];
  if (divine >= 1) return { value: divine, unit: "divine" };
  return exalted >= 0.05 ? { value: exalted, unit: "exalted" } : null;
}

/** The same in words, as the prices the app answers. */
export const inWords = ({ value, unit }) => `${value.toFixed(value < 100 ? 1 : 0)} ${unit}`;

const SHORT_UNITS = { divine: "div", exalted: "ex" };

/** A price in the smallest room, with the letters players write: two orbs look too much alike this small. */
function tag({ value, unit }, className) {
  const letters = el("span", "stash-unit", SHORT_UNITS[unit]);
  letters.translate = false;
  const little = unit === "exalted" && value < 1 ? " little" : "";
  return el("span", `${className} ${unit}${little}`, el("span", "stash-number", short(value)), letters);
}

/** Names the picture of an item may be listed under. The name of a rare is drawn at random: only its base has one. */
export const pictured = (item) => (item.rarity === "rare" ? [item.base] : [item.title, item.base]);

/** Whether `place` is a cell of `tab`: a tab can have been read again with another size. */
function fits(place, tab) {
  if (!Number.isInteger(place.column) || !Number.isInteger(place.row)) return false;
  return place.column >= 0 && place.row >= 0 && place.column + (place.width || 1) <= tab.columns && place.row + (place.height || 1) <= tab.rows;
}

/** The items of each tab by its id, `NOWHERE` for those without one, or in a tab that is gone. */
export function sortOut(items, tabs) {
  const held = new Map(tabs.map((tab) => [tab.id, []]));
  const nowhere = [];
  for (const item of items) (held.get(item.place?.tab) ?? nowhere).push(item);
  if (nowhere.length) held.set(NOWHERE, nowhere);
  return held;
}

/** What the player reads under the pointer. */
function said(item, better) {
  const name = item.count > 1 ? `${item.title} × ${item.count}` : item.title;
  return [name, item.base, item.price?.headline ?? (item.waiting ? "Looking for its price…" : "No price"), better && "Better than what you wear"].filter(Boolean).join("\n");
}

/** One item, without its place. `better`: it beats what is worn. */
export function cell(item, better, onPick) {
  const node = el("button", `stash-cell ${item.rarity}${better ? " better" : ""}`, picture(pictured(item).filter(Boolean), "stash-picture"), icon(item.rarity === "other" ? "prices" : "gear"));
  node.type = "button";
  node.addEventListener("click", onPick);
  if (item.count > 1) node.append(el("span", "stash-count", many.format(item.count)));
  if (better) node.append(icon("upgrade", "stash-up"));
  const worth = worthOf([item]);
  if (worth) node.append(tag(worth, "stash-tag"));
  else if (item.waiting) node.append(el("span", "stash-tag waiting", "…"));
  node.setAttribute("aria-label", item.title);
  return tip(node, said(item, better));
}

/**
 * The cells of `tab`, `nodes` being `{ item, node }`: the grid, then the ones the tab holds without
 * a place in a grid (the tabs for currency are not one).
 */
export function layOut(tab, nodes) {
  const [placed, loose] = [[], []];
  for (const one of nodes) (tab && fits(one.item.place, tab) ? placed : loose).push(one);
  for (const { item, node } of placed) {
    const { column, row, width, height } = item.place;
    node.classList.toggle("wide", width > 1);
    node.style.gridArea = `${row + 1} / ${column + 1} / span ${height || 1} / span ${width || 1}`;
  }
  for (const { node } of loose) node.style.gridArea = "";
  // Read from left to right and from top to bottom, whatever the order of the visits.
  placed.sort((a, b) => a.item.place.row - b.item.place.row || a.item.place.column - b.item.place.column);
  return { placed: placed.map(({ node }) => node), loose: loose.map(({ node }) => node) };
}

/** The places of `tab` that hold something the app has not read: the mouse has not been over it yet. */
export function unread(tab) {
  return (tab.unknown ?? []).filter((place) => fits(place, tab)).map(({ column, row, width, height }) => {
    const node = el("div", "stash-unread", "?");
    node.style.gridArea = `${row + 1} / ${column + 1} / span ${height || 1} / span ${width || 1}`;
    return tip(node, "Not read yet: in the game, move the mouse over it");
  });
}

/** The frame of the grid of `tab`, empty. */
export function frame(tab) {
  const node = el("div", tab.columns > NORMAL_COLUMNS ? "stash-grid large" : "stash-grid");
  node.dir = "ltr"; // the game draws it the same way in every language
  node.style.setProperty("--columns", tab.columns);
  node.style.setProperty("--rows", tab.rows);
  return node;
}

/**
 * Moves the keyboard from one cell of `root` to the nearest one in the direction of an arrow: a full
 * tab would take hundreds of presses on Tab. Only one cell is on the way of Tab (see `reach`).
 */
export function followArrows(root) {
  root.addEventListener("keydown", (event) => {
    const [x, y] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key] ?? [0, 0];
    const from = event.target.closest(".stash-cell");
    if (!from || (!x && !y)) return;
    event.preventDefault();
    const middle = (node) => {
      const at = node.getBoundingClientRect();
      return [at.left + at.width / 2, at.top + at.height / 2];
    };
    const [left, top] = middle(from);
    let [nearest, distance] = [null, Infinity];
    for (const node of root.querySelectorAll(".stash-cell")) {
      const [across, down] = [middle(node)[0] - left, middle(node)[1] - top];
      const along = across * x + down * y;
      const aside = Math.abs(x ? down : across);
      if (node === from || along < 1 || aside > along * 2) continue;
      const far = along + aside * 2;
      if (far < distance) [nearest, distance] = [node, far];
    }
    if (!nearest) return;
    reach(root, nearest);
    nearest.focus();
  });
}

/** Makes `chosen` (or the first cell) the one that Tab stops on. */
export function reach(root, chosen) {
  const cells = [...root.querySelectorAll(".stash-cell")];
  const stop = cells.includes(chosen) ? chosen : cells[0];
  for (const node of cells) node.tabIndex = node === stop ? 0 : -1;
}

/** One entry of the row of tabs: its name (a node) and what it is worth, or how many `items` the filter found there. */
export function tabEntry({ id, name, items }, isOpen, isFiltered, onOpen) {
  const node = el("button", `stash-tab${isOpen ? " active" : ""}${isFiltered && !items.length ? " off" : ""}`, name);
  node.type = "button";
  node.dataset.tab = id;
  node.setAttribute("aria-pressed", String(isOpen));
  node.addEventListener("click", onOpen);
  const worth = worthOf(items);
  if (isFiltered) node.append(el("span", "tag", many.format(items.length)));
  else if (worth) node.append(tag(worth, "stash-tab-worth"));
  return node;
}
