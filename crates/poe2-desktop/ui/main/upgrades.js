// "What to replace" page: which slots of the live character have the most to gain, which mods to look
// for, and the weighted search to open on the trade site. PoB2 computes one slot at a time,
// so results appear one by one and an item copied in game never waits for the whole gear.

import { button, change, el, modCell } from "./dom.js";
import { thumb } from "./pictures.js";

/** What the player can want most, for every tab that ranks by it. */
export const GOALS = [
  { id: "balanced", label: "Balanced" },
  { id: "damage", label: "Damage" },
  { id: "survival", label: "Survival" },
];
// Below this gain in score a decent rare is not worth the money.
const WORTH_IT = 0.02;

/** The slots to look at: every worn item, and empty slots that take jewellery or armour. */
function slotsOf(sheet) {
  const worn = new Set(sheet.items.map((item) => item.slot));
  // Without a weapon PoB2 cannot know which kind to look for (and a bow leaves one empty).
  return sheet.grid_slots.filter((slot) => worn.has(slot) || !slot.startsWith("Weapon"));
}

/** Whether the app can look for something better in `slot`. */
export const canReplace = (sheet, slot) => slotsOf(sheet).includes(slot);

/** Creates the page. `go(page, source)` opens another one; `onNews()` runs at each new result. */
export function createUpgrades(invoke, { go, onNews }) {
  let sheet = null; // the sheet the results belong to
  let goal = "balanced";
  let selected = null; // slot name; null = the best one
  let run = 0; // a newer run makes the older one stop
  let budget = "";
  const results = new Map(); // slot -> { report } or { error }

  const root = el("div", "upgrades-tab");
  const intro = el("p", "muted", "How much a new rare would change your character, slot by slot: a decent one you can buy today, and the best one you can wear, to know what to aim for.");
  const goals = el("div", "switcher goals");
  const progress = el("span", "status");
  const list = el("div", "slot-list");
  const detail = el("div");
  let drawn = {}; // the slot and the result shown in it
  // The slot the player is reading or searching for stays, even when another one comes first.
  for (const use of ["focusin", "pointerdown"]) detail.addEventListener(use, () => { selected = drawn.slot; });
  const first = el("div");
  root.append(
    first,
    intro,
    el("div", "setting-row", null, el("span", "muted", "What matters most"), goals, progress),
    el("div", "split", null, el("section", "panel list-panel", null, el("h2", "panel-title", "Every slot, the most useful first"), list), detail),
  );

  const itemIn = (slot) => sheet.items.find((item) => item.slot === slot);

  /** Best gain first; empty slots lead, unfinished and failed ones close the list. */
  function ranked() {
    const rank = (slot) => {
      const report = results.get(slot)?.report;
      if (!report) return -Infinity;
      if (!itemIn(slot)) return Infinity;
      return report.example?.gain ?? -1e6;
    };
    // Sort is stable, but Infinity - Infinity is not a number: compare, do not subtract.
    return slotsOf(sheet).sort((a, b) => (rank(a) === rank(b) ? 0 : rank(a) < rank(b) ? 1 : -1));
  }

  function summary(slot) {
    const result = results.get(slot);
    if (!result) return el("span", "gains", "…");
    if (result.error) return el("span", "gains negative", "failed");
    if (!itemIn(slot)) return el("span", "gains delta up", "empty slot");
    const example = result.report.example;
    if (!example) return el("span", "gains", "no mod helps here");
    // A swap that breaks something scores low without the worn item being good: say which it is.
    const problem = example.problems.length > 0;
    if (example.gain < WORTH_IT && !problem) return el("span", "gains", "already strong");
    const line = el("span", "gains", null, "Damage ", change(example.damage), "Survival ", change(example.survival));
    if (problem) line.append(el("span", "gap", "with a catch"));
    return line;
  }

  function row(slot, isSelected) {
    const item = itemIn(slot);
    const node = button(`slot-row upgrade-row ${item?.rarity ?? "empty"}${isSelected ? " selected" : ""}`, null, () => {
      selected = slot;
      draw();
    });
    node.append(thumb(item), el("span", "slot-label", slot), el("span", "slot-item", item?.name ?? "—"), summary(slot));
    return node;
  }

  function modTable(mods) {
    const head = el("tr", "", null, el("th", "", "Mod"), el("th", "num", "Damage"), el("th", "num", "Survival"));
    const rows = mods.map((mod) => el("tr", "", null, modCell(mod), el("td", "num", change(mod.damage)), el("td", "num", change(mod.survival))));
    return el("table", "stat-table", null, el("thead", "", null, head), el("tbody", "", null, ...rows));
  }

  /** A made-up item: what it changes, then what each of its affixes brings. */
  function madeUp(title, item) {
    if (!item) return [];
    return [
      el("h3", "stat-group-title", title),
      el("p", "", null, "Damage ", change(item.damage), ", survival ", change(item.survival)),
      modTable(item.mods),
      ...item.problems.map((text) => el("p", "gap", `Watch out: ${text}`)),
    ];
  }

  function searchRow(report) {
    const input = el("input", "text-input budget");
    input.id = "budget";
    input.type = "number";
    input.min = "0";
    input.placeholder = "no limit";
    input.value = budget;
    input.addEventListener("input", () => {
      budget = input.value;
    });
    const label = el("label", "muted", "Budget, in exalted");
    label.htmlFor = input.id;
    const status = el("p", "status");
    const buttons = [];
    const open = async (query, opened) => {
      for (const node of buttons) node.disabled = true;
      status.className = "status";
      status.textContent = "Opening your browser…";
      try {
        await invoke("open_upgrade_search", { query, maxExalted: Number(budget) || null });
        status.textContent = opened;
      } catch (error) {
        status.className = "status error";
        status.textContent = String(error).slice(0, 200);
      }
      for (const node of buttons) node.disabled = false;
    };
    if (report.simple_query) {
      buttons.push(button("action primary", "Decent rares, the cheapest first", () => open(report.simple_query, "Opened in your browser: items with most of the mods of the decent rare below, the cheapest first.")));
    }
    if (report.best_query) {
      buttons.push(button("action", "Close to the best, the cheapest first", () => open(report.best_query, "Opened in your browser: items with most of the best item's mods, cheapest first. No result means nobody sells one now.")));
    }
    buttons.push(button("action", "The best for my build (sign in there first)", () => open(report.query, "Opened in your browser: the best items for your build come first. If the site says the query is too complex, sign in there and reload the page.")));
    return el("div", "trade-search", null, el("h3", "stat-group-title", "Look for one on the trade site, in your browser"), el("div", "setting-row", null, label, input), el("div", "setting-row", null, ...buttons), status);
  }

  /** The slots that come next, for the home page. */
  function nextOnes(slots) {
    const rows = slots.filter((slot) => {
      const report = results.get(slot)?.report;
      return report && (!itemIn(slot) || (report.example?.gain ?? 0) >= WORTH_IT);
    });
    if (!rows.length) return [];
    const row = (slot) => {
      const item = itemIn(slot);
      const node = button(`slot-row upgrade-row ${item?.rarity ?? "empty"}`, null, () => go("upgrades", { slot }));
      node.append(thumb(item), el("span", "slot-label", slot), el("span", "slot-item", item?.name ?? "—"), summary(slot));
      return node;
    };
    return [el("h3", "stat-group-title", "Then"), el("div", "slot-list", ...rows.slice(0, 3).map(row))];
  }

  /** The answer in one panel: which slot first, what it brings, and the search. `more`: also what comes next. */
  function verdict({ more = false } = {}) {
    const panel = (title, ...parts) => el("section", "panel todo", el("h2", "panel-title", title), ...parts);
    const total = sheet ? slotsOf(sheet).length : 0;
    const slot = sheet && ranked()[0];
    const report = slot && results.get(slot)?.report;
    const pending = results.size < total;
    if (!report) return panel("What to replace first", el("p", "muted", pending ? "PoB2 is testing better items on each slot…" : "PoB2 could not test your gear."));
    const item = itemIn(slot);
    const { example } = report;
    const parts = [];
    if (pending) {
      // No button yet: another slot would take its place under the pointer.
      return panel(
        "Looking for what to replace first…",
        el("p", "muted", `Slots checked: ${results.size} of ${total}`),
        el("p", "", el("span", "", "Best so far:"), " ", el("b", "", slot), " ", el("span", "muted", item?.name ?? "empty slot")),
      );
    }
    if (item && !example?.problems.length && (example?.gain ?? 0) < WORTH_IT) {
      return panel("Your gear is already strong", ...parts, el("p", "muted", "No single decent rare changes much. Aim for the best items below, or improve one you wear."), el("div", "setting-row", button("action", "Improve an item", () => go("craft"))));
    }
    const name = el("div", `slot-row plain ${item?.rarity ?? "empty"}`, thumb(item), el("b", "", slot), el("span", "slot-item", item?.name ?? "empty slot"));
    parts.push(name);
    const brings = (value) => (Math.abs(value ?? 0) < 0.05 ? el("span", "muted", "no change") : change(value));
    if (example) parts.push(el("p", "", el("span", "", "What a decent rare you can buy would bring:"), " ", el("span", "", "Damage"), " ", brings(example.damage), " · ", el("span", "", "Survival"), " ", brings(example.survival)));
    if (example?.problems.length) parts.push(...example.problems.map((text) => el("p", "gap", `Watch out: ${text}`)));
    const actions = el("div", "setting-row", button("action primary", "Find better", () => go("upgrades", { slot })));
    if (item && item.rarity !== "unique") actions.append(button("action", "Improve it", () => go("craft", { slot })));
    return panel(item ? "Replace this first" : "Fill this empty slot first", ...parts, actions, ...(more ? nextOnes(ranked().slice(1)) : []));
  }

  function slotPanel(slot) {
    const result = results.get(slot);
    const title = el("h2", "panel-title", slot);
    if (!result) return el("section", "panel", null, title, el("p", "muted", "PoB2 is testing mods on this slot…"));
    if (result.error) return el("section", "panel", null, title, el("p", "negative", result.error));
    const { report } = result;
    const item = itemIn(slot);
    const parts = [title];
    if (report.query) parts.push(searchRow(report));
    if (item?.rarity === "unique") {
      parts.push(el("p", "gap", "You wear a unique here. Its special effect may matter more than these numbers: check before you replace it."));
    }
    parts.push(...madeUp("A decent rare", report.example), ...madeUp("The best you can wear", report.best));
    if (slot === "Boots") parts.push(el("p", "muted", "Movement speed is not counted in these numbers: look for it as well."));
    if (report.mods.length) {
      parts.push(
        el("h3", "stat-group-title", "Mods to look for, one by one"),
        el("p", "muted small", "Measured on a blank item: the item you wear may already have the mod. The two items above are compared with what you wear."),
        modTable(report.mods),
      );
    } else parts.push(el("p", "muted", "PoB2 found no mod that helps here."));
    return el("section", "panel", null, ...parts);
  }

  function draw() {
    const order = ranked();
    const chosen = order.includes(selected) ? selected : order[0];
    first.replaceChildren(verdict());
    onNews();
    goals.replaceChildren(
      ...GOALS.map(({ id, label }) =>
        button(id === goal ? "choice active" : "choice", label, () => {
          if (id === goal) return;
          goal = id;
          start();
        }),
      ),
    );
    list.replaceChildren(...order.map((slot) => row(slot, slot === chosen)));
    // The results of the other slots must not take the budget field away while the player types.
    const result = results.get(chosen);
    if (drawn.slot !== chosen || drawn.result !== result) {
      drawn = { slot: chosen, result };
      detail.replaceChildren(slotPanel(chosen));
    }
  }

  async function start() {
    const current = ++run;
    results.clear();
    drawn = {};
    const slots = slotsOf(sheet);
    draw();
    for (const [index, slot] of slots.entries()) {
      progress.textContent = `Checking ${index + 1} of ${slots.length}…`;
      let result;
      try {
        result = { report: await invoke("get_slot_upgrades", { slotName: slot, goal }) };
      } catch (error) {
        result = { error: String(error) };
      }
      if (current !== run) return; // another build or goal has taken over
      results.set(slot, result);
      draw();
    }
    progress.textContent = "";
  }

  return {
    /** The page for the player's `sheet`; computes again when the character has changed. */
    show(live) {
      if (live !== sheet) {
        sheet = live;
        start();
      }
      return root;
    },
    /** Opens a slot. */
    work({ slot }) {
      selected = slot;
      draw();
    },
    /** The answer in one panel, for the home page. */
    verdict,
  };
}
