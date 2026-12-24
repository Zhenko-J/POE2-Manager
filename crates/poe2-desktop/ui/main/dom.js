// The pieces every page is made of (ADR-0021). All text goes through textContent: item and build
// data come from files and the game clipboard and must never be parsed as HTML.

import { icon } from "./icons.js";

/** Creates an element with a class list, optional text and children. */
export function el(tag, className, text, ...children) {
  // `text` may be omitted when the first child is an element.
  if (text instanceof Node) {
    children.unshift(text);
    text = undefined;
  }
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = text;
  for (const child of children) node.append(child);
  return node;
}

/**
 * Shows `nodes` in `parent`, in place of what is there. What the player is typing in keeps the
 * keyboard when it is still shown.
 */
export function swap(parent, ...nodes) {
  const shown = parent.childNodes;
  if (shown.length === nodes.length && nodes.every((node, index) => node === shown[index])) return;
  const used = parent.contains(document.activeElement) ? document.activeElement : null;
  const [from, to] = [used?.selectionStart, used?.selectionEnd];
  parent.replaceChildren(...nodes);
  if (!used?.isConnected || document.activeElement === used) return;
  used.focus({ preventScroll: true });
  if (typeof from === "number") used.setSelectionRange(from, to);
}

/** Draws `nodes` in `parent` again: the keyboard stays on the control it was on. */
export function renew(parent, ...nodes) {
  const controls = () => [...parent.querySelectorAll("button, summary, select, input")];
  const at = controls().indexOf(document.activeElement);
  swap(parent, ...nodes);
  if (at >= 0 && !parent.contains(document.activeElement)) controls()[at]?.focus({ preventScroll: true });
}

/** A titled panel. */
export function card(title, ...children) {
  const node = el("section", "card");
  node.append(el("h2", "card-title", title), ...children);
  return node;
}

/** A button of the given class that runs `onClick`. */
export function button(className, text, onClick) {
  const node = el("button", className, text);
  node.type = "button";
  if (onClick) node.addEventListener("click", onClick);
  return node;
}

// --- Tooltips ---

const GAP = 8; // pixels between a thing and its tooltip
let bubble = null; // one for the whole page, so that no panel cuts it
let owner = null; // what it is about

function hideTip() {
  owner?.removeAttribute("aria-describedby");
  owner = null;
  if (bubble) bubble.hidden = true;
}

function showTip(node, text) {
  if (!bubble) {
    bubble = el("div", "bubble");
    bubble.id = "tip";
    bubble.setAttribute("role", "tooltip");
    document.body.append(bubble);
    document.addEventListener("keydown", (event) => event.key === "Escape" && hideTip());
    // What it is about can be drawn again, or scroll away, under the pointer.
    document.addEventListener("pointermove", () => owner && !owner.isConnected && hideTip());
    // The keyboard scrolls the page to what it reaches: the tooltip follows.
    document.addEventListener("scroll", () => (owner && owner === document.activeElement ? placeTip() : hideTip()), true);
  }
  owner = node;
  bubble.textContent = text;
  bubble.hidden = false;
  node.setAttribute("aria-describedby", bubble.id);
  requestAnimationFrame(placeTip); // once the text is in the language of the player: its size changes
}

function placeTip() {
  if (!owner) return;
  const at = owner.getBoundingClientRect();
  const { width, height } = bubble.getBoundingClientRect();
  const left = Math.min(Math.max(GAP, at.left + at.width / 2 - width / 2), window.innerWidth - width - GAP);
  const above = at.top - height - GAP;
  bubble.style.left = `${left}px`;
  bubble.style.top = `${above > GAP ? above : at.bottom + GAP}px`;
}

/** Explains `node` under the pointer and at the keyboard: one or two short sentences. */
export function tip(node, text) {
  const show = () => showTip(node, text);
  for (const name of ["pointerenter", "focus"]) node.addEventListener(name, show);
  for (const name of ["pointerleave", "blur"]) node.addEventListener(name, hideTip);
  return node;
}

/** The same on a plain text, which the keyboard then reaches too. */
export function note(node, text) {
  node.tabIndex = 0;
  return tip(node, text);
}

/** A round "?" that says `text`. */
export function help(text) {
  const node = button("help", "?");
  node.setAttribute("aria-label", "Help");
  node.addEventListener("click", () => showTip(node, text));
  return tip(node, text);
}

/** A button that is only an icon: `label` is read aloud and shown as its tooltip. */
export function iconButton(name, label, onClick, className = "") {
  const node = button(`icon-button ${className}`.trim(), null, onClick);
  node.setAttribute("aria-label", label);
  node.append(icon(name));
  return tip(node, label);
}

// --- Numbers ---

/** A change in percent with its sign, coloured; a dash when there is nothing to say. */
export function change(value) {
  if (value === null || Math.abs(value) < 0.05) return el("span", "muted", "–");
  const digits = Math.abs(value) < 10 ? 1 : 0;
  return el("span", `delta ${value > 0 ? "up" : "down"}`, `${value > 0 ? "+" : ""}${value.toFixed(digits)}%`);
}

/** What a change does to damage and to survival, always in this order. `named`: with their names. */
export function gain(damage, survival, named = false) {
  const part = (name, label, value) => {
    const node = el("span", "gain-part", icon(name), el("span", named ? "" : "sr-only", label), change(value ?? null));
    node.title = label;
    return node;
  };
  return el("span", "gain", part("damage", "Damage", damage), part("survival", "Survival", survival));
}

/** The text of a mod, with what its numbers do not say. */
export function modCell(mod, weak = false) {
  const cell = el("td", `raw-line mod${weak ? " weak" : ""}`, mod.text);
  if (mod.note) cell.append(el("div", "muted small", mod.note));
  return cell;
}

// --- Forms ---

/** A choice of two to four words. `options`: `{ id, label, icon? }`. */
export function segments(label, options, current, onPick) {
  const node = el("div", "switcher");
  node.setAttribute("role", "group");
  node.setAttribute("aria-label", label);
  for (const { id, label: text, icon: name } of options) {
    const one = button(id === current ? "choice active" : "choice", null, () => id !== current && onPick(id));
    if (name) one.append(icon(name));
    one.append(el("span", "", text));
    one.setAttribute("aria-pressed", String(id === current));
    node.append(one);
  }
  return node;
}

let fields = 0;

/** One row of a form: the label of `control`, then `control` and `more`. */
export function field(label, control, ...more) {
  control.id ||= `field-${++fields}`;
  const name = el("label", "setting-label", label);
  name.htmlFor = control.id;
  return el("div", "setting-row", name, control, ...more);
}

/** One setting: its name, what is worth knowing about it, and its control at the end of the row. */
export function option(label, control, about, ...more) {
  const row = field(label, control, ...more);
  row.classList.add("option");
  if (about) row.firstChild.after(help(about));
  return row;
}

/**
 * An on/off setting. `onMove(on)` runs when the player moves the switch, which stays where it was
 * until `show(on)`: nothing is said to be on before it is saved.
 */
export function onOff(label, about, onMove) {
  const box = el("input", "switch");
  box.type = "checkbox";
  box.setAttribute("role", "switch");
  const said = el("span", "option-state muted", "Off");
  said.setAttribute("aria-hidden", "true"); // the switch says it already
  const row = option(label, box, about);
  box.before(said);
  box.addEventListener("change", () => {
    const wanted = box.checked;
    box.checked = !wanted;
    onMove(wanted);
  });
  return {
    row,
    box,
    show(on) {
      box.checked = on;
      said.textContent = on ? "On" : "Off";
    },
  };
}

/** What is not needed every day, closed. */
export function fold(title, ...children) {
  return el("details", "fold", el("summary", "", title), ...children);
}

// --- The three states of a page or a panel ---

function state(kind, ...parts) {
  const node = el("div", `state ${kind}`);
  node.append(...parts);
  return node;
}

/** Something is on its way. */
export function loading(text) {
  const node = state("loading", el("span", "state-bar"), el("p", "", text));
  node.setAttribute("role", "status");
  return node;
}

/** Nothing here yet: one line, and the buttons that change it. */
export function empty(name, text, ...actions) {
  return state("", icon(name), el("p", "", text), ...(actions.length ? [el("div", "row", ...actions)] : []));
}

/** It did not work: why, and what to try. */
export function failed(message, ...actions) {
  const node = state("failed", icon("warning"), el("p", "", message), ...(actions.length ? [el("div", "row", ...actions)] : []));
  node.setAttribute("role", "alert");
  return node;
}
