// Prices in the settings: the trade price search (ADR-0005) and the one on hover (ADR-0022), each off
// until the player has read its own notice and confirmed, and the league.

import { button, el, onOff, option } from "./dom.js";

/** The name of the option, the same on every page. */
export const PRICE_SEARCH = "Price search on the trade site";
/** What the player reads before turning it on. */
const ACCESS = "Reads prices from the trade site through undocumented access, not approved by Grinding Gear Games: at your own risk.";
export const NOTICE = `${ACCESS} One search per key press or click, never by itself, never with your account.`;
/** The same for the search on hover: who accepted the first notice has not accepted this one. */
export const HOVER_SEARCH = "Price on hover, in the stash mode";
export const HOVER_NOTICE =
  "In the stash mode, resting the mouse on an item searches its price on the trade site by itself, never with your account. " +
  "Grinding Gear Games has not approved it: the site can block you for a while, and your account could be sanctioned.";
/** Both at once. "Never by itself" would be false here. */
export const BOTH_NOTICE = `${ACCESS} ${HOVER_NOTICE}`;

/** What `notice` says, one line per sentence, and the two answers. */
export function consentBox(id, notice, accept, refuse) {
  const lines = notice.split(/(?<=\.) /).map((sentence) => el("p", "", sentence));
  const text = el("div", "consent-text", ...lines);
  text.id = id;
  const node = el("div", "consent", text, el("div", "row", button("action primary", "Turn on", accept), button("action", "Cancel", refuse)));
  node.tabIndex = -1; // focused when it opens: a second key press must not accept it unread
  node.setAttribute("role", "group");
  node.setAttribute("aria-labelledby", id);
  return node;
}

/**
 * Builds it: `{ node, league, read() }`, `league` being the row of the advanced settings. `invoke`
 * calls a Tauri command.
 */
export function pricesSection(invoke) {
  let current = { league: null, trade_search: false }; // `hover_search` too, when the app can do it

  const league = el("select", "action");
  league.id = "price-league";
  const leagueStatus = el("p", "status small");

  const search = onOff(PRICE_SEARCH, "On: the app shows the asking price of similar items. Off: it offers the search to open in your browser.", (on) => {
    // Without the first one, the second has nothing to search with.
    if (!on) save({ trade_search: false, hover_search: false }, status);
    else ask(notice, search);
  });
  const hover = onOff(HOVER_SEARCH, "On: the price of a magic or rare item comes when the mouse rests on it. Off: check it with your key.", (on) => {
    if (!on) save({ hover_search: false }, status);
    else ask(hoverNotice, hover);
  });
  const notice = consentBox("price-notice", NOTICE, () => save({ trade_search: true }, status), () => close(search));
  const hoverNotice = consentBox("hover-notice", HOVER_NOTICE, () => save({ hover_search: true }, status), () => close(hover));
  const status = el("p", "status small");

  /** Opens the notice `box` of an option, or closes it when it is open already. */
  function ask(box, from) {
    if (!box.hidden) return close(from);
    box.hidden = false;
    box.focus();
  }

  function close(from) {
    show();
    from.box.focus();
  }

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
    hover.show(Boolean(current.hover_search));
    hover.row.hidden = !current.trade_search || current.hover_search === undefined;
    notice.hidden = hoverNotice.hidden = true;
    league.value = current.league ?? "";
  }

  function say(where, text, kind = "") {
    where.textContent = text;
    where.className = `status small ${kind}`;
  }

  /** `where`: the line under the setting that was changed. */
  async function save(change, where) {
    const from = [[notice, search], [hoverNotice, hover]].find(([box]) => box.contains(document.activeElement))?.[1];
    const wanted = { ...current, ...change };
    if (current.hover_search === undefined) delete wanted.hover_search;
    try {
      const warning = await invoke("set_price_settings", { league: wanted.league, tradeSearch: wanted.trade_search, hoverSearch: wanted.hover_search });
      current = wanted;
      say(where, warning ?? "", "warn");
    } catch (error) {
      say(where, String(error).slice(0, 200), "error");
    }
    show();
    from?.box.focus(); // its button is gone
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
    node: el("section", "panel", search.row, notice, hover.row, hoverNotice, status),
    league: el("section", "", option("League", league), leagueStatus),
    read: load,
  };
}
