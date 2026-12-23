// Which item to work on: a worn one, the last one checked in the game, or a pasted text.
// A source is `{ slot }`, `{ last: true }` or `{ text }`. Once chosen, the list folds into one
// line: the answer gets the room.

import { button, el } from "./dom.js";
import { thumb } from "./pictures.js";

/** Creates the picker; `onPick(source)` runs on each choice. */
export function createItemPicker({ onPick }) {
  let unfolded = false;
  let last = null; // the arguments of the last drawing
  const node = el("section", "panel item-picker");
  const list = el("div", "picker-list");
  const paste = el("textarea", "text-input craft-paste");
  paste.placeholder = "Hover the item in game, press Ctrl+Alt+C, then paste here with Ctrl+V";
  paste.setAttribute("aria-label", "Text of an item copied from the game");
  paste.addEventListener("input", () => {
    const text = paste.value;
    if (!text.trim()) return;
    paste.value = ""; // the next item must not be added to this one
    pick({ text });
  });

  function pick(source) {
    unfolded = false;
    onPick(source);
  }

  function line(items, source) {
    const item = source.slot && !source.text && items.find((one) => one.slot === source.slot);
    const name = item
      ? [thumb(item), el("span", "slot-label", item.slot), el("span", "slot-item", item.name)]
      : [el("span", "slot-item", source.last ? "The last item I checked in game" : "An item not worn")];
    return el(
      "div",
      "picker-line",
      el("div", `slot-row plain ${item?.rarity ?? "normal"}`, ...name),
      button("action", "Change item", () => {
        unfolded = true;
        draw(...last);
      }),
    );
  }

  /** Shows `items` as the worn ones, and which of them is `source`. */
  function draw(items, source) {
    last = [items, source];
    if (source && !unfolded) {
      node.replaceChildren(line(items, source));
      return;
    }
    list.replaceChildren(
      ...items.map((item) => {
        const row = button(`slot-row ${item.rarity}`, null, () => pick({ slot: item.slot }));
        row.append(thumb(item), el("span", "slot-label", item.slot), el("span", "slot-item", item.name));
        return row;
      }),
    );
    node.replaceChildren(
      el("h2", "panel-title", "Which item?"),
      el(
        "div",
        "picker-parts",
        el("div", "", el("h3", "stat-group-title", "One you wear"), list),
        el("div", "picker-another", el("h3", "stat-group-title", "Another one"), el("div", "picker-other", button("action", "The last item I checked in game", () => pick({ last: true })), paste)),
      ),
    );
  }

  return { node, draw, fold: () => { unfolded = false; } };
}
