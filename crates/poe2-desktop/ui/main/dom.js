// Tiny DOM helpers. All text goes through textContent: item and build data come from
// files and the game clipboard and must never be parsed as HTML.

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

/** The text of a mod, with what its numbers do not say. */
export function modCell(mod, weak = false) {
  const cell = el("td", `raw-line mod${weak ? " weak" : ""}`, mod.text);
  if (mod.note) cell.append(el("div", "muted small", mod.note));
  return cell;
}

/** A change in percent with its sign, coloured; a dash when there is nothing to say. */
export function change(value) {
  if (value === null || Math.abs(value) < 0.05) return el("span", "muted", "–");
  const digits = Math.abs(value) < 10 ? 1 : 0;
  return el("span", `delta ${value > 0 ? "up" : "down"}`, `${value > 0 ? "+" : ""}${value.toFixed(digits)}%`);
}
