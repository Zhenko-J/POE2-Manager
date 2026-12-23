// "Price an item" page: the player's item beside the cheapest listings of the trade site (ADR-0005). One
// search per click; ticking a line or moving a value only sorts what was read. Buying stays in
// the player's hands.

import { button, change, el } from "./dom.js";
import { createItemPicker } from "./item-picker.js";
import { ageOf, loosened, median, sortOffers } from "./market-sort.js";
import { picture } from "./pictures.js";
import { NOTICE, PRICE_SEARCH } from "./prices.js";

const SORTS = [
  { id: "price", label: "Cheapest" },
  { id: "gain", label: "Best for my build" },
];
const amount = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });

/** Creates the tab. `invoke` calls a Tauri command; `onOption` runs once the price search is turned on. */
export function createMarket(invoke, onOption) {
  let sheet = null;
  let source = null; // see item-picker.js
  let run = 0; // a newer request makes the older answer useless
  let card = null; // { data } or { error }
  let choice = null; // { ticked: [{ on, min }], mayMiss }
  let board = null; // { data } or { error }
  let asked = null; // the choice of the last search
  let effects = new Map(); // listing id -> what it changes, null when PoB2 cannot tell
  let searching = false;
  let allowed = null; // the trade search option; null until read
  let sort = "price";
  let freeAt = 0; // no search before this time
  let clock = null;

  const mine = el("div");
  const offers = el("div", "market-offers");
  const picker = createItemPicker({ onPick: open });
  const root = el(
    "div", "market-tab", null,
    el("p", "muted", "Pick an item: you see it beside the cheapest ones for sale. Tick what matters and move the values: the listings are sorted again without a new search. You buy on the site or in the game yourself."),
    picker.node,
    el("div", "market-columns", null, mine, offers),
  );

  async function open(next) {
    source = next;
    const current = ++run;
    card = board = asked = choice = null;
    effects = new Map();
    searching = false;
    draw();
    if (!source) return;
    const item = source.slot && sheet.items.find((entry) => entry.slot === source.slot);
    let found;
    try {
      found = { data: await invoke("open_price_check", { text: source.last ? null : (item?.raw ?? source.text) }) };
    } catch (error) {
      found = { error: String(error) };
    }
    if (current !== run) return;
    card = found;
    if (found.data) {
      choice = { ticked: found.data.criteria.map(({ on, min }) => ({ on, min })), mayMiss: found.data.may_miss };
    }
    draw();
  }

  async function readOption() {
    try {
      allowed = (await invoke("get_price_settings")).trade_search;
    } catch (error) {
      console.error("cannot read the price settings", error);
      allowed = false;
    }
    drawMine();
    drawOffers();
  }

  const wish = () => ({
    ticked: choice.ticked.flatMap(({ on, min }, index) => (on ? [{ index, min }] : [])),
    mayMiss: choice.mayMiss,
  });

  async function search(more) {
    const current = run;
    // The next page belongs to the search already made, whatever was ticked since.
    const wanted = more ? asked.wish : wish();
    if (!more) {
      board = null;
      asked = { wish: wanted, ...structuredClone(choice) };
    }
    searching = true;
    drawMine();
    drawOffers();
    try {
      const data = await invoke("run_price_check", { ...wanted, more });
      if (current !== run) return;
      board = { data };
    } catch (halt) {
      if (current !== run) return;
      const error = halt?.message ?? String(halt);
      if (halt?.wait) pause(halt.wait);
      board = { ...(more ? board : {}), error };
    }
    searching = false;
    drawMine();
    drawOffers();
    await measure(current);
  }

  /** Counts the seconds down until the trade site can be asked again. */
  function pause(seconds) {
    freeAt = Date.now() + seconds * 1000;
    clearInterval(clock);
    clock = setInterval(() => {
      drawActions();
      if (Date.now() < freeAt) return;
      clearInterval(clock);
      drawOffers();
    }, 1000);
  }

  /** One listing at a time, so that an item checked in the game never waits behind them. */
  async function measure(current) {
    for (const { id } of board?.data?.offers ?? []) {
      if (effects.has(id)) continue;
      let effect = null;
      try {
        effect = await invoke("measure_listing", { id });
      } catch (error) {
        console.error("listing not measured", error);
      }
      if (current !== run) return;
      effects.set(id, effect);
      drawOffers();
    }
  }

  const actions = el("div");

  function drawActions() {
    if (!choice) return;
    const wait = Math.ceil((freeAt - Date.now()) / 1000);
    const nodes = [];
    if (allowed) {
      const start = button("action primary", asked ? "Search again" : "Search", () => search(false));
      start.disabled = searching || wait > 0;
      nodes.push(start);
      if (wait > 0) nodes.push(el("span", "status warn", `Possible again in ${wait} s`));
    }
    nodes.push(button("action", "Open on the trade site", async () => {
      try {
        await invoke("open_price_search", wish());
      } catch (error) {
        actions.append(el("p", "negative", String(error)));
      }
    }));
    actions.replaceChildren(el("div", "setting-row", null, ...nodes));
  }

  /** The option is off: what it does, and its switch. */
  function offPanel() {
    const problem = el("p", "negative");
    const turnOn = button("action primary", "Turn on", async () => {
      turnOn.disabled = true;
      try {
        const { league } = await invoke("get_price_settings");
        await invoke("set_price_settings", { league, tradeSearch: true });
      } catch (error) {
        problem.textContent = String(error).slice(0, 200);
        turnOn.disabled = false;
        return;
      }
      onOption();
      await readOption();
    });
    return el(
      "section",
      "panel",
      el("h2", "panel-title", PRICE_SEARCH),
      el("p", "", "Off for now. Once it is on, the cheapest similar items show here, with their prices. “Open on the trade site” works without it."),
      el("div", "consent", el("p", "", NOTICE), el("div", "setting-row", turnOn)),
      problem,
    );
  }

  function criterionRow(criterion, index) {
    const state = choice.ticked[index];
    const box = el("input");
    box.type = "checkbox";
    box.checked = state.on;
    const row = el("li", `market-line${state.on ? "" : " off"}`);
    box.addEventListener("change", () => {
      state.on = box.checked;
      row.classList.toggle("off", !state.on);
      drawOffers();
    });
    row.append(el("label", "market-pick", null, box, el("span", criterion.total ? "raw-line" : "raw-line mod", criterion.text), ...(criterion.total ? [el("strong", "", amount.format(criterion.value))] : [])));
    if (criterion.min === null) return row;
    const value = criterion.value;
    const whole = Number.isInteger(value);
    const slider = el("input", "market-slider");
    slider.type = "range";
    slider.min = String(value < 0 ? value * 2 : 0);
    slider.max = String(value < 0 ? 0 : whole ? Math.ceil(value * 1.5) : value * 1.5);
    slider.step = whole ? "1" : "0.01";
    slider.value = String(state.min);
    slider.setAttribute("aria-label", "Lowest value that will do");
    const shown = el("strong", "market-min", amount.format(state.min));
    slider.addEventListener("input", () => {
      state.min = Number(slider.value);
      shown.textContent = amount.format(state.min);
      drawOffers();
    });
    row.append(el("div", "market-value", null, el("span", "muted small", "At least"), shown, slider));
    return row;
  }

  function drawMine() {
    if (!source) return mine.replaceChildren();
    if (!card) return mine.replaceChildren(el("div", "empty", "PoB2 is reading this item…"));
    if (card.error) return mine.replaceChildren(el("section", "panel", null, el("p", "negative", card.error)));
    const { name, base, rarity, criteria, unmatched } = card.data;
    const header = el("div", `item-header ${rarity}`, null, el("div", "item-name", name));
    if (base) header.append(el("div", "item-base", base));
    const parts = [header, actions, el("p", "muted small", rarity === "unique" ? "Every copy of this unique is searched. Tick a line to ask for a better roll." : "Only the ticked lines count. They are remembered for this kind of item, and the overlay follows them.")];
    parts.push(el("ul", "market-lines", null, ...criteria.map(criterionRow)));
    if (criteria.filter((one) => !one.total).length > 1) {
      const box = el("input");
      box.type = "checkbox";
      box.checked = choice.mayMiss;
      box.addEventListener("change", () => {
        choice.mayMiss = box.checked;
        drawOffers();
      });
      parts.push(el("label", "market-pick", null, box, el("span", "", "Also accept the items without one of the ticked mods")));
    }
    if (unmatched) parts.push(el("p", "muted small", `Mods the trade site cannot search: ${unmatched}`));
    drawActions();
    return mine.replaceChildren(el("section", "panel", null, ...parts));
  }

  function priceNode(price) {
    if (!price) return el("div", "market-price muted", "No price");
    const node = el("div", "market-price", null, el("span", "stash-price", `${amount.format(price.amount)} ×`), " ", picture([price.currency], "inline"), el("span", "stash-price", price.currency));
    // "1.0 exalted" beside "1 × Exalted Orb" would say the same thing twice.
    const converted = !price.currency.toLowerCase().startsWith(price.text.split(" ").pop());
    if (price.worth !== null && converted) node.append(el("span", "muted small", " ≈ "), el("span", "muted small", price.text));
    return node;
  }

  /** The value of a line against the player's item: what the eye would otherwise work out. */
  function gap(offer, index) {
    const { value, min } = card.data.criteria[index];
    if (min === null || value === null || offer.values[index] === null) return [];
    const more = offer.values[index] - value;
    if (Math.abs(more) < 0.005) return [el("span", "muted small", "same as yours")];
    return [el("span", `delta small ${more > 0 ? "up" : "down"}`, `${more > 0 ? "+" : ""}${amount.format(more)}`)];
  }

  function offerNode({ offer, missing }) {
    const effect = effects.get(offer.id);
    const measured = effects.has(offer.id);
    const level = [offer.base, offer.item_level ? `Item level ${offer.item_level}` : null].filter(Boolean).join(" · ");
    const facts = el("div", "muted small", level);
    if (offer.corrupted) facts.append(" · ", el("span", "negative", "Corrupted"));
    const age = ageOf(offer.listed, Date.now());
    const says = !measured ? el("span", "muted small", "PoB2 is measuring it…") : effect
      ? el("div", "market-effect", null, el("span", "muted", "Damage"), change(effect.damage_percent), el("span", "muted", "Survival"), change(effect.survival_percent), el("span", "muted small", effect.slot))
      : el("span", "muted small", "Not measured on your character");
    const totals = card.data.criteria.flatMap((one, index) => (one.total && offer.values[index] !== null
      ? [el("li", "", null, el("span", "raw-line", one.text), " ", el("strong", "", amount.format(offer.values[index])), " ", ...gap(offer, index))]
      : []));
    const lines = offer.mods.map((mod) => {
      const counts = mod.criterion !== null && choice.ticked[mod.criterion].on;
      const line = el("li", "", null, el("span", `raw-line mod${counts ? "" : " weak"}`, mod.text));
      if (mod.tier) line.append(" ", el("span", "muted small market-tier", mod.tier));
      if (counts) line.append(" ", ...gap(offer, mod.criterion));
      return line;
    });
    const node = el(
      "li", "panel market-offer", null,
      el("div", "market-head", null, priceNode(offer.price), ...(age ? [el("span", "muted small", age)] : [])),
      el("div", `slot-row plain ${offer.rarity}`, null, el("span", "slot-item", offer.name)),
      facts,
      says,
      el("ul", "market-mods", null, ...totals, ...lines),
    );
    if (missing.length) {
      node.append(el("div", "gap small", null, el("span", "", "Missing or too low:"), " ", ...missing.flatMap((index, place) => [...(place ? [", "] : []), el("span", "raw-line", card.data.criteria[index].text)])));
    }
    return node;
  }

  function drawOffers() {
    const open = offers.querySelector("details")?.open ?? false;
    if (!choice) return offers.replaceChildren();
    if (allowed === false && !board) return offers.replaceChildren(offPanel());
    if (!board && searching) return offers.replaceChildren(el("div", "empty", "Asking the trade site…"));
    if (!board) return offers.replaceChildren(el("div", "empty", "Press Search to see the cheapest ones for sale."));
    if (!board.data) return offers.replaceChildren(el("section", "panel", null, el("p", "negative", board.error)));
    const { offers: read, total, unread, league } = board.data;
    if (!read.length) return offers.replaceChildren(el("section", "panel", null, el("p", "", "Nobody sells such an item. Untick a line or lower a value, then search again."), el("p", "muted small", league)));
    const { fits, others } = sortOffers(read, card.data.criteria, choice, sort, effects);
    const typical = median(fits.map(({ offer }) => offer.price).filter(Boolean));
    const head = el("section", "panel", null, el("div", "stash-value", null, typical ? `about ${typical.text}` : "No price"));
    head.append(el("p", "muted small", `Meet your choices: ${fits.length} of the ${read.length} read, ${total} for sale. Asking prices, not sales. ${league}`));
    if (loosened(asked, choice)) head.append(el("p", "gap", "You now accept more than what was searched: search again to see the cheaper ones."));
    if (board.error) head.append(el("p", "negative", board.error));
    head.append(el("div", "switcher goals", null, ...SORTS.map(({ id, label }) => button(id === sort ? "choice active" : "choice", label, () => {
      sort = id;
      drawOffers();
    }))));
    const parts = [head, el("ul", "market-list", null, ...fits.map(offerNode))];
    if (unread) {
      const more = button("action", searching ? "Asking the trade site…" : "Read ten more", () => search(true));
      more.disabled = searching || Date.now() < freeAt;
      parts.push(more);
    }
    if (others.length) {
      const rest = el("details", "", null, el("summary", "stat-group-title", `Do not meet your choices: ${others.length}`), el("ul", "market-list", null, ...others.map(offerNode)));
      rest.open = open;
      parts.push(rest);
    }
    return offers.replaceChildren(...parts);
  }

  function draw() {
    picker.draw(sheet.items, source);
    drawMine();
    drawOffers();
  }

  return {
    /** The tab for the live `sheet`; measures again when the character has changed. */
    show(live) {
      readOption(); // it may have changed in Settings
      if (live !== sheet) {
        const worn = () => source?.slot && !source.text && sheet?.items.find((item) => item.slot === source.slot)?.raw;
        const before = worn();
        sheet = live;
        const now = worn();
        if (before && now !== before) {
          // Another item is worn there, or none: what is shown is not about it.
          if (now) open(source);
          else open(null);
        } else {
          effects = new Map();
          draw();
          measure(run);
        }
      }
      return root;
    },
    /** Opens an item, see item-picker.js. */
    work(next) {
      picker.fold();
      open(next);
    },
  };
}
