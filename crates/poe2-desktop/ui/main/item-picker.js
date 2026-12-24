// Which item to work on: a strip of pictures for the worn ones, the last one checked in the game,
// or a pasted text. Always in view, so another item is one click away. A source is `{ slot }`,
// `{ last: true }` or `{ text }`; `{ slot, text }` is a worn item after a change.

import { button, el, help, iconButton } from "./dom.js";
import { icon } from "./icons.js";
import { itemNames, picture } from "./pictures.js";

const HOW_TO_COPY = "In the game: hover the item and press Ctrl+Alt+C. Here: Ctrl+V.";

/** Creates the picker; `onPick(source)` runs on each choice. */
export function createItemPicker({ onPick }) {
  const worn = el("div", "picker-list");
  worn.setAttribute("role", "group");
  worn.setAttribute("aria-label", "One you wear");
  // One line high: what is pasted leaves at once.
  const paste = el("textarea", "text-input picker-paste");
  paste.rows = 1;
  paste.placeholder = "Paste a copied item";
  paste.setAttribute("aria-label", "Text of an item copied from the game");
  paste.addEventListener("input", () => {
    const text = paste.value;
    if (!text.trim()) return;
    paste.value = ""; // the next item must not be added to this one
    onPick({ text });
  });
  const last = iconButton("bag", "The last item I checked in game", () => onPick({ last: true }), "picker-last");
  const node = el("section", "panel item-picker", worn, el("div", "picker-other", last, paste, help(HOW_TO_COPY)));

  function tile(item, isPicked) {
    const one = button(`picker-item ${item.rarity}${isPicked ? " selected" : ""}`, null, () => onPick({ slot: item.slot }));
    one.append(picture(itemNames(item), "picker-picture"), icon("gear"));
    one.dataset.pick = item.slot;
    one.title = `${item.slot}\n${item.name}`;
    one.setAttribute("aria-label", `${item.slot}: ${item.name}`);
    one.setAttribute("aria-pressed", String(isPicked));
    return one;
  }

  /** Shows `items` as the worn ones, and which of them is `source`. */
  function draw(items, source) {
    const used = document.activeElement?.dataset?.pick;
    worn.replaceChildren(...items.map((item) => tile(item, item.slot === source?.slot)));
    last.classList.toggle("selected", Boolean(source?.last));
    // Drawn again under the keyboard: it stays where it was.
    if (used) [...worn.children].find((one) => one.dataset.pick === used)?.focus();
  }

  return { node, draw };
}
