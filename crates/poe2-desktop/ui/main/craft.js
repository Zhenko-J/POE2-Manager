// Craft (ADR-0021): on one side the item and what each affix brings, on the other one thing at a time:
// the next step, a change to try, the other ways, what can still come. The item is a worn one, the last
// one checked in the game, or a pasted text. Advice only: the player does every step.

import { button, change, el, empty, failed, fold, gain, help, iconButton, loading, modCell, note, renew, segments, swap } from "./dom.js";
import { icon } from "./icons.js";
import { createItemPicker } from "./item-picker.js";
import { picture } from "./pictures.js";
import { GOALS } from "./upgrades.js";
import { chanceText, costOf, costText, createWorkbench } from "./workbench.js";

const NOTHING = { state: "unknown" }; // a currency without a known price
const NO_UNIQUE = "Uniques cannot be crafted";

/** Creates the page. `invoke` calls a Tauri command. */
export function createCraft(invoke, { go }) {
  let sheet = null;
  let goal = "balanced";
  let source = null; // see item-picker.js
  let trail = []; // the sources before each change tried on a copy
  let run = 0; // a newer request makes the older answer useless
  let regain = false; // the button just pressed is gone: the keyboard goes back to the views
  let result = null; // { report } or { error }
  let view = "next"; // what the side panel shows
  let openWay = null; // title of the way unfolded
  let chancesOn = null; // the player's choice; null until read
  let chances = null; // { report } or { error }, once worked out

  const goals = el("div");
  const picker = createItemPicker({ onPick: choose });
  const body = el("div", "stack");
  const root = el("div", "craft-tab stack", el("div", "craft-top", goals, picker.node), body);
  const itemPanel = el("section", "panel craft-item");
  const views = el("div", "craft-views");
  const shown = el("div", "craft-shown stack");
  const sidePanel = el("section", "panel craft-side", views, shown);
  const both = el("div", "craft-both", itemPanel, sidePanel);

  const bench = createWorkbench({
    ask: (command, extra = {}) => invoke(command, { ...request(), ...extra }),
    orbs: (names, priced) => orbs(names, "small", priced),
    dearer,
    pricesOf,
    optIn,
    onTry(text) {
      trail.push(source);
      source = { text, slot: source.slot };
      regain = true;
      load();
    },
    onAim: () => result?.report && drawItem(result.report),
  });

  // --- What is worked on ---

  function choose(next) {
    trail = [];
    source = next;
    view = "next";
    prices.clear();
    bench.reset(true);
    load();
  }

  const wornItem = () => sheet.items.find((entry) => entry.slot === source.slot);

  function request() {
    const item = source.slot && !source.text && wornItem();
    return { text: item?.raw ?? source.text ?? null, slotName: source.slot ?? null, goal };
  }

  /** A worn unique is not even asked about. */
  const isUnique = () => Boolean(source.slot) && !source.text && wornItem()?.rarity === "unique";

  async function load() {
    const current = ++run;
    result = chances = openWay = null;
    bench.reset();
    draw();
    if (isUnique()) return;
    let answer;
    try {
      answer = { report: await invoke("get_craft_advice", request()) };
    } catch (error) {
      answer = { error: String(error) };
    }
    if (current !== run) return;
    result = answer;
    // Another item may be checked in the game while this one is worked on.
    if (source.last && answer.report) source = { ...source, text: answer.report.text };
    if (answer.report && view === "change") bench.open(firstPlace(answer.report));
    draw();
    if (answer.error) return;
    chancesOn ??= await invoke("get_craft_chances_setting").catch(() => false);
    if (current !== run) return;
    draw();
    if (chancesOn) await loadChances(current);
  }

  async function loadChances(current) {
    let answer;
    try {
      answer = { report: await invoke("get_craft_chances", request()) };
    } catch (error) {
      answer = { error: String(error) };
    }
    if (current !== run || !chancesOn) return;
    chances = answer;
    draw();
  }

  async function showChances(on) {
    try {
      await invoke("set_craft_chances_setting", { on });
    } catch (error) {
      chances = { error: String(error) };
      see("come");
      return;
    }
    chancesOn = on;
    chances = null;
    bench.refresh(); // its chances change too
    draw();
    if (on) await loadChances(run);
  }

  // --- Currencies and their prices ---

  const prices = new Map(); // name -> promise of its price line
  let batch = null; // the names of one drawing, asked together

  function priceLine(name) {
    if (!prices.has(name)) {
      if (!batch) {
        const names = [];
        const found = Promise.resolve()
          .then(() => {
            batch = null;
            return invoke("get_material_prices", { names });
          })
          .catch((error) => {
            console.error("no material prices", error);
            for (const one of names) prices.delete(one); // asked again at the next drawing
            return {};
          });
        batch = { names, found };
      }
      batch.names.push(name);
      prices.set(name, batch.found.then((lines) => lines?.[name] ?? NOTHING));
    }
    return prices.get(name);
  }

  async function pricesOf(names) {
    return Object.fromEntries(await Promise.all(names.map(async (name) => [name, await priceLine(name)])));
  }

  function orb(name, priced) {
    const text = el("span", "craft-orb-text", el("span", "craft-orb-name", name));
    const node = el("li", "craft-orb", picture([name], "craft-picture"), text);
    if (!priced) return node;
    const price = el("span", "craft-price", "…");
    priceLine(name).then((line) => {
      const known = line.state === "known";
      price.textContent = known ? line.headline : "no price";
      price.classList.toggle("muted", !known);
    });
    text.append(price);
    return node;
  }

  /** What a step uses up. */
  const orbs = (names, size = "", priced = true) => el("ul", `craft-orbs ${size}`.trim(), ...names.map((name) => orb(name, priced)));

  // --- The item ---

  /** What the workbench starts with: a free place, or the first affix that brings nothing. */
  function firstPlace({ affixes, free_prefix: prefix, free_suffix: suffix }) {
    if (prefix) return { side: "prefix" };
    if (suffix) return { side: "suffix" };
    return affixes.find((affix) => !affix.useful && !affix.fractured) ?? null;
  }

  function changeButton(name, label, place) {
    return el("td", "craft-edit", iconButton(name, label, async () => {
      const ready = bench.open(place);
      see("change");
      await ready;
      // In a small window the change is under the item, out of view.
      if (sidePanel.offsetTop > itemPanel.offsetTop) sidePanel.scrollIntoView();
    }));
  }

  const isAimed = (side, text) => view === "change" && bench.isAt(side, text);

  function tierMark({ tier, tiers }) {
    if (!tier) return el("span", "muted", result.report.slot ? "special" : "–");
    const mark = el("span", `craft-tier${tier === 1 ? " best" : ""}`, el("b", "", `T${tier}`), el("span", "muted", `/${tiers}`));
    mark.title = "Tier: 1 is the best";
    return mark;
  }

  function affixRow(affix) {
    const text = modCell(affix, !affix.useful);
    if (affix.fractured) text.append(" ", note(el("span", "tag craft-from", "fractured"), "This affix is locked for good: nothing can remove it or change its value."));
    return el(
      "tr", isAimed(affix.side, affix.text) ? "selected" : "",
      text,
      el("td", "num", tierMark(affix)),
      ...(result.report.slot ? [el("td", "num", change(affix.damage)), el("td", "num", change(affix.survival))] : []),
      affix.fractured ? el("td") : changeButton("edit", "Change this affix", affix),
    );
  }

  function freeRow(side, isFirst) {
    const cell = el("td", "", el("span", "craft-free", "free"));
    cell.colSpan = 4;
    return el("tr", isFirst && isAimed(side, null) ? "selected" : "", cell, changeButton("add", `Add a ${side}`, { side }));
  }

  const effectHeads = () => [["damage", "Damage"], ["survival", "Survival"]].map(([name, label]) => {
    const head = el("th", "num", icon(name, `c-${name}`), el("span", "sr-only", label));
    head.title = label;
    return head;
  });

  function itemTable(report) {
    const group = (side, label, free) => {
      const rows = report.affixes.filter((affix) => affix.side === side).map(affixRow);
      // PoB2 knows neither the places nor the effect of waystones and tablets: no free row, no effect column.
      if (report.slot) for (let count = 0; count < free; count += 1) rows.push(freeRow(side, count === 0));
      if (!rows.length) return [];
      const head = el("th", "craft-side-name", label);
      head.scope = "rowgroup";
      head.rowSpan = rows.length;
      rows[0].prepend(head);
      return [el("tbody", "", ...rows)];
    };
    const head = el("tr", "", el("th"), el("th"), el("th", "num", "Tier"), ...(report.slot ? effectHeads() : []), el("th"));
    const groups = [...group("prefix", "Prefix", report.free_prefix), ...group("suffix", "Suffix", report.free_suffix)];
    return groups.length ? el("table", "stat-table craft-affixes", el("thead", "", head), ...groups) : el("p", "muted", "No affix yet");
  }

  function drawItem(report) {
    const about = el("div", "craft-about");
    if (!report.name.includes(report.base)) about.append(el("span", "item-base", report.base));
    about.append(report.item_level ? el("span", "", `Item level ${report.item_level}`) : note(el("span", "gap", "Item level unknown"), "Some tiers may be out of reach."));
    if (report.slot && !source.slot) about.append(el("span", "", `measured in ${report.slot}`));
    const parts = [el("div", `item-header ${report.rarity}`, el("div", "item-name", report.name), about), itemTable(report)];
    if (!report.certain) {
      parts.push(el("div", "row gap small craft-note", icon("warning"), el("span", "", "The free places are a guess"), help("Two readings are possible for the prefixes and suffixes of this item. Paste its detailed text (Ctrl+Alt+C in game) to be sure of the free places.")));
    }
    if (report.unread.length) parts.push(el("p", "muted small craft-note", `Not recognised as affixes: ${report.unread.join(" · ")}`));
    renew(itemPanel, ...parts);
  }

  /** What was tried so far, and the way back. */
  function trailPart() {
    if (!trail.length) return [];
    const back = (count) => {
      source = trail[trail.length - count];
      trail.length -= count;
      regain = true;
      load();
    };
    return [
      el(
        "section", "panel row craft-trail",
        icon("craft"),
        el("span", "", `Changes tried on a copy: ${trail.length}`),
        iconButton("undo", "Undo the last change", () => back(1)),
        button("action", "Back to my item", () => back(trail.length)),
      ),
    ];
  }

  // --- The next step ---

  const fact = (label, value, ...more) => el("div", "craft-fact", el("span", "muted small", label), el("div", "row", value, ...more));

  function costFact(uses) {
    const value = el("strong", "craft-price", "…");
    const node = fact("Cost", value);
    pricesOf(uses).then((lines) => {
      const cost = costOf({ tries: 1, uses: uses.map((name) => ({ name, per_try: 1 })) }, lines);
      if (cost) value.textContent = costText(cost);
      else node.hidden = true; // the currency without a price says so
    });
    return node;
  }

  /** The chance that a step helps: an estimate, for a player who wants them. */
  function chanceFacts(uses) {
    if (!result.report.slot || chancesOn === null) return [];
    if (!chancesOn) return [fact("Chance", button("link", "Estimate it", () => see("come")))];
    if (!chances) return [fact("Chance", el("strong", "", "…"))];
    const found = chances.report?.orbs.find((one) => one.uses.join() === uses.join());
    if (!found) return [];
    return [
      fact("Chance", el("strong", "", chanceText(found.better)), el("span", "tag", "PoE2DB estimate")),
      fact("On average", gain(found.damage, found.survival)),
    ];
  }

  /** What can go wrong. */
  const risk = (text) => (text ? [el("div", "craft-risk", icon("warning"), el("span", "", text))] : []);

  function dearer(names) {
    if (!names.length) return [];
    return [el("div", "craft-dearer", note(el("span", "muted small", "Or better"), "Dearer versions that never give the lowest tiers"), orbs(names, "small"))];
  }

  const titled = (tag, className, step) => el(tag, `craft-titled ${className}`.trim(), el("span", "", step.title), " ", help(step.why));

  function nextPart({ summary, steps: [first, ...later], ways, rarity, slot }) {
    if (!first) {
      // This sentence names a place of the old page: it is said shorter. The others show as they come.
      if (!summary.includes("keep it as it is")) return [empty("close", summary)];
      const better = button("action", "Find better", () => go("upgrades", { slot }));
      return [empty("check", "Keep it as it is", ...(ways.length ? [button("action", "Other ways", () => see("ways"))] : []), ...(slot ? [better] : []))];
    }
    const parts = [
      titled("h2", "craft-title", first),
      orbs(first.uses),
      el("div", "craft-facts", ...(first.uses.length > 1 ? [costFact(first.uses)] : []), ...chanceFacts(first.uses)),
      ...risk(first.risk),
      ...dearer(first.better),
    ];
    // On a rare item it counts the affixes that help and the free places: the item shows them.
    if (rarity !== "rare" || !slot) parts.push(el("p", "muted small", summary));
    if (later.length) {
      const list = el("ol", "craft-list", ...later.map((step) => el("li", "", titled("div", "", step), orbs(step.uses, "small"), ...risk(step.risk))));
      list.start = 2;
      parts.push(list);
    }
    return parts;
  }

  // --- The other ways ---

  /** A way beyond orbs, closed: its best result shows; open, how it works and what can go wrong. */
  function wayNode(way) {
    const parts = [orbs(way.uses), el("p", "small", way.why)];
    if (way.results.length) {
      const rows = way.results.map((one) => {
        const cell = modCell(one);
        if (one.rune) cell.prepend(orbs([one.rune], "small"));
        return el("tr", "", cell, el("td", "num", change(one.damage)), el("td", "num", change(one.survival)));
      });
      parts.push(el("table", "stat-table", el("thead", "", el("tr", "", el("th", "", "Results that help you"), ...effectHeads())), el("tbody", "", ...rows)));
    }
    parts.push(...risk(way.risk), ...dearer(way.better));
    const node = fold(way.title, el("div", "stack craft-way-body", ...parts));
    node.classList.add("craft-way");
    if (way.results.length) node.firstChild.append(el("span", "craft-up-to", el("span", "muted small", "up to"), gain(way.results[0].damage, way.results[0].survival)));
    node.name = "craft-way"; // one open at a time
    node.open = way.title === openWay;
    node.addEventListener("toggle", () => {
      if (node.open) openWay = way.title;
      else if (openWay === way.title) openWay = null;
    });
    return node;
  }

  const waysPart = ({ ways }) => [el("p", "muted small", "From the surest to the riskiest"), el("div", "craft-ways", ...ways.map(wayNode))];

  // --- What can still come, and how often ---

  /** The estimates are read on another site: said where the player clicks. */
  function optIn() {
    return el(
      "div", "row craft-opt-in",
      button("action", "Show the estimated chances", () => showChances(true)),
      el("span", "muted small", "Reads a page of poe2db.tw"),
      help("At most once a week for each kind of item. Nothing about you is sent."),
    );
  }

  function orbRow(one) {
    return el(
      "tr", "",
      el("td", "", orbs(one.uses, "small")),
      el("td", "num", el("strong", "", chanceText(one.better))),
      el("td", "num", one.worse === null ? "–" : chanceText(one.worse)),
      el("td", "num", change(one.damage)),
      el("td", "num", change(one.survival)),
      el("td", "num", one.tries === null ? "–" : one.tries > 99 ? "99+" : String(one.tries)),
    );
  }

  function comePart(report) {
    const options = optionsPart(report);
    if (!report.slot || chancesOn === null) return options;
    if (!chancesOn) return [...options, optIn(), ...(chances?.error ? [el("p", "negative", chances.error)] : [])];
    if (!chances) return [...options, loading("Working it out…")];
    const hide = button("action quiet", "Hide the estimated chances", () => showChances(false));
    if (chances.error) return [...options, failed(chances.error, hide)];
    const { orbs: all, note, not_measured: missing } = chances.report;
    if (note) return [...options, el("p", "gap", note), el("div", "", hide)];
    const missed = missing ? `\nAffixes nobody has measured, counted as average: ${missing}` : "";
    const title = el(
      "h3", "panel-title craft-odds-title",
      el("span", "", "What an orb brings on average"),
      el("span", "tag", "PoE2DB estimate"),
      help(`Community estimates published by PoE2DB, partly from before version 1.0: trust the order, not the exact numbers.${missed}`),
    );
    const tries = el("th", "num", "Tries ", help("Tries: how many orbs give 8 chances in 10 of a better item, each used on an item like this one."));
    const head = el("tr", "", el("th", "", ""), el("th", "num", "Gets better"), el("th", "num", "Gets worse"), ...effectHeads(), tries);
    return [title, el("table", "stat-table", el("thead", "", head), el("tbody", "", ...all.map(orbRow))), ...options, el("div", "", hide)];
  }

  /** An affix needs a free place: what it takes when there is none. */
  function placesNote({ slot, free_prefix: prefix, free_suffix: suffix }) {
    if (!slot || (prefix && suffix)) return "";
    if (!prefix && !suffix) return "\nThe item is full: these can only take the place of an affix it already has.";
    return prefix ? "\nNo free suffix: the ones below can only take the place of another suffix." : "\nNo free prefix: the ones below can only take the place of another prefix.";
  }

  function optionsPart(report) {
    if (!report.options.length) return report.slot ? [el("p", "muted", "Nothing useful can come")] : [];
    const known = chances?.report?.affixes ?? [];
    const rows = report.options.map((affix) => {
      const cells = [el("td", "craft-side-name", affix.side), modCell(affix), el("td", "num", tierMark(affix))];
      if (known.length) {
        const found = known.find((entry) => entry.side === affix.side && entry.text === affix.text);
        cells.push(el("td", "num", found ? chanceText(found.chance) : "–"));
      }
      return el("tr", "", ...cells, el("td", "num", change(affix.damage)), el("td", "num", change(affix.survival)));
    });
    const about = `Best tier this item level allows, middle value.${known.length ? " The chance is an estimate, for the first orb above and all tiers together." : ""}${placesNote(report)}`;
    const name = el("th", "", "Affix ", help(about));
    const head = el("tr", "", el("th"), name, el("th", "num", "Tier"), ...(known.length ? [el("th", "num", "Chance")] : []), ...effectHeads());
    return [el("table", "stat-table", el("thead", "", head), el("tbody", "", ...rows))];
  }

  // --- The page ---

  const PARTS = {
    next: nextPart,
    change: () => [bench.node],
    ways: waysPart,
    come: comePart,
  };

  function viewsOf({ ways, options, slot }) {
    const all = [{ id: "next", label: "Next step" }, { id: "change", label: "Try a change" }];
    if (ways.length) all.push({ id: "ways", label: "Other ways" });
    if (options.length || slot) all.push({ id: "come", label: "What can come" });
    return all;
  }

  function see(id) {
    view = id;
    if (id === "change") bench.open(bench.node.hasChildNodes() ? null : firstPlace(result.report));
    draw();
  }

  function drawSide(report) {
    const all = viewsOf(report);
    if (!all.some(({ id }) => id === view)) view = "next";
    renew(views, segments("What to see", all, view, see));
    sidePanel.classList.toggle("craft-advice", view === "next");
    renew(shown, ...PARTS[view](report));
  }

  function page() {
    const panel = (state) => [...trailPart(), el("section", "panel", state)];
    if (!source) return panel(empty("craft", "Pick an item above"));
    if (isUnique()) return panel(empty("craft", NO_UNIQUE));
    if (!result) return panel(loading("Testing this item…"));
    if (result.error) {
      // The command refuses a pasted unique with this sentence.
      if (result.error.includes("only normal, magic and rare items")) return panel(empty("craft", NO_UNIQUE));
      return panel(failed(result.error, button("action", "Try again", load)));
    }
    drawItem(result.report);
    drawSide(result.report);
    return [...trailPart(), both];
  }

  function draw() {
    renew(goals, segments("What matters most", GOALS, goal, (id) => {
      goal = id;
      if (source) load();
      else draw();
    }));
    picker.draw(sheet.items, source);
    swap(body, ...page());
    if (regain && views.isConnected) {
      regain = false;
      if (document.activeElement === document.body) views.querySelector(".active")?.focus({ preventScroll: true });
    }
  }

  return {
    /** The page for the player's `sheet`; computes again when the character has changed. */
    show(live) {
      if (live !== sheet) {
        sheet = live;
        source = trail[0] ?? source; // the item itself, not the copy with the changes tried
        trail = [];
        if (source?.slot && !wornItem()) source = null;
        if (source) load();
        else draw();
      }
      return root;
    },
    /** Opens an item, see item-picker.js. */
    work(next) {
      choose(next);
    },
  };
}
