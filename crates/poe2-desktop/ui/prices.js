// Prices over the game: the app says what to write and where, in pixels of the game's window.
import { killFirst, outlook, placement, tooWeak } from "./main/army-parts.js";
import { el } from "./main/dom.js";
import { ago } from "./main/format.js";
import { startLanguage } from "./main/language.js";
import { placeCard } from "./card-place.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const labels = document.getElementById("labels");
const totals = document.getElementById("totals");
const card = document.getElementById("card");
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
    fontSize: `${Math.max(8, Math.min(side * 0.26, (side * 1.6) / Math.max(6, said.length)))}px`,
  });
  return node;
}

function totalLine({ place, text }) {
  return el("div", "total", el("span", "", PLACES[place]), el("b", "", text));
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

/** The mode of the stash is on: how to stop it, and what is left to look at, once nothing prevents it. */
function modeLines({ key, unseen, warning }, note) {
  return [
    !note && !warning && el("div", "", unseen ? `Places not read yet: ${unseen}. Move the mouse over them.` : "Move the mouse over an item: it goes in your stash list."),
    warning && el("div", "warn-text", warning),
    key && el("div", "muted small", `Stash mode on. Stop it with ${key}`),
  ];
}

/** What is known of the item under the mouse. */
function cardLines({ title, base, rarity, price, asked, notes, key }) {
  if (!title) return [el("div", "", "This item could not be read"), key && el("div", "muted small", `Press ${key} on it`)];
  return [
    el("div", `name ${rarity}`, title),
    base && el("div", "muted small", base),
    price ? el("div", "worth", price.headline) : el("div", "muted", "No known price"),
    price?.detail && el("div", "muted small", price.detail),
    price && asked && el("div", "muted small", "Asking prices, not sales."),
    price && el("div", "muted small", ago(price.checked * 1000)),
    ...notes.map((note) => el("div", "warn-text small", note)),
    !price && key && el("div", "", `Press ${key} to find its price`),
  ];
}

let about = null;

/** Beside the item, and never over the panel the game opened for it. */
function putCard() {
  if (!about) return;
  const scale = window.devicePixelRatio;
  const [item, panel] = [about.item, about.panel].map((box) => box?.map((side) => side / scale));
  const { width, height } = card.getBoundingClientRect();
  const [left, top] = placeCard({ width, height }, item, panel, { width: window.innerWidth, height: window.innerHeight });
  Object.assign(card.style, { left: `${left / card.style.zoom}px`, top: `${top / card.style.zoom}px` });
}

function drawCard(next) {
  about = next;
  card.hidden = !about;
  if (about) card.replaceChildren(...cardLines(about).filter(Boolean));
  putCard();
}

async function refresh() {
  try {
    const view = await invoke("get_screen_view");
    // On a large screen the total is as easy to read as on a small one.
    totals.style.zoom = card.style.zoom = Math.max(1, Math.min(2.5, window.innerHeight / 1080));
    labels.replaceChildren(...view.labels.map(label));
    totals.replaceChildren(...view.totals.map(totalLine));
    totals.classList.toggle("mode", Boolean(view.mode));
    drawCard(view.card);
    if (view.army) totals.append(...battle(view));
    else if (view.note) totals.append(el("div", "", view.note));
    else if (view.league) {
      if (view.hours) totals.append(el("div", "warn-text", `Prices from ${view.hours} hours ago`));
      totals.append(el("div", "muted small", `poe.ninja · ${view.league}`));
    }
    if (view.mode) totals.append(...modeLines(view.mode, view.note).filter(Boolean));
    // The window is shown once this is done.
    setTimeout(() => invoke("screen_drawn"));
  } catch (error) {
    console.error("cannot read the prices", error);
  }
}

// The words in the language of the player change its size: it is put in place again.
new ResizeObserver(putCard).observe(card);
startLanguage(invoke);
window.__TAURI__.event.listen("screen-prices-updated", refresh);
// The window went to a screen with another scale: the places are in its pixels.
window.addEventListener("resize", refresh);
refresh();
