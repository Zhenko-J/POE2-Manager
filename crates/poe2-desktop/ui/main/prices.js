// Prices section of the Settings tab: the league, and the trade price search (ADR-0005),
// which is off until the player has read the notice and confirmed.

import { button, el } from "./dom.js";

/** The name of the option, the same on every page. */
export const PRICE_SEARCH = "Price search on the trade site";
/** What the player reads before turning it on. */
export const NOTICE =
  "The trade site has no official price service. This option uses the same undocumented access as " +
  "other community tools, and Grinding Gear Games has not approved it: you use it at your own risk. " +
  "The app sends one search per key press or click, never by itself, and never asks for your account or session.";

/** Builds the section: `{ node, read() }`. `invoke` calls a Tauri command. */
export function pricesSection(invoke) {
  let current = { league: null, trade_search: false };

  const league = el("select", "action");
  league.id = "price-league";
  const leagueLabel = el("label", "setting-label", "League");
  leagueLabel.htmlFor = league.id;

  const toggle = button("action", "");
  const state = el("span", "status");
  const confirm = button("action primary", "Turn on");
  const cancel = button("action", "Cancel");
  const notice = el("div", "consent", null, el("p", "", NOTICE), el("div", "setting-row", null, confirm, cancel));
  const status = el("p", "status small");

  function showLeagues(names) {
    const automatic = el("option", "", "Current league (automatic)");
    automatic.value = "";
    // A saved league that has ended stays visible: the choice must not change silently.
    const all = current.league && !names.includes(current.league) ? [current.league, ...names] : names;
    league.replaceChildren(
      automatic,
      ...all.map((name) => {
        const option = el("option", "", name);
        option.value = name;
        return option;
      }),
    );
    league.value = current.league ?? "";
  }

  function show() {
    toggle.textContent = current.trade_search ? "Turn off" : "Turn on…";
    state.textContent = current.trade_search ? "On" : "Off";
    notice.hidden = true;
    toggle.hidden = false;
    league.value = current.league ?? "";
  }

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status small ${kind}`;
  }

  async function save(change) {
    const wanted = { ...current, ...change };
    try {
      const warning = await invoke("set_price_settings", { league: wanted.league, tradeSearch: wanted.trade_search });
      current = wanted;
      say(warning ?? "", "warn");
    } catch (error) {
      say(String(error).slice(0, 200), "error");
    }
    show();
  }

  league.addEventListener("change", () => save({ league: league.value || null }));
  toggle.addEventListener("click", () => {
    if (current.trade_search) {
      save({ trade_search: false });
      return;
    }
    notice.hidden = false;
    toggle.hidden = true;
    confirm.focus();
  });
  confirm.addEventListener("click", () => save({ trade_search: true }));
  cancel.addEventListener("click", () => {
    show();
    toggle.focus();
  });

  async function load() {
    try {
      current = await invoke("get_price_settings");
      showLeagues([]);
      show();
      showLeagues(await invoke("get_leagues"));
    } catch (error) {
      say(`The list of leagues could not be read: ${String(error).slice(0, 160)}`, "warn");
    }
  }
  showLeagues([]);
  show();
  load();

  const node = el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Prices"),
    el("p", "muted small", "Uniques, currency, runes and other exchange items are priced from poe.ninja."),
    el("div", "setting-row", null, leagueLabel, league),
    el("div", "setting-row", null, el("span", "setting-label", PRICE_SEARCH), toggle, state),
    el("p", "muted small", "For magic and rare items. On: the app shows the asking price of similar items. Off: it offers the search to open in your browser."),
    notice,
    status,
  );
  return { node, read: load };
}
