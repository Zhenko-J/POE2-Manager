// Workbench of the Craft tab: the player picks a change, sees whether it can be done, how and at
// what average cost, and goes on from the changed copy. Nothing is done in the game.

import { button, change, el, modCell } from "./dom.js";
import { whole } from "./format.js";

/** Ways shown before "Show all". */
const WAYS_SHOWN = 5;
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

/** The cheapest first; those without a known cost keep their order, after the others. */
export function byCost(ways, prices) {
  return ways
    .map((way, index) => ({ way, index, cost: costOf(way, prices) }))
    .sort((a, b) => (a.cost?.exalted ?? Infinity) - (b.cost?.exalted ?? Infinity) || a.index - b.index);
}

/**
 * Creates the workbench. `ask(command, extra)` calls the app for the item shown; `material(name)`
 * draws a currency; `priceOf(names)` reads prices, then calls `draw`; `onTry(text)` goes on with
 * the changed item.
 */
export function createWorkbench({ ask, material, prices, priceOf, onTry, redraw }) {
  let bench = null; // { data } or { error }; null: not opened
  let loading = false;
  let picked = null; // { kind, index } being prepared
  let wanted = null; // { id, level }
  let search = "";
  let answer = null; // { data } or { error }
  let showAll = false;
  let run = 0;

  async function measure() {
    const current = ++run;
    loading = true;
    redraw();
    let found;
    try {
      found = { data: await ask("open_workbench") };
    } catch (error) {
      found = { error: String(error) };
    }
    if (current !== run) return;
    loading = false;
    bench = found;
    redraw();
    const steps = found.data ? [...found.data.story, ...found.data.recipe] : [];
    await priceOf(steps.flatMap((step) => [...step.uses, ...step.better]));
  }

  async function plan(wish) {
    const current = ++run;
    answer = { waiting: true };
    showAll = false;
    redraw();
    let found;
    try {
      found = { data: await ask("plan_craft_change", { wish }) };
    } catch (error) {
      found = { error: String(error) };
    }
    if (current !== run) return;
    answer = found;
    redraw();
    if (found.data) await priceOf(found.data.ways.flatMap((way) => way.uses.map((use) => use.name)));
  }

  function pick(kind, affix) {
    picked = { kind, affix };
    wanted = null;
    answer = null;
    search = "";
    if (kind === "remove") plan({ kind, index: affix.index });
    else redraw();
  }

  function affixNode(affix) {
    const node = el("li", "bench-affix", null, el("span", `side ${affix.side}`, affix.side), el("span", "raw-line mod bench-text", affix.text));
    if (affix.fractured) {
      node.append(el("span", "muted small", "fractured: cannot be removed"));
      return node;
    }
    const chosen = (kind) => (picked?.kind === kind && picked.affix.index === affix.index ? "action active" : "action");
    node.append(
      button(chosen("remove"), "Remove", () => pick("remove", affix)),
    );
    if (bench.data.choices.length) node.append(button(chosen("replace"), "Replace", () => pick("replace", affix)));
    if (affix.range) node.append(button(chosen("improve"), "Raise the value", () => pick("improve", affix)));
    return node;
  }

  function tierPicker(choice) {
    const node = el("select", "action");
    node.setAttribute("aria-label", "Lowest tier that will do");
    for (const tier of choice.tiers) {
      const option = el("option", "", tier.text.replaceAll("\n", " / "));
      option.value = String(tier.level);
      option.selected = tier.level === wanted.level;
      node.append(option);
    }
    node.addEventListener("change", () => {
      wanted.level = Number(node.value);
      askWanted();
    });
    return node;
  }

  function askWanted() {
    const { kind, affix } = picked;
    plan(kind === "add" ? { kind, ...wanted } : { kind, index: affix.index, ...wanted });
  }

  function choiceRow(choice) {
    const best = choice.tiers[0];
    const cell = modCell(best, !choice.useful);
    if (choice.only_from) cell.append(el("div", "muted small", null, el("span", "", "Only from:"), " ", el("span", "", choice.only_from)));
    const active = wanted?.id === choice.id;
    const row = el(
      "tr", active ? "selected" : "", null,
      el("td", `side ${choice.side}`, choice.side),
      cell,
      el("td", "num", change(best.damage)),
      el("td", "num", change(best.survival)),
      el("td", "", null, button(active ? "action active" : "action", "Choose", () => {
        wanted = { id: choice.id, level: best.level };
        askWanted();
      })),
    );
    return row;
  }

  /** Only what can go there: a side with a place, and nothing of a kind already on the item. */
  function choicePicker() {
    const { affix } = picked;
    const sides = affix ? affix.sides : bench.data.open_sides;
    const possible = bench.data.choices.filter((choice) => sides.includes(choice.side) && (choice.twin === null || choice.twin === affix?.index));
    const words = el("input", "text-input");
    words.type = "search";
    words.placeholder = "Find an affix";
    words.setAttribute("aria-label", "Find an affix");
    words.value = search;
    const rows = el("tbody");
    const fill = () => {
      const asked = search.toLowerCase().split(/\s+/).filter(Boolean);
      const fits = (choice) => asked.every((word) => `${choice.side} ${choice.only_from ?? ""} ${choice.tiers[0].text}`.toLowerCase().includes(word));
      rows.replaceChildren(...possible.filter(fits).map(choiceRow));
    };
    words.addEventListener("input", () => {
      search = words.value;
      fill();
    });
    fill();
    const head = el("tr", "", null, el("th", "", ""), el("th", "", "Affix"), el("th", "num", "Damage"), el("th", "num", "Survival"), el("th", "", ""));
    const chosen = wanted && bench.data.choices.find((choice) => choice.id === wanted.id);
    return [
      words,
      el("div", "bench-choices", null, el("table", "stat-table", null, el("thead", "", null, head), rows)),
      ...(chosen ? [el("div", "setting-row", null, el("span", "muted", "Lowest tier that will do"), tierPicker(chosen))] : []),
    ];
  }

  function valuePicker() {
    const [low, high, value] = picked.affix.range;
    const field = el("input", "text-input bench-value");
    field.type = "number";
    field.min = String(low);
    field.max = String(high);
    field.step = Number.isInteger(low) && Number.isInteger(high) ? "1" : "0.1";
    field.value = String(picked.value ?? high);
    field.setAttribute("aria-label", "Lowest value that will do");
    field.addEventListener("change", () => { picked.value = Number(field.value); });
    return [
      el("p", "muted small", `Now ${value}, between ${low} and ${high} in this tier.`),
      el("div", "setting-row", null, el("span", "muted", "Lowest value that will do"), field, button("action", "How?", () => {
        picked.value = Number(field.value);
        plan({ kind: "improve", index: picked.affix.index, value: picked.value });
      })),
    ];
  }

  function costText(cost) {
    return cost.divine >= 1 ? `${amount.format(cost.divine)} divine` : `${amount.format(cost.exalted)} exalted`;
  }

  function wayNode({ way, cost }, cheapest) {
    const facts = el("p", "bench-facts");
    facts.append(el("strong", "", way.chance === null ? "Chance unknown" : `Chance: ${chanceText(way.chance)}`));
    if (way.tries !== null && way.tries > 1.05) facts.append(" · ", el("span", "", `about ${way.tries < 10 ? amount.format(Math.round(way.tries * 10) / 10) : whole(way.tries)} tries`));
    if (cost) facts.append(" · ", el("span", "", "average cost:"), " ", el("span", "stash-price", costText(cost)));
    if (cheapest) facts.append(" ", el("span", "bench-best", "cheapest"));
    const node = el("li", "craft-step", null, el("ul", "craft-materials", null, ...way.uses.map((use) => material(use.name))), facts, el("p", "", way.how));
    if (way.risk) node.append(el("p", "gap", way.risk));
    return node;
  }

  function answerPart() {
    if (!answer) return [];
    if (answer.waiting) return [el("p", "muted", "Working it out…")];
    if (answer.error) return [el("p", "negative", answer.error)];
    const { refusal, ways, after } = answer.data;
    if (refusal) return [el("h4", "bench-title", "Cannot be done"), el("p", "gap", refusal)];
    const sorted = byCost(ways, prices());
    const shown = showAll ? sorted : sorted.slice(0, WAYS_SHOWN);
    const priced = sorted.filter((entry) => entry.cost).length;
    const parts = [
      el("h4", "bench-title", "It can be done"),
      el("ul", "craft-steps craft-ways", null, ...shown.map((entry, index) => wayNode(entry, index === 0 && priced > 1))),
    ];
    if (sorted.length > shown.length) parts.push(button("action", "Show all the ways", () => { showAll = true; redraw(); }));
    if (ways.some((way) => way.tries > 1.05)) parts.push(el("p", "muted small", "Average over many players, each try on an item like this one: you can be luckier, or need many more."));
    if (!bench.data.estimated && ways.some((way) => way.chance === null)) parts.push(el("p", "muted small", "Show the estimated chances below to get a chance and a cost here."));
    if (after) parts.push(button("action", "Continue with the changed item", () => onTry(after)));
    else parts.push(el("p", "muted small", "The changed item cannot be written: paste its detailed text (Ctrl+Alt+C in game)."));
    return parts;
  }

  function recipeNode(step) {
    const node = el("li", "craft-step", null, el("div", "craft-step-title", step.title), el("p", "", step.why));
    if (step.uses.length) node.append(el("ul", "craft-materials", null, ...step.uses.map(material)));
    if (step.chance !== null) node.append(el("p", "bench-facts", `Chance: ${chanceText(step.chance)}`));
    if (step.better.length) node.append(el("p", "muted small", "Dearer versions that never give the lowest tiers:"), el("ul", "craft-materials", null, ...step.better.map(material)));
    return node;
  }

  function folded(title, note, steps) {
    if (!steps.length) return [];
    return [el("details", "bench-fold", null, el("summary", "stat-group-title", title), el("p", "muted small", note), el("ol", "craft-steps", null, ...steps.map(recipeNode)))];
  }

  return {
    /** Forgets everything: another item is shown. */
    reset() {
      run += 1;
      bench = picked = wanted = answer = null;
      loading = false;
      search = "";
    },
    open: measure,
    isOpen: () => bench !== null || loading,
    /** The part of the page under the affixes. */
    draw() {
      const title = el("h3", "stat-group-title", "Craft it yourself");
      if (loading) return [title, el("p", "muted", "PoB2 is measuring every affix that can come…")];
      if (!bench) {
        return [
          title,
          el("p", "muted", "Choose a change: you see whether it can be done, how, with what chance and at what cost. Then go on from the changed item, on a copy."),
          button("action", "Open the workbench", measure),
        ];
      }
      if (bench.error) return [title, el("p", "negative", bench.error)];
      const { affixes, choices, open_sides: open, story, recipe } = bench.data;
      const parts = [title, el("ul", "bench-affixes", null, ...affixes.map(affixNode))];
      if (!choices.length) parts.push(el("p", "muted small", "PoB2 does not know the affixes of this kind of item: only removing one or raising its value can be worked out."));
      else if (open.length) parts.push(button(picked?.kind === "add" ? "action active" : "action", "Add an affix", () => pick("add", null)));
      if (picked) {
        const body = picked.kind === "improve" ? valuePicker() : picked.kind === "remove" ? [] : choicePicker();
        parts.push(el("div", "bench-panel", null, ...body, ...answerPart()));
      }
      parts.push(
        ...folded("How it was most likely made", "What the item itself tells. Ordinary orbs leave no trace.", story),
        ...folded("How to make one like it", "Aims only at the affixes that help this build. Each chance is for one try, once the steps before have worked.", recipe),
      );
      return parts;
    },
  };
}
