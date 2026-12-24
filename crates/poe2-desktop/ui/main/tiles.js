// Small square pictures of items and gems, on the colour of their rarity, as in the Gear page.
// A picture that is missing leaves the name in its place.

import { el } from "./dom.js";
import { itemNames, picture } from "./pictures.js";

function tile(className, names, name) {
  return el("span", `gear-slot gear-tile ${className}`, picture(names, "gear-picture"), el("span", "gear-name", name));
}

/** The picture of a worn item, or an empty place. `slot`: what to write when there is none. */
export function itemTile(item, slot) {
  if (!item) return el("span", "gear-slot gear-tile empty");
  const node = tile(item.rarity, itemNames(item), slot.replace(/ \d+$/, ""));
  node.title = [item.name, ...item.mods.map(({ text }) => text)].join("\n"); // the whole item on hover
  return node;
}

export const gemTile = (name) => tile("gem", [name], name);

/** Tells what a picture without text shows, to a screen reader and on hover. */
export function named(node, label) {
  node.title ||= label;
  node.setAttribute("role", "img");
  node.setAttribute("aria-label", label);
  return node;
}

/** From the player's to the target's; it turns with the reading direction (builds.css). */
export function arrow() {
  const node = el("span", "arrow", "→");
  node.setAttribute("aria-hidden", "true");
  return node;
}

/** The three dots that move while the app works. */
export function working(text) {
  const dots = el("span", "dots", el("i"), el("i"), el("i"));
  dots.setAttribute("aria-hidden", "true");
  const node = el("p", "working", dots, el("span", "", text));
  node.setAttribute("role", "status");
  return node;
}
