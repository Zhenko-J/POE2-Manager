// Tree tab: the passive tree at full size with a side panel. With a target loaded the
// panel lists what to allocate and refund and the drawing carries the diff colours;
// without one it lists the character's own keystones and notables. All text through
// textContent.

import { button, el } from "./dom.js";
import { signed } from "./format.js";
import { buildTreeView } from "./tree-view.js";

// A name in a list is a button that centres the node in the drawing.
function nameList(title, names, pick, idByName) {
  if (names.length === 0) return null;
  const item = (name) => el("li", "gem", null, button("node-link", name, () => pick(idByName.get(name))));
  return el("div", "name-list", null, el("div", "muted", title), el("ul", "gems", null, ...names.map(item)));
}

/** Node id by name among `ids` (the first one when a name repeats). */
function idsByName(ids, nodesById) {
  const found = new Map();
  for (const id of ids) {
    const node = nodesById.get(id);
    if (node && !found.has(node.name)) found.set(node.name, id);
  }
  return found;
}

function plural(count, word) {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

function appendLists(node, changes, pick, idByName) {
  for (const block of [
    nameList("Keystones", changes.keystones, pick, idByName),
    nameList("Notables", changes.notables, pick, idByName),
    nameList("Ascendancy", changes.ascendancy, pick, idByName),
  ]) {
    if (block) node.append(block);
  }
}

function changesBlock(title, className, changes, ids, pick, nodesById) {
  const node = el("section", `panel tree-changes ${className}`);
  node.append(el("h2", "panel-title", `${title} · ${plural(ids.length, "node")}`));
  const summary = [plural(changes.points, "passive point")];
  if (changes.ascendancy_points) summary.push(plural(changes.ascendancy_points, "ascendancy point"));
  node.append(el("div", "muted small", summary.join(" · ")));
  appendLists(node, changes, pick, idsByName(ids, nodesById));
  if (changes.small) node.append(el("div", "muted small", `+ ${plural(changes.small, "small passive")}`));
  return node;
}

/** What the character has allocated, in the shape of `NodeChanges` (names only). */
function allocatedNames(tree, nodesById) {
  const names = { keystones: [], notables: [], ascendancy: [] };
  for (const id of tree.shared) {
    const node = nodesById.get(id);
    if (!node) continue;
    if (node.ascendancy) names.ascendancy.push(node.name);
    else if (node.kind === "keystone") names.keystones.push(node.name);
    else if (node.kind === "notable") names.notables.push(node.name);
  }
  for (const list of Object.values(names)) list.sort();
  return names;
}

function legend(unfinished) {
  const item = (state, text) => el("span", "legend-item", null, el("span", `swatch swatch-${state}`), text);
  return el("div", "legend", null, item("allocate", "to allocate"), ...(unfinished ? [] : [item("refund", "to refund")]), item("shared", unfinished ? "yours" : "shared"), item("none", "unallocated"));
}

function pointsPanel(tree, diff) {
  const lines = [];
  if (diff) {
    lines.push(`Passive points: live ${tree.points_live}, target ${tree.points_target} (${signed(tree.points_target - tree.points_live)})`);
    lines.push(`Ascendancy points: live ${tree.ascendancy_points_live}, target ${tree.ascendancy_points_target} (${signed(tree.ascendancy_points_target - tree.ascendancy_points_live)})`);
  } else {
    lines.push(`Passive points: ${tree.points_live}`, `Ascendancy points: ${tree.ascendancy_points_live}`);
  }
  const node = el("section", "panel", null, el("h2", "panel-title", "Passive points"), ...lines.map((line) => el("div", "", line)));
  if (diff && tree.ascendancy_live !== tree.ascendancy_target) {
    node.append(el("div", "gap", `Ascendancy: live ${tree.ascendancy_live ?? "none"}, target ${tree.ascendancy_target ?? "none"}`));
  }
  return node;
}

/** Which build the tree is compared with. */
function comparedWith(tree, build) {
  const node = el("section", "panel", el("h2", "panel-title", "Compared with the build you follow"), el("div", "", build));
  if (isUnfinished(tree)) node.append(el("p", "gap", `That build has only ${tree.points_target} passive points and you have ${tree.points_live}: it looks unfinished. Keep yours: nothing here says that you should refund them.`));
  return node;
}

/** Fewer than half of the player's points: what it lacks says nothing of what to refund. */
export const isUnfinished = (tree) => tree.points_target < tree.points_live / 2;

/** Whether two tree payloads have the same allocated and changed nodes (so the same drawing). */
export function sameTree(a, b) {
  if (!a || !b) return false;
  const key = (t) => [t.shared, t.to_allocate, t.to_refund].map((ids) => ids.join(",")).join("|");
  return key(a) === key(b) && a.nodes.length === b.nodes.length;
}

/**
 * Builds the Tree tab from a `TreeComparison`. `build`: the name of the build it compares the live
 * character with; null when it is the live tree alone.
 */
export function renderTree(compared, build) {
  const diff = build !== null;
  const unfinished = diff && isUnfinished(compared);
  const tree = unfinished ? { ...compared, shared: [...compared.shared, ...compared.to_refund], to_refund: [] } : compared;
  const drawing = buildTreeView(tree, diff);
  const nodesById = new Map(tree.nodes.map((node) => [node.id, node]));
  const pick = (id) => {
    if (id !== undefined) drawing.focusNode(id);
  };
  const side = el("div", "tree-side");
  if (diff && tree.version_mismatch) {
    side.append(
      el("div", "notice warn", `The trees are not the same version (live ${tree.version_live}, target ${tree.version_target}): node ids may not match, so this comparison is unreliable.`),
    );
  }
  if (diff) side.append(comparedWith(tree, build));
  side.append(pointsPanel(tree, diff));
  if (diff) {
    side.append(changesBlock("To allocate", "to-allocate", tree.allocate, tree.to_allocate, pick, nodesById));
    if (!unfinished) side.append(changesBlock("To refund", "to-refund", tree.refund, tree.to_refund, pick, nodesById));
  } else {
    const panel = el("section", "panel", null, el("h2", "panel-title", "Allocated"));
    appendLists(panel, allocatedNames(tree, nodesById), pick, idsByName(tree.shared, nodesById));
    side.append(panel);
  }
  const reset = button("action", "Reset view", () => drawing.resetView());
  const hint = el("span", "muted small", "Wheel to zoom, drag to pan, hover for a node's stats, click to pin");
  const toolbar = el("div", "tree-toolbar", null, ...(diff ? [legend(unfinished)] : []), hint, reset);
  return el("div", "tree-tab", null, side, el("div", "tree-main", null, toolbar, drawing.node));
}
