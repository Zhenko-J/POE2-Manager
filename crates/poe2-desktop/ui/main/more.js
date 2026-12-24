// "More": the tools that serve now and then, each with the few words that say what it is for.

import { button, el } from "./dom.js";
import { icon } from "./icons.js";

const TOOLS = [
  ["guide", "campaign", "Campaign", "Where to go next, bonuses you missed"],
  ["loot", "loot", "Loot filter", "Loot labels that follow the prices"],
  ["army", "army", "Army", "Your chance to win a Conquerors battle"],
  ["ask", "ask", "Ask AI", "Optional: with your own AI account"],
];

/** Builds the page; `go(page)` opens a tool. */
export function renderMore(go) {
  return el(
    "div",
    "more-tab",
    ...TOOLS.map(([page, picture, name, use]) => {
      const node = button("tile", null, () => go(page));
      node.dataset.page = page;
      node.append(icon(picture), el("span", "tile-name", name), el("span", "muted", use));
      return node;
    }),
  );
}
