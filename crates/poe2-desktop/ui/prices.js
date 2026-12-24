// Prices over the game: the app says what to write and where, in pixels of the game's window.
import { el } from "./main/dom.js";
import { startLanguage } from "./main/language.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const labels = document.getElementById("labels");
const totals = document.getElementById("totals");
const PLACES = { tab: "This tab", inventory: "Inventory" };

function label({ left, top, width, height, text, worth, each }) {
  const scale = window.devicePixelRatio;
  const said = each ? `${text} ×?` : text;
  const node = el("div", `price ${worth}`, el("span", "", said));
  const side = width / scale;
  Object.assign(node.style, {
    left: `${left / scale}px`,
    top: `${top / scale}px`,
    width: `${side}px`,
    height: `${height / scale}px`,
    // The text stays inside its item, whatever the size of the game.
    fontSize: `${Math.max(8, Math.min(13, (side * 1.75) / Math.max(6, said.length)))}px`,
  });
  return node;
}

function totalLine({ place, text, items, at_least: atLeast }) {
  return el("div", "total", el("span", "", `${PLACES[place]}: ${items} priced`), el("b", "", `${atLeast ? "≥ " : ""}${text}`));
}

async function refresh() {
  try {
    const view = await invoke("get_screen_view");
    labels.replaceChildren(...view.labels.map(label));
    totals.replaceChildren(...view.totals.map(totalLine));
    if (view.note) totals.append(el("div", "", view.note));
    else {
      if (view.hours) totals.append(el("div", "warn-text", `These prices are ${view.hours} hours old: poe.ninja did not answer since.`));
      totals.append(el("div", "muted small", `poe.ninja prices, ${view.league}. Click or Escape to close.`));
    }
  } catch (error) {
    console.error("cannot read the prices", error);
  }
}

startLanguage(invoke);
window.__TAURI__.event.listen("screen-prices-updated", refresh);
// The window went to a screen with another scale: the places are in its pixels.
window.addEventListener("resize", refresh);
refresh();
