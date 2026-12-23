// "Improve an item" page: what to do next to craft an item, for the live character. The item is a worn one,
// the last one checked in game, or a pasted text. Advice only: the player does every step.

import { button, change, el, modCell } from "./dom.js";
import { createItemPicker } from "./item-picker.js";
import { picture } from "./pictures.js";
import { GOALS } from "./upgrades.js";
import { chanceText, createWorkbench } from "./workbench.js";

const NOTHING = { state: "unknown", headline: "no price" };

/** Creates the tab. `invoke` calls a Tauri command. */
export function createCraft(invoke) {
  let sheet = null;
  let goal = "balanced";
  let source = null; // { slot } | { last: true } | { text, slot }
  let trail = []; // the sources before each change tried on a copy
  let run = 0; // a newer request makes the older answer useless
  let result = null; // { report } or { error }
  let prices = null; // name -> price line, once poe.ninja has answered
  let chancesOn = null; // the player's choice; null until read
  let chances = null; // { report } or { error }, once worked out

  const root = el("div", "craft-tab");
  const goals = el("div", "switcher goals");
  const picker = createItemPicker({ onPick: choose });
  const detail = el("div");
  root.append(
    el("p", "muted", "Pick an item: you see what each affix brings you, what can still come on it, and what to do next. You craft in the game yourself; nothing is done for you."),
    el("div", "setting-row", null, el("span", "muted", "What matters most"), goals),
    picker.node,
    detail,
  );

  function choose(next) {
    trail = [];
    source = next;
    load();
  }

  const bench = createWorkbench({
    ask: (command, extra = {}) => invoke(command, { ...request(), ...extra }),
    material,
    prices: () => prices,
    priceOf: (names) => priceOf(names, run),
    onTry(text) {
      trail.push(source);
      source = { text, slot: source.slot };
      load({ keepOpen: true });
    },
    redraw: () => draw(),
  });

  /** What was tried so far, and the way back. */
  function trailPart() {
    if (!trail.length) return [];
    const back = (count) => {
      source = trail[trail.length - count];
      trail.length -= count;
      load({ keepOpen: true });
    };
    return [
      el(
        "div", "setting-row bench-trail", null,
        el("strong", "", `Changes tried on a copy: ${trail.length}`),
        button("action", "Undo the last change", () => back(1)),
        button("action", "Back to my item", () => back(trail.length)),
      ),
    ];
  }

  async function load({ keepOpen = false } = {}) {
    const current = ++run;
    result = null;
    if (!keepOpen) prices = null; // the same currencies come back at each step
    chances = null;
    bench.reset();
    draw();
    let wanted = request();
    let answer;
    try {
      const report = await invoke("get_craft_advice", wanted);
      answer = { report };
    } catch (error) {
      answer = { error: String(error) };
    }
    if (current !== run) return;
    result = answer;
    draw();
    if (answer.error) return;
    if (source.last) {
      // Another item may be checked in the game while this one is worked on.
      source = { ...source, text: answer.report.text };
      wanted = request();
    }
    if (keepOpen) bench.open();
    await priceOf(namesIn(answer.report), current);
    chancesOn ??= await invoke("get_craft_chances_setting").catch(() => false);
    if (current !== run) return;
    draw();
    if (chancesOn) await loadChances(wanted, current);
  }

  /** Everything of the advice that has a price. */
  function namesIn({ steps, ways }) {
    const runes = ways.flatMap((way) => way.results.map((result) => result.rune).filter(Boolean));
    return [...[...steps, ...ways].flatMap((step) => [...step.uses, ...step.better]), ...runes];
  }

  function request() {
    const item = source.slot && !source.text && sheet.items.find((entry) => entry.slot === source.slot);
    return { text: item?.raw ?? source.text ?? null, slotName: source.slot ?? null, goal };
  }

  async function loadChances(wanted, current) {
    let answer;
    try {
      answer = { report: await invoke("get_craft_chances", wanted) };
    } catch (error) {
      answer = { error: String(error) };
    }
    if (current !== run || !chancesOn) return;
    chances = answer;
    draw();
    await priceOf((answer.report?.orbs ?? []).flatMap((orb) => orb.uses), current);
  }

  async function showChances(on) {
    try {
      await invoke("set_craft_chances_setting", { on });
    } catch (error) {
      chances = { error: String(error) };
      draw();
      return;
    }
    chancesOn = on;
    chances = null;
    if (bench.isOpen()) bench.open(); // its chances change too
    draw();
    if (on) await loadChances(request(), run);
  }

  /** Asks the prices not known yet, then draws them. */
  async function priceOf(wanted, current) {
    const names = [...new Set(wanted)].filter((name) => !prices || !(name in prices));
    if (!names.length) return;
    let found;
    try {
      found = await invoke("get_material_prices", { names });
    } catch (error) {
      console.error("no material prices", error);
      found = {};
    }
    if (current !== run) return;
    prices = { ...prices, ...found };
    draw();
  }

  function material(name) {
    const line = prices ? (prices[name] ?? NOTHING) : null;
    const known = line?.state === "known";
    return el("li", "", null, picture([name], "inline"), el("span", "craft-material", name), " ", el("span", known ? "stash-price" : "muted small", line ? (known ? line.headline : NOTHING.headline) : "…"));
  }

  function stepNode(step) {
    const node = el("li", "craft-step", null, el("div", "craft-step-title", step.title), el("p", "", step.why));
    node.append(el("ul", "craft-materials", null, ...step.uses.map(material)));
    if (step.better.length) {
      node.append(el("p", "muted small", "Dearer versions that never give the lowest tiers:"), el("ul", "craft-materials", null, ...step.better.map(material)));
    }
    if (step.risk) node.append(el("p", "gap", step.risk));
    return node;
  }

  /** A way beyond orbs: the step, then the results that would help. */
  function wayNode(way) {
    const node = stepNode(way);
    if (way.results.length) {
      const head = el("tr", "", null, el("th", "", "Results that help you"), el("th", "num", "Damage"), el("th", "num", "Survival"));
      const rows = way.results.map((result) => {
        const cell = modCell(result);
        if (result.rune) cell.prepend(el("ul", "craft-materials", null, material(result.rune)));
        return el("tr", "", null, cell, el("td", "num", change(result.damage)), el("td", "num", change(result.survival)));
      });
      node.append(el("table", "stat-table", null, el("thead", "", null, head), el("tbody", "", null, ...rows)));
    }
    return node;
  }

  function orbRow(orb) {
    const uses = el("ul", "craft-materials", null, ...orb.uses.map(material));
    const tries = orb.tries === null ? "–" : orb.tries > 99 ? "99+" : String(orb.tries);
    return el(
      "tr", "", null,
      el("td", "", null, uses),
      el("td", "num", chanceText(orb.better)),
      el("td", "num", orb.worse === null ? "–" : chanceText(orb.worse)),
      el("td", "num", change(orb.damage)),
      el("td", "num", change(orb.survival)),
      el("td", "num", tries),
    );
  }

  function chancesPart() {
    const title = el("h3", "stat-group-title", "What an orb brings on average");
    if (chancesOn === null) return [];
    if (!chancesOn) {
      return [
        title,
        el("p", "muted", "How often does each orb help? The game does not say, but players have estimated it."),
        button("action", "Show the estimated chances", () => showChances(true)),
        el("p", "muted small", "The app then reads one page of poe2db.tw for this kind of item, at most once a week. Nothing about you is sent."),
        ...(chances?.error ? [el("p", "negative", chances.error)] : []),
      ];
    }
    const hide = button("action", "Hide the estimated chances", () => showChances(false));
    if (!chances) return [title, el("p", "muted", "PoB2 is measuring every affix that can come…")];
    if (chances.error) return [title, el("p", "negative", chances.error), hide];
    const { orbs, note, not_measured: missing } = chances.report;
    if (note) return [title, el("p", "gap", note), hide];
    const labels = ["Orb", "Gets better", "Gets worse", "Damage", "Survival", "Tries"];
    const head = el("tr", "", null, ...labels.map((label, index) => el("th", index ? "num" : "", label)));
    return [
      title,
      el("table", "stat-table", null, el("thead", "", null, head), el("tbody", "", null, ...orbs.map(orbRow))),
      el("p", "muted small", "Tries: how many orbs give 8 chances in 10 of a better item, each used on an item like this one."),
      el("p", "gap", "Community estimates published by PoE2DB, partly from before version 1.0: trust the order, not the exact numbers."),
      ...(missing ? [el("p", "muted small", `Affixes nobody has measured, counted as average: ${missing}`)] : []),
      hide,
    ];
  }

  function affixRow(affix, chanceOf) {
    const tier = affix.tier ? `T${affix.tier} of ${affix.tiers}` : result.report.slot ? "special" : "–";
    const text = modCell(affix, !affix.useful);
    if (affix.fractured) text.append(el("span", "muted small", " fractured: cannot be removed"));
    return el("tr", "", null, el("td", `side ${affix.side}`, affix.side), text, el("td", "num", tier), ...(chanceOf ? [el("td", "num", chanceOf(affix))] : []), el("td", "num", change(affix.damage)), el("td", "num", change(affix.survival)));
  }

  /** `chanceOf` adds a column: the chance of each affix. */
  function table(rows, chanceOf = null) {
    const head = el("tr", "", null, el("th", "", ""), el("th", "", "Affix"), el("th", "num", "Tier"), ...(chanceOf ? [el("th", "num", "Chance")] : []), el("th", "num", "Damage"), el("th", "num", "Survival"));
    return el("table", "stat-table", null, el("thead", "", null, head), el("tbody", "", null, ...rows.map((row) => affixRow(row, chanceOf))));
  }

  /** An affix needs a free place: what it takes when there is none. */
  function placesNote({ slot, free_prefix: prefix, free_suffix: suffix }) {
    if (!slot || (prefix && suffix)) return [];
    if (!prefix && !suffix) return [el("p", "gap", "The item is full: these can only take the place of an affix it already has.")];
    return [el("p", "gap", prefix ? "No free suffix: the ones below can only take the place of another suffix." : "No free prefix: the ones below can only take the place of another prefix.")];
  }

  function reportPanel(report) {
    const header = el("div", `item-header ${report.rarity}`, null, el("div", "item-name", report.name));
    if (!report.name.includes(report.base)) header.append(el("div", "item-base", report.base));
    const level = report.item_level ? `Item level ${report.item_level}` : "Item level unknown: some tiers below may be out of reach";
    const places = `free: ${report.free_prefix} prefix, ${report.free_suffix} suffix`;
    // Waystones and tablets are not measured, and PoB2 does not know their places.
    const facts = report.slot ? `${level} · measured in ${report.slot} · ${places}` : level;
    const parts = [...trailPart(), header, el("p", "muted small", facts)];
    if (!report.certain) {
      parts.push(el("p", "gap", "Two readings are possible for the prefixes and suffixes of this item. Paste its detailed text (Ctrl+Alt+C in game) to be sure of the free places."));
    }
    if (report.affixes.length) parts.push(table(report.affixes));
    if (report.unread.length) parts.push(el("p", "muted small", `Not recognised as affixes: ${report.unread.join(" · ")}`));
    parts.push(el("h3", "stat-group-title", "What to do next"), el("p", "craft-summary", report.summary));
    if (report.steps.length) parts.push(el("ol", "craft-steps", null, ...report.steps.map(stepNode)));
    parts.push(...bench.draw());
    if (report.slot) parts.push(...chancesPart());
    if (report.ways.length) {
      parts.push(
        el("h3", "stat-group-title", "Other ways to improve it"),
        el("p", "muted small", "From the surest to the riskiest. The gains are measured on your character; the game does not publish the chances."),
        el("ul", "craft-steps craft-ways", null, ...report.ways.map(wayNode)),
      );
    }
    if (report.options.length) {
      const known = chances?.report?.affixes ?? [];
      const chanceOf = (affix) => {
        const found = known.find((entry) => entry.side === affix.side && entry.text === affix.text);
        return found ? chanceText(found.chance) : "–";
      };
      parts.push(
        el("h3", "stat-group-title", "What helps you among what can come"),
        ...placesNote(report),
        table(report.options, known.length ? chanceOf : null),
        el("p", "muted small", known.length
          ? "Best tier this item level allows, middle value. The chance is an estimate, for the first orb above and all tiers together."
          : "Best tier this item level allows, middle value. The game does not publish how likely each affix is: this is what is possible, not what is probable."),
      );
    }
    return el("section", "panel", null, ...parts);
  }

  function draw() {
    goals.replaceChildren(
      ...GOALS.map(({ id, label }) =>
        button(id === goal ? "choice active" : "choice", label, () => {
          if (id === goal) return;
          goal = id;
          if (source) load();
          else draw();
        }),
      ),
    );
    picker.draw(sheet.items.filter((item) => item.rarity !== "unique"), source);
    if (!source) detail.replaceChildren();
    else if (!result) detail.replaceChildren(el("div", "empty", "PoB2 is testing what can come on this item…"));
    else if (result.error) detail.replaceChildren(el("section", "panel", null, ...trailPart(), el("p", "negative", result.error)));
    else detail.replaceChildren(reportPanel(result.report));
  }

  return {
    /** The tab for the live `sheet`; computes again when the character has changed. */
    show(live) {
      if (live !== sheet) {
        sheet = live;
        source = trail[0] ?? source; // the item itself, not the copy with the changes tried
        trail = [];
        if (source?.slot && !sheet.items.some((item) => item.slot === source.slot)) source = null;
        if (source) load();
        else draw();
      }
      return root;
    },
    /** Opens an item, see item-picker.js. */
    work(next) {
      picker.fold();
      choose(next);
    },
  };
}
