// The gear of the comparison: the slots to change, the most useful first, then what is already
// right and what only the player wears.

import { button, el, swap } from "./dom.js";
import { signed } from "./format.js";
import { arrow, itemTile, named, working } from "./tiles.js";

const WORTH_SAYING = 0.5; // percent: below, a change is not shown
const REAL = 0.005; // score: a change smaller than that is no reason to change an item

// Sign and meaning of each line of the target's item.
const LINES = {
  same: ["✓", "You have it"],
  better: ["✓", "Yours is higher"],
  lower: ["↑", "Yours is lower"],
  missing: ["+", "You do not have it"],
};

/**
 * Nothing to gain in this slot: the same item, or the same base with the same lines. A higher number is
 * not always better ("increased Mana Cost"): those slots are measured.
 */
function isRight({ status, live, target, mods }) {
  if (status === "same") return true;
  return Boolean(live && target) && live.base_name === target.base_name && mods.length > 0 && mods.every(({ state }) => state === "same");
}

/** The slots by what there is to do. */
export function sortGear(gear) {
  const right = gear.filter(isRight);
  const mine = gear.filter((diff) => diff.status === "empty_in_target");
  return { right, mine, change: gear.filter((diff) => !right.includes(diff) && !mine.includes(diff)) };
}

/** An item's name without its base, which has its own place. */
function ownName({ name, base_name: base }) {
  return name.endsWith(`, ${base}`) ? name.slice(0, -base.length - 2) : name;
}

/** How many lines of the target's item the player has. */
function owned(mods) {
  const count = mods.filter(({ state }) => state !== "missing").length;
  return el("span", "owned small muted", mods.length ? `You have ${count} of its ${mods.length} mods` : "");
}

/** What wearing the target's item would change: nothing yet, a failure (null), or its effects. */
function effects(gain) {
  if (gain === undefined) return [];
  if (gain === null) return [named(el("span", "muted no-gain", "–"), "Could not be measured")];
  const chip = (percent, amount, what) => {
    const value = percent ?? amount;
    if (!Number.isFinite(value) || Math.abs(value) < (percent === null ? 1 : WORTH_SAYING)) return [];
    const shown = percent === null ? signed(value) : `${value > 0 ? "+" : "-"}${Math.abs(value).toFixed(Math.abs(value) < 10 ? 1 : 0)}%`;
    return [el("span", `chip ${what} ${value > 0 ? "good" : "bad"}`, el("b", "", shown), " ", el("span", "", what))];
  };
  return [...chip(gain.damage_percent, gain.damage, "damage"), ...chip(gain.survival_percent, gain.survival, "survival")];
}

/** "Cold 13% → 40%", for each resistance that would change. */
function resistances(gain) {
  return (gain?.resistances ?? []).map(({ element, before, after }) =>
    el("span", "resistance", el("span", `c-${element.toLowerCase()}`, element), el("span", after < before ? "negative" : "", ` ${before}% → ${after}%`)));
}

/** Where a change goes: worth doing now ("first"), later, or of little effect. `null`: could not be measured. */
function groupOf(gain, target, level) {
  if (gain && (target.level > level || gain.gain < -REAL)) return "later";
  return gain?.gain > REAL ? "first" : "little";
}

/** "+60 → +95": the numbers of the player's line and of the target's, where they differ. */
function numbersApart(yours, wanted) {
  const numbers = (text) => text.match(/[+-]?\d+(?:\.\d+)?%?/g) ?? [];
  const [from, to] = [numbers(yours ?? ""), numbers(wanted)];
  if (from.length !== to.length) return null;
  return from.map((value, index) => [value, to[index]]).filter(([a, b]) => a !== b).map((pair) => pair.join(" → ")).join(", ") || null;
}

function targetLine({ text, yours, state }) {
  const [sign, meaning] = LINES[state];
  const apart = state === "lower" ? numbersApart(yours, text) : null;
  return el("li", `mod-line ${state}`, named(el("span", "mod-sign", sign), meaning), el("span", "raw-line mod", text), ...(apart ? [el("span", "mod-apart", apart)] : []));
}

function itemHead(label, item) {
  if (!item) return [el("div", "muted small", label), el("p", "muted", "Nothing there")];
  return [el("div", "muted small", label), el("div", `item-name in-${item.rarity}`, ownName(item)), el("div", "item-base", item.base_name)];
}

/** Both items side by side. In the target's, first what to look for: what the player lacks. */
function detail({ slot, live, target, mods, extra }, gain, { go, canReplace }) {
  const has = ({ state }) => state === "same" || state === "better";
  const lines = (title, some) => (some.length ? [el("h4", "mods-title small", title), el("ul", "mod-lines", ...some.map(targetLine))] : []);
  const own = (live?.mods ?? []).map(({ text }) => el("li", `mod-line${extra.includes(text) ? " extra" : ""}`, el("span", "raw-line mod", text)));
  return el(
    "div",
    "change-detail",
    el(
      "div",
      "",
      ...itemHead("You", live),
      el("ul", "mod-lines", ...own),
      // Under the player's item: under the target's, it would read "better than the target".
      ...(canReplace(slot) ? [button("action", "Find better", () => go("upgrades", { slot }))] : []),
    ),
    el(
      "div",
      "",
      ...itemHead("Target", target),
      ...lines("Missing or too low", mods.filter((mod) => !has(mod))),
      ...lines("You have it", mods.filter(has)),
      ...(gain?.notes ?? []).map(({ kind, text }) => el("p", `small gain-note ${kind}`, text)),
      button("action", "Price it", () => go("market", { text: target.raw })),
    ),
  );
}

/** The row of a slot to change; a click unfolds both items under it. */
function changeRow(diff, ctx) {
  const { slot, live, target, mods } = diff;
  const rank = el("span", "change-rank");
  const gains = el("span", "change-gains");
  const why = el("span", "small change-why"); // what the percents do not say
  // The own name of a rare or magic item is drawn at random: its base is what can be looked for.
  const title = target.rarity === "unique" ? ownName(target) : target.base_name;
  const name = el("span", "change-name", el("span", `item-name in-${target.rarity}`, title), el("span", "muted small", slot), why);
  const head = button("change-head", null, () => unfold(!ctx.opened.has(slot)));
  head.dataset.slot = slot;
  head.append(rank, itemTile(live, slot), arrow(), itemTile(target, slot), name, owned(mods), gains, el("span", "change-more", "▾"));
  const node = el("li", "change-row", head);
  const row = {
    slot,
    node,
    gain: undefined, // what the app measured; null: it could not
    group: () => groupOf(row.gain, target, ctx.level),
    setGain(gain) {
      row.gain = gain;
      swap(gains, ...effects(gain));
      const bad = gain?.notes.find(({ kind }) => kind === "bad")?.text;
      const reason = target.level > ctx.level ? `Requires level ${target.level}` : (bad ?? (row.group() === "later" ? "You would be weaker" : null));
      swap(why, ...(reason ? [el("span", "gap", reason)] : []), ...resistances(gain));
      if (ctx.opened.has(slot)) unfold(true);
    },
    setRank(place) {
      rank.textContent = place;
    },
  };
  function unfold(on) {
    if (on) ctx.opened.add(slot);
    else ctx.opened.delete(slot);
    head.setAttribute("aria-expanded", String(on));
    node.classList.toggle("open", on);
    swap(node, head, ...(on ? [detail(diff, row.gain, ctx)] : []));
  }
  unfold(ctx.opened.has(slot));
  return row;
}

/** A strip of pictures without text: what they are shows on hover. */
function strip(title, className, diffs, item) {
  const tile = (diff) => named(itemTile(item(diff), diff.slot), `${diff.slot}: ${item(diff).name}`);
  return el("div", `strip ${className}`, el("h3", "strip-title", title), el("div", "strip-tiles", ...diffs.map(tile)));
}

/**
 * The section, and `measure()`, which asks the effects of each change one at a time
 * (the app computes one thing at once), only while the section is on screen and `ctx.canMeasure()`.
 * `ctx`: `{ invoke, go, level, canMeasure, opened, groups, order }`; `opened` (slots), `groups`
 * (slot -> group) and `order` (slots, the most useful first) are kept from one comparison to the next.
 */
export function gearSection(gear, ctx) {
  const { right, mine, change } = sortGear(gear);
  const last = ({ slot }) => (ctx.order.includes(slot) ? ctx.order.indexOf(slot) : ctx.order.length);
  const rows = [...change].sort((a, b) => last(a) - last(b)).map((diff) => changeRow(diff, ctx));
  const part = (title, className = "", order = null) => {
    const list = el("ol", `changes ${className}`);
    const said = order ? [" ", el("span", "muted group-order", order)] : [];
    const node = el("div", "", ...(title ? [el("h3", "strip-title group-title", el("span", "", title), ...said)] : []), list);
    return { list, node };
  };
  // Until everything is measured, the rows say nothing of what comes first.
  const parts = { waiting: part(null, "waiting"), first: part("Change first", "", "best gain first, damage and survival together"), little: part("Little effect"), later: part("Not now", "later") };
  const nothingYet = el("p", "muted", "Nothing better to wear at your level yet.");
  const lists = el("div", "", nothingYet, ...Object.values(parts).map(({ node }) => node));
  const progress = el("span", "muted small"); // how far the measures are
  progress.setAttribute("aria-hidden", "true"); // read aloud, it would talk without end
  const node = el("section", "card", el("h2", "card-title compare-title", el("span", "", "Gear"), progress));
  if (rows.length) node.append(lists);
  else node.append(right.length ? el("p", "positive", "✓ You already wear all of it.") : el("p", "muted", "The target has no gear."));
  if (right.length) node.append(strip("Already right", "right", right, (diff) => diff.live));
  if (mine.length) node.append(strip("Only you", "only-mine", mine, (diff) => diff.live));

  let running = false;

  const isMeasured = () => rows.every((row) => row.gain !== undefined);

  /** Puts each row in the group remembered for its slot. */
  function place(sorted) {
    const groupNow = ({ slot }) => ctx.groups.get(slot) ?? "waiting";
    for (const [group, { list, node: block }] of Object.entries(parts)) {
      const own = sorted.filter((row) => groupNow(row) === group);
      own.forEach((row, index) => row.setRank(group === "first" ? index + 1 : ""));
      swap(list, ...own.map((row) => row.node));
      block.hidden = !own.length;
    }
    nothingYet.hidden = !sorted.length || sorted.some((row) => ["waiting", "first"].includes(groupNow(row)));
  }

  /** Sorts the rows, but does not move what the player is reading or pointing at, except the first time: they wait for it. */
  function tidy() {
    // A click leaves the focus on its row: only the one of a keyboard says where the player is.
    const inUse = () => ctx.opened.size || lists.matches(":hover") || lists.querySelector(":focus-visible");
    if (!isMeasured() || (ctx.order.length && inUse())) return;
    const value = (row) => row.gain?.gain ?? -Infinity;
    const sorted = [...rows].sort((a, b) => value(b) - value(a) || 0);
    ctx.order.splice(0, ctx.order.length, ...sorted.map((row) => row.slot));
    ctx.groups.clear();
    sorted.forEach((row) => ctx.groups.set(row.slot, row.group()));
    place(sorted);
  }

  async function measure() {
    if (running || isMeasured()) return;
    running = true;
    for (const row of rows) {
      if (row.gain !== undefined) continue;
      if (!lists.isConnected || !ctx.canMeasure()) break;
      swap(progress, working(`Finding what to change first… ${rows.indexOf(row) + 1}/${rows.length}`));
      row.node.classList.add("measuring");
      row.setGain(await ctx.invoke("get_target_gain", { slot: row.slot }).catch((error) => {
        console.warn("no gain for", row.slot, error);
        return null;
      }));
      row.node.classList.remove("measuring");
    }
    running = false;
    swap(progress);
    tidy();
  }

  place(rows);
  lists.addEventListener("pointerleave", tidy);
  lists.addEventListener("focusout", () => queueMicrotask(tidy));
  return { node, measure };
}
