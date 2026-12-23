// Stash tab: the items the player checked with the overlay while the list was on, sorted by
// what to do with them. Prices of magic and rare items come only from a key press on the item
// (ADR-0005); the tab asks poe.ninja again for the others, on a click.

import { button, change, el } from "./dom.js";
import { keyCap } from "./keys.js";
import { picture } from "./pictures.js";
import { rawText } from "./items.js";
import { createSearchText } from "./search-text.js";

const amount = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });

const GROUPS = [
  { id: "wear", title: "Better than what you wear", hint: "Compared with your live character by PoB2." },
  { id: "sell", title: "To sell", hint: "No gain for this character, best price first." },
  { id: "unpriced", title: "No price yet", hint: "Search them on the trade site, or turn on the price of rare items in Settings and check them again in game." },
  { id: "currency", title: "Currency and materials", hint: null },
  { id: "worn", title: "You wear these", hint: "Same name and base as an item you wear. A second copy of a unique lands here too." },
];

/** "3 h ago" from Unix seconds. */
function ago(seconds) {
  const minutes = Math.max(0, Math.round(Date.now() / 60000 - seconds / 60));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  return hours < 48 ? `${hours} h ago` : `${Math.round(hours / 24)} days ago`;
}

/** Sum of the prices, in divine when it is worth one. */
function total(items) {
  const sum = (currency) => items.reduce((all, item) => all + (item.price?.[currency] ?? 0), 0);
  const [divine, exalted] = [sum("divine"), sum("exalted")];
  return divine >= 1 ? `${amount.format(divine)} divine` : exalted ? `${amount.format(exalted)} exalted` : null;
}

/** Creates the tab. `invoke` calls a Tauri command. */
export function createStash(invoke, go) {
  let sheet = null;
  let items = [];
  let build = null; // the live character; an item compared with another one is outdated
  let saving = false;
  let selected = null; // item id
  let filter = "";
  let shown = false; // the tab has been opened: until then nothing is computed
  let checking = false;
  let loads = 0;
  const failed = new Set(); // `id build` pairs PoB2 refused: not tried again for this build

  const root = el("div", "stash-tab");
  const toggle = el("input");
  toggle.type = "checkbox";
  toggle.addEventListener("change", () => act(() => invoke("set_stash_saving", { on: toggle.checked })));
  const how = el("div", "tip");
  const reprice = button("action", "Update prices", updatePrices);
  const search = el("input", "text-input");
  search.type = "search";
  search.placeholder = "Filter by name, base or mod";
  search.setAttribute("aria-label", "Filter the list");
  search.addEventListener("input", () => {
    filter = search.value.trim().toLowerCase();
    draw();
  });
  const clearRow = el("div", "setting-row");
  const status = el("p", "status");
  const summary = el("p", "stash-total");
  const list = el("div", "stash-groups");
  const detail = el("div");
  const searchText = createSearchText(invoke);
  root.append(
    how,
    summary,
    el("div", "setting-row", null, search, reprice, clearRow),
    status,
    el("div", "split", null, list, detail),
    searchText.root,
  );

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

  function isWorn(item) {
    if (item.rarity !== "rare" && item.rarity !== "unique") return false;
    return sheet.items.some((worn) => worn.name.includes(item.title) && (worn.base_name === item.base || worn.name.includes(item.base)));
  }

  function groupOf(item) {
    if (item.rarity === "other") return "currency";
    if (isWorn(item)) return "worn";
    if (item.kind === "upgrade") return "wear";
    return item.price ? "sell" : "unpriced";
  }

  function visible() {
    return filter ? items.filter((item) => item.text.toLowerCase().includes(filter) || item.title.toLowerCase().includes(filter)) : items;
  }

  function row(item, isSelected) {
    const node = button(`slot-row stash-row ${item.rarity}${isSelected ? " selected" : ""}`, null, () => {
      selected = item.id;
      draw();
    });
    const name = el("span", "stash-name", null, el("span", "slot-item", item.title));
    if (item.base) name.append(" ", el("span", "slot-base", item.base));
    node.append(picture([item.title, item.base], "thumb"), name, el("span", "stash-price", item.price?.headline ?? ""));
    if (item.kind === "upgrade" && item.verdict) {
      const { slot, damage_percent: damage, survival_percent: survival } = item.verdict;
      node.append(el("span", "stash-effect", null, `replaces ${slot}`, el("span", "", null, "Damage ", change(damage)), el("span", "", null, "Survival ", change(survival))));
    }
    return node;
  }

  function group({ title, hint }, entries, chosen) {
    const node = el("section", "panel list-panel", null, el("h2", "panel-title", `${title} · ${entries.length}`));
    if (hint) node.append(el("p", "muted small", hint));
    node.append(el("div", "slot-list", null, ...entries.map((item) => row(item, item.id === chosen))));
    return node;
  }

  function detailPanel(item) {
    const header = el("div", `item-header ${item.rarity}`, null, el("div", "item-name", item.title));
    if (item.base) header.append(el("div", "item-base", item.base));
    const parts = [header];
    if (item.price) {
      parts.push(el("p", "stash-value", item.price.headline), el("p", "muted small", `${item.price.detail} · checked ${ago(item.price.checked)}`));
    } else {
      parts.push(el("p", "muted", "No price yet."));
    }
    if (item.verdict) {
      const { slot, damage_percent: damage, survival_percent: survival } = item.verdict;
      parts.push(el("p", "", null, `In place of ${slot}: damage `, change(damage), ", survival ", change(survival)));
    }
    parts.push(...item.notes.map((text) => el("p", "muted small", text)));
    const actions = el("div", "setting-row");
    if (item.rarity === "magic" || item.rarity === "rare") {
      actions.append(
        button("action primary", "Find similar items", () =>
          act(async () => {
            await invoke("open_stash_search", { id: item.id });
          }),
        ),
      );
    }
    if (item.rarity === "magic" || item.rarity === "rare") {
      actions.append(button("action", "Price it", () => go("market", { text: item.text })), button("action", "Improve it", () => go("craft", { text: item.text })));
    }
    actions.append(button("action", "Remove from the list", () => act(() => invoke("remove_from_stash", { id: item.id }))));
    // Same shape as an equipped item, so that the text is coloured the same way.
    // The first block (class, rarity, name, base) is already in the header.
    const text = item.text
      .replaceAll("\r", "")
      .split(/^-+$/m)
      .slice(1)
      .map((block) => block.trim())
      .join("\n");
    parts.push(actions, rawText({ raw: text, name: item.title, base_name: item.base ?? "", rarity: item.rarity }));
    return el("section", "panel", null, ...parts);
  }

  function drawClear() {
    if (!items.length) {
      clearRow.replaceChildren();
      return;
    }
    clearRow.replaceChildren(
      button("action", "Empty the list…", () => {
        clearRow.replaceChildren(
          el("span", "gap", `Remove all ${items.length} items from the list?`),
          button("action", "Remove all", () => act(() => invoke("remove_from_stash", {}))),
          button("action", "Cancel", drawClear),
        );
      }),
    );
  }

  function draw() {
    toggle.checked = saving;
    how.replaceChildren(
      el("label", "loot-tick", toggle, el("span", "", "Keep here every item I check in the game")),
      el("div", "muted small", el("span", "", "In the game, hover an item and press"), " ", keyCap("check"), el("span", "", saving ? ": it is added to this list." : ": nothing is kept while the box is empty.")),
      el("div", "muted small", el("span", "", "To see the prices of a whole stash tab at once, open it in the game and press"), " ", keyCap("prices")),
    );
    reprice.disabled = !items.length;
    if (!items.length) {
      summary.textContent = "";
      list.replaceChildren(el("div", "empty", "Your list is empty. Tick the box above, then check items of your stash in the game, one press per item. The list stays on this computer; nothing in the game is touched."));
      detail.replaceChildren();
      return;
    }
    const entries = visible();
    const grouped = new Map(GROUPS.map((entry) => [entry.id, []]));
    for (const item of entries) grouped.get(groupOf(item)).push(item);
    const worth = (item) => item.price?.exalted ?? 0;
    const gain = (item) => item.verdict?.gain ?? 0;
    for (const [id, group] of grouped) {
      group.sort((a, b) => (id === "wear" ? gain(b) - gain(a) : worth(b) - worth(a)));
    }
    const toSell = total(grouped.get("sell"));
    summary.textContent = toSell ? `To sell: about ${toSell} in asking prices` : "";
    const order = GROUPS.flatMap(({ id }) => grouped.get(id));
    const chosen = order.find((item) => item.id === selected) ?? order[0];
    list.replaceChildren(...GROUPS.filter(({ id }) => grouped.get(id).length).map((entry) => group(entry, grouped.get(entry.id), chosen?.id)));
    if (!entries.length) list.replaceChildren(el("div", "empty", "No item matches this filter."));
    detail.replaceChildren(...(chosen ? [detailPanel(chosen)] : []));
  }

  async function load() {
    const current = ++loads;
    try {
      const fresh = await invoke("get_stash");
      if (current !== loads) return;
      ({ items, saving } = fresh);
    } catch (error) {
      if (current === loads) say(String(error).slice(0, 200), "error");
      return;
    }
    drawClear();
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
    const next = () => items.find((item) => item.rarity !== "other" && item.build !== build && !failed.has(`${item.id} ${build}`));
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
      failed.add(`${item.id} ${against}`);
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
    const ids = items.map((item) => item.id);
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
    /** The tab, compared with the live `sheet`. */
    show(live) {
      if (live !== sheet || !shown) {
        sheet = live;
        searchText.show(live);
        shown = true;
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
