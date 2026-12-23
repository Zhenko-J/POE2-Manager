// Loot filter tab: looks by price, items chosen one by one, and the rules of the player's own
// filter. The app writes a copy; the player's file is never changed (ADR-0012).

import { button, el } from "./dom.js";
import { closest } from "./language.js";
import { extras, lookEditor, option, sample } from "./loot-look.js";

const TYPING_MS = 250;
const SAVE_MS = 500;
/** Rules drawn at once: a filter has hundreds. */
const RULES_SHOWN = 40;
const ITEMS_SHOWN = 60;
const HIDDEN = "hide";
/** An item to show each look with, from the dearest look to the cheapest. */
const SAMPLES = ["Mirror of Kalandra", "Divine Orb", "Chaos Orb", "Exalted Orb", "Regal Orb", "Orb of Transmutation"];

const failure = (error) => String(error).slice(0, 300);

/** Runs `work` once the calls stop for `delay`. */
function calm(work, delay) {
  let timer = null;
  return () => {
    clearTimeout(timer);
    timer = setTimeout(work, delay);
  };
}

/** `$type->currency $tier->a !x` as "currency · a": the words its author sorts rules by. */
function ruleTitle(rule) {
  const words = [...rule.note.matchAll(/\$\w+->(\S+)/g)].map((found) => found[1]);
  return words.join(" · ") || rule.note || rule.conditions.join(", ") || "*";
}

/** Creates the tab. `invoke` calls a Tauri command. */
export function createLoot(invoke) {
  let view = null; // what get_loot_filter answered
  let plan = null;
  let rules = [];
  let piles = null;
  let target = null;
  let language = "en";
  let started = false;
  let latestSort = 0;
  let latestRules = 0;
  let latestFind = 0;

  const root = el("div", "loot-tab");
  const filterPanel = el("section", "panel");
  const pricePanel = el("section", "panel");
  const ownPanel = el("section", "panel");
  const rulesPanel = el("section", "panel");
  const writePanel = el("section", "panel loot-write");
  const priceStatus = el("p", "status");
  const writeStatus = el("p", "status");
  const write = button("action primary", "Write my filter", writeFilter);
  writePanel.append(el("div", "setting-row", write, writeStatus));

  const say = (node, text, kind = "") => {
    node.textContent = text;
    node.className = `status ${kind}`.trim();
  };

  const save = calm(async () => {
    try {
      await invoke("save_loot_plan", { plan });
    } catch (error) {
      say(writeStatus, failure(error), "error");
    }
  }, SAVE_MS);
  const sortAgain = calm(sort, TYPING_MS);

  function changed({ prices = false } = {}) {
    save();
    if (prices && piles) sortAgain();
  }

  async function start() {
    root.replaceChildren(el("div", "empty", "Looking for your filters…"));
    try {
      language = (await invoke("get_language").catch(() => null)) ?? closest(navigator.languages);
      take(await invoke("get_loot_filter"));
    } catch (error) {
      started = false; // tried again when the tab is opened again
      root.replaceChildren(el("div", "empty error-card", failure(error)));
    }
  }

  function take(answer) {
    view = answer;
    plan = answer.plan;
    root.replaceChildren(filterPanel, pricePanel, ownPanel, rulesPanel, writePanel);
    write.disabled = !view.found;
    if (!view.found) say(writeStatus, "Choose the folder of your filters first, at the top of this page.", "warn");
    drawFilter();
    drawPrices();
    drawOwn();
    loadRules();
    if (view.made) sayMade(view.made);
  }

  // --- The player's filter ---

  function drawFilter(problem = "") {
    const picker = el("select", "action");
    picker.id = "loot-source";
    picker.append(option("", "None: only the rules made here"));
    for (const source of view.sources) {
      const node = option(source.id, source.name);
      node.translate = false;
      picker.append(node);
    }
    picker.value = plan.source ?? "";
    const gone = plan.source && picker.value !== plan.source;
    if (gone) picker.value = "";
    picker.addEventListener("change", () => {
      plan.source = picker.value || null;
      changed();
      drawFilter();
      loadRules();
    });
    const label = el("label", "muted", "Start from this filter");
    label.htmlFor = picker.id;

    const folder = el("input", "text-input");
    folder.value = view.folder;
    folder.dir = "ltr";
    folder.setAttribute("aria-label", "Folder of your filters");
    const setFolder = async (path) => {
      try {
        take(await invoke("set_loot_folder", { folder: path }));
      } catch (error) {
        drawFilter(failure(error));
      }
    };
    const place = el(
      "details",
      "",
      el("summary", "muted", "Folder of your filters"),
      el("div", "setting-row", folder, button("action", "Use this folder", () => setFolder(folder.value)), button("action", "The game's folder", () => setFolder(""))),
    );
    place.open = !view.found || Boolean(problem);
    filterPanel.replaceChildren(
      el("h2", "panel-title", "Your loot filter"),
      el("p", "muted", "The app adds its rules in front of a copy of your filter. Your own file is never changed."),
      el("div", "setting-row", label, picker, button("action", "Look again", start)),
    );
    if (!view.found) filterPanel.append(el("p", "gap", "This folder does not exist on this computer: start the game once, or choose another folder."));
    else if (gone) filterPanel.append(el("p", "gap", "The filter you chose is not in the folder any more."));
    else if (!plan.source) filterPanel.append(el("p", "muted small", "Without a filter to start from, the items not listed here keep the look of the game."));
    if (problem) filterPanel.append(el("p", "status error", problem));
    filterPanel.append(place);
  }

  // --- Looks by price ---

  async function sort() {
    const current = ++latestSort;
    say(priceStatus, "Reading the prices on poe.ninja…");
    try {
      const answer = await invoke("sort_loot", { plan });
      if (current !== latestSort) return;
      piles = answer;
      say(priceStatus, `Prices of the league ${answer.league}`);
      drawPiles();
    } catch (error) {
      if (current === latestSort) say(priceStatus, failure(error), "error");
    }
  }

  function amount(value, label, onChange) {
    const node = el("input", "text-input budget");
    node.type = "number";
    node.min = "0";
    node.step = "any";
    node.value = value;
    node.setAttribute("aria-label", label);
    node.addEventListener("change", () => {
      const read = node.value === "" ? NaN : Number(node.value);
      node.value = onChange(Number.isFinite(read) ? Math.max(0, read) : null);
    });
    return node;
  }

  /** The tiers go from the dearest to the cheapest: a price stays between its neighbours. */
  function setFrom(place, value) {
    const tier = plan.tiers[place];
    if (value !== null) {
      const most = plan.tiers[place - 1]?.from ?? Infinity;
      const least = plan.tiers[place + 1]?.from ?? 0;
      tier.from = Math.min(most, Math.max(least, value));
      changed({ prices: true });
      drawOwnList();
    }
    return tier.from;
  }

  function tierRow(tier, place) {
    const shown = el("div", "loot-sample");
    const drawSample = () => shown.replaceChildren(sample(SAMPLES[place] ?? SAMPLES.at(-1), tier.look), extras(tier.look));
    drawSample();
    const editor = el("div", "");
    const open = button("action", "Change the look", () => {
      const closed = !editor.firstChild;
      open.textContent = closed ? "Close" : "Change the look";
      editor.replaceChildren(
        ...(closed
          ? [
              lookEditor(tier.look, view, (look) => {
                tier.look = look;
                drawSample();
                changed();
              }),
            ]
          : []),
      );
    });
    const items = el("div", "loot-pile");
    items.dataset.pile = place;
    return el(
      "div",
      "loot-tier",
      el("div", "loot-row", el("span", "muted", "From"), amount(tier.from, "Price in exalted orbs", (value) => setFrom(place, value)), el("span", "muted", "exalted"), shown, open),
      editor,
      items,
    );
  }

  function drawPrices() {
    const kind = (text, key) => {
      const box = el("input");
      box.type = "checkbox";
      box.checked = plan[key];
      box.addEventListener("change", () => {
        plan[key] = box.checked;
        changed({ prices: true });
      });
      return el("label", "loot-tick", box, el("span", "", text));
    };
    const hidden = el("div", "loot-pile");
    hidden.dataset.pile = HIDDEN;
    pricePanel.replaceChildren(
      el("h2", "panel-title", "Looks by price"),
      el("p", "muted", "A stack counts for what it holds: twenty cheap orbs can get the look of a dear one. The names in the looks are only examples."),
      el("div", "setting-row", kind("Currency, runes, gems and other exchange items", "exchange"), kind("Unique items, by the dearest one they can be", "uniques")),
      ...plan.tiers.map(tierRow),
      el(
        "div",
        "loot-tier",
        el(
          "div",
          "loot-row",
          el("span", "muted", "Hide exchange items under"),
          amount(plan.hide_below, "Hide exchange items under", (value) => {
            if (value !== null) {
              plan.hide_below = value;
              changed({ prices: true });
            }
            return plan.hide_below;
          }),
          el("span", "muted", "exalted"),
          el("span", "muted small", "0 hides nothing. Unique and quest items are never hidden."),
        ),
        hidden,
      ),
      el("div", "setting-row", button("action", "See which items", sort), priceStatus),
    );
    drawPiles();
  }

  function pile(items) {
    if (!items.length) return [el("span", "muted small", "No item")];
    const list = el("div", "loot-items");
    for (const item of items.slice(0, ITEMS_SHOWN)) {
      const line = el("span", "loot-item", el("span", item.unique ? "loot-unique" : "", item.unique ?? item.name));
      if (item.unique) line.append(el("span", "muted small", item.name));
      line.append(el("span", "muted small", item.price));
      list.append(line);
    }
    if (items.length > ITEMS_SHOWN) list.append(el("span", "muted small", `And ${items.length - ITEMS_SHOWN} more`));
    return [el("details", "", el("summary", "muted small", `Items: ${items.length}`), list)];
  }

  function drawPiles() {
    if (!piles) return;
    for (const node of pricePanel.querySelectorAll("[data-pile]")) {
      const { pile: place } = node.dataset;
      const open = node.querySelector("details")?.open;
      node.replaceChildren(...pile(place === HIDDEN ? piles.sorted.hidden : (piles.sorted.tiers[Number(place)] ?? [])));
      if (open && node.querySelector("details")) node.querySelector("details").open = true;
    }
  }

  // --- Items chosen one by one ---

  const ownList = el("div", "loot-own");
  const ownStatus = el("p", "status");

  function addOwn(name, unique, tier) {
    if (plan.personal.some((one) => one.name === name && one.unique === unique)) return false;
    plan.personal.push({ name, unique, tier });
    return true;
  }

  async function addTarget() {
    let added = 0;
    try {
      for (const item of target?.items ?? []) {
        const found = await invoke("find_loot_names", { language: "en", words: item.base_name });
        if (!found.some((one) => one.english === item.base_name)) continue;
        const unique = item.rarity === "unique";
        // A base drops all the time, the unique hardly ever.
        if (addOwn(item.base_name, unique, unique ? 0 : plan.tiers.length - 1)) added += 1;
      }
      say(ownStatus, added ? `Items added: ${added}` : "Every item of your target is already in the list.");
    } catch (error) {
      say(ownStatus, failure(error), "error");
    }
    if (added) changed();
    drawOwnList();
  }

  function ownRow(one) {
    const look = one.tier === null ? {} : plan.tiers[one.tier]?.look ?? {};
    const picker = el("select", "action");
    picker.setAttribute("aria-label", "Look");
    picker.append(...plan.tiers.map((tier, place) => option(String(place), `Look from ${tier.from} exalted`)), option(HIDDEN, "Hidden"));
    picker.value = one.tier === null ? HIDDEN : String(one.tier);
    picker.addEventListener("change", () => {
      one.tier = picker.value === HIDDEN ? null : Number(picker.value);
      changed();
      drawOwnList();
    });
    const box = el("input");
    box.type = "checkbox";
    box.checked = one.unique;
    box.addEventListener("change", () => {
      one.unique = box.checked;
      changed();
    });
    const remove = button("action", "Remove", () => {
      plan.personal = plan.personal.filter((other) => other !== one);
      changed();
      drawOwnList();
    });
    return el("div", "loot-row", el("div", "loot-sample", sample(one.name, look, one.tier === null)), el("label", "loot-tick", box, el("span", "", "Only when unique")), picker, remove);
  }

  function drawOwnList() {
    ownList.replaceChildren(...plan.personal.map(ownRow));
    const add = ownPanel.querySelector("[data-target]");
    if (add) add.disabled = !target;
  }

  function drawOwn() {
    const words = el("input", "text-input");
    words.type = "search";
    words.placeholder = "Name of a base item";
    words.setAttribute("aria-label", "Find an item");
    const found = el("div", "search-found");
    const find = calm(async () => {
      const current = ++latestFind;
      let names = [];
      try {
        names = await invoke("find_loot_names", { language, words: words.value });
      } catch (error) {
        say(ownStatus, failure(error), "error");
      }
      if (current !== latestFind) return;
      found.replaceChildren(
        ...names.map(({ shown, english }) => {
          const node = button("choice", shown, () => {
            words.value = "";
            found.replaceChildren();
            if (addOwn(english, false, 0)) changed();
            drawOwnList();
          });
          node.translate = false;
          return node;
        }),
      );
      if (!names.length && words.value.trim()) found.replaceChildren(el("span", "muted", "No item of the game has these words."));
    }, TYPING_MS);
    words.addEventListener("input", find);
    const add = button("action", "Add the items of my target build", addTarget);
    add.dataset.target = "";
    ownPanel.replaceChildren(
      el("h2", "panel-title", "Always show, always hide"),
      el("p", "muted", "These items keep the look you choose, whatever their price."),
      el("div", "setting-row", words, add),
      found,
      ownStatus,
      ownList,
    );
    drawOwnList();
  }

  // --- Rules of the player's filter ---

  const ruleList = el("div", "loot-rules");
  const ruleWords = el("input", "text-input");
  ruleWords.type = "search";
  ruleWords.placeholder = "An item, a class, a word of the filter";
  ruleWords.setAttribute("aria-label", "Find a rule");
  ruleWords.addEventListener("input", calm(drawRules, TYPING_MS));

  async function loadRules() {
    const current = ++latestRules;
    rules = [];
    rulesPanel.hidden = !plan.source;
    if (!plan.source) return;
    rulesPanel.replaceChildren(
      el("h2", "panel-title", "Rules of your filter"),
      el("p", "muted", "Change how a rule looks, or show and hide its items. The rules above come first."),
      el("div", "setting-row", ruleWords),
      ruleList,
    );
    ruleList.replaceChildren(el("span", "muted", "Reading your filter…"));
    try {
      const answer = await invoke("get_loot_rules", { source: plan.source });
      if (current !== latestRules) return;
      rules = answer.map((rule) => ({ ...rule, words: [rule.note, ...rule.conditions].join(" ").toLowerCase() }));
      drawRules();
    } catch (error) {
      if (current === latestRules) ruleList.replaceChildren(el("p", "status error", failure(error)));
    }
  }

  function setEdit(rule, fields) {
    const edit = { ...plan.edits[rule.key], ...fields };
    if (edit.hidden === rule.hidden) delete edit.hidden;
    if (Object.keys(edit).length) plan.edits[rule.key] = edit;
    else delete plan.edits[rule.key];
    changed();
  }

  function ruleRow(rule) {
    const row = el("div", "loot-tier");
    const editor = el("div", "");
    const line = el("div", "loot-row");
    const draw = () => {
      const edit = plan.edits[rule.key];
      const look = edit?.look ?? rule.look;
      const hidden = edit?.hidden ?? rule.hidden;
      const title = el("span", "loot-title muted small", ruleTitle(rule));
      title.translate = false;
      title.title = rule.conditions.join("\n");
      const shown = (value, text) => button(hidden === value ? "choice active" : "choice", text, () => {
        setEdit(rule, { hidden: value });
        draw();
      });
      const open = button("action", editor.firstChild ? "Close" : "Change the look", () => {
        if (editor.firstChild) editor.replaceChildren();
        else {
          editor.replaceChildren(
            lookEditor(look, view, (next) => {
              setEdit(rule, { look: next });
              redrawSample();
            }),
          );
        }
        draw();
      });
      const place = el("div", "loot-sample", sample(rule.sample || "Item", look, hidden), extras(look));
      const redrawSample = () => {
        const now = plan.edits[rule.key];
        place.replaceChildren(sample(rule.sample || "Item", now?.look ?? rule.look, now?.hidden ?? rule.hidden), extras(now?.look ?? rule.look));
        reset.hidden = !now;
      };
      const reset = button("action", "Undo my changes", () => {
        delete plan.edits[rule.key];
        changed();
        editor.replaceChildren();
        draw();
      });
      reset.hidden = !edit;
      line.replaceChildren(place, title, el("div", "switcher", shown(false, "Show"), shown(true, "Hide")), open, reset);
    };
    draw();
    row.append(line, editor);
    return row;
  }

  function drawRules() {
    const words = ruleWords.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = rules.filter((rule) => words.every((word) => rule.words.includes(word)));
    // What the player changed comes first: it is what they look for.
    found.sort((a, b) => Number(b.key in plan.edits) - Number(a.key in plan.edits));
    ruleList.replaceChildren(
      el("p", "muted small", found.length > RULES_SHOWN ? `Rules shown: ${RULES_SHOWN} of ${found.length}. Type a word to find the others.` : `Rules: ${found.length}`),
      ...found.slice(0, RULES_SHOWN).map(ruleRow),
    );
  }

  // --- Writing ---

  function sayMade(made) {
    const name = el("strong", "", made.name);
    name.translate = false;
    const when = el("span", "", new Date(made.when * 1000).toLocaleString(language));
    when.translate = false;
    writeStatus.className = "status";
    writeStatus.replaceChildren(
      el("span", "", "Written:"),
      " ",
      name,
      " · ",
      when,
      el("br"),
      el("span", "", "In the game, open the options, then the interface page, and choose this filter in the list. If it was already chosen, choose another one, then this one again."),
    );
  }

  async function writeFilter() {
    write.disabled = true;
    say(writeStatus, "Reading the prices and writing your filter…");
    try {
      sayMade(await invoke("write_loot_filter", { plan }));
    } catch (error) {
      say(writeStatus, failure(error), "error");
    }
    write.disabled = false;
  }

  return {
    /** The tab; `build` is the target build the player follows, or null. */
    show(build) {
      target = build;
      if (!started) {
        started = true;
        start();
      } else if (plan) drawOwnList();
      return root;
    },
  };
}
