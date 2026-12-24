// A build alone, while there is nothing to compare it with: its main numbers, its gear, its gems,
// its passive tree.

import { short } from "./compare.js";
import { button, el, swap } from "./dom.js";
import { renderItems } from "./items.js";
import { renderSkills } from "./skills.js";
import { working } from "./tiles.js";
import { renderTree, sameTree } from "./tree.js";

const TABS = [["gear", "Gear"], ["gems", "Gems"], ["tree", "Passive tree"]];

/** The main numbers, those the build has: enough to see at once that the right one was pasted. */
function mainNumbers({ combined_dps: damage, defences: d }) {
  const all = [["Damage", damage], ["Survival", d.total_ehp], ["Life", d.life], ["Energy Shield", d.energy_shield], ["Mana", d.mana]];
  const known = all.filter(([, value]) => Math.round(value) > 0);
  return known.map(([label, value]) => el("div", "meter", el("span", "meter-label", label), el("span", "meter-value", short(value))));
}

export function createLook(invoke) {
  let shown = { kind: null, sheet: null, pages: new Map() }; // the build and its pages already drawn
  let open = "gear";
  const choices = TABS.map(([id, label]) => button("choice", label, () => {
    open = id;
    draw();
  }));
  const tabs = el("div", "switcher look-tabs", ...choices);
  const body = el("div");
  const numbers = el("div", "meters");
  const drawnTrees = new WeakMap(); // page -> the tree drawn in it
  const whose = el("h2", "look-title");
  const node = el("div", "look", whose, numbers, tabs, body);

  /** Reads the tree into `page`. The drawing stays (zoom, place) when the passives are the same. */
  function readTree(kind, page) {
    invoke(kind === "live" ? "get_live_tree" : "get_target_tree")
      .then((tree) => {
        if (!sameTree(drawnTrees.get(page), tree)) swap(page, renderTree(tree, null));
        drawnTrees.set(page, tree);
      })
      .catch((error) => {
        drawnTrees.delete(page);
        swap(page, el("div", "card error-card", String(error)));
      });
  }

  /** The tree is heavy: read when its tab is opened. */
  function treePage({ kind }) {
    const page = el("div", "look-tree", working("Reading the passive tree…"));
    readTree(kind, page);
    return page;
  }

  function draw() {
    TABS.forEach(([id], index) => {
      choices[index].classList.toggle("active", id === open);
      choices[index].setAttribute("aria-pressed", String(id === open));
    });
    const { sheet, kind, pages } = shown;
    if (!pages.has(open)) pages.set(open, open === "gear" ? renderItems(sheet, null) : open === "gems" ? renderSkills(sheet, kind) : treePage(shown));
    swap(body, pages.get(open));
  }

  return {
    /** `kind`: "live" or "target". */
    show(kind, sheet) {
      if (sheet !== shown.sheet) {
        const tree = kind === shown.kind ? shown.pages.get("tree") : undefined;
        shown = { kind, sheet, pages: new Map(tree ? [["tree", tree]] : []) };
        if (tree) readTree(kind, tree);
        whose.textContent = kind === "live" ? "My character" : "Target build";
        swap(numbers, ...mainNumbers(sheet));
      }
      draw();
      return node;
    },
  };
}
