// Checked in game page: the items the player checked with the overlay while the list was on, the
// ones better than what is worn first. Prices of magic and rare items come only from a key press on
// the item (ADR-0005); the page asks poe.ninja again for the others, on a click.

import { button, el, empty, failed, gain, iconButton, loading, note, swap, tip } from "./dom.js";
import { ago } from "./format.js";
import { icon } from "./icons.js";
import { rawText } from "./items.js";
import { keyCap } from "./keys.js";
import { itemTile, money, redraw } from "./market.js";
import { createSearchText } from "./search-text.js";

const amount = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });

/** Magic and rare items: no price list has them, and they can be crafted. */
const isRolled = (item) => item.rarity === "magic" || item.rarity === "rare";

const lacksPrice = (item) => isRolled(item) && !item.price;

/** Sum of the prices, in divine when it is worth one. */
function total(items) {
  const sum = (currency) => items.reduce((all, item) => all + (item.price?.[currency] ?? 0), 0);
  const [divine, exalted] = [sum("divine"), sum("exalted")];
  return divine >= 1 ? `${amount.format(divine)} divine` : exalted ? `${amount.format(exalted)} exalted` : null;
}

/** Creates the page. `invoke` calls a Tauri command; `go(page, source)` opens another one. */
export function createStash(invoke, go) {
  let sheet = null;
  let items = null; // null until read
  let problem = null; // why the list could not be read
  let build = null; // the player's character; an item compared with another one is outdated
  let saving = false;
  let priced = true; // the price search is on: rare items get a price when they are checked
  let selected = null; // item id
  let filter = "";
  let shown = false; // the page has been opened: until then nothing is computed
  let checking = false;
  let emptying = false; // the player is asked to confirm
  let loads = 0;
  const refused = new Set(); // `id build` pairs PoB2 refused: not tried again for this build

  const toggle = el("input");
  toggle.type = "checkbox";
  toggle.addEventListener("change", () => save(toggle.checked));
  const keep = el("label", "stash-keep", toggle, el("span", "", "Keep what I check"));
  const keeping = el("div", "row", keep, keyCap("check"));
  // Where the price search is turned on: Price check, on the first item that lacks a price.
  const rares = button("action", "Price rare items", () => go("market", { text: items.find(lacksPrice).text }));
  const reprice = iconButton("refresh", "Update prices", updatePrices);
  const clear = iconButton("trash", "Empty the list…", () => {
    emptying = true;
    draw();
    bar.querySelector(".stash-sure button")?.focus();
  });
  const search = el("input", "text-input stash-filter");
  search.type = "search";
  search.placeholder = "Filter";
  search.setAttribute("aria-label", "Filter by name, base or mod");
  search.addEventListener("input", () => {
    filter = search.value.trim().toLowerCase();
    draw();
  });
  const worth = el("div", "stash-worth");
  const tools = el("div", "row", search, reprice, clear);
  const bar = el("section", "panel stash-bar");
  const status = el("p", "status");
  const list = el("section", "panel stash-list");
  const detail = el("div", "stash-detail");
  const body = el("div", "cols stash-cols", list, detail);
  const searchText = createSearchText(invoke);
  const root = el("div", "stack");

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

  const save = (on) => act(() => invoke("set_stash_saving", { on }));

  /** Same name and base as an item worn: that one, or a second copy of a unique. */
  function isWorn(item) {
    if (item.rarity !== "rare" && item.rarity !== "unique") return false;
    return sheet.items.some((worn) => worn.name.includes(item.title) && (worn.base_name === item.base || worn.name.includes(item.base)));
  }

  /** What to wear first, then the best prices, and last what is worn already. */
  function inOrder(entries) {
    const known = entries.map((item) => {
      const worn = isWorn(item);
      const better = !worn && item.kind === "upgrade";
      return { item, worn, better, rank: better ? 0 : worn ? 2 : 1, gain: better ? (item.verdict?.gain ?? 0) : 0, worth: item.price?.exalted ?? -1 };
    });
    return known.sort((a, b) => a.rank - b.rank || b.gain - a.gain || b.worth - a.worth);
  }

  function visible() {
    return filter ? items.filter((item) => item.text.toLowerCase().includes(filter) || item.title.toLowerCase().includes(filter)) : items;
  }

  const gainOf = ({ verdict }) => (verdict ? [gain(verdict.damage_percent, verdict.survival_percent)] : []);

  function row({ item, worn, better }, isSelected) {
    const node = button(`slot-row stash-row ${item.rarity}${isSelected ? " selected" : ""}`, null, () => {
      selected = item.id;
      draw();
    });
    node.dataset.keep = item.id;
    node.setAttribute("aria-pressed", String(isSelected));
    const name = el("span", `stash-name ${item.rarity}`, el("span", "slot-item", item.title));
    if (item.base) name.append(el("span", "slot-base", item.base));
    const mark = el("span", "stash-mark");
    if (better) mark.append(tip(el("span", "tag stash-better", icon("upgrade"), el("span", "", "Better")), "Better than what you wear"));
    if (worn) mark.append(tip(el("span", "tag muted", "Worn"), "Same name and base as an item you wear. A second copy of a unique lands here too."));
    const price = item.price ? el("span", "stash-price", ...money(item.price.headline)) : el("span", "stash-price muted small", "No price");
    // The name of a rare is drawn at random: only its base has a picture.
    node.append(itemTile(item.rarity === "rare" ? [item.base] : [item.title, item.base], item.rarity), name, mark, el("span", "stash-gain", ...gainOf(item)), price);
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

  function detailPanel({ item }) {
    const header = el("div", `item-header ${item.rarity}`, el("div", "item-name", item.title));
    if (item.base) header.append(el("div", "item-base", item.base));
    const { price, verdict } = item;
    const parts = [header, price ? el("strong", "stash-value", ...money(price.headline)) : el("strong", "stash-value muted", "No price")];
    if (price) parts.push(el("p", "muted small", `${price.detail} · ${ago(price.checked * 1000)}`));
    if (verdict) parts.push(el("div", "row", el("span", "", `Against your ${verdict.slot}`), ...gainOf(item)));
    parts.push(...item.notes.map((text) => el("p", "muted small", text)));
    const actions = el("div", "row stash-actions");
    if (isRolled(item)) {
      actions.append(
        button("action primary", price ? "Find similar items" : "Price", () => go("market", { text: item.text })),
        button("action", "Craft", () => go("craft", { text: item.text })),
        iconButton("open", "Open on the trade site", () => act(() => invoke("open_stash_search", { id: item.id }))),
      );
    }
    actions.append(iconButton("trash", "Remove from the list", () => act(() => invoke("remove_from_stash", { id: item.id })), "stash-remove"));
    [...actions.children].forEach((node, index) => { node.dataset.keep = `action ${index}`; });
    parts.push(actions, textOf(item));
    return el("section", "panel", ...parts);
  }

  function drawBar(entries) {
    toggle.checked = saving;
    const sum = total(entries);
    const parts = [];
    if (sum) parts.push(el("span", "muted small", "Total"), el("strong", "stash-value", ...money(sum)));
    const known = entries.filter((item) => item.price).length;
    const all = entries.length === 1 ? "1 item" : `${entries.length} items`;
    // The sum leaves out the items without a price: never said to be the worth of all of them.
    const count = el("span", "", sum && known < entries.length ? `${known} of ${entries.length} priced` : all);
    parts.push(el("span", "row muted small", count, ...(sum ? ["·", note(el("span", "", "asking prices"), "Asking prices, not sales.")] : [])));
    if (!priced && items.some(lacksPrice)) parts.push(rares);
    swap(worth, ...parts);
    if (!emptying) {
      swap(bar, worth, keeping, tools);
      return;
    }
    const cancel = button("action", "Cancel", () => {
      emptying = false;
      draw();
      clear.focus();
    });
    const sure = button("action", "Remove all", () => {
      emptying = false;
      act(() => invoke("remove_from_stash", {}));
    });
    swap(bar, el("div", "row stash-sure", el("span", "gap", `Remove all ${items.length} items from the list?`), cancel, sure));
  }

  /** Nothing in the list: how to fill it. */
  function nothing() {
    if (!saving) return empty("bag", "Keep the items you check in game", button("action primary", "Turn on", () => save(true)));
    return empty("bag", "In game: hover an item, press", keyCap("check"));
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
    if (!items.length) {
      toggle.checked = saving;
      emptying = false;
      swap(root, el("section", "panel stash-nothing", nothing(), ...(saving ? [keep] : [])), status, searchText.root);
      return;
    }
    const entries = visible();
    keeping.prepend(keep); // the empty list borrows it
    drawBar(entries);
    const order = inOrder(entries);
    const chosen = order.find(({ item }) => item.id === selected) ?? order[0];
    redraw(body, () => {
      list.replaceChildren(...(order.length ? order.map((entry) => row(entry, entry === chosen)) : [empty("search", "No item matches this filter.")]));
      detail.replaceChildren(...(chosen ? [detailPanel(chosen)] : []));
    });
    swap(root, bar, status, body, searchText.root);
  }

  async function readOption() {
    try {
      priced = (await invoke("get_price_settings")).trade_search;
    } catch (error) {
      console.error("cannot read the price settings", error);
    }
  }

  async function load() {
    const current = ++loads;
    try {
      const fresh = await invoke("get_stash");
      if (current !== loads) return;
      ({ items, saving } = fresh);
      problem = null;
    } catch (error) {
      if (current !== loads) return;
      if (items) say(String(error).slice(0, 200), "error");
      else problem = String(error);
      draw();
      return;
    }
    draw();
    if (!items.length) return;
    // The engine may be busy for a while: the list does not wait for it.
    try {
      const against = await invoke("get_build_id");
      if (current !== loads) return;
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
    const next = () => items.find((item) => item.rarity !== "other" && item.build !== build && !refused.has(`${item.id} ${build}`));
    for (let item = next(); item; item = next()) {
      const left = items.filter((entry) => entry.rarity !== "other" && entry.build !== build).length;
      say(`Comparing with your current character… ${left} left`);
      const against = build;
      try {
        await invoke("recheck_stash_item", { id: item.id });
      } catch (error) {
        console.error("cannot compare", item.title, error);
      }
      // Marked even after a success: a build that changes meanwhile has another number.
      refused.add(`${item.id} ${against}`);
      done += 1;
      try {
        ({ items, saving } = await invoke("get_stash"));
        build = await invoke("get_build_id");
      } catch {
        break;
      }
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
    /** The page, compared with the player's `sheet`. */
    show(live) {
      const before = priced;
      readOption().then(() => priced !== before && items && draw()); // it may have changed since
      if (live !== sheet || !shown) {
        sheet = live;
        searchText.show(live);
        shown = true;
        draw();
        load();
      }
      return root;
    },
    /** The list changed in the background (an item was checked in game). */
    changed() {
      if (shown) load();
    },
  };
}
