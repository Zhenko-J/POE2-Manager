// Price check page: what an item is worth, from the cheapest similar ones on the trade site
// (ADR-0005). The answer comes first, then the listings it is made of. One search per click;
// ticking a line or moving a value only sorts what was read. Buying stays in the player's hands.

import { button, el, empty, failed, fold, gain, help, iconButton, loading, segments, swap, tip } from "./dom.js";
import { ago } from "./format.js";
import { icon } from "./icons.js";
import { createItemPicker } from "./item-picker.js";
import { keyCap } from "./keys.js";
import { askedFor, loosened, sortOffers } from "./market-sort.js";
import { itemNames, picture } from "./pictures.js";
import { NOTICE, PRICE_SEARCH } from "./prices.js";

const SORTS = [
  { id: "price", label: "Cheapest" },
  { id: "gain", label: "Best for my build" },
];
const ORBS = { exalted: "Exalted Orb", divine: "Divine Orb" };
/** A line of an item against the player's: its sign, and the word that explains it. */
const MARKS = { up: ["▲", "better"], down: ["▼", "lower"], missing: ["✕", "missing"] };
const amount = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });

/** "5.0 exalted" as `["5", "exalted"]`; a text without a number comes back whole. */
function split(text) {
  const [, count, unit] = /^([\d.]+) (.+)$/.exec(text) ?? [null, "", text];
  return [count && amount.format(Number(count)), unit];
}

/** A price in words ("5.0 exalted") behind the picture of its orb. */
export function money(text) {
  const [count, unit] = split(text);
  return [...(ORBS[unit] ? [picture([ORBS[unit]], "inline")] : []), el("span", "", `${count} ${unit}`.trim())];
}

/** Which offers make the price: `counted` of the `alike` ones, from the cheapest. */
function offersText(counted, alike) {
  if (counted < alike) return `The ${counted} cheapest of ${alike} like yours`;
  return alike === 1 ? "1 offer like yours" : `${alike} offers like yours`;
}

/** From `low` to `high`, the unit written once when it is the same. */
function priceRange(low, high) {
  const [from, to] = [split(low.text), split(high.text)];
  if (from.join() === to.join()) return money(high.text);
  if (from[1] !== to[1]) return [...money(low.text), "–", ...money(high.text)];
  const nodes = money(high.text);
  nodes.splice(-1, 0, from[0], el("span", "", "–")); // apart, for the languages read from right to left
  return nodes;
}

/** The picture of an item on the colour of its rarity; `names`: where to look for it. */
export const itemTile = (names, rarity) => el("span", `prices-tile ${rarity}`, picture(names, "prices-picture"), icon(rarity === "other" ? "prices" : "gear"));

/** The sign of `kind` (see `MARKS`), then `parts`. */
const mark = (kind, ...parts) => el("span", `market-mark ${kind}`, el("span", "", MARKS[kind][0]), ...parts);

/** How to read the marks of a listing. */
const legend = () => el("div", "market-marks muted small", el("span", "", "Against yours"), ...Object.entries(MARKS).map(([kind, [, word]]) => mark(kind, el("span", "", word))));

/** Runs `draw`, which makes the nodes of `root` again, and gives the keyboard back to the same thing. */
export function redraw(root, draw) {
  const key = root.contains(document.activeElement) ? document.activeElement.dataset.keep : null;
  draw();
  if (key) [...root.querySelectorAll("[data-keep]")].find((node) => node.dataset.keep === key)?.focus({ preventScroll: true });
}

/** Creates the page. `invoke` calls a Tauri command; `onOption` runs once the price search is turned on. */
export function createMarket(invoke, onOption) {
  let sheet = null;
  let source = null; // see item-picker.js
  let run = 0; // a newer request makes the older answer useless
  let card = null; // { data } or { error }
  let choice = null; // { ticked: [{ on, min }], mayMiss }
  let board = null; // { data } or { error }
  let asked = null; // the choice of the last search
  let effects = new Map(); // listing id -> what it changes, null when it cannot be told
  let gains = new Map(); // listing id -> where that is shown
  let opened = new Set(); // ids of the listings unfolded
  let othersOpen = null; // null until the player opens or closes them
  let searching = false;
  let allowed = null; // the trade search option; null until read
  let sort = "price";
  let freeAt = 0; // no search before this time
  let clock = null;
  let problem = null; // why the trade site did not open, or the option was not kept

  const picker = createItemPicker({ onPick: open });
  const answer = el("section", "panel market-answer");
  const face = el("div", "market-face");
  const worth = el("div", "market-worth");
  const start = button("action primary", "Search", () => search(false));
  const site = iconButton("open", "Open on the trade site", openSite);
  const lines = el("section", "panel");
  const spare = el("label", "market-pick market-spare");
  const offers = el("div", "market-offers");
  offers.tabIndex = -1; // takes the keyboard when the button that asked for them is gone
  const work = el("div", "cols", lines, offers);
  const root = el("div", "stack", picker.node);
  const actions = el("div", "row market-actions");
  answer.append(face, worth, actions);

  async function open(next) {
    source = next;
    const current = ++run;
    card = board = asked = choice = problem = null;
    effects = new Map();
    opened = new Set();
    othersOpen = null;
    searching = false;
    draw();
    if (!source) return;
    const item = wornItem();
    let found;
    try {
      found = { data: await invoke("open_price_check", { text: source.last ? null : (source.text ?? item?.raw) }) };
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

  /** The worn item being priced, or undefined. */
  const wornItem = () => (source?.slot ? sheet.items.find((item) => item.slot === source.slot) : undefined);

  async function readOption() {
    try {
      allowed = (await invoke("get_price_settings")).trade_search;
    } catch (error) {
      console.error("cannot read the price settings", error);
      allowed = false;
    }
    drawAnswer();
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
      opened = new Set();
      asked = { wish: wanted, ...structuredClone(choice) };
    }
    searching = true;
    drawAnswer();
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
    drawAnswer();
    drawOffers();
    await measure(current);
  }

  async function openSite() {
    problem = null;
    try {
      await invoke("open_price_search", wish());
    } catch (error) {
      problem = String(error);
    }
    drawAnswer();
  }

  /** Counts the seconds down until the trade site can be asked again. */
  function pause(seconds) {
    freeAt = Date.now() + seconds * 1000;
    clearInterval(clock);
    clock = setInterval(() => {
      drawStart();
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
      if (sort === "gain") drawOffers();
      else gains.get(id)?.replaceChildren(effectOf(id));
    }
  }

  // --- The answer ---

  /** The listings read, sorted by the choices of the player. */
  const sorted = () => sortOffers(board.data.offers, card.data.criteria, choice, sort, effects);

  function drawStart() {
    const wait = Math.ceil((freeAt - Date.now()) / 1000);
    const again = asked && !searching;
    start.disabled = searching || wait > 0;
    start.textContent = wait > 0 ? `Again in ${wait} s` : again ? "Search again" : "Search";
    // Once answered, it stands out again only when it would bring something new.
    start.classList.toggle("primary", !board?.data || loosened(asked, choice));
  }

  function worthNodes() {
    if (!board?.data) return [];
    const { offers: read, total, league } = board.data;
    const { fits } = sorted();
    const range = askedFor(fits);
    if (!range) return [el("strong", "market-price-big muted", "No price")];
    const how = help(`Asking prices, not sales. From the cheapest to the middle price of those like yours. Read: ${read.length} of the ${total} for sale, ${league}`);
    const facts = el("div", "row muted", el("span", "", offersText(range.count, fits.length)), "·", el("span", "", "asking prices"), how);
    if (loosened(asked, choice)) facts.append(el("span", "gap", "Search again to see more"));
    return [el("strong", "market-price-big", ...priceRange(range.low, range.high)), facts];
  }

  function drawAnswer() {
    if (!choice) return;
    drawStart();
    swap(actions, ...(allowed ? [start, site] : [])); // else the choice below has its own
    const parts = worthNodes();
    if (problem) parts.push(el("div", "negative small", problem));
    swap(worth, ...parts);
  }

  function drawFace() {
    const { name, base, rarity } = card.data;
    const worn = wornItem();
    // The name of a rare is drawn at random: only its base has a picture.
    const names = worn && !source.text ? itemNames(worn) : rarity === "rare" && base ? [base] : [name, base];
    const text = el("div", rarity, el("div", "item-name", name));
    if (base) text.append(el("div", "item-base", base));
    face.replaceChildren(itemTile(names, rarity), text);
  }

  // --- The lines of the item ---

  function sliderOf(criterion, state) {
    const { value } = criterion;
    const whole = Number.isInteger(value);
    const slider = el("input", "market-slider");
    slider.type = "range";
    slider.min = String(value < 0 ? value * 2 : 0);
    slider.max = String(value < 0 ? 0 : whole ? Math.ceil(value * 1.5) : value * 1.5);
    slider.step = whole ? "1" : "0.01";
    slider.value = String(state.min);
    slider.setAttribute("aria-label", "Lowest value that will do");
    const atLeast = () => `≥ ${amount.format(state.min)}`;
    const shown = el("span", "market-min", atLeast());
    slider.addEventListener("input", () => {
      state.min = Number(slider.value);
      shown.textContent = atLeast();
      choiceChanged();
    });
    return [slider, shown];
  }

  function tickBox(checked, onChange) {
    const box = el("input");
    box.type = "checkbox";
    box.checked = checked;
    box.addEventListener("change", () => onChange(box.checked));
    return box;
  }

  function lineOf(criterion, index) {
    const state = choice.ticked[index];
    const row = el("li", `market-line${state.on ? "" : " off"}`);
    const box = tickBox(state.on, (on) => {
      state.on = on;
      row.classList.toggle("off", !on);
      choiceChanged();
    });
    const text = el("span", `raw-line${criterion.total ? "" : " mod"}`, criterion.text);
    row.append(el("label", "market-pick", box, text, ...(criterion.total ? [el("b", "", amount.format(criterion.value))] : [])));
    if (criterion.min !== null) row.append(...sliderOf(criterion, state));
    return row;
  }

  function drawLines() {
    const { rarity, criteria, unmatched } = card.data;
    const unique = rarity === "unique";
    const parts = [
      el(
        "div", "market-lines-head",
        el("h2", "panel-title", "What matters", help(unique ? "Every copy of this unique is searched. Tick a line to ask for a better roll." : "Only the ticked lines count. They are remembered for this kind of item, and the overlay follows them.")),
        el("span", "muted small", "At least"),
      ),
      el("ul", "market-lines", ...criteria.map(lineOf)),
    ];
    if (unique) parts.splice(1, 0, el("p", "muted small", "Tick a line to ask for a better roll."));
    const box = tickBox(choice.mayMiss, (on) => {
      choice.mayMiss = on;
      choiceChanged();
    });
    spare.replaceChildren(box, el("span", "", "Also those missing one mod"));
    parts.push(spare);
    if (unmatched) parts.push(el("p", "muted small", `Mods the trade site cannot search: ${unmatched}`));
    lines.replaceChildren(...parts);
    drawSpare();
  }

  /** One of the ticked mods may miss: nothing to choose below two of them. */
  function drawSpare() {
    spare.hidden = choice.ticked.filter(({ on }, index) => on && !card.data.criteria[index].total).length < 2;
  }

  function choiceChanged() {
    drawSpare();
    drawAnswer();
    drawOffers();
  }

  // --- The listings ---

  function priceNode(price) {
    if (!price) return el("span", "market-price muted", "No price");
    const unit = Object.keys(ORBS).find((one) => ORBS[one] === price.currency);
    // Apart, so that the game can name the other currencies in the language of the player.
    const written = unit ? money(`${price.amount} ${unit}`) : [picture([price.currency], "inline"), el("span", "", el("span", "", amount.format(price.amount)), " ", el("span", "", price.currency))];
    const node = el("span", "market-price", ...written);
    // "5 exalted" twice would say nothing more.
    if (price.worth !== null && split(price.text)[1] !== unit) node.append(el("span", "market-converted muted small", el("span", "", "≈"), el("span", "", split(price.text).join(" "))));
    return node;
  }

  function effectOf(id) {
    if (!effects.has(id)) return el("span", "muted", "…");
    const effect = effects.get(id);
    return effect ? gain(effect.damage_percent, effect.survival_percent) : tip(gain(null, null), "Not measured on your character");
  }

  /** A line of the player's item against the same one of `offer`: a kind of `MARKS`, null when equal. */
  function against(offer, index) {
    const { value } = card.data.criteria[index];
    const theirs = offer.values[index];
    if (theirs === null) return "missing";
    if (value === null || Math.abs(theirs - value) < 0.005) return null;
    return theirs > value ? "up" : "down";
  }

  /** How many of the ticked lines are better, lower and missing; which ones is in the tooltip. */
  function countsOf(offer) {
    const kinds = card.data.criteria.map((_, index) => (choice.ticked[index].on ? against(offer, index) : null));
    return Object.keys(MARKS).flatMap((kind) => {
      const texts = card.data.criteria.filter((_, index) => kinds[index] === kind).map(({ text }) => text);
      return texts.length ? [tip(mark(kind, el("span", "", String(texts.length)), el("span", "sr-only", MARKS[kind][1])), texts.join("\n"))] : [];
    });
  }

  /** The same, for one line of the unfolded listing: both values. */
  function valuesOf(offer, index) {
    const kind = against(offer, index);
    if (!kind) return el("span", "market-mark", "same as yours");
    if (kind === "missing") return mark(kind, el("span", "", "missing"));
    return mark(kind, el("span", "", "your item"), el("span", "", `${amount.format(card.data.criteria[index].value)} → ${amount.format(offer.values[index])}`));
  }

  /** Everything the listing says, once unfolded. */
  function moreOf(offer) {
    const { criteria } = card.data;
    const values = (index) => (choice.ticked[index].on ? [valuesOf(offer, index)] : []);
    const shown = new Set();
    const totals = criteria.flatMap((one, index) => (one.total && offer.values[index] !== null
      ? [el("li", "", el("span", "raw-line", one.text), el("b", "", amount.format(offer.values[index])), ...values(index))]
      : []));
    const mods = offer.mods.map((mod) => {
      const counts = mod.criterion !== null && choice.ticked[mod.criterion].on;
      const line = el("li", "", el("span", `raw-line mod${counts ? "" : " weak"}`, mod.text));
      if (mod.tier) line.append(el("span", "muted small", mod.tier));
      if (counts && !shown.has(mod.criterion)) line.append(...values(mod.criterion));
      shown.add(mod.criterion);
      return line;
    });
    // Every line counted above the fold is here, even without a mod of its own.
    const left = criteria.flatMap(({ text, total }, index) => (choice.ticked[index].on && !shown.has(index) && !(total && offer.values[index] !== null)
      ? [el("li", "", el("span", "raw-line weak", text), ...values(index))]
      : []));
    const effect = effects.get(offer.id);
    const facts = [offer.base, offer.item_level ? `Item level ${offer.item_level}` : null, effect?.best_of_several ? `Against your ${effect.slot}` : null].filter(Boolean).join(" · ");
    return el("div", "market-more", el("div", "muted small", facts), el("ul", "market-mods", ...totals, ...mods, ...left));
  }

  function offerNode({ offer }) {
    const age = ago(offer.listed);
    const name = el("div", `market-name ${offer.rarity}`, el("span", "slot-item", offer.name));
    if (offer.corrupted) name.append(el("span", "tag negative", "Corrupted"));
    if (age) name.append(el("span", "muted small", age));
    const brings = el("div", "market-gain", effectOf(offer.id));
    gains.set(offer.id, brings);
    const head = el(
      "summary", "market-head",
      priceNode(offer.price),
      el("div", "market-what", name, el("div", "market-marks", ...countsOf(offer))),
      brings,
      icon("next", "muted"),
    );
    head.dataset.keep = offer.id;
    const node = el("details", "panel market-offer", head, moreOf(offer));
    node.open = opened.has(offer.id);
    node.addEventListener("toggle", () => (node.open ? opened.add(offer.id) : opened.delete(offer.id)));
    return el("li", "", node);
  }

  /** The option is off: its whole notice, the button that accepts it, and the way without it. */
  function consent() {
    const refusal = el("p", "negative");
    const turnOn = button("action primary", "Turn on and search", async () => {
      const current = run;
      turnOn.disabled = true;
      try {
        const { league } = await invoke("get_price_settings");
        problem = await invoke("set_price_settings", { league, tradeSearch: true });
      } catch (error) {
        refusal.textContent = String(error).slice(0, 200);
        turnOn.disabled = false;
        return;
      }
      onOption();
      await readOption();
      // The one search this click is for, unless another item was picked meanwhile.
      if (!allowed || current !== run || Date.now() < freeAt) return;
      offers.focus({ preventScroll: true });
      await search(false);
    });
    return el(
      "section", "panel market-consent",
      el("h2", "panel-title", icon("prices"), PRICE_SEARCH),
      ...NOTICE.split(/(?<=\.) /).map((sentence) => el("p", "", sentence)),
      el("div", "row", turnOn, button("action", "Open on the trade site", openSite)),
      refusal,
    );
  }

  function listParts() {
    const { offers: read, unread } = board.data;
    if (!read.length) return [el("section", "panel", empty("search", "Nobody sells such an item. Untick a line or lower a value, then search again."))];
    const { fits, unpriced, others } = sorted();
    const parts = [];
    if (fits.length) {
      const nodes = fits.map(offerNode);
      // Where the price given above stops.
      const { count } = askedFor(fits);
      if (sort === "price" && count < fits.length) nodes.splice(count, 0, el("li", "market-rule", el("span", "", "More expensive, not counted")));
      const order = segments("Sort", SORTS, sort, (id) => {
        sort = id;
        drawOffers();
        offers.querySelector(".switcher .active")?.focus();
      });
      parts.push(el("div", "row market-sort", order, ...(choice.ticked.some(({ on }) => on) ? [legend()] : [])), el("ul", "market-list", ...nodes));
    } else if (!unpriced.length) parts.push(el("section", "panel", empty("search", "None like yours. Untick a line or lower a value.")));
    if (board.error) parts.push(el("p", "negative", board.error));
    if (unread) {
      const more = button("action", searching ? "Asking the trade site…" : "Read ten more", () => search(true));
      more.disabled = searching || Date.now() < freeAt;
      more.dataset.keep = "more";
      parts.push(more);
    }
    const aside = [...others, ...unpriced];
    if (aside.length) {
      const rest = fold(`Less like yours, or no price: ${aside.length}`, el("ul", "market-list", ...aside.map(offerNode)));
      rest.firstChild.dataset.keep = "others";
      // Nothing else to see when all those like yours lack a price.
      rest.open = othersOpen ?? (!fits.length && unpriced.length > 0);
      rest.firstChild.addEventListener("click", () => { othersOpen = !rest.open; });
      parts.push(rest);
    }
    return parts;
  }

  function offerParts() {
    if (allowed === null) return [];
    if (!allowed && !board) return [consent()];
    if (searching && !board) return [el("section", "panel", loading("Asking the trade site…"))];
    if (!board) return [el("section", "panel", empty("search", "Tick what matters, then search"))];
    if (!board.data) return [el("section", "panel", failed(board.error))];
    return listParts();
  }

  function drawOffers() {
    if (!choice) return;
    gains = new Map();
    redraw(offers, () => offers.replaceChildren(...offerParts()));
  }

  /** Where an item can come from, before there is one. */
  const ways = () => el(
    "div", "market-ways",
    el("div", "market-way", icon("gear"), el("h2", "", "Something you wear"), el("p", "", "Pick it above")),
    el("div", "market-way", icon("bag"), el("h2", "", "Something in your stash"), el("p", "", el("span", "", "In the game, hover it and press"), " ", keyCap("check")), el("p", "muted small", "The price shows over the game")),
  );

  function draw() {
    picker.draw(sheet.items, source);
    const panel = (...nodes) => swap(root, picker.node, el("section", "panel", ...nodes));
    if (!source) panel(ways());
    else if (!card) panel(loading("Reading this item…"));
    else if (card.error) panel(failed(card.error, button("action", "Try again", () => open(source))));
    else {
      drawFace();
      drawLines();
      drawAnswer();
      drawOffers();
      swap(root, picker.node, answer, work);
    }
  }

  return {
    /** The page for the player's `sheet`; measures again when the character has changed. */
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
      open(next);
    },
  };
}
