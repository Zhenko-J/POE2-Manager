// "Try a change" on the Craft page: 1 choose a change, 2 see how it is done, its chance and its
// cost, 3 go on from the changed item, on a copy. Nothing is done in the game.

import { button, el, empty, failed, fold, gain, help, loading, note, renew, segments, swap } from "./dom.js";
import { whole } from "./format.js";

/** Ways shown before "Show all the ways". */
const WAYS_SHOWN = 3;
const amount = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 3 });

/** A chance in percent, without false precision. */
export function chanceText(value) {
  if (value <= 0) return "0%";
  return value < 1 ? "<1%" : `${Math.round(value)}%`;
}

/** Average cost of a way in exalted and divine orbs; null while a price is missing. */
export function costOf(way, prices) {
  if (way.tries === null || !prices) return null;
  const sum = (unit) => way.uses.reduce((total, { name, per_try: count }) => total + (prices[name]?.[unit] ?? NaN) * count, 0) * way.tries;
  const exalted = sum("exalted");
  return Number.isFinite(exalted) ? { exalted, divine: sum("divine") } : null;
}

/** A cost of `costOf`, in the currency a player counts in. */
export function costText(cost) {
  return cost.divine >= 1 ? `${amount.format(cost.divine)} divine` : `${amount.format(cost.exalted)} exalted`;
}

/** The cheapest first; those without a known cost keep their order, after the others. */
function byCost(ways, prices) {
  return ways
    .map((way, index) => ({ way, index, cost: costOf(way, prices) }))
    .sort((a, b) => (a.cost?.exalted ?? Infinity) - (b.cost?.exalted ?? Infinity) || a.index - b.index);
}

function triesText(tries) {
  if (tries === null) return "?";
  if (tries <= 1.05) return "1";
  return tries < 10 ? amount.format(Math.round(tries * 10) / 10) : whole(tries);
}

const samePlace = (place, side, text) => place?.side === side && (place.text ?? null) === text;

/**
 * Creates the workbench. `ask(command, extra)` calls the app for the item shown; `orbs(names, priced)`
 * draws currencies and `dearer(names)` the better ones; `pricesOf(names)` reads their prices; `optIn()` offers the estimated chances;
 * `onTry(text)` goes on with the changed item; `onAim()`: another affix is being changed.
 * A place is `{ side, text }` for an affix of the item, `{ side }` for a free one.
 */
export function createWorkbench({ ask, orbs, dearer, pricesOf, optIn, onTry, onAim }) {
  let data = null; // what can be changed; null until measured
  let place = null;
  let kind = null; // add, replace, remove or improve
  let wish = null; // the change being worked out
  let run = 0;
  let words = ""; // looked for among the affixes
  let finder = null; // where they are typed
  let wasTyping = false; // when the bench was emptied

  const chooser = el("div", "craft-step-body");
  const level = el("div");
  const answer = el("div", "stack");
  const next = el("div", "craft-step-body");
  const numbered = (number, ...nodes) => el("section", "craft-step", el("span", "craft-number", String(number)), ...nodes);
  const second = numbered(2, el("div", "craft-step-body", level, answer));
  const third = numbered(3, next);
  const node = el("div", "stack");

  async function measure() {
    const current = ++run;
    data = null;
    swap(node, loading("Testing every affix…"));
    try {
      const found = await ask("open_workbench");
      if (current !== run) return;
      data = found;
    } catch (error) {
      if (current === run) swap(node, failed(String(error), button("action", "Try again", measure)));
      return;
    }
    const folds = [recipePart("How it was most likely made", data.story), recipePart("How to make one like it", data.recipe)];
    if (!places().length) {
      place = null;
      onAim();
      swap(node, empty("close", "Nothing can be changed on it"), ...folds.flat());
      return;
    }
    swap(node, numbered(1, chooser), second, third, ...folds.flat());
    aim(place, wish); // measured again: the player keeps what they were looking at
  }

  /** What can be changed: the affixes that are not locked, then the sides with a free place. */
  function places() {
    const { affixes, choices, open_sides: open } = data;
    return [...affixes.filter((affix) => !affix.fractured), ...(choices.length ? open.map((side) => ({ side })) : [])];
  }

  /** Goes to `wanted`, or to the first thing that can be changed. `kept`: the change to show there. */
  function aim(wanted, kept = null) {
    const all = places();
    place = all.find((one) => samePlace(one, wanted?.side, wanted?.text ?? null)) ?? all[0];
    const known = kindsOf(place).map(({ id }) => id);
    turnTo(known.includes(kind) ? kind : known[0], kept);
    onAim();
  }

  function kindsOf({ text, range }) {
    if (text === undefined) return [{ id: "add" }];
    const kinds = [{ id: "remove", label: "Remove" }];
    if (data.choices.length) kinds.unshift({ id: "replace", label: "Replace" });
    if (range && range[2] < range[1]) kinds.push({ id: "improve", label: "Raise the value" });
    return kinds;
  }

  function turnTo(wanted, kept = null) {
    kind = wanted;
    forget();
    const kinds = kindsOf(place);
    const what = el("div", "row craft-what", placePicker());
    if (kinds.length > 1) what.append(segments("Change", kinds, kind, (id) => turnTo(id)));
    const parts = [what];
    if (!data.choices.length) parts.push(el("p", "muted small", "PoB2 does not know the affixes of this kind of item: only removing one or raising its value can be worked out."));
    if (kind === "add" || kind === "replace") parts.push(...affixPicker(kept));
    if (kind === "improve") parts.push(valuePicker(kept));
    renew(chooser, ...parts);
    if (wasTyping && finder?.isConnected) {
      if (document.activeElement === document.body) finder.focus({ preventScroll: true });
      wasTyping = false;
    }
    if (kind === "remove") plan({ kind, index: place.index });
  }

  /** The change shown is no longer the one asked for. */
  function forget() {
    run += 1;
    wish = null;
    swap(level);
    second.hidden = third.hidden = true;
  }

  function placePicker() {
    const node = el("select", "action craft-place");
    node.setAttribute("aria-label", "What to change");
    const all = places();
    for (const one of all) {
      const option = el("option", "", one.text?.replaceAll("\n", " / ") ?? `Add a ${one.side}`);
      option.selected = samePlace(one, place.side, place.text ?? null);
      node.append(option);
    }
    node.addEventListener("change", () => aim(all[node.selectedIndex]));
    return node;
  }

  /** Only what can go there: a side with a place, and nothing of a kind already on the item. */
  function affixPicker(kept) {
    const sides = place.sides ?? [place.side];
    const possible = data.choices.filter((choice) => sides.includes(choice.side) && (choice.twin === null || choice.twin === place.index));
    if (!possible.length) return [empty("close", "Nothing can go there")];
    const rows = possible.map((choice) => {
      const best = choice.tiers[0];
      const text = el("span", `raw-line mod${choice.useful ? "" : " weak"}`, best.text);
      const about = el("span", "craft-choice-text", text);
      if (best.note) about.append(el("span", "muted small", best.note));
      if (sides.length > 1) about.append(el("span", "muted small", choice.side));
      if (choice.only_from) about.append(el("span", "tag craft-from", choice.only_from));
      const node = button("craft-choice", null, () => take(best.level));
      const take = (lowest) => {
        for (const other of rows) other.node.setAttribute("aria-pressed", String(other.node === node));
        const pick = (tier) => plan({ kind, index: place.index, id: choice.id, level: tier });
        swap(level, ...(choice.tiers.length > 1 ? [tierPicker(choice, lowest, pick)] : []));
        pick(lowest);
      };
      node.append(about, gain(best.damage, best.survival));
      node.setAttribute("aria-pressed", "false");
      return { node, take, id: choice.id, words: `${choice.side} ${choice.only_from ?? ""} ${best.text}`.toLowerCase() };
    });
    if (kept) rows.find((row) => row.id === kept.id)?.take(kept.level);
    const list = el("div", "craft-choices", ...rows.map((row) => row.node));
    const field = (finder = el("input", "text-input"));
    field.type = "search";
    field.placeholder = "Find an affix";
    field.setAttribute("aria-label", "Find an affix");
    const sift = () => {
      words = field.value; // measured again, or on another line: still there
      const asked = words.toLowerCase().split(/\s+/).filter(Boolean);
      for (const row of rows) row.node.hidden = !asked.every((word) => row.words.includes(word));
    };
    field.value = words;
    field.addEventListener("input", sift);
    sift();
    return [field, list];
  }

  function atLeast(control, ...more) {
    const label = el("label", "muted", "At least");
    control.id = "craft-at-least";
    label.htmlFor = control.id;
    return el("div", "row craft-least", label, control, ...more);
  }

  function tierPicker(choice, lowest, pick) {
    const node = el("select", "action");
    for (const tier of choice.tiers) {
      const option = el("option", "", tier.text.replaceAll("\n", " / "));
      option.value = String(tier.level);
      option.selected = tier.level === lowest;
      node.append(option);
    }
    node.addEventListener("change", () => pick(Number(node.value)));
    return atLeast(node);
  }

  function valuePicker(kept) {
    const [low, high, value] = place.range;
    const field = el("input", "text-input craft-value");
    field.type = "number";
    field.min = String(low);
    field.max = String(high);
    field.step = Number.isInteger(low) && Number.isInteger(high) ? "1" : "0.1";
    field.placeholder = String(value);
    const show = () => field.value && plan({ kind, index: place.index, value: Number(field.value) });
    field.addEventListener("change", show);
    field.value = String(kept?.value ?? high);
    show();
    return atLeast(field, el("span", "muted", `${low} – ${high}`));
  }

  // --- 2: how it is done ---

  async function plan(wanted) {
    const current = ++run;
    wish = wanted;
    second.hidden = false;
    third.hidden = true;
    swap(answer, loading("Working it out…"));
    let found;
    try {
      found = await ask("plan_craft_change", { wish });
    } catch (error) {
      if (current === run) swap(answer, failed(String(error), button("action", "Try again", () => plan(wanted))));
      return;
    }
    if (current !== run) return;
    if (found.refusal) {
      swap(answer, empty("close", found.refusal));
      return;
    }
    const prices = await pricesOf(found.ways.flatMap((way) => way.uses.map((use) => use.name)));
    if (current !== run) return;
    drawWays(found.ways, prices);
    third.hidden = false;
    swap(next, found.after
      ? el("div", "row", button("action primary", "Go on from this item", () => onTry(found.after)), help("On a copy: your own item stays as it is."))
      : el("p", "muted small", "The changed item cannot be written: paste its detailed text (Ctrl+Alt+C in game)."));
    third.scrollIntoView({ block: "nearest" });
  }

  function drawWays(ways, prices, all = false) {
    const sorted = byCost(ways, prices);
    const shown = all ? sorted : sorted.slice(0, WAYS_SHOWN);
    const counted = ways.some((way) => way.chance !== null);
    const table = el("table", "stat-table", el("tbody", "", ...shown.map((entry) => wayRow(entry, counted))));
    if (counted) {
      const tries = el("th", "num", "Tries ", help("Average over many players, each try on an item like this one: you can be luckier, or need many more."));
      table.prepend(el("thead", "", el("tr", "", el("th", "", data.estimated ? el("span", "tag", "PoE2DB estimate") : ""), el("th", "num", "Chance"), tries, el("th", "num", "Cost"), el("th"))));
    }
    const parts = [table];
    if (sorted.length > shown.length) parts.push(el("div", "", button("action quiet", "Show all the ways", () => drawWays(ways, prices, true))));
    if (!data.estimated && ways.some((way) => way.chance === null)) parts.push(optIn());
    renew(answer, ...parts);
  }

  /** What it takes, its numbers when some are known, then how it works and what can go wrong. */
  function wayRow({ way, cost }, counted) {
    const about = help([way.how, way.risk].filter(Boolean).join("\n"));
    about.classList.toggle("craft-risky", Boolean(way.risk));
    const numbers = [
      el("td", "num", el("strong", "", way.chance === null ? "?" : chanceText(way.chance))),
      el("td", "num", triesText(way.tries)),
      el("td", "num craft-price", cost ? costText(cost) : "?"),
    ];
    return el("tr", "", el("td", "", orbs(way.uses.map((use) => use.name), !cost)), ...(counted ? numbers : []), el("td", "num", about));
  }

  // --- How it was made, how to make another ---

  function recipePart(title, steps) {
    if (!steps.length) return [];
    return [fold(title, el("ol", "craft-list", ...steps.map(recipeStep)))];
  }

  function recipeStep(step) {
    const line = el("div", "row", el("span", "", step.title), help(step.why));
    if (step.chance !== null) line.append(note(el("strong", "", chanceText(step.chance)), "Chance of one try, once the steps before have worked."));
    const node = el("li", "", line);
    if (step.uses.length) node.append(orbs(step.uses));
    node.append(...dearer(step.better));
    return node;
  }

  return {
    node,
    /** Forgets what was measured; `another`: for a new item, so the words typed go too. */
    reset(another = false) {
      run += 1;
      wasTyping ||= Boolean(finder) && document.activeElement === finder;
      if (another) {
        words = "";
        wasTyping = false;
      }
      data = place = kind = wish = null;
      swap(node);
    },
    /** Shows the change of `wanted`, a place; without one, what was shown stays. Resolves once it is shown. */
    async open(wanted) {
      if (wanted) place = wanted;
      if (!node.hasChildNodes()) await measure();
      else if (data && wanted) aim(wanted);
    },
    /** Measures again: the chances are now known, or no longer. */
    refresh() {
      if (node.hasChildNodes()) measure();
    },
    /** Whether this place is the one being changed. */
    isAt: (side, text = null) => samePlace(place, side, text),
  };
}
