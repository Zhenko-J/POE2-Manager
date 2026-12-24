// The stash drawn as in the game: its tabs, then the open one, each item at its place with its
// picture, its stack and its price. Nothing here asks the app for anything: see stash.js.
//
// A tab is a grid of cells, or a drawing of its own, as the one of the currency. The second kind is
// drawn from what the app says of it, places as shares of the panel: no tab is known by name here.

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

/** Whether `tab` is a grid of cells. */
const isGrid = (tab) => tab.columns > 0 && tab.rows > 0;

/** The rounding of a measure can put the side of a place a hair outside of the panel. */
const HAIR = 0.01;

/** Whether `place` is one of `tab`: a tab can have been read again with another size. */
function fits(place, tab) {
  if (!isGrid(tab)) {
    const { x, y, w, h } = place;
    return [x, y, w, h].every(Number.isFinite) && w > 0 && h > 0 && x >= -HAIR && y >= -HAIR && x + w <= 1 + HAIR && y + h <= 1 + HAIR;
  }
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

const percent = (share) => `${(share * 100).toFixed(3)}%`;

/** Puts `node` at `place` of `tab`; without a place, where the page puts it. */
function put(node, place, tab) {
  const { style } = node;
  style.gridArea = style.left = style.top = style.width = style.height = "";
  if (!place) return;
  if (isGrid(tab)) {
    const { column, row, width, height } = place;
    node.classList.toggle("wide", width > 1);
    style.gridArea = `${row + 1} / ${column + 1} / span ${height || 1} / span ${width || 1}`;
    return;
  }
  node.classList.remove("wide");
  [style.left, style.top, style.width, style.height] = [place.x, place.y, place.w, place.h].map(percent);
}

/** Whether the middle of `place` is in `slot`. */
function isIn({ x, y, w, h }, slot) {
  const [across, down] = [x + w / 2 - slot.x, y + h / 2 - slot.y];
  return across >= 0 && down >= 0 && across < slot.w && down < slot.h;
}

/** The places of `list` on the open `page`: all of them in a tab that shows everything at once. */
const onPage = (list, page) => (list ?? []).filter((one) => page === null || one.page === page);

/** The parts of `tab` the game shows one at a time; none in most tabs. */
export const pagesOf = (tab) => (isGrid(tab) ? [] : (tab.pages ?? []));

/** Whether `item` is on `page` of `tab`. One whose page is gone is on all of them: never lost. */
export const isOnPage = (item, tab, page) => page === null || item.place.page === page || !pagesOf(tab).some(({ id }) => id === item.place.page);

/**
 * What `page` of `tab` shows, `nodes` being `{ item, node }`: the cells with a place, the places that
 * hold something not read, the slots nothing is in, and the cells of the items whose place was not seen.
 */
export function layOut(tab, page, nodes) {
  const [placed, loose] = [[], []];
  for (const one of nodes) (fits(one.item.place, tab) && (page === null || one.item.place.page === page) ? placed : loose).push(one);
  const free = new Set(isGrid(tab) ? [] : onPage(tab.slots, page).filter((slot) => fits(slot, tab)));
  /** The slot `place` is in: it was measured with care, the place in passing. Or `place` itself. */
  const settle = (place) => {
    const slot = [...free].find((one) => isIn(place, one));
    free.delete(slot);
    return slot ?? place;
  };
  for (const { item, node } of placed) put(node, settle(item.place), tab);
  const unknown = onPage(tab.unknown, page).filter((place) => fits(place, tab)).map(settle);
  for (const { node } of loose) put(node, null, tab);
  // Read from left to right and from top to bottom, whatever the order of the visits.
  const order = isGrid(tab) ? ({ row, column }) => [row, column] : ({ x, y, h }) => [Math.round((y + h / 2) * 20), x];
  placed.sort((a, b) => {
    const [[down, across], [below, beside]] = [order(a.item.place), order(b.item.place)];
    return down - below || across - beside;
  });
  return { placed: placed.map(({ node }) => node), unknown, slots: [...free], loose: loose.map(({ node }) => node) };
}

/** An empty slot of a tab with a drawing of its own. `item`: what the game keeps there. */
export function emptySlot(slot, tab) {
  const node = el("div", "stash-slot", ...(slot.item ? [picture([slot.item], "stash-picture")] : []));
  put(node, slot, tab);
  return slot.item ? tip(node, `Empty: ${slot.item}`) : node;
}

/** A place of `tab` that holds something the app has not read: the mouse has not been over it yet. */
export function unread(place, tab) {
  const node = el("div", "stash-unread", "?");
  put(node, place, tab);
  return tip(node, "Not read yet: in the game, move the mouse over it");
}

/** The frame of `tab`, empty; null when nothing says where its items are. `items`: what it holds. */
export function frame(tab, items) {
  const isFree = !isGrid(tab);
  const places = isFree ? [...(tab.slots ?? []), ...(tab.unknown ?? []), ...items.map(({ place }) => place)] : [];
  if (isFree && !places.some((place) => fits(place, tab))) return null;
  const node = el("div", isFree ? "stash-grid free" : tab.columns > NORMAL_COLUMNS ? "stash-grid large" : "stash-grid");
  node.dir = "ltr"; // the game draws it the same way in every language
  node.style.setProperty("--columns", isFree ? (tab.ratio > 0 ? tab.ratio : 1) : tab.columns);
  node.style.setProperty("--rows", isFree ? 1 : tab.rows);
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
