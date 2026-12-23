// The sections of the app, named after what the player wants to do, and the pages of each. A
// section with one page has no second row.

import { button } from "./dom.js";

export const SECTIONS = [
  { id: "home", label: "Home", pages: [{ id: "home", label: "Home" }] },
  {
    id: "character",
    label: "My character",
    pages: [
      { id: "items", label: "Gear" },
      { id: "skills", label: "Skills" },
      { id: "tree", label: "Passive tree" },
    ],
  },
  {
    id: "progress",
    label: "Get stronger",
    pages: [
      { id: "upgrades", label: "What to replace" },
      { id: "craft", label: "Improve an item" },
      { id: "compare", label: "Follow a build" },
    ],
  },
  {
    id: "prices",
    label: "Prices and loot",
    pages: [
      { id: "market", label: "Price an item" },
      { id: "stash", label: "Items I checked" },
      { id: "loot", label: "Loot filter" },
    ],
  },
  {
    id: "campaign",
    label: "Campaign",
    pages: [
      { id: "guide", label: "Guide" },
      { id: "army", label: "Army" },
    ],
  },
  { id: "ask", label: "Ask AI", aside: true, pages: [{ id: "ask", label: "Ask AI" }] },
  { id: "settings", label: "Settings", aside: true, pages: [{ id: "settings", label: "Settings" }] },
];

const lastPage = new Map(); // section -> the page left open there

const sectionOf = (page) => SECTIONS.find((section) => section.pages.some((one) => one.id === page));

function entry(className, label, current, onClick) {
  const node = button(current ? `${className} active` : className, label, onClick);
  if (current) node.setAttribute("aria-current", "page");
  return node;
}

/** Draws both rows; `onSelect(page)` runs on a click. */
export function renderTabs(root, pagesRoot, active, onSelect) {
  const open = sectionOf(active);
  lastPage.set(open.id, active);
  root.replaceChildren(
    ...SECTIONS.map((section) => {
      const node = entry("tab", section.label, section === open, () => onSelect(lastPage.get(section.id) ?? section.pages[0].id));
      node.dataset.section = section.id;
      if (section.aside) node.classList.add("tab-aside");
      return node;
    }),
  );
  pagesRoot.hidden = open.pages.length < 2;
  pagesRoot.setAttribute("aria-label", open.label);
  pagesRoot.replaceChildren(
    ...open.pages.map((page) => {
      const node = entry("page-tab", page.label, page.id === active, () => onSelect(page.id));
      node.dataset.page = page.id;
      return node;
    }),
  );
}
