// "Keys in the game" section of the Settings tab: what each key does, and how to change it.

import { button, el } from "./dom.js";

const ACTIONS = {
  check: ["Check the item under the cursor", "Verdict for your character, and price. Press again on the same item to open its search on the trade site."],
  prices: ["Show prices on the screen", "Writes the price on every item of the open tab and of your inventory, and what they are worth together. One key press, one picture of the game's window: it is read on this computer, then dropped. The first time, the pictures of the priced items are downloaded (about 1,100, one or two minutes)."],
  army: ["Turn the army mode on or off", "Over the game: move the mouse over your troops, then over the enemy's, to see your chance to win, whom to kill first and where to place each troop. Press again to stop. The pictures of the game's window are read on this computer, then dropped."],
  hideout: ["Go to your hideout", "Writes /hideout in the chat and nothing else. A message you were typing would be sent: finish it first."],
};
// Windows' number of the key: `code` names its place, which is not what is printed on it.
const KEYS = { 186: "semicolon", 187: "equal", 188: "comma", 189: "minus", 190: "period", 191: "slash", 192: "backquote", 219: "bracketleft", 220: "backslash", 221: "bracketright", 222: "quote", 33: "pageup", 34: "pagedown", 35: "end", 36: "home", 45: "insert", 106: "numpadmultiply", 107: "numpadadd", 109: "numpadsubtract", 110: "numpaddecimal", 111: "numpaddivide", 19: "pause", 145: "scrolllock" };

/** The key as the app names it: `ctrl+shift+d`; null while only Ctrl, Shift or Alt is held. */
export function keyName(event) {
  const code = event.keyCode;
  let key = KEYS[code] ?? null;
  if ((code >= 65 && code <= 90) || (code >= 48 && code <= 57)) key = String.fromCharCode(code).toLowerCase();
  if (code >= 112 && code <= 123) key = `f${code - 111}`;
  if (code >= 96 && code <= 105) key = `numpad${code - 96}`;
  if (!key) return null;
  return [event.ctrlKey && "ctrl", event.altKey && "alt", event.shiftKey && "shift", key].filter(Boolean).join("+");
}

/** What the prices on the screen are waiting for. */
function readiness(state) {
  if (state.state === "preparing") return state.total ? `Getting ready: ${state.done} of ${state.total} pictures` : "Getting ready: reading the prices";
  if (state.state === "ready") return `Ready: ${state.pictures} pictures, prices of ${state.league}`;
  return state.state === "failed" ? `Not ready: ${state.reason}` : "";
}

/**
 * Builds the section; `onKeys(keys)` gets the keys now in use. Returns `{ node, read() }`: the app
 * may still be starting, so the page reads again until `read` answers true.
 */
export function keysSection(invoke, onKeys) {
  const rows = el("div", "key-rows");
  const status = el("p", "status small");
  const ready = el("p", "muted small");
  let waiting = null; // action whose key is being chosen

  const say = (text, bad) => {
    status.textContent = text;
    status.className = `status small${bad ? " error" : ""}`;
  };
  async function choose(action, key) {
    waiting = null;
    try {
      show(await invoke("set_key", { action, key }));
      say("");
    } catch (error) {
      show(await invoke("get_keys"));
      say(String(error).slice(0, 300), true);
    }
  }
  function show(keys) {
    onKeys(keys);
    rows.replaceChildren(
      ...keys.map(({ action, label, usual, problem }) => {
        const [title, about] = ACTIONS[action];
        const pick = button("action key-pick", waiting === action ? "Press the keys…" : (label ?? "No key"), () => {
          waiting = waiting === action ? null : action;
          say(waiting ? "Hold Ctrl or Shift and press a key, or press F1 to F11 alone. Escape: no change." : "");
          show(keys);
          rows.querySelector(".key-pick.waiting")?.focus();
        });
        pick.classList.toggle("waiting", waiting === action);
        pick.setAttribute("aria-label", `Key for: ${title}`);
        const remove = action === "check" ? button("action quiet", "Usual key", () => choose(action, null)) : button("action quiet", "Remove", () => choose(action, null));
        remove.hidden = usual;
        const text = el("div", "key-text", el("div", "key-title", title), el("div", "muted small", about));
        if (problem) text.append(el("div", "status small error", problem));
        if (action === "prices" && label) text.append(ready);
        return el("div", "key-row", text, el("div", "key-buttons", pick, remove));
      }),
    );
  }
  window.addEventListener(
    "keydown",
    (event) => {
      if (!waiting) return;
      if (!rows.isConnected) {
        waiting = null; // the player went to another page
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      const action = waiting;
      if (event.key === "Escape") {
        waiting = null;
        say("");
        invoke("get_keys").then(show);
        return;
      }
      const name = keyName(event);
      if (name) choose(action, name);
      else if (!["Control", "Shift", "Alt", "AltGraph"].includes(event.key)) say("This key cannot be used: choose another one.", true);
    },
    true,
  );
  const showReady = (state) => {
    ready.textContent = readiness(state);
  };
  window.__TAURI__.event.listen("screen-prices-state", ({ payload }) => showReady(payload));
  window.__TAURI__.event.listen("keys-updated", ({ payload }) => show(payload));
  invoke("get_screen_state").then(showReady).catch((error) => console.error("cannot read the state of the prices", error));
  const node = el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Keys in the game"),
    el("p", "muted", "They work while the game is in front. Click a key to change it."),
    rows,
    status,
  );
  return {
    node,
    async read() {
      try {
        const keys = await invoke("get_keys");
        show(keys);
        // The item check always has a key once the app listens to them.
        return keys.some(({ action, label }) => action === "check" && label);
      } catch (error) {
        console.error("cannot read the keys", error);
        return false;
      }
    },
  };
}
