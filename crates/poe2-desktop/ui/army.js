// The army mode over the game: a mark around the card under the mouse, and a panel that says what
// was read and what to do. Clicks go through this window: nothing here can be pressed.
import { battlefield, chance, face, firstToKill, groupIds, isNoneFirst, numberBox, tooWeak, troopName } from "./main/army-parts.js";
import { el, swap } from "./main/dom.js";
import { startLanguage } from "./main/language.js";
import { connectPictures } from "./main/pictures.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const markNode = document.getElementById("mark");
const panel = document.getElementById("panel");

const READ_AGAIN = "Number not read: move the mouse over it again, or write it in the app.";
const FLASH_MS = 1200;
/** More would not fit above the battle: the last ones read are shown. */
const MOST_SHOWN = 23;

let view = null;
let drawn = ""; // what the panel shows: left alone while it is the same
let known = null; // side and group -> what was read of it, at the last drawing
const flashes = new Map(); // side and group -> when it was read

// ---------------------------------------------------------------------------- mark

const corners = el("canvas");
const sign = el("b");
markNode.append(corners, sign);

/** The four corners, on a canvas because a line half a pixel nearer would be read with the card. */
function drawCorners({ width, height }) {
  const near = Math.ceil(height * 0.06);
  const thick = Math.max(2, Math.floor(height * 0.09) - near);
  const far = near + thick;
  const across = far + Math.floor(width * 0.075);
  const down = far + Math.floor(height * 0.075);
  const edge = Math.max(1, Math.round(thick / 5)); // dark, to be seen on snow as in a cave
  corners.width = width + 2 * far;
  corners.height = height + 2 * far;
  const pen = corners.getContext("2d");
  const { color } = getComputedStyle(markNode);
  for (const [right, bottom] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
    pen.setTransform(right ? -1 : 1, 0, 0, bottom ? -1 : 1, right * corners.width, bottom * corners.height);
    pen.fillStyle = "#14100b";
    pen.fillRect(0, 0, across, thick);
    pen.fillRect(0, 0, thick, down);
    pen.fillStyle = color;
    pen.fillRect(edge, edge, across - 2 * edge, thick - edge);
    pen.fillRect(edge, edge, thick - edge, down - 2 * edge);
  }
  return far;
}

/** Marks the card under the mouse; places are in pixels of the game's window. */
function drawMark() {
  const { mark } = view;
  markNode.hidden = !mark;
  if (!mark) return;
  markNode.className = mark.known ? "known" : "unknown";
  sign.textContent = mark.known ? "✓" : "?";
  const far = drawCorners(mark);
  const place = (node, left, top, width, height) => {
    const sides = { left, top, width, height };
    for (const side in sides) node.style[side] = `${sides[side] / window.devicePixelRatio}px`;
  };
  place(markNode, mark.left, mark.top, mark.width, mark.height);
  place(corners, -far, -far, corners.width, corners.height);
  markNode.style.fontSize = markNode.style.height;
}

// ---------------------------------------------------------------------------- panel

/** Remembers what is new since the last drawing. */
function notice({ own, enemies }) {
  const now = new Map();
  const look = (side, groups) => groupIds(groups).forEach((id, row) => {
    const { count, away = false } = groups[row];
    now.set(`${side} ${id}`, `${count} ${away}`);
  });
  look("own", own);
  look("enemy", enemies);
  if (known) for (const [id, read] of now) if (known.get(id) !== read) flashes.set(id, performance.now());
  known = now;
}

/** Lights `node` up when its troop has just been read. */
function lit(node, id) {
  const since = performance.now() - (flashes.get(id) ?? -Infinity);
  if (since < FLASH_MS) {
    node.classList.add("flash");
    node.style.animationDelay = `${-since}ms`; // goes on where it was, when the panel is drawn again
  }
  return node;
}

function field(army) {
  const ids = { own: groupIds(army.own), enemy: groupIds(army.enemies) };
  return battlefield(army, (side, row, group) => [lit(face(group.troop, numberBox(group), group.order), `${side} ${ids[side][row]}`)]);
}

/** The player's troops read so far, before their places are known. */
function seen(own) {
  const ids = groupIds(own);
  const here = own.map((group, row) => ({ group, id: `own ${ids[row]}` })).filter(({ group }) => !group.away);
  const shown = here.length > MOST_SHOWN ? here.slice(1 - MOST_SHOWN) : here;
  const node = el("div", here.length > 8 ? "army-seen many" : "army-seen");
  if (shown.length < here.length) node.append(el("div", "army-more", `+${here.length - shown.length}`));
  node.append(...shown.map(({ group, id }) => lit(face(group.troop, numberBox(group)), id)));
  return node;
}

/** What to do next, in one sentence; null when nothing is missing. */
function hint({ own, enemies, partial }) {
  const here = own.filter((one) => !one.away);
  if ([...here, ...enemies].some((one) => !one.count)) return READ_AGAIN;
  if (!here.length && !enemies.length) return "Move the mouse over your troops, then over the enemy's.";
  if (!here.length) return "Now move the mouse over your troops.";
  if (!enemies.length) return "Move the mouse over your other troops, then over the enemy's.";
  return partial ? "Move the mouse over the other enemies too." : null;
}

function head(key) {
  const node = el("header", "", el("i", "army-dot"), el("span", "army-title", "Army"));
  if (key) node.append(el("span", "army-stop", el("span", "", "Stop"), el("kbd", "", key)));
  return node;
}

/** The sentence of the moment; the battlefield has no place for a troop without a number. */
function say({ army, note }, next) {
  const again = !note && next === READ_AGAIN;
  const node = el("div", note || again ? "army-hint note" : "army-hint", el("div", "", note ?? next));
  if (again && army.advice) node.append(...army.own.filter((one) => !one.count && !one.away).slice(0, 2).map((one) => face(one.troop, numberBox(one))));
  return node;
}

function parts(shown) {
  const { army, key, note, quiet } = shown;
  const nodes = [head(key)];
  const next = hint(army);
  const { advice, enemies, own } = army;
  const first = firstToKill(army);
  if (quiet && advice) {
    const line = el("div", "army-short", el("div", "", tooWeak(army) ?? chance(army)));
    if (first) line.append(face(first.troop, numberBox(first), 1));
    return [...nodes, line];
  }
  if (note || next) nodes.push(say(shown, next));
  if (quiet) return nodes;
  if (advice) {
    nodes.push(tooWeak(army), chance(army), field(army));
    if (first) nodes.push(el("div", "army-first", el("span", "army-order", "1"), el("span", "muted", "Kill first:"), " ", troopName(first.troop)));
    else if (isNoneFirst(army)) nodes.push(el("div", "army-first muted", "No enemy to kill first."));
    return nodes;
  }
  if (enemies.length) nodes.push(el("div", "army-side enemy", "Enemy"), field(army));
  if (own.some((one) => !one.away)) nodes.push(el("div", "army-side own", "You"), seen(own));
  return nodes;
}

function drawPanel() {
  panel.classList.toggle("right", view.right);
  panel.classList.toggle("quiet", view.quiet);
  const { army, key, note, quiet } = view;
  const wanted = JSON.stringify([army, key, note, quiet]);
  if (wanted === drawn) return;
  drawn = wanted;
  notice(army);
  swap(panel, ...parts(view).filter(Boolean));
}

// ---------------------------------------------------------------------------- updates

let reading = false;
let again = false;

/** One question at a time: the mouse can move faster than the answers come. */
async function refresh() {
  again = true;
  if (reading) return;
  reading = true;
  while (again) {
    again = false;
    try {
      view = await invoke("get_army_overlay");
      drawMark();
      drawPanel();
    } catch (error) {
      console.error("cannot read the army", error);
    }
  }
  reading = false;
}

connectPictures(invoke);
startLanguage(invoke);
window.__TAURI__.event.listen("army-overlay-updated", refresh);
// The window went to a screen with another scale: the places are in its pixels.
window.addEventListener("resize", refresh);
refresh();
