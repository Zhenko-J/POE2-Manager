// The keys of the game, as printed on the keyboard, wherever a page names one.

import { el } from "./dom.js";

let labels = null; // action -> label, null when it has no key; null until read
const shown = new Set(); // WeakRef of the names on the pages

function write(node) {
  node.textContent = labels ? (labels[node.dataset.key] ?? "no key yet") : "…";
}

/** The key of `action` ("check", "prices", "army", "hideout"); it follows the settings. */
export function keyCap(action) {
  const node = el("kbd");
  node.dataset.key = action;
  write(node);
  shown.add(new WeakRef(node));
  return node;
}

/** Whether the player has a key for `action`. */
export const hasKey = (action) => Boolean(labels?.[action]);

/** Takes the answer of `get_keys`. */
export function setKeys(keys) {
  labels = Object.fromEntries(keys.map(({ action, label }) => [action, label]));
  for (const ref of shown) {
    const node = ref.deref();
    if (node) write(node);
    else shown.delete(ref);
  }
}
