// Home: what to do first for this character, what the app does inside the game, and what is left
// to set up. Everything here leads to the page that does it.

import { button, el, swap } from "./dom.js";
import { keyCap } from "./keys.js";
import { PRICE_SEARCH } from "./prices.js";

const IN_GAME = [
  ["check", "Hover an item: is it better than mine, and what is it worth?"],
  ["prices", "Prices written on your stash, your inventory or a shop"],
  ["army", "Your chance to win a battle of the Conquerors, and the best placement"],
  ["hideout", "Go to your hideout"],
];

/**
 * Creates the page. `ctx`: `{ go(page, source), openSettings(section), openTarget(), upgrades, setup }`.
 */
export function createHome(invoke, { go, openSettings, openTarget, upgrades, setup }) {
  const news = el("div");
  const first = el("div", "home-side");
  const second = el("div", "home-side");
  const root = el("div", "home-tab", news, el("div", "home-columns", first, second));
  let facts = { stash: 0, tradeSearch: true, guide: true };
  let state = null;

  function todo(title, ...parts) {
    return el("section", "panel todo", el("h2", "panel-title", title), ...parts);
  }

  function noCharacter() {
    if (setup.lacksPob()) return [setup.missing()];
    if (!state.fatal) return [el("section", "panel", el("p", "muted", "Starting the PoB2 engine… this takes a few seconds."))];
    return [
      todo(
        "No character to show yet",
        el("p", "", "Open your character in Path of Building 2 and save it, or give the app the .build file the game writes. It appears here by itself."),
        el("div", "setting-row", button("action primary", "Choose where my character comes from", () => openSettings("live"))),
        el("details", "", el("summary", "muted", "What went wrong"), el("p", "negative setup-error", state.fatal)),
      ),
    ];
  }

  function priorities() {
    if (!state.sheet) return noCharacter();
    const out = [];
    const serious = state.sheet.warnings.filter((one) => one.severity === "critical");
    if (serious.length) {
      out.push(todo("Fix this first", el("ul", "warning-list", ...serious.map((one) => el("li", "critical", one.message))), el("div", "setting-row", button("action", "See my gear", () => go("items")))));
    }
    out.push(upgrades.verdict({ more: true }));
    if (facts.stash) {
      out.push(todo("You already own something better", el("p", "", `Items of your list better than what you wear: ${facts.stash}`), el("div", "setting-row", button("action", "See them", () => go("stash")))));
    }
    if (state.target) {
      out.push(todo("The build you follow", el("p", "", state.targetName), el("div", "setting-row", button("action", "See what is missing", () => go("compare")), button("action", "Follow another build", openTarget))));
    }
    return out;
  }

  function step(title, why, label, onClick) {
    return el("div", "home-step", el("div", "", el("div", "key-title", title), el("div", "muted small", why)), button("action", label, onClick));
  }

  function steps() {
    const out = [];
    if (!state.target) out.push(step("Follow a build", "Paste the link of a build you like: the app shows what separates you from it.", "Choose a build", () => go("compare")));
    if (!facts.guide) out.push(step("Turn the campaign guide on", "Where to go next, and the permanent bonuses you would miss.", "See the guide", () => go("guide")));
    if (!facts.tradeSearch) out.push(step(PRICE_SEARCH, "For magic and rare items. Off for now: the other items are already priced.", "Read what it does", () => openSettings("prices")));
    if (!out.length) return [];
    return [el("section", "panel", el("h2", "panel-title", "To go further"), ...out)];
  }

  function inGame() {
    return el(
      "section",
      "panel",
      el("h2", "panel-title", "While you play"),
      el("p", "muted", "Press one of these keys in the game: the app answers over it."),
      ...IN_GAME.map(([action, text]) => el("div", "home-key", keyCap(action), el("span", "", text))),
      el("div", "setting-row", button("action", "Change the keys", () => openSettings("keys"))),
    );
  }

  function draw() {
    swap(news, ...[setup.news()].filter(Boolean));
    swap(first, ...priorities());
    swap(second, inGame(), ...steps());
  }

  async function read() {
    const ask = (command, take, otherwise) => invoke(command).then(take).catch((error) => {
      console.error(command, error);
      return otherwise;
    });
    const [better, tradeSearch, guide] = await Promise.all([
      ask("get_stash", ({ items }) => items.filter((item) => item.kind === "upgrade"), []),
      ask("get_price_settings", (saved) => saved.trade_search, true),
      ask("get_guide", (answer) => answer.on, true),
    ]);
    facts = { ...facts, tradeSearch, guide };
    if (root.isConnected) draw();
    // Only the items compared with the character as it is now; the engine may take a while to say.
    const build = better.length && state.sheet ? await ask("get_build_id", (id) => id, null) : null;
    facts = { ...facts, stash: better.filter((item) => item.build === build).length };
    if (root.isConnected) draw();
  }

  return {
    /** `now`: `{ sheet, fatal, target, targetName }`. */
    show(now) {
      state = now;
      draw();
      read();
      return root;
    },
    /** Something shown here has changed. */
    changed() {
      if (root.isConnected && state) draw();
    },
  };
}
