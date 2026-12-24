// Passive tree page: the tree at full size, and beside it the points and what to change. A name is a
// button that shows its passive in the drawing. Without a target: what the player has taken.

import { button, el, empty, fold, help, iconButton, tip } from "./dom.js";
import { icon } from "./icons.js";
import { buildTreeView, KIND_LABELS } from "./tree-view.js";

/** Fewer than half of the player's points: what it lacks says nothing of what to remove. */
export const isUnfinished = (tree) => tree.points_target < tree.points_live / 2;

const plural = (count, word) => `${count} ${word}${count === 1 ? "" : "s"}`;

/** How many points away from the player's tree each passive to add is. */
function distances(tree) {
  const links = new Map();
  for (const { from, to } of tree.edges) {
    for (const [one, other] of [[from, to], [to, from]]) links.set(one, [...(links.get(one) ?? []), other]);
  }
  const wanted = new Set(tree.to_allocate);
  const found = new Map(tree.shared.map((id) => [id, 0]));
  const queue = [...tree.shared];
  for (const id of queue) {
    for (const next of links.get(id) ?? []) {
      if (!wanted.has(next) || found.has(next)) continue;
      found.set(next, found.get(id) + 1);
      queue.push(next);
    }
  }
  return found;
}

/** The picture of a passive, once the ones of the drawing are there. */
function nodePicture(node, pictures) {
  const canvas = el("canvas", "picture node-picture");
  canvas.width = canvas.height = 1;
  canvas.setAttribute("aria-hidden", "true");
  pictures.then((found) => {
    const bitmap = found.get(node.art.icon);
    if (!bitmap) return;
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    canvas.getContext("2d").drawImage(bitmap, 0, 0);
  });
  return canvas;
}

/** Passives as buttons. The ones that are not plain notables say what they are. */
function nodeList(nodes, drawing) {
  const row = (node) => {
    const one = button("node-row", null, () => drawing.focusNode(node.id));
    one.append(nodePicture(node, drawing.pictures), el("span", "node-link", node.name));
    const kind = node.ascendancy ? "Ascendancy" : ["notable", "normal"].includes(node.kind) ? null : KIND_LABELS[node.kind];
    if (kind) one.append(el("span", "muted small", kind));
    return one;
  };
  return el("div", "node-list", ...nodes.map(row));
}

/** The passives of `ids`: those with a name of their own in sight, the small ones closed. */
function passives(tree, ids, drawing) {
  const known = new Map(tree.nodes.map((node) => [node.id, node]));
  const far = distances(tree);
  const place = ({ id, kind, ascendancy }) => (kind === "keystone" ? -2 : ascendancy ? -1 : (far.get(id) ?? tree.nodes.length));
  const nodes = ids.map((id) => known.get(id)).filter((node) => node && !["class_start", "ascendancy_start"].includes(node.kind));
  nodes.sort((a, b) => place(a) - place(b) || a.name.localeCompare(b.name, "en"));
  const isSmall = (node) => !node.ascendancy && !["notable", "keystone"].includes(node.kind);
  const small = nodes.filter(isSmall);
  return [
    nodeList(nodes.filter((node) => !isSmall(node)), drawing),
    ...(small.length ? [fold(`+ ${plural(small.length, "small passive")}`, nodeList(small, drawing))] : []),
  ];
}

const amount = (sign, { points, ascendancy_points: ascendancy }) => `${sign}${points + ascendancy}`;

function toAdd(tree, drawing) {
  const title = el("h2", "panel-title", el("span", "tree-amount positive", amount("+", tree.allocate)), el("span", "", "Add"), help("The closest to your tree first"));
  return el("section", "panel tree-changes", title, ...passives(tree, tree.to_allocate, drawing));
}

/** Closed while there is something to add: points come from there first. */
function toRemove(tree, drawing) {
  const node = el("details", "panel tree-changes", el("summary", "panel-title", el("span", "tree-amount negative", amount("−", tree.refund)), el("span", "", "Remove"), icon("next")), ...passives(tree, tree.to_refund, drawing));
  node.open = !tree.to_allocate.length;
  return node;
}

/** The points spent. `build`: the name of the target, null without one. */
function points(tree, build) {
  const who = (name, text) => el("th", "num", icon(name), el("span", "", text));
  const count = (value, ascendancy) => el("td", "num", el("b", "", String(value)), ...(ascendancy ? [el("div", "gap small", ascendancy)] : []));
  const row = (label, mine, theirs, names = []) => el("tr", "", el("td", "muted", label), count(mine, names[0]), ...(build === null ? [] : [count(theirs, names[1])]));
  const body = el("tbody");
  if (build !== null) {
    const target = who("target", "Target");
    target.tabIndex = 0;
    body.append(el("tr", "", el("td"), who("character", "You"), tip(target, build)));
  }
  const other = tree.ascendancy_live !== tree.ascendancy_target;
  body.append(
    row("Passive points", tree.points_live, tree.points_target),
    row("Ascendancy", tree.ascendancy_points_live, tree.ascendancy_points_target, other ? [tree.ascendancy_live ?? "none", tree.ascendancy_target ?? "none"] : []),
  );
  return el("section", "panel", el("table", "tree-points", body));
}

/** Whether two tree payloads have the same allocated and changed nodes (so the same drawing). */
export function sameTree(a, b) {
  if (!a || !b) return false;
  const key = (t) => [t.shared, t.to_allocate, t.to_refund].map((ids) => ids.join(",")).join("|");
  return key(a) === key(b) && a.nodes.length === b.nodes.length;
}

function legend(unfinished) {
  const item = (state, text) => el("span", "legend-item", el("span", `swatch swatch-${state}`), el("span", "", text));
  return el("div", "legend", item("allocate", "Add"), ...(unfinished ? [] : [item("refund", "Remove")]), item("shared", unfinished ? "yours" : "in both"));
}

/**
 * Builds the page from a `TreeComparison`. `build`: the name of the build the player's tree is
 * compared with; null when it is that tree alone.
 */
export function renderTree(compared, build) {
  const diff = build !== null;
  const unfinished = diff && isUnfinished(compared);
  const tree = unfinished ? { ...compared, shared: [...compared.shared, ...compared.to_refund], to_refund: [] } : compared;
  const drawing = buildTreeView(tree, { shared: diff && !unfinished ? "in both" : "yours" });

  const side = el("div", "tree-side");
  if (diff && tree.version_mismatch) side.append(el("p", "notice warn", `Different tree versions (you ${tree.version_live}, target ${tree.version_target}): this comparison can be wrong.`));
  if (unfinished) side.append(el("p", "notice warn", `The target looks unfinished: ${tree.points_target} points, you have ${tree.points_live}. Keep yours.`));
  side.append(points(tree, build));
  if (!diff) side.append(el("section", "panel tree-changes", ...passives(tree, tree.shared, drawing)));
  if (tree.to_allocate.length) side.append(toAdd(tree, drawing));
  if (tree.to_refund.length) side.append(toRemove(tree, drawing));
  if (diff && !tree.to_allocate.length && !tree.to_refund.length) side.append(el("section", "panel", empty("check", "Nothing to change")));

  const tools = el("div", "tree-tools", help("Scroll to zoom, drag to move. Click a passive to keep its card, click beside it to close."), iconButton("refresh", "Reset view", () => drawing.resetView()));
  drawing.node.append(tools, ...(diff ? [legend(unfinished)] : []));
  const page = el("div", "tree-tab", side, drawing.node);
  page.addEventListener("keydown", (event) => event.key === "Escape" && drawing.release());
  return page;
}
