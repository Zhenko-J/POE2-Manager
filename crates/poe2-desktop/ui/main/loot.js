// Loot filter page: looks by price, items chosen one by one, and the rules of the player's own
// filter. The app writes a copy; the player's file is never changed (ADR-0012).

import { button, el, failed, fold, help, iconButton, loading, segments, swap, tip } from "./dom.js";
import { icon } from "./icons.js";
import { closest } from "./language.js";
import { extras, lookEditor, option, redraw, sample } from "./loot-look.js";

const TYPING_MS = 250;
const SAVE_MS = 500;
/** Rules drawn at once: a filter has hundreds. */
const RULES_SHOWN = 40;
const ITEMS_SHOWN = 60;
const HIDDEN = "hide";
/** An item to show each look with, from the dearest look to the cheapest. */
const SAMPLES = ["Mirror of Kalandra", "Divine Orb", "Chaos Orb", "Exalted Orb", "Regal Orb", "Orb of Transmutation"];
const IN_THE_GAME = "In the game: Options, Interface, then choose this filter. Already chosen? Choose another one, then this one again.";

const failure = (error) => String(error).slice(0, 300);

/** Runs `work` once the calls stop for `delay`. */
function calm(work, delay) {
  let timer = null;
  return () => {
    clearTimeout(timer);
    timer = setTimeout(work, delay);
  };
}

/** "3 h ago" from Unix seconds. */
function ago(seconds) {
  const minutes = Math.round((Date.now() / 1000 - seconds) / 60);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  return hours < 48 ? `${hours} h ago` : `${Math.round(hours / 24)} days ago`;
}

/** `$type->currency $tier->a !x` as "currency · a": the words its author sorts rules by. */
function ruleTitle(rule) {
  const words = [...rule.note.matchAll(/\$\w+->(\S+)/g)].map((found) => found[1]);
  return words.join(" · ") || rule.note || rule.conditions.join(", ") || "*";
}

/** A text the page must not translate: a file, a rule of the player. */
function asWritten(node) {
  node.translate = false;
  return node;
}

/** Creates the page. `invoke` calls a Tauri command. */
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
  let made = null; // the copy written last: { name, when }
  let unwritten = false; // choices changed since, during this visit
  let problem = ""; // why the choices or the copy could not be written

  const root = el("div", "loot-tab stack");
  const filterBox = el("div", "row loot-source");
  const folderBox = el("div", "loot-folder");
  const writeStatus = el("div", "row loot-state");
  const doneBox = el("div");
  const pricePanel = el("section", "panel");
  const priceStatus = el("p", "status");
  const write = button("action primary", "Write my filter", writeFilter);
  const topPanel = el("section", "panel loot-top", el("div", "row", filterBox, el("div", "row loot-write", writeStatus, write)), folderBox, doneBox);
  const ownCount = el("span", "guide-count");
  const ownFold = fold("Always show, always hide");
  const rulesFold = fold("Rules of your filter");
  const folderFold = fold("Folder of your filters");
  ownFold.firstChild.append(ownCount);
  const morePanel = el("section", "panel loot-more", ownFold, rulesFold, folderFold);

  const say = (node, text, kind = "") => {
    node.textContent = text;
    node.className = `status ${kind}`.trim();
  };

  const save = calm(async () => {
    try {
      await invoke("save_loot_plan", { plan });
    } catch (error) {
      drawState(failure(error));
    }
  }, SAVE_MS);
  const sortAgain = calm(sort, TYPING_MS);

  function changed({ prices = false } = {}) {
    save();
    unwritten = true;
    drawState();
    if (prices && piles) sortAgain();
  }

  async function start() {
    swap(root, loading("Looking for your filters…"));
    try {
      language = (await invoke("get_language").catch(() => null)) ?? closest(navigator.languages);
      take(await invoke("get_loot_filter"));
    } catch (error) {
      started = false; // tried again when the page is opened again
      swap(root, failed(failure(error), button("action", "Try again", open)));
    }
  }

  function open() {
    started = true;
    start();
  }

  function take(answer) {
    view = answer;
    plan = answer.plan;
    made = answer.made;
    write.disabled = !view.found;
    swap(root, topPanel, pricePanel, morePanel);
    drawFilter();
    drawState();
    drawPrices();
    drawOwn();
    loadRules();
  }

  // --- The player's filter ---

  function sourcePicker() {
    const picker = el("select", "action");
    picker.id = "loot-source";
    picker.dataset.key = "source";
    picker.append(option("", "None: only the rules made here"), ...view.sources.map((source) => asWritten(option(source.id, source.name))));
    picker.value = plan.source ?? "";
    picker.addEventListener("change", () => {
      plan.source = picker.value || null;
      changed();
      drawFilter();
      loadRules();
    });
    return picker;
  }

  function drawFilter(refused = "") {
    const picker = sourcePicker();
    const gone = plan.source && picker.value !== plan.source;
    if (gone) picker.value = "";
    const label = el("label", "loot-name", "Your loot filter");
    label.htmlFor = picker.id;
    const parts = [label, picker];
    if (!plan.source) parts.push(help("Without a filter to start from, the items not listed here keep the look of the game."));
    parts.push(iconButton("refresh", "Look again", start), el("span", "muted small", "Your own file is never changed."));
    if (gone) parts.push(el("span", "gap", "The filter you chose is not in the folder any more."));
    redraw(filterBox, ...parts);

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
    const row = [
      el("div", "setting-row", folder, button("action", "Use this folder", () => setFolder(folder.value)), button("action", "The game's folder", () => setFolder(""))),
      ...(refused ? [el("p", "status error", refused)] : []),
    ];
    // Nothing can be written without it: it comes first then.
    folderFold.hidden = !view.found;
    swap(folderBox, ...(view.found ? [] : [el("p", "gap row", icon("warning"), el("span", "", "This folder does not exist on this computer: start the game once, or choose another folder.")), ...row]));
    if (view.found) swap(folderFold, folderFold.firstChild, ...row);
    if (refused) folderFold.open = true;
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
    const node = el("input", "text-input loot-price");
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

  /** The pencil that opens and closes `editor`; `make()`: the fields. */
  function lookButton(editor, make) {
    const node = iconButton("edit", "Change the look", () => {
      const closed = !editor.firstChild;
      swap(editor, ...(closed ? [make()] : []));
      node.setAttribute("aria-expanded", String(closed));
      node.classList.toggle("active", closed);
    });
    node.setAttribute("aria-expanded", "false");
    return node;
  }

  function tierRow(tier, place) {
    const shown = el("div", "loot-sample");
    const drawSample = () => swap(shown, sample(SAMPLES[place] ?? SAMPLES.at(-1), tier.look), extras(tier.look));
    drawSample();
    const editor = el("div");
    const edit = lookButton(editor, () =>
      lookEditor(tier.look, view, (look) => {
        tier.look = look;
        drawSample();
        changed();
      }),
    );
    shown.addEventListener("click", () => edit.click()); // the pencil is the way of the keyboard
    const items = el("div", "loot-pile");
    items.dataset.pile = place;
    const from = el("div", "loot-from", el("span", "muted", "From"), amount(tier.from, "Price in exalted orbs", (value) => setFrom(place, value)), el("span", "muted", "exalted"));
    return el("div", "loot-tier", el("div", "loot-row", from, shown, edit), editor, items);
  }

  function kind(text, about, key) {
    const box = el("input");
    box.type = "checkbox";
    box.checked = plan[key];
    box.addEventListener("change", () => {
      plan[key] = box.checked;
      changed({ prices: true });
    });
    tip(box, about);
    return tip(el("label", "loot-tick", box, el("span", "", text)), about);
  }

  /** Under the looks: what is too cheap to show, and the items behind each look. */
  function footer() {
    const hidden = el("div", "loot-pile");
    hidden.dataset.pile = HIDDEN;
    const below = amount(plan.hide_below, "Hide exchange items under", (value) => {
      if (value !== null) {
        plan.hide_below = value;
        changed({ prices: true });
      }
      return plan.hide_below;
    });
    const hide = el("div", "row", el("span", "muted", "Hide exchange items under"), below, el("span", "muted", "exalted"), help("0 hides nothing. Unique and quest items are never hidden."));
    return [el("div", "row loot-foot", hide, el("div", "row", priceStatus, button("action", "See which items", sort))), hidden];
  }

  function drawPrices() {
    swap(
      pricePanel,
      el(
        "div",
        "row loot-kinds",
        el("h2", "panel-title", el("span", "", "Looks by price"), help("A stack counts for what it holds: twenty cheap orbs can get the look of a dear one. The names in the looks are only examples.")),
        kind("Currency, runes, gems", "Currency, runes, gems and other exchange items", "exchange"),
        kind("Uniques", "Unique items, by the dearest one they can be", "uniques"),
      ),
      el("div", "loot-ground", ...plan.tiers.map(tierRow)),
      ...footer(),
    );
    drawPiles();
  }

  function pile(items) {
    if (!items.length) return [el("span", "muted small", "No item")];
    const list = el("div", "loot-items");
    for (const item of items.slice(0, ITEMS_SHOWN)) {
      const one = el("span", "loot-item", el("span", item.unique ? "loot-unique" : "", item.unique ?? item.name));
      if (item.unique) one.append(el("span", "muted small", item.name));
      one.append(el("span", "muted small", item.price));
      list.append(one);
    }
    if (items.length > ITEMS_SHOWN) list.append(el("span", "muted small", `And ${items.length - ITEMS_SHOWN} more`));
    return [el("details", "", el("summary", "muted small", `Items: ${items.length}`), list)];
  }

  function drawPiles() {
    if (!piles) return;
    for (const node of pricePanel.querySelectorAll("[data-pile]")) {
      const { pile: place } = node.dataset;
      const opened = node.querySelector("details")?.open;
      swap(node, ...pile(place === HIDDEN ? piles.sorted.hidden : (piles.sorted.tiers[Number(place)] ?? [])));
      if (opened && node.querySelector("details")) node.querySelector("details").open = true;
    }
  }

  // --- Items chosen one by one ---

  const ownList = el("div");
  const ownStatus = el("p", "status");
  const addTargetButton = button("action", "Add the items of my target build", addTarget);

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

  function ownRow(one, place) {
    const look = one.tier === null ? {} : plan.tiers[one.tier]?.look ?? {};
    const picker = el("select", "action");
    picker.dataset.key = `look ${place}`;
    picker.setAttribute("aria-label", "Look");
    picker.append(...plan.tiers.map((tier, at) => option(String(at), `Look from ${tier.from} exalted`)), option(HIDDEN, "Hidden"));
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
    const remove = iconButton("trash", "Remove", () => {
      plan.personal = plan.personal.filter((other) => other !== one);
      changed();
      drawOwnList();
    });
    remove.dataset.key = `remove ${place}`;
    return el("div", "loot-row loot-line", el("div", "loot-sample", sample(one.name, look, one.tier === null)), el("label", "loot-tick", box, el("span", "", "Only when unique")), picker, remove);
  }

  function drawOwnList() {
    redraw(ownList, ...plan.personal.map(ownRow));
    ownCount.textContent = String(plan.personal.length);
    ownCount.hidden = !plan.personal.length;
    addTargetButton.hidden = !target;
  }

  function drawOwn() {
    const words = el("input", "text-input");
    words.type = "search";
    words.placeholder = "Name of a base item";
    words.setAttribute("aria-label", "Find an item");
    const found = el("div", "loot-found");
    const find = calm(async () => {
      const current = ++latestFind;
      let names = [];
      try {
        names = await invoke("find_loot_names", { language, words: words.value });
      } catch (error) {
        say(ownStatus, failure(error), "error");
      }
      if (current !== latestFind) return;
      swap(
        found,
        ...names.map(({ shown, english }) =>
          asWritten(
            button("action", shown, () => {
              words.value = "";
              swap(found);
              if (addOwn(english, false, 0)) changed();
              drawOwnList();
              words.focus();
            }),
          ),
        ),
      );
      if (!names.length && words.value.trim()) swap(found, el("span", "muted", "No item of the game has these words."));
    }, TYPING_MS);
    words.addEventListener("input", find);
    swap(ownFold, ownFold.firstChild, el("div", "setting-row", words, addTargetButton, help("These items keep the look you choose, whatever their price.")), found, ownStatus, ownList);
    drawOwnList();
  }

  // --- Rules of the player's filter ---

  const ruleList = el("div");
  const ruleWords = el("input", "text-input");
  ruleWords.type = "search";
  ruleWords.placeholder = "An item, a class, a word of the filter";
  ruleWords.setAttribute("aria-label", "Find a rule");
  ruleWords.addEventListener("input", calm(drawRules, TYPING_MS));
  rulesFold.append(el("div", "setting-row", ruleWords, help("Change how a rule looks, or show and hide its items. The rules above come first.")), ruleList);

  async function loadRules() {
    const current = ++latestRules;
    rules = [];
    rulesFold.hidden = !plan.source;
    if (!plan.source) return;
    swap(ruleList, loading("Reading your filter…"));
    try {
      const answer = await invoke("get_loot_rules", { source: plan.source });
      if (current !== latestRules) return;
      rules = answer.map((rule) => ({ ...rule, words: [rule.note, ...rule.conditions].join(" ").toLowerCase() }));
      drawRules();
    } catch (error) {
      if (current === latestRules) swap(ruleList, failed(failure(error), button("action", "Try again", loadRules)));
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
    const editor = el("div");
    const place = el("div", "loot-sample");
    const shown = el("div");
    const title = asWritten(el("span", "loot-title muted small", ruleTitle(rule)));
    title.title = rule.conditions.join("\n");
    const now = () => ({ look: rule.look, hidden: rule.hidden, ...plan.edits[rule.key] });
    const reset = iconButton("undo", "Undo my changes", () => {
      delete plan.edits[rule.key];
      changed();
      if (editor.firstChild) edit.click();
      draw();
      edit.focus();
    });
    const edit = lookButton(editor, () =>
      lookEditor(now().look, view, (look) => {
        setEdit(rule, { look });
        draw();
      }),
    );
    const draw = () => {
      const { look, hidden } = now();
      swap(place, sample(rule.sample || "Item", look, hidden), extras(look));
      const options = [{ id: false, label: "Show" }, { id: true, label: "Hide" }];
      swap(shown, segments("Show or hide", options, hidden, (value) => {
        setEdit(rule, { hidden: value });
        draw();
        shown.querySelector(".active")?.focus();
      }));
      reset.classList.toggle("loot-same", !(rule.key in plan.edits));
    };
    draw();
    return el("div", "loot-line", el("div", "loot-row", place, title, shown, reset, edit), editor);
  }

  function drawRules() {
    const words = ruleWords.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = rules.filter((rule) => words.every((word) => rule.words.includes(word)));
    // What the player changed comes first: it is what they look for.
    found.sort((a, b) => Number(b.key in plan.edits) - Number(a.key in plan.edits));
    swap(
      ruleList,
      el("p", "muted small", found.length > RULES_SHOWN ? `Rules shown: ${RULES_SHOWN} of ${found.length}. Type a word to find the others.` : `Rules: ${found.length}`),
      ...found.slice(0, RULES_SHOWN).map(ruleRow),
    );
  }

  // --- Writing ---

  /** What the copy is worth now: never written, out of date, or written at that time. */
  function drawState(why = "") {
    problem = why;
    if (problem) return swap(writeStatus, el("span", "status error", problem));
    if (!made) return swap(writeStatus, el("span", "muted", "Not written yet"));
    if (unwritten) return swap(writeStatus, el("span", "gap", "Changes not written yet"));
    const said = tip(el("span", "", `Written ${ago(made.when)}`), `${made.name}\n${new Date(made.when * 1000).toLocaleString(language)}`);
    said.tabIndex = 0;
    // Said in full just after the writing.
    swap(writeStatus, el("span", "positive row", icon("check"), said), ...(doneBox.firstChild ? [] : [help(IN_THE_GAME)]));
  }

  /** Shown once, when it serves: the game does not take a new filter by itself. */
  function drawDone() {
    const close = iconButton("close", "Close", () => {
      swap(doneBox);
      drawState();
      write.focus();
    });
    swap(doneBox, el("div", "loot-done", icon("key"), el("div", "", asWritten(el("strong", "", made.name)), el("div", "", IN_THE_GAME)), close));
  }

  async function writeFilter() {
    write.disabled = true;
    swap(writeStatus, el("span", "muted", "Reading the prices and writing your filter…"));
    try {
      made = await invoke("write_loot_filter", { plan });
      unwritten = false;
      drawDone();
      drawState();
    } catch (error) {
      drawState(failure(error));
    }
    write.disabled = false;
    if (document.activeElement === document.body) write.focus(); // lost while it was disabled
  }

  return {
    /** The page; `build` is the target build the player follows, or null. */
    show(build) {
      target = build;
      if (!started) open();
      else if (plan) {
        drawOwnList();
        if (!write.disabled) drawState(problem);
      }
      return root;
    },
  };
}
