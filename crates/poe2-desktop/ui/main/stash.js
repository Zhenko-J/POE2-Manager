// Stash page: what the player has in the game, tab by tab, as the overlay saw it when the mouse went
// over it, and the items checked with a key. Prices of magic and rare items come only from a key press
// or a click (ADR-0005); the page asks poe.ninja again for the others, on a click.

import { button, el, empty, failed, gain, iconButton, loading, note, renew, segments, swap, tip } from "./dom.js";
import { ago } from "./format.js";
import { icon } from "./icons.js";
import { rawText } from "./items.js";
import { hasKey, keyCap } from "./keys.js";
import { itemTile, money } from "./market.js";
import { BOTH_NOTICE, HOVER_NOTICE, consentBox } from "./prices.js";
import { createSearchText } from "./search-text.js";
import { ALL, NOWHERE, cell, emptySlot, followArrows, frame, inWords, isOnPage, layOut, pagesOf, pictured, reach, sortOut, tabEntry, unread, worthOf } from "./stash-grid.js";

/** The mouse can go over several items a second: the page is read again once for all of them. */
const GATHER_MS = 250;
/** While items are compared one after the other, the list is read again at most this often. */
const FRESH_MS = 1000;
/** Lines of the list shown at once. */
const LINES = 200;

/** Magic and rare items: no price list has them, and they can be crafted. */
const isRolled = (item) => item.rarity === "magic" || item.rarity === "rare";

const lacksPrice = (item) => isRolled(item) && !item.price && !item.waiting;

/** How many `items` there are. A sum leaves out those without a price: never said to be the worth of all of them. */
function counted(items) {
  const known = items.filter((item) => item.price).length;
  if (known && known < items.length) return `${known} of ${items.length} priced`;
  return items.length === 1 ? "1 item" : `${items.length} items`;
}

/**
 * Creates the page. `invoke` calls a Tauri command; `go(page, source)` opens another one, and
 * `openKeys()` shows where keys are chosen.
 */
export function createStash(invoke, go, openKeys) {
  let sheet = null; // null without a character: the stash does not need one
  let items = null; // null until read
  let tabs = [];
  let readsTabs = false; // the app reads the stash of the game: until it says so, only the key fills the list
  let problem = null; // why the list could not be read
  let build = null; // the player's character; an item compared with another one is outdated
  let saving = false;
  let priced = true; // the price search is on: rare items get a price when they are checked
  let hovers; // the search on hover is on; undefined when the app cannot do it
  let consent = null; // its notice, while the player reads it
  let opened = null; // the tab the player chose; until then, the one seen last in the game
  const turned = new Map(); // id of a tab -> the page of it the player chose
  let selected = null; // item id
  let wanted = null; // id of an item another page asked for, until the list is read
  let filter = "";
  let lines = LINES;
  let shown = false; // the page has been opened: until then nothing is computed
  let checking = false;
  let asking = null; // what the player is asked to confirm: ALL, or the id of a tab
  let removable = null; // id of the tab that is open, when it is one of the game
  let loads = 0;
  let timer = null;
  const refused = new Set(); // `id build` pairs PoB2 refused: not tried again for this build
  const drawn = new Map(); // `kind id` -> { key, node }: what did not change keeps its node
  const translations = new Map(); // English name -> the same in the language of the player

  const toggle = el("input");
  toggle.type = "checkbox";
  toggle.addEventListener("change", () => act(() => invoke("set_stash_saving", { on: toggle.checked })));
  const keep = el("label", "stash-keep", toggle, el("span", "", "Keep what I check"));
  // Turns the search on hover on; without it, Price check does, on the first item that lacks a price.
  const rares = button("action", "Price rare items", () => {
    if (hovers === undefined) return go("market", { text: items.find(lacksPrice).text });
    consent = consent ? null : consentBox("stash-notice", priced ? HOVER_NOTICE : BOTH_NOTICE, searchOnHover, () => {
      consent = null;
      draw();
      rares.focus();
    });
    draw();
    consent?.focus();
  });
  const reprice = iconButton("refresh", "Update prices", updatePrices);
  const clear = button("action quiet", "Empty the list…", () => ask(ALL));
  const drop = button("action quiet", "Remove this tab…", () => ask(removable));
  const search = el("input", "text-input stash-filter");
  search.type = "search";
  search.placeholder = "Filter";
  search.setAttribute("aria-label", "Filter by name, base or mod");
  search.addEventListener("input", () => {
    filter = search.value.trim().toLowerCase();
    lines = LINES;
    draw();
  });
  const worth = el("div", "stash-worth");
  const tools = el("div", "row stash-tools", search, reprice);
  const bar = el("section", "panel stash-bar", worth, tools);
  const foot = el("div", "row stash-foot");
  const status = el("p", "status");
  const row = el("nav", "stash-tabs");
  row.setAttribute("aria-label", "Stash");
  const head = el("div", "stash-head");
  const pager = el("div", "stash-pages");
  const place = el("div", "stash-place");
  const view = el("section", "panel stash-view", head, pager, place);
  const detail = el("div", "stash-detail");
  const body = el("div", "cols stash-cols", view, detail);
  const searchText = createSearchText(invoke);
  const root = el("div", "stack");
  followArrows(place);

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status ${kind}`.trim();
  }

  /** Runs one command, then reads the list again; an error is shown, never thrown. */
  async function act(run) {
    try {
      await run();
      say("");
    } catch (error) {
      say(String(error).slice(0, 200), "error");
    }
    await load();
  }

  // --- What is known of an item ---

  /** Same name and base as an item worn: that one, or a second copy of a unique. */
  function isWorn(item) {
    if (!sheet || item.place || (item.rarity !== "rare" && item.rarity !== "unique")) return false;
    return sheet.items.some((worn) => worn.name.includes(item.title) && (worn.base_name === item.base || worn.name.includes(item.base)));
  }

  /** What to wear first, then the best prices, and last what is worn already. */
  function inOrder(some) {
    const known = some.map((item) => {
      const worn = isWorn(item);
      const better = !worn && item.kind === "upgrade";
      return { item, worn, better, rank: better ? 0 : worn ? 2 : 1, gain: better ? (item.verdict?.gain ?? 0) : 0, worth: item.price?.exalted ?? -1 };
    });
    return known.sort((a, b) => a.rank - b.rank || b.gain - a.gain || b.worth - a.worth);
  }

  function matches(item) {
    if (!filter) return true;
    const names = [item.title, item.base, translations.get(item.title), translations.get(item.base), item.text];
    return names.some((text) => text?.toLowerCase().includes(filter));
  }

  const gainOf = ({ verdict }) => (verdict ? [gain(verdict.damage_percent, verdict.survival_percent)] : []);

  const nameOf = (tab) => {
    const node = el("span", "stash-tab-name", tab.name || `Tab ${tabs.indexOf(tab) + 1}`);
    if (tab.name) node.translate = false; // the player's own words
    return node;
  };

  /** The node `make()` drew for `what`, made again only when `key` is not the one of last time. */
  function kept(what, key, make) {
    const known = drawn.get(what);
    if (known?.key === key) return known.node;
    const node = make();
    drawn.set(what, { key, node });
    return node;
  }

  function choose(id) {
    selected = id;
    draw();
  }

  /** The cell or the line of an item, with what changes from one drawing to the next. */
  function marked(node, isSelected) {
    node.classList.toggle("selected", isSelected);
    node.setAttribute("aria-pressed", String(isSelected));
    return node;
  }

  // --- The pieces of the page ---

  function line({ item, worn, better }, tab) {
    const node = button(`slot-row stash-row ${item.rarity}`, null, () => choose(item.id));
    const name = el("span", `stash-name ${item.rarity}`, el("span", "slot-item", item.count > 1 ? `${item.title} × ${item.count}` : item.title));
    const under = [item.base && el("span", "", item.base), tab && nameOf(tab)].filter(Boolean);
    if (under.length === 2) under.splice(1, 0, el("span", "", "·"));
    if (under.length) name.append(el("span", "slot-base stash-under", ...under));
    const mark = el("span", "stash-mark");
    if (better) mark.append(tip(el("span", "tag stash-better", icon("upgrade"), el("span", "", "Better")), "Better than what you wear"));
    if (worn) mark.append(tip(el("span", "tag muted", "Worn"), "Same name and base as an item you wear. A second copy of a unique lands here too."));
    const price = item.price ? el("span", "stash-price", ...money(item.price.headline)) : el("span", "stash-price muted small", item.waiting ? "…" : "No price");
    node.append(itemTile(pictured(item), item.rarity), name, mark, el("span", "stash-gain", ...gainOf(item)), price);
    return node;
  }

  /** The block above the first line has the class, the rarity, the name and the base: shown already. */
  function textOf(item) {
    const text = item.text
      .replaceAll("\r", "")
      .split(/^-+$/m)
      .slice(1)
      .map((block) => block.trim())
      .join("\n");
    // Same shape as an equipped item, so that the text is coloured the same way.
    return rawText({ raw: text, name: item.title, base_name: item.base ?? "", rarity: item.rarity });
  }

  function detailPanel(item, tab) {
    const header = el("div", `item-header ${item.rarity}`, el("div", "item-name", item.count > 1 ? `${item.title} × ${item.count}` : item.title));
    if (item.base) header.append(el("div", "item-base", item.base));
    const { price, verdict } = item;
    const parts = [header, price ? el("strong", "stash-value", ...money(price.headline)) : el("strong", "stash-value muted", item.waiting ? "Looking for its price…" : "No price")];
    if (price) parts.push(el("p", "muted small", `${price.detail} · ${ago(price.checked * 1000)}`));
    if (verdict) parts.push(el("div", "row", el("span", "", `Against your ${verdict.slot}`), ...gainOf(item)));
    parts.push(...(item.notes ?? []).map((text) => el("p", "muted small", text)));
    const actions = el("div", "row stash-actions");
    if (isRolled(item)) {
      actions.append(
        button("action primary", price ? "Find similar items" : "Price", () => go("market", { text: item.text })),
        button("action", "Craft", () => go("craft", { text: item.text })),
        iconButton("open", "Open on the trade site", () => act(() => invoke("open_stash_search", { id: item.id }))),
      );
    }
    if (tab) {
      const where = button("action quiet", null, () => open(tab.id, item.id));
      where.append(icon("stash"), nameOf(tab));
      actions.append(where);
    }
    actions.append(iconButton("trash", "Remove from the list", () => act(() => invoke("remove_from_stash", { id: item.id })), "stash-remove"));
    parts.push(actions, textOf(item));
    return el("section", "panel", ...parts);
  }

  /** What everything is worth, or what the filter found. */
  function drawBar(found) {
    const sum = worthOf(found);
    const parts = [el("span", "muted small", filter ? counted(found) : "Total")];
    if (sum) parts.push(el("strong", "stash-value", ...money(inWords(sum))));
    const about = filter ? [] : [el("span", "", counted(found))];
    if (sum) about.push(...(about.length ? ["·"] : []), note(el("span", "", "asking prices"), "Asking prices, not sales."));
    parts.push(el("span", "row muted small", ...about));
    if (!(hovers ?? priced) && items.some(lacksPrice)) parts.push(rares);
    else consent = null;
    renew(worth, ...parts);
  }

  /** Asks before taking `what` out of the list: everything, or a tab. */
  function ask(what) {
    asking = what;
    draw();
    foot.querySelector(".stash-sure button")?.focus();
  }

  /** `tab`: the one that is open, when it is one of the game. */
  function drawFoot(tab) {
    if (asking === null || (asking !== ALL && asking !== tab?.id)) {
      const ends = kept("ends", "", () => el("div", "row stash-ends"));
      removable = tab?.id ?? null;
      swap(ends, ...(tab ? [drop] : []), ...(items.length ? [clear] : []));
      swap(foot, keep, ...(items.length ? [keyCap("check")] : []), ...(ends.childElementCount ? [ends] : []));
      return;
    }
    const all = asking === ALL;
    const cancel = button("action", "Cancel", () => {
      asking = null;
      draw();
      (all ? clear : drop).focus();
    });
    const sure = button("action", all ? "Remove all" : "Remove", () => {
      asking = null;
      act(() => (all ? invoke("remove_from_stash", {}) : invoke("remove_stash_tab", { id: tab.id })));
    });
    const question = all ? `Remove all ${items.length} items from the list?` : "Remove this tab and its items from the list?";
    renew(foot, el("div", "row stash-sure", el("span", "gap", question), cancel, sure));
  }

  /** Opens the tab `id`, on the item `item` when there is one. */
  function open(id, item = null) {
    opened = id;
    asking = null;
    selected = item;
    const page = items.find((one) => one.id === item)?.place?.page;
    if (page) turned.set(id, page);
    lines = LINES;
    draw();
    if (item) place.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
  }

  /** The tab to show: the one chosen, else the one the mouse was in last, else everything. */
  function current(held) {
    if (opened === ALL || held.has(opened)) return opened;
    const seen = tabs.filter((tab) => tab.read).sort((a, b) => b.read - a.read)[0];
    return seen?.id ?? tabs[0]?.id ?? ALL;
  }

  function drawTabs(held, id) {
    const entries = tabs.map((tab) => ({ id: tab.id, name: nameOf(tab) }));
    if (held.has(NOWHERE)) entries.push({ id: NOWHERE, name: el("span", "", "Place unknown") });
    const all = { id: ALL, name: el("span", "", "All"), items: items.filter(matches) };
    renew(
      row,
      ...[all, ...entries.map((entry) => ({ ...entry, items: held.get(entry.id).filter(matches) }))].map((entry) =>
        tabEntry(entry, entry.id === id, Boolean(filter), () => open(entry.id)),
      ),
    );
  }

  function drawHead(tab, found) {
    const parts = [el("h2", "", nameOf(tab)), el("span", "muted small", counted(found))];
    if (tab.read) parts.push(el("span", "muted small", `Seen ${ago(tab.read * 1000)}`));
    if (tab.unknown?.length) parts.push(el("span", "small stash-left", `Not read yet: ${tab.unknown.length}`));
    const sum = worthOf(found);
    if (sum) parts.push(el("strong", "stash-price", ...money(inWords(sum))));
    swap(head, ...parts);
  }

  /** The page of `tab` to show: the one chosen, else the one read last. Null when it has only one. */
  function pageOf(tab) {
    const pages = pagesOf(tab);
    if (!pages.length) return null;
    if (pages.some(({ id }) => id === turned.get(tab.id))) return turned.get(tab.id);
    return pages.reduce((last, one) => ((one.read ?? 0) > (last.read ?? 0) ? one : last)).id;
  }

  /** The parts of a tab the game shows one at a time. With a filter, those where it finds something say how much. */
  function drawPages(tab, page, held) {
    const pages = tab ? pagesOf(tab) : [];
    if (!pages.length) return swap(pager);
    const label = ({ id, name }) => {
      const found = filter ? held.filter((item) => item.place.page === id && matches(item)).length : 0;
      return found ? `${name} (${found})` : name;
    };
    const turn = (id) => {
      turned.set(tab.id, id);
      selected = null;
      draw();
    };
    renew(pager, segments("Stash", pages.map((one) => ({ id: one.id, label: label(one) })), page, turn));
  }

  /** The open tab, every item at its place; those the filter leaves out stay, faded. */
  function drawGrid(tab, page, held, chosen) {
    const nodes = held.map((entry) => {
      const { item, better } = entry;
      const key = JSON.stringify([item.title, item.base, item.rarity, item.count, item.price, item.waiting, better]);
      const node = marked(kept(`cell ${item.id}`, key, () => cell(item, better, () => choose(item.id))), item === chosen);
      node.classList.toggle("off", !matches(item));
      return { item, node };
    });
    const { placed, unknown, slots, loose } = layOut(tab, page, nodes);
    const drawings = [];
    // A page the player never opened in the game: what it holds is not known, it is not empty.
    const never = pagesOf(tab).some((one) => one.id === page && !one.read) && !placed.length;
    const grid = never ? null : frame(tab, held.map(({ item }) => item));
    if (never) drawings.push(empty("stash", "Not read yet: open it in the game"));
    if (grid) {
      const same = kept(`grid ${tab.id}`, `${grid.className} ${grid.style.cssText}`, () => grid);
      same.classList.toggle("filtered", Boolean(filter));
      const holes = kept(`slots ${tab.id}`, JSON.stringify(slots), () => slots.map((slot) => emptySlot(slot, tab)));
      const marks = kept(`unread ${tab.id}`, JSON.stringify(unknown), () => unknown.map((one) => unread(one, tab)));
      swap(same, ...holes, ...marks, ...placed);
      drawings.push(same);
    }
    if (loose.length) {
      const tiles = kept(`tiles ${tab.id}`, "", () => el("div", "stash-tiles"));
      swap(tiles, ...loose);
      drawings.push(tiles);
    }
    swap(place, ...drawings);
    reach(place, nodes.find(({ item }) => item === chosen)?.node);
  }

  function drawList(order, chosen) {
    const tabOf = (item) => tabs.find((tab) => tab.id === item.place?.tab);
    const nodes = order.slice(0, lines).map((entry) => {
      const { item, worn, better } = entry;
      const key = JSON.stringify([item, worn, better, tabOf(item)?.name]);
      return marked(kept(`line ${item.id}`, key, () => line(entry, tabOf(item))), item === chosen);
    });
    if (order.length > lines) {
      nodes.push(button("action stash-more", "Show more", () => {
        lines += LINES;
        draw();
      }));
    }
    swap(head);
    const list = kept("list", "", () => el("div", "stash-list"));
    swap(list, ...(nodes.length ? nodes : [empty("search", "No item matches this filter.")]));
    swap(place, list);
  }

  /** Nothing in the list: the one thing to do next. */
  function howToFill() {
    const press = (action) => (hasKey(action) ? keyCap(action) : button("action primary", "Choose the key", openKeys));
    if (readsTabs) return empty("stash", "In the game, press this key and move the mouse over your stash", press("prices"));
    if (saving) return empty("stash", "In game: hover an item, press", press("check"));
    return empty("stash", "Keep the items you check in game", button("action primary", "Turn on", () => act(() => invoke("set_stash_saving", { on: true }))));
  }

  function draw() {
    if (!items) {
      const again = button("action", "Try again", () => {
        problem = null;
        draw();
        load();
      });
      swap(root, el("section", "panel", problem ? failed(problem, again) : loading("Reading your list…")));
      return;
    }
    toggle.checked = saving;
    if (!items.length && !tabs.length) {
      asking = null;
      if (readsTabs || saving) drawFoot();
      else swap(foot); // the button above turns the same thing on
      swap(root, el("section", "panel", howToFill()), status, ...below());
      return;
    }
    if (wanted) {
      const item = items.find((one) => one.id === wanted);
      wanted = null;
      search.value = filter = "";
      if (item) return open(tabs.find((one) => one.id === item.place?.tab)?.id ?? ALL, item.id);
    }
    const held = sortOut(items, tabs);
    const id = current(held);
    const tab = tabs.find((one) => one.id === id);
    const page = tab ? pageOf(tab) : null;
    const inside = id === ALL ? items : held.get(id).filter((item) => !tab || isOnPage(item, tab, page));
    const order = inOrder(inside.filter(matches));
    // What the detail shows first is what matters most in the tab.
    const chosen = inside.find((item) => item.id === selected) ?? order[0]?.item;
    drawBar(items.filter(matches));
    drawFoot(tab);
    if (tabs.length) drawTabs(held, id);
    if (tab) {
      drawHead(tab, held.get(id).filter(matches));
      drawPages(tab, page, held.get(id));
      drawGrid(tab, page, inOrder(inside), chosen);
    } else {
      drawPages(null);
      drawList(order, chosen);
    }
    if (chosen) {
      const from = tab ? null : tabs.find((one) => one.id === chosen.place?.tab);
      const { price } = chosen;
      const key = JSON.stringify([chosen, from?.name, price && ago(price.checked * 1000)]);
      swap(detail, kept("detail", key, () => detailPanel(chosen, from)));
    } else swap(detail);
    swap(root, bar, ...(consent ? [consent] : []), status, ...(tabs.length ? [row] : []), body, ...below());
    forget();
  }

  /** What serves now and then. The words for the search box are chosen for a character. */
  const below = () => [...(sheet ? [searchText.root] : []), foot];

  /** Drops the nodes of the items that are gone. */
  function forget() {
    const ids = new Set(items.map((item) => item.id));
    for (const what of drawn.keys()) {
      const [, kind, id] = /^(cell|line) (.*)$/s.exec(what) ?? [];
      if (kind && !ids.has(id)) drawn.delete(what);
    }
  }

  // --- Reading ---

  async function readOption() {
    try {
      ({ trade_search: priced, hover_search: hovers } = await invoke("get_price_settings"));
    } catch (error) {
      console.error("cannot read the price settings", error);
    }
  }

  /** The player has read the notice: both options, since the search on hover uses the first one. */
  async function searchOnHover() {
    let warning;
    try {
      const { league } = await invoke("get_price_settings");
      warning = await invoke("set_price_settings", { league, tradeSearch: true, hoverSearch: true });
    } catch (error) {
      say(String(error).slice(0, 200), "error");
      return;
    }
    say(warning ?? "", "warn");
    await readOption();
    draw();
    (row.querySelector(".active") ?? search).focus(); // the button of the notice is gone
  }

  /** The names in the language of the player, so that the filter finds what the page shows. */
  async function readNames() {
    const language = document.documentElement.lang;
    if (language === "en") return;
    const texts = [...new Set(items.flatMap((item) => [item.title, item.base]))].filter((text) => text && !translations.has(text)).slice(0, 2000);
    if (!texts.length) return;
    try {
      const said = await invoke("translate_game_texts", { language, texts });
      texts.forEach((text, index) => translations.set(text, said[index]));
      if (filter) draw();
    } catch (error) {
      console.error("cannot translate the names of the list", error);
    }
  }

  /** Takes an answer of `get_stash`. */
  function take(fresh) {
    items = fresh.items;
    tabs = fresh.tabs ?? [];
    readsTabs = Array.isArray(fresh.tabs);
    saving = fresh.saving;
  }

  async function load() {
    const request = ++loads;
    try {
      const fresh = await invoke("get_stash");
      if (request !== loads) return;
      take(fresh);
      problem = null;
    } catch (error) {
      if (request !== loads) return;
      if (items) say(String(error).slice(0, 200), "error");
      else problem = String(error);
      draw();
      return;
    }
    draw();
    if (!items.length) return;
    readNames();
    if (!sheet) return; // nothing to compare with
    // The engine may be busy for a while: the list does not wait for it.
    try {
      const against = await invoke("get_build_id");
      if (request !== loads) return;
      build = against;
    } catch (error) {
      console.error("cannot tell the character the list is compared with", error);
      return;
    }
    compareOutdated();
  }

  /** Compares again, one at a time, the items last compared with another character. */
  async function compareOutdated() {
    if (checking || !build) return;
    checking = true;
    let done = 0;
    let read = performance.now();
    const outdated = () => items.filter((item) => item.rarity !== "other" && item.build !== build && !refused.has(`${item.id} ${build}`));
    for (let left = outdated(); left.length; left = outdated()) {
      const [item] = left;
      say(`Comparing with your current character… ${left.length} left`);
      const against = build;
      try {
        await invoke("recheck_stash_item", { id: item.id });
      } catch (error) {
        console.error("cannot compare", item.title, error);
      }
      // Marked even after a success: a build that changes meanwhile has another number.
      refused.add(`${item.id} ${against}`);
      done += 1;
      if (left.length > 1 && performance.now() - read < FRESH_MS) continue;
      try {
        take(await invoke("get_stash"));
        build = await invoke("get_build_id");
      } catch {
        break;
      }
      read = performance.now();
      draw();
    }
    if (done) say("");
    checking = false;
  }

  async function updatePrices() {
    reprice.disabled = true;
    try {
      await askPrices(items.map((item) => item.id));
    } finally {
      reprice.disabled = false;
    }
  }

  async function askPrices(ids) {
    let skipped = 0;
    let failures = 0;
    let inARow = 0;
    for (const [index, id] of ids.entries()) {
      say(`Updating prices… ${index + 1} of ${ids.length}`);
      try {
        if (!(await invoke("reprice_stash_item", { id }))) skipped += 1;
        inARow = 0;
      } catch (error) {
        failures += 1;
        inARow += 1;
        console.error("cannot update a price", error);
        if (inARow < 2) continue;
        // One item can fail alone; two in a row, the site does not answer.
        await load();
        say(String(error).slice(0, 200), "error");
        return;
      }
    }
    await load();
    const parts = [`Prices updated from poe.ninja: ${ids.length - skipped - failures}`];
    if (failures) parts.push(`failed: ${failures}`);
    if (skipped) parts.push(`not listed there: ${skipped} (magic and rare items: check them again in game)`);
    say(`${parts.join("; ")}.`);
  }

  return {
    /** The page; its items are compared with the player's `live` sheet, when there is one. */
    show(live) {
      const before = `${priced} ${hovers}`;
      readOption().then(() => `${priced} ${hovers}` !== before && items && draw()); // it may have changed since
      if (live !== sheet || !shown) {
        sheet = live;
        if (live) searchText.show(live);
        shown = true;
        draw();
        load();
      }
      return root;
    },
    /** Shows the item `id` in its tab. */
    work({ id }) {
      wanted = id;
      draw();
    },
    /** The list changed in the background: the mouse went over an item, or one was checked. */
    changed() {
      if (!shown || timer) return;
      timer = setTimeout(() => {
        timer = null;
        load();
      }, GATHER_MS);
    },
  };
}
