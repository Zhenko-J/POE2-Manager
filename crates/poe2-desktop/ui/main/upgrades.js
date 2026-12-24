// "Find better" page: which slots of the player's character have the most to gain, and what to put
// there. One choice (an item to buy now, the best possible, mod by mod) drives the gain, the search
// opened on the trade site and the table. PoB2 tests one slot at a time, so results appear one by
// one and an item copied in game never waits for the whole gear.

import { button, change, el, empty, failed, gain, help, loading, modCell, segments, swap, tip } from "./dom.js";
import { icon } from "./icons.js";
import { isSame } from "./items.js";
import { itemNames, picture } from "./pictures.js";

/** What the player can want most, for every tab that ranks by it. */
export const GOALS = [
  { id: "balanced", label: "Balanced" },
  { id: "damage", label: "Damage", icon: "damage" },
  { id: "survival", label: "Survival", icon: "survival" },
];
// Below this gain in score a decent rare is not worth the money.
const WORTH_IT = 0.02;

/** What to look for in a slot. `query`: the search of the report that goes with it. */
const VIEWS = [
  { id: "example", label: "To buy now", query: "simple_query", about: "The cheapest rares with most of these mods." },
  { id: "best", label: "Best possible", query: "best_query", about: "What to aim for: few are for sale." },
  { id: "mods", label: "Mod by mod", query: "query", about: "Everything for sale, the best for your build first." },
];

// Where a slot stands, when its gain alone does not say it.
const TAGS = {
  failed: ["warning", "failed"],
  vacant: ["add", "empty slot"],
  useless: ["close", "no mod helps here"],
  strong: ["check", "already strong"],
  catch: ["warning", "with a catch"],
};

/** The slots to look at: every worn item, and empty slots that take jewellery or armour. */
function slotsOf(sheet) {
  const worn = new Set(sheet.items.map((item) => item.slot));
  // Without a weapon PoB2 cannot know which kind to look for (and a bow leaves one empty).
  return sheet.grid_slots.filter((slot) => worn.has(slot) || !slot.startsWith("Weapon"));
}

/** Whether the app can look for something better in `slot`. */
export const canReplace = (sheet, slot) => slotsOf(sheet).includes(slot);

/** The picture of a worn item on the colour of its rarity. */
function tile(item, className) {
  const shown = item ? [picture(itemNames(item), "picker-picture"), icon("gear")] : [icon("add")];
  return el("span", `picker-item ${className} ${item?.rarity ?? "vacant"}`, ...shown);
}

/** The name of an item without its base, which the picture shows; nothing for an empty slot. */
const nameOf = (item) => (item ? [el("span", "slot-item", item.name.split(",")[0])] : []);

function tagOf(state) {
  if (!TAGS[state]) return [];
  const [name, text] = TAGS[state];
  return [el("span", `tag upgrades-tag ${state}`, icon(name), el("span", "", text))];
}

function modTable(mods) {
  const number = (name, label) => {
    const cell = el("th", "num", icon(name), el("span", "sr-only", label));
    cell.title = label;
    return cell;
  };
  const head = el("tr", "", el("th", "", "Each mod alone"), number("damage", "Damage"), number("survival", "Survival"));
  const rows = mods.map((mod) => el("tr", "", modCell(mod), el("td", "num", change(mod.damage)), el("td", "num", change(mod.survival))));
  return el("table", "stat-table upgrades-mods", el("thead", "", head), el("tbody", "", ...rows));
}

/** Creates the page. `go(page, source)` opens another one; `onNews()` runs at each new result. */
export function createUpgrades(invoke, { go, targetItem, onNews }) {
  let sheet = null; // the sheet the results belong to
  let goal = "balanced";
  let selected = null; // slot name; null = the best one
  let view = "example"; // what to look for, kept from one slot to the next
  let run = 0; // a newer run makes the older one stop
  const results = new Map(); // slot -> { report } or { error }
  const rows = new Map(); // slot -> its line, kept so that the keyboard stays on it
  let wasTyping = false; // the budget, when its panel was drawn again
  let drawn = {}; // the slot, the result and the view shown on the right

  const goals = el("div");
  const count = el("span", "status");
  const bar = el("progress", "upgrades-bar");
  bar.setAttribute("aria-label", "Testing your gear");
  const progress = el("div", "row upgrades-progress", bar, count);
  const list = el("div", "slot-list upgrades-list");
  list.setAttribute("role", "group");
  list.setAttribute("aria-label", "Every slot, the most useful first");
  const ranking = el("section", "panel upgrades-ranking", list);
  const detail = el("section", "panel upgrades-detail");
  const body = el("div", "upgrades-body");
  const root = el("div", "upgrades-tab stack", el("div", "row upgrades-top", goals, progress), body);
  // One field for every slot: what is typed in it survives whatever is drawn around it.
  const budget = el("input", "text-input upgrades-budget");
  budget.id = "budget";
  budget.type = "number";
  budget.min = "0";
  budget.placeholder = "no limit";
  // The slot the player is reading or searching for stays, even when another one comes first.
  for (const use of ["focusin", "pointerdown", "wheel"]) {
    detail.addEventListener(use, () => { selected = drawn.slot; }, { passive: true });
  }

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

  /** `pending`, one of `TAGS`, or `better` when a decent rare simply helps. */
  function stateOf(slot) {
    const result = results.get(slot);
    if (!result) return "pending";
    if (result.error) return "failed";
    if (!itemIn(slot)) return "vacant";
    const { example } = result.report;
    if (!example) return "useless";
    // A swap that breaks something scores low without the worn item being good: say which it is.
    if (example.problems.length) return "catch";
    return example.gain < WORTH_IT ? "strong" : "better";
  }

  /**
   * What to replace first, for the home page: `{ pending, done, total }` while the slots are tested,
   * then `{ slot, item, example, strong }`; null when PoB2 could not test any.
   */
  function best() {
    const total = sheet ? slotsOf(sheet).length : 0;
    if (!sheet || results.size < total) return { pending: true, done: results.size, total };
    const [slot] = ranked();
    const report = slot && results.get(slot).report;
    if (!report) return null;
    const { example } = report;
    const item = itemIn(slot);
    return { slot, item, example, strong: Boolean(item) && !example?.problems.length && (example?.gain ?? 0) < WORTH_IT };
  }

  // --- Left: the slots ---

  function row(slot, index, isSelected) {
    if (!rows.has(slot)) {
      const item = itemIn(slot);
      const node = button("", null, () => {
        selected = slot;
        draw();
      });
      const [rank, summary] = [el("span", "upgrades-rank"), el("span", "upgrades-summary")];
      const what = el("span", `upgrades-what ${item?.rarity ?? "vacant"}`, el("span", "upgrades-slot", slot), ...nameOf(item));
      if (item) what.title = item.name;
      node.append(rank, tile(item, "upgrades-tile"), what, summary);
      rows.set(slot, { node, rank, summary });
    }
    const { node, rank, summary } = rows.get(slot);
    const state = stateOf(slot);
    const example = ["better", "catch"].includes(state) && results.get(slot).report.example;
    node.className = `slot-row upgrades-row ${state}${isSelected ? " selected" : ""}`;
    node.setAttribute("aria-pressed", String(isSelected));
    rank.textContent = state === "vacant" || example?.gain >= WORTH_IT ? index + 1 : "";
    summary.replaceChildren(...(state === "pending" ? ["…"] : []), ...(example ? [gain(example.damage, example.survival)] : []), ...tagOf(state));
    return node;
  }

  // --- Right: the chosen slot ---

  /** What the target wears there: the gain is measured on a rare, not on that item. */
  function targetOf(slot, item) {
    const wanted = targetItem(slot);
    if (!wanted) return [];
    if (item && isSame(item, wanted)) return [el("span", "upgrades-target muted small", icon("target"), el("span", "", "Same as the target"))];
    return [el("span", "upgrades-target small", icon("target"), el("span", "muted", "Target:"), el("span", wanted.rarity, el("span", "slot-item", wanted.name.split(",")[0])))];
  }

  function head(slot) {
    const item = itemIn(slot);
    const link = (name, label, page) => {
      const node = button("action quiet", null, () => go(page, { slot }));
      node.append(icon(name), el("span", "", label));
      return node;
    };
    const links = [];
    if (item && item.rarity !== "unique") links.push(link("craft", "Craft", "craft"));
    if (item) links.push(link("prices", "Price", "market"));
    // What the other tags say is written in full below.
    const tag = ["strong", "vacant"].includes(stateOf(slot)) ? tagOf(stateOf(slot)) : [];
    const what = el("div", `upgrades-what ${item?.rarity ?? "vacant"}`, el("h2", "upgrades-title", slot, ...tag), ...nameOf(item), ...targetOf(slot, item));
    if (item) what.title = item.name;
    return el("div", "upgrades-head", tile(item, "upgrades-tile"), what, el("div", "row upgrades-links", ...links));
  }

  /** The gain of what is looked for, and what these numbers leave out. */
  function answer(report, shown) {
    const made = report[shown];
    const lines = [];
    if (shown === "mods") lines.push(el("div", "row upgrades-alone", el("span", "", "Each mod alone"), help("Measured on a blank item: the item you wear may already have the mod.")));
    else lines.push(gain(made.damage, made.survival), el("span", "muted small", shown === "best" ? "The best you can wear" : "A decent rare with these mods"));
    return el("div", "upgrades-answer", ...lines);
  }

  function warnings(slot, report, shown) {
    const warn = (text) => el("p", "upgrades-warning gap", icon("warning"), el("span", "", text));
    const lines = (report[shown].problems ?? []).map((text) => warn(`Watch out: ${text}`));
    if (itemIn(slot)?.rarity === "unique") lines.push(warn("Its unique effect is not counted"));
    if (slot === "Boots") lines.push(el("p", "muted small", "Movement speed is not counted"));
    return lines;
  }

  /** The way to the trade site: the budget, one button, and what happened. */
  function search(report, shown) {
    // A made-up item with too few mods has no search of its own.
    const own = report[VIEWS.find((one) => one.id === shown).query];
    const query = own ?? report.query;
    if (!query) return [];
    const byWeight = query === report.query;
    const status = el("p", "status");
    status.setAttribute("role", "status");
    let busy = false; // not `disabled`, which would take the keyboard away from the button
    const open = async () => {
      if (busy) return;
      busy = true;
      status.className = "status";
      status.textContent = "Opening your browser…";
      try {
        await invoke("open_upgrade_search", { query, maxExalted: Number(budget.value) || null });
        status.textContent = shown === "best" && own ? "Opened in your browser. No result means nobody sells one now." : "Opened in your browser.";
      } catch (error) {
        status.className = "status error";
        status.textContent = String(error).slice(0, 200);
      }
      busy = false;
    };
    const find = button("action primary", null, open);
    find.append(el("span", "", "Find on the trade site"), icon("open"));
    const label = el("label", "muted small", "Budget, in exalted");
    label.htmlFor = budget.id;
    const parts = [el("div", "upgrades-money", label, budget), el("div", "upgrades-find", ...(byWeight ? [el("span", "gap small", "Sign in there first")] : []), find)];
    return [el("div", "upgrades-search", ...parts), status];
  }

  function chooseView(options, shown) {
    const node = segments("What to look for", options, shown, (id) => {
      view = id;
      draw();
      detail.querySelector(".upgrades-view .active")?.focus();
    });
    node.classList.add("upgrades-view");
    [...node.children].forEach((one, index) => tip(one, options[index].about));
    return node;
  }

  function panel(slot, result) {
    if (!result) return [head(slot), loading("Testing this slot…")];
    if (result.error) return [head(slot), failed(result.error, button("action", "Try again", retry))];
    const { report } = result;
    const options = VIEWS.filter(({ id }) => (id === "mods" ? report.mods.length : report[id]));
    if (!options.length) return [head(slot), empty("check", "No mod helps here")];
    const shown = options.some(({ id }) => id === view) ? view : options[0].id;
    const [way, ...status] = search(report, shown);
    return [
      head(slot),
      ...(options.length > 1 ? [chooseView(options, shown)] : []),
      el("div", "upgrades-offer", el("div", "upgrades-deal", answer(report, shown), ...(way ? [way] : [])), ...warnings(slot, report, shown), ...status),
      modTable(shown === "mods" ? report.mods : report[shown].mods),
    ];
  }

  // --- The page ---

  function drawGoals() {
    const node = segments("What matters most", GOALS, goal, (id) => {
      goal = id;
      start();
      goals.querySelector(".active").focus();
    });
    goals.replaceChildren(node);
  }

  function drawProgress() {
    const total = slotsOf(sheet).length;
    progress.hidden = results.size >= total;
    bar.max = total;
    bar.value = results.size;
    count.textContent = `${results.size}/${total}`;
  }

  function draw() {
    const order = ranked();
    onNews();
    drawProgress();
    // The same reason for every slot is said once.
    const reasons = new Set(order.map((slot) => results.get(slot)?.error));
    if (reasons.size === 1 && !reasons.has(undefined)) {
      drawn = {};
      const again = button("action primary", "Try again", retry);
      const isUsed = body.contains(document.activeElement);
      swap(body, el("section", "panel", failed([...reasons][0], again)));
      if (isUsed) again.focus();
      return;
    }
    const chosen = order.includes(selected) ? selected : order[0];
    swap(list, ...order.map((slot, index) => row(slot, index, slot === chosen)));
    // The results of the other slots must not take the budget field away while the player types.
    const result = results.get(chosen);
    if (drawn.slot !== chosen || drawn.result !== result || drawn.view !== view) {
      wasTyping ||= document.activeElement === budget;
      swap(detail, ...panel(chosen, result));
      if (wasTyping && budget.isConnected) {
        wasTyping = false;
        if (document.activeElement === document.body) budget.focus({ preventScroll: true });
      }
      drawn = { slot: chosen, result, view };
    }
    swap(body, ranking, detail);
  }

  /** Tests every slot that has no result yet, the one the player looks at first. */
  async function test() {
    const current = ++run;
    const slots = slotsOf(sheet);
    const waiting = () => (slots.includes(selected) && !results.has(selected) ? selected : slots.find((slot) => !results.has(slot)));
    for (let slot = waiting(); slot; slot = waiting()) {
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
  }

  function start() {
    results.clear();
    drawn = {};
    drawGoals();
    draw();
    test();
  }

  function retry() {
    for (const [slot, { error }] of results) if (error) results.delete(slot);
    draw();
    list.querySelector(".selected").focus(); // the button pressed is gone
    test();
  }

  return {
    /** The page for the player's `sheet`; computes again when the character has changed. */
    show(live) {
      if (live !== sheet) {
        const used = document.activeElement !== budget && root.contains(document.activeElement);
        sheet = live;
        rows.clear();
        start();
        if (used && document.activeElement === document.body) list.querySelector(".selected")?.focus({ preventScroll: true });
      } else {
        // The target can have changed since.
        drawn = {};
        draw();
      }
      return root;
    },
    /** Opens a slot, on the item the numbers of the other pages speak of. */
    work({ slot }) {
      selected = slot;
      view = "example";
      draw();
    },
    best,
  };
}
