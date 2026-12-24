// Prices over the game: the app says what to write and where, in pixels of the game's window.
import { killFirst, outlook, placement, tooWeak } from "./main/army-parts.js";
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
    // The text stays inside its item and grows with it, whatever the size of the game.
    fontSize: `${Math.max(8, Math.min(side * 0.26, (side * 1.75) / Math.max(6, said.length)))}px`,
  });
  return node;
}

function totalLine({ place, text, items, at_least: atLeast }) {
  return el("div", "total", el("span", "", `${PLACES[place]}: ${items} priced`), el("b", "", `${atLeast ? "≥ " : ""}${text}`));
}

/** The battle to come, after the key of the army. */
function battle({ army, unread }) {
  const nodes = [];
  if (army.battle) nodes.push(el("div", "title", army.battle));
  if (army.advice) nodes.push(tooWeak(army), outlook(army.advice), killFirst(army), placement(army));
  else if (!unread) nodes.push(el("div", "", army.own.some((one) => one.count) ? "Your troops are up to date. Open the page of a mission and press the key again." : "Enemies read. Press the key again on the battlefield, where your own troops are listed."));
  if (unread) nodes.push(el("div", "warn-text", `Numbers that could not be read: ${unread}. Check them on the Army page.`));
  nodes.push(el("div", "muted small", "An estimate, without your own fighting. Click or Escape to close."));
  return nodes.filter(Boolean);
}

async function refresh() {
  try {
    const view = await invoke("get_screen_view");
    // On a large screen the total is as easy to read as on a small one.
    totals.style.zoom = Math.max(1, Math.min(2.5, window.innerHeight / 1080));
    labels.replaceChildren(...view.labels.map(label));
    totals.replaceChildren(...view.totals.map(totalLine));
    if (view.army) totals.append(...battle(view));
    else if (view.note) totals.append(el("div", "", view.note));
    else {
      if (view.hours) totals.append(el("div", "warn-text", `Prices from ${view.hours} hours ago`));
      totals.append(el("div", "muted small", `poe.ninja · ${view.league}`));
    }
    // The window is shown once this is done.
    setTimeout(() => invoke("screen_drawn"));
  } catch (error) {
    console.error("cannot read the prices", error);
  }
}

startLanguage(invoke);
window.__TAURI__.event.listen("screen-prices-updated", refresh);
// The window went to a screen with another scale: the places are in its pixels.
window.addEventListener("resize", refresh);
refresh();
