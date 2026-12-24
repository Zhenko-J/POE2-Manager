// The navigation (ADR-0021): a short rail named after what the player wants to do, around the
// comparison of their character with a build, and a row for the pages of the open section.

import { button, el } from "./dom.js";
import { icon } from "./icons.js";

const SECTIONS = [
  { id: "home", label: "Home", pages: [{ id: "home", label: "Home" }] },
  {
    id: "compare",
    label: "Compare",
    pages: [
      { id: "compare", label: "Differences" },
      { id: "tree", label: "Passive tree" },
      { id: "items", label: "Gear" },
      { id: "skills", label: "Skills" },
    ],
  },
  {
    id: "upgrade",
    label: "Upgrade",
    pages: [
      { id: "upgrades", label: "Find better" },
      { id: "craft", label: "Craft" },
    ],
  },
  {
    id: "prices",
    label: "Prices",
    pages: [{ id: "market", label: "Price check" }],
  },
  { id: "stash", label: "Stash", pages: [{ id: "stash", label: "Stash" }] },
  {
    id: "more",
    label: "More",
    pages: [
      { id: "more", label: "More" },
      { id: "guide", label: "Campaign" },
      { id: "loot", label: "Loot filter" },
      { id: "army", label: "Army" },
      { id: "ask", label: "Ask AI" },
    ],
  },
  { id: "settings", label: "Settings", last: true, pages: [{ id: "settings", label: "Settings" }] },
];

const lastPage = new Map(); // section -> the page left open there

const sectionOf = (page) => SECTIONS.find((section) => section.pages.some((one) => one.id === page));

function entry(className, current, onClick, ...parts) {
  const node = button(current ? `${className} active` : className, null, onClick);
  node.append(...parts);
  if (current) node.setAttribute("aria-current", "page");
  return node;
}

/** Draws the rail and the row of pages; `onSelect(page)` runs on a click. */
export function renderTabs(root, pagesRoot, active, onSelect) {
  const open = sectionOf(active);
  // "More" always shows its choices again: what was open there is one of several tools.
  if (open.id !== "more") lastPage.set(open.id, active);
  const used = document.activeElement?.dataset;
  const [section, page] = [used?.section, used?.page];
  root.replaceChildren(
    ...SECTIONS.map((one) => {
      const node = entry("tab", one === open, () => onSelect(lastPage.get(one.id) ?? one.pages[0].id), icon(one.id), el("span", "", one.label));
      node.dataset.section = one.id;
      if (one.last) node.classList.add("tab-last");
      return node;
    }),
  );
  pagesRoot.hidden = open.pages.length < 2 || active === "more";
  pagesRoot.setAttribute("aria-label", open.label);
  pagesRoot.replaceChildren(
    ...open.pages
      .filter((one) => one.id !== "more")
      .map((one) => {
        const node = entry("page-tab", one.id === active, () => onSelect(one.id), one.label);
        node.dataset.page = one.id;
        return node;
      }),
  );
  // Drawn again under the keyboard: it stays where it was.
  if (section) root.querySelector(`[data-section="${section}"]`)?.focus();
  else if (page) pagesRoot.querySelector(`[data-page="${page}"]`)?.focus();
}
