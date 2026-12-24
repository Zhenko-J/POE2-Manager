// Prices in the settings: the trade price search (ADR-0005), which is off until the player has read
// the notice and confirmed, and the league.

import { button, el, onOff, option } from "./dom.js";

/** The name of the option, the same on every page. */
export const PRICE_SEARCH = "Price search on the trade site";
/** What the player reads before turning it on. */
export const NOTICE =
  "The trade site has no official price service. This uses the same undocumented access as other community " +
  "tools, not approved by Grinding Gear Games: at your own risk. One search per key press or click, never by " +
  "itself, never with your account.";

/**
 * Builds it: `{ node, league, read() }`, `league` being the row of the advanced settings. `invoke`
 * calls a Tauri command.
 */
export function pricesSection(invoke) {
  let current = { league: null, trade_search: false };

  const league = el("select", "action");
  league.id = "price-league";
  const leagueStatus = el("p", "status small");

  const search = onOff(PRICE_SEARCH, "On: the app shows the asking price of similar items. Off: it offers the search to open in your browser.", (on) => {
    if (!on) save({ trade_search: false }, status);
    else if (notice.hidden) {
      notice.hidden = false;
      notice.focus(); // on the text, not on the button: a second key press must not accept it unread
    } else cancel.click();
  });
  const text = el("p", "", NOTICE);
  text.id = "price-notice";
  const confirm = button("action primary", "Turn on", () => save({ trade_search: true }, status));
  const cancel = button("action", "Cancel", () => {
    show();
    search.box.focus();
  });
  const notice = el("div", "consent", text, el("div", "row", confirm, cancel));
  notice.tabIndex = -1;
  notice.setAttribute("role", "group");
  notice.setAttribute("aria-labelledby", text.id);
  const status = el("p", "status small");

  function showLeagues(names) {
    const automatic = el("option", "", "Current league (automatic)");
    automatic.value = "";
    // A saved league that has ended stays visible: the choice must not change silently.
    const all = current.league && !names.includes(current.league) ? [current.league, ...names] : names;
    league.replaceChildren(
      automatic,
      ...all.map((name) => {
        const node = el("option", "", name);
        node.value = name;
        return node;
      }),
    );
    league.value = current.league ?? "";
  }

  function show() {
    search.show(current.trade_search);
    notice.hidden = true;
    league.value = current.league ?? "";
  }

  function say(where, text, kind = "") {
    where.textContent = text;
    where.className = `status small ${kind}`;
  }

  /** `where`: the line under the setting that was changed. */
  async function save(change, where) {
    const inNotice = notice.contains(document.activeElement);
    const wanted = { ...current, ...change };
    try {
      const warning = await invoke("set_price_settings", { league: wanted.league, tradeSearch: wanted.trade_search });
      current = wanted;
      say(where, warning ?? "", "warn");
    } catch (error) {
      say(where, String(error).slice(0, 200), "error");
    }
    show();
    if (inNotice) search.box.focus(); // its button is gone
  }

  league.addEventListener("change", () => save({ league: league.value || null }, leagueStatus));

  async function load() {
    try {
      current = await invoke("get_price_settings");
      showLeagues([]);
      show();
      showLeagues(await invoke("get_leagues"));
      say(leagueStatus, "");
    } catch (error) {
      say(leagueStatus, `The list of leagues could not be read: ${String(error).slice(0, 160)}`, "warn");
    }
  }
  showLeagues([]);
  show();
  load();

  return {
    node: el("section", "panel", search.row, notice, status),
    league: el("section", "", option("League", league), leagueStatus),
    read: load,
  };
}
