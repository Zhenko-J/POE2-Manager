// Home (ADR-0021): the player's character facing the build they follow, and the one thing to do
// next. Two lines come under it only when they serve now: something better already found in the
// game, and the campaign while the player is in it. Everything else has its own page.

import { button, el, empty, failed, gain, loading, note, renew, swap } from "./dom.js";
import { icon } from "./icons.js";
import { isSame } from "./items.js";
import { itemNames, picture } from "./pictures.js";
import { renderVersus } from "./versus.js";

/** The name of an item without its base, which the picture shows. */
const shortName = (item) => item.name.split(",")[0];

/**
 * Creates the page. `ctx`: `{ go(page, source), openSource(), openTarget(), targetItem(slot), upgrades, setup }`.
 */
export function createHome(invoke, { go, openSource, openTarget, targetItem, upgrades, setup }) {
  const news = el("div");
  const versus = el("div");
  const next = el("div");
  const also = el("div", "stack");
  const root = el("div", "home-tab stack", news, versus, next, also);
  let state = null;
  let better = []; // items checked in the game, better than what the character wears now
  let compared = null; // the character `better` was found for
  let reading = 0; // a newer reading makes the older one useless
  let campaign = null; // where the player is in the campaign, once they turned the guide on

  function card(kind, title, ...parts) {
    return el("section", `panel next ${kind}`, el("h2", "next-title", title), ...parts);
  }

  /** A picture with its name under it. */
  function figure(kind, name, ...shown) {
    return el("figure", "", el("div", `next-item ${kind}`, ...shown), el("figcaption", kind, name));
  }

  /** What the target wears there, in one line. */
  function targetLine(slot, item) {
    const wanted = targetItem(slot);
    if (!wanted) return [];
    if (item && isSame(item, wanted)) return [el("span", "next-target muted small", icon("target"), el("span", "", "Same as the target"))];
    return [el("span", "next-target small", icon("target"), el("span", "muted", "Target:"), el("span", wanted.rarity, el("span", "slot-item", shortName(wanted))))];
  }

  /** One line under the next thing to do. */
  const line = (name, parts, label, onClick) => el("section", "panel also", icon(name), el("div", "row also-text", ...parts), button("action", label, onClick));

  /** What stops the character comes before any gain. */
  function broken(warnings) {
    return card("critical", "Fix this first", el("ul", "warning-list", ...warnings.map((one) => el("li", "critical", one.message))), el("div", "row", button("action primary", "See my gear", () => go("items"))));
  }

  /** Something better, already seen in the game. */
  function ownedLine([best]) {
    const { slot, damage_percent: damage, survival_percent: survival } = best.verdict;
    const name = el("span", best.rarity, el("span", "slot-item", best.title));
    return line("stash", [el("b", "", "Stash"), name, el("span", "muted", `Better than your ${slot}`), gain(damage, survival)], "See it", () => go("stash", { id: best.id }));
  }

  function campaignLine({ here, act, next: after, left }) {
    const parts = [el("b", "", `Act ${act}`), el("span", "", here.name)];
    if (after.length) parts.push(icon("next", "muted"), el("span", "", after[0].name));
    if (left.length) parts.push(el("span", "gap", left.length === 1 ? "1 bonus missed" : `${left.length} bonuses missed`));
    return line("campaign", parts, "Campaign", () => go("guide"));
  }

  function replace({ slot, item, example }) {
    const worn = item ? figure(item.rarity, el("span", "slot-item", shortName(item)), picture(itemNames(item), "next-picture"), icon("gear")) : figure("empty", el("span", "", "empty slot"), icon("gear"));
    const wanted = figure("rare", note(el("span", "slot-item", "A decent rare"), "What a rare you can buy today would bring, not the item of the target"), icon("upgrade"));
    return card(
      "",
      item ? "Replace this first" : "Fill this empty slot first",
      el(
        "div",
        "next-body",
        el("div", "next-pair", worn, icon("next", "muted"), wanted),
        el("div", "next-what", el("strong", "next-slot", slot), ...(example ? [gain(example.damage, example.survival, true)] : []), ...targetLine(slot, item), ...(example?.problems ?? []).map((text) => el("p", "gap small", text))),
        el("div", "row next-actions", button("action primary", "Find better", () => go("upgrades", { slot })), button("action", "All slots", () => go("upgrades"))),
      ),
    );
  }

  function nextThing() {
    const serious = state.sheet.warnings.filter((one) => one.severity === "critical");
    if (serious.length) return broken(serious);
    const best = upgrades.best();
    if (!best) return card("", "Replace this first", failed("Your gear could not be tested", button("action", "See why", () => go("upgrades"))));
    if (best.pending) return card("", "What to replace first", loading(`Testing your gear: ${best.done} of ${best.total}`));
    if (best.strong) return card("", "Nothing urgent", empty("check", "Your gear is already strong", button("action", "All slots", () => go("upgrades")), button("action", "Improve an item", () => go("craft"))));
    return replace(best);
  }

  function drawNext() {
    renew(next, ...(state.sheet ? [nextThing()] : []));
  }

  function drawAlso() {
    renew(also, ...(state.sheet && better.length ? [ownedLine(better)] : []), ...(campaign?.here ? [campaignLine(campaign)] : []));
  }

  function draw() {
    swap(news, ...[setup.news()].filter(Boolean));
    if (!state.sheet && setup.lacksPob()) {
      swap(versus, setup.missing());
      swap(next);
      return;
    }
    const waiting = !state.sheet && !state.fatal;
    if (waiting) swap(versus, el("section", "panel", loading("Reading your character…")));
    else {
      const does = { openSource, openTarget, compare: () => go("compare") };
      // Without a character the target is refused for the same reason: said once, below.
      const targetError = state.targetError === state.fatal ? null : state.targetError;
      const parts = [renderVersus({ ...state, targetError }, does)];
      // No character yet is where everybody starts, not a failure.
      if (state.fatal && !/^No (character|PoB2 build)/.test(state.fatal)) parts.push(el("section", "panel", failed(state.fatal)));
      renew(versus, ...parts);
    }
    drawNext();
  }

  /** The checked items that beat the worn ones: only those compared with the character as it is now. */
  async function readBetter() {
    if (!state.sheet) return [];
    const { items } = await invoke("get_stash");
    const found = items.filter((item) => item.kind === "upgrade" && item.verdict);
    const build = found.length ? await invoke("get_build_id") : null;
    return found.filter((item) => item.build === build).sort((a, b) => b.verdict.gain - a.verdict.gain);
  }

  async function readCampaign() {
    const { on, guide } = await invoke("get_guide");
    return on ? guide : null;
  }

  async function readAlso() {
    const current = ++reading;
    const [checked, place] = await Promise.allSettled([readBetter(), readCampaign()]);
    for (const { reason } of [checked, place]) if (reason) console.error("cannot read a line of the home page", reason);
    if (current !== reading) return; // a newer reading has the answer
    better = checked.value ?? [];
    campaign = place.value ?? null;
    if (root.isConnected) drawAlso();
  }

  return {
    /** `now`: `{ sheet, fatal, target, targetError }`. */
    show(now) {
      state = now;
      if (compared !== state.sheet) better = []; // found for another character
      compared = state.sheet;
      draw();
      drawAlso();
      readAlso();
      return root;
    },
    /** The game was played: an item checked, an area entered. */
    played() {
      if (state && root.isConnected) readAlso();
    },
    /** Something shown here has changed. */
    changed() {
      if (!root.isConnected || !state) return;
      if (state.sheet) {
        swap(news, ...[setup.news()].filter(Boolean));
        drawNext();
      } else draw();
    },
  };
}
