// The player's character against the target build: how close, slot by slot what to change, then
// the gems, the passive tree and the numbers. Everything is in the `Comparison` of the engine.

import { gearSection, sortGear } from "./compare-gear.js";
import { button, el } from "./dom.js";
import { whole } from "./format.js";
import { gemTile, named } from "./tiles.js";
import { isUnfinished } from "./tree.js";

const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });
/** `68,512`, then `1.3 M`: apart from its letter, the number is written as the language does. */
export const short = (value) => (Math.abs(value) < 1e6 ? whole(value) : compact.format(value).replace(/([A-Z])$/, " $1"));

// ---------------------------------------------------------------------------- gems

/** The target's gem has a higher level or quality. */
const isBehind = (gap) => gap.target_level > gap.live_level || gap.target_quality > gap.live_quality;

/** Something of the target is missing; what only the player has does not count. */
const needsWork = (skill) => skill.status === "target_only" || skill.to_add.length > 0 || skill.gem_gaps.some(isBehind);

/** How many gems of the target the player has, at its level. */
function gemCount(skills) {
  let [have, all] = [0, 0];
  for (const skill of skills) {
    all += skill.target_gems.length;
    if (skill.status === "matched") have += skill.target_gems.length - skill.to_add.length - skill.gem_gaps.filter(isBehind).length;
  }
  return [Math.max(0, have), all];
}

/** The level and the quality to reach. */
function gapOf(gap) {
  const parts = [];
  if (gap.target_level > gap.live_level) parts.push(`Level ${gap.live_level} → ${gap.target_level}`);
  if (gap.target_quality > gap.live_quality) parts.push(`Quality ${gap.live_quality}% → ${gap.target_quality}%`);
  return parts.map((part) => el("b", "gem-apart", part));
}

/** The gems to do the same thing with, after the word for it. */
function gemGroup(kind, label, gems) {
  if (!gems.length) return [];
  const chip = ({ name, gap }) => el("li", `gem-chip ${kind}`, gemTile(name), el("span", "gem-label", name), ...(gap ? gapOf(gap) : []));
  return [el("div", "gem-group", el("span", "gem-kind small", label), el("ul", "gem-chips", ...gems.map(chip)))];
}

/** `again`: the other side runs this skill too, but fewer times. */
function skillRow(skill, again) {
  const isNew = skill.status === "target_only";
  const supports = skill.target_gems.map((gem) => gem.name).filter((name) => name !== skill.skill);
  const gaps = skill.gem_gaps.filter(isBehind);
  const own = gaps.find((gap) => gap.name === skill.skill); // beside the name: the gem itself is there
  const head = el("div", "skill-name", gemTile(skill.skill), el("span", "gem-name active", skill.skill), ...(isNew ? [el("span", "chip good", again ? "One more" : "New")] : []), ...(own ? gapOf(own) : []));
  return el(
    "li",
    "skill-change",
    head,
    ...gemGroup("add", "Add", (isNew ? supports : skill.to_add).map((name) => ({ name }))),
    ...gemGroup("raise", "Level up", gaps.filter((gap) => gap !== own).map((gap) => ({ name: gap.name, gap }))),
    ...gemGroup("drop", "Remove", skill.to_remove.map((name) => ({ name }))),
  );
}

function gemStrip(title, skills) {
  return el("div", "strip right", el("h3", "strip-title", title), el("div", "strip-tiles", ...skills.map(({ skill }) => named(gemTile(skill), skill))));
}

function gemsSection(skills) {
  const mine = skills.filter((skill) => skill.status === "live_only");
  const todo = skills.filter((skill) => skill.status !== "live_only" && needsWork(skill));
  const right = skills.filter((skill) => skill.status === "matched" && !needsWork(skill));
  const both = new Set(skills.filter((skill) => skill.status === "matched").map(({ skill }) => skill));
  const node = el("section", "card", el("h2", "card-title", "Gems"));
  node.append(todo.length ? el("ul", "skill-rows", ...todo.map((skill) => skillRow(skill, both.has(skill.skill)))) : el("p", "positive", "✓ You already have all of them."));
  if (right.length) node.append(gemStrip("Already right", right));
  if (mine.length) node.append(el("details", "only-mine", el("summary", "muted", "Only you"), el("ul", "skill-rows", ...mine.map(({ skill }) => el("li", "skill-name", gemTile(skill), el("span", "", skill), ...(both.has(skill) ? [el("span", "chip", "One more")] : []))))));
  return node;
}

// ---------------------------------------------------------------------------- passive tree

const pointsOf = (changes) => changes.points + changes.ascendancy_points;

function treeCount(tree) {
  const all = tree.points_target + tree.ascendancy_points_target;
  return [Math.max(0, all - pointsOf(tree.allocate)), all];
}

/** `when`: the moment to do it or what it costs, in a few words. */
function passives(title, when, className, sign, changes) {
  if (!pointsOf(changes)) return [];
  const chip = (kind, label) => (name) => el("li", `passive ${kind}`, ...(label ? [named(el("span", "passive-mark", "◆"), label)] : []), el("span", "", name));
  const chips = [
    ...changes.keystones.map(chip("keystone", "Keystone")),
    ...changes.ascendancy.map(chip("ascendancy", "Ascendancy")),
    ...changes.notables.map(chip("notable", null)),
  ];
  const small = changes.small ? [el("li", "passive small-ones", `+ ${changes.small} small passive${changes.small === 1 ? "" : "s"}`)] : [];
  return [el("div", `passives ${className}`, el("h3", "strip-title", el("b", "passive-sign", sign), " ", el("span", "", title), " ", el("span", "muted", String(pointsOf(changes))), " ", el("span", "passive-when", when)), el("ul", "passive-chips", ...chips, ...small))];
}

function treeSection(tree, go) {
  const title = el("h2", "card-title compare-title", el("span", "", "Passive tree"));
  const node = el("section", "card", title);
  if (!tree) {
    node.append(el("p", "muted", "The passive tree could not be read."));
    return node;
  }
  title.append(button("link", "See on the tree", () => go("tree")));
  // The next levels bring more points than there are to take back: they come first.
  const levelsFirst = tree.points_target - tree.points_live >= tree.refund.points;
  const [now, last] = levelsFirst ? ["with your next points", "last: taking points back costs gold"] : ["", "taking points back costs gold"];
  const changes = [...passives("To take", now, "take", "+", tree.allocate), ...(isUnfinished(tree) ? [] : passives("To drop", last, "drop", "−", tree.refund))];
  if (tree.version_mismatch) node.append(el("p", "gap small", "The two trees are not from the same version of the game: some passives may be wrong."));
  node.append(...(changes.length ? changes : [el("p", "positive", "✓ You already have all of it.")]));
  return node;
}

// ---------------------------------------------------------------------------- numbers

// In the words of the meters, and first.
const MAIN = new Map([["combined_dps", "Damage"], ["total_ehp", "Survival"]]);

const share = (mine, wanted) => (wanted > 0 ? Math.max(0, Math.min(1, mine / wanted)) : 1);

/** A bar filled to `part` (0 to 1), green once full. */
function bar(part) {
  const node = el("span", part >= 1 ? "bar full" : "bar", el("i"));
  node.style.setProperty("--part", part);
  return node;
}

function statRow({ id, label, live, target }) {
  const unit = id.endsWith("_res") ? "%" : "";
  const enough = Math.round(live) >= Math.round(target);
  return el(
    "tr",
    enough ? "enough" : "",
    el("td", "", MAIN.get(id) ?? label),
    el("td", "num", `${short(live)}${unit}`),
    el("td", "num", `${short(target)}${unit}`),
    el("td", "stat-bar", bar(share(live, target))),
    el("td", "num stat-apart", enough ? "✓" : `-${short(target - live)}${unit}`),
  );
}

function statsSection(stats) {
  const known = stats.filter(({ live, target }) => Math.round(live) || Math.round(target));
  const ordered = [...known.filter(({ id }) => MAIN.has(id)).reverse(), ...known.filter(({ id }) => !MAIN.has(id))];
  const head = el("tr", "", el("th", ""), el("th", "num", "You"), el("th", "num", "Target"), el("th", ""), el("th", ""));
  return el("section", "card", el("h2", "card-title", "Numbers"), el("table", "stat-table numbers", el("thead", "", head), el("tbody", "", ...ordered.map(statRow))));
}

// ---------------------------------------------------------------------------- the whole

function meter(label, part, value, section) {
  const node = button(part >= 1 ? "meter full" : "meter", null, () => {
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    section.scrollIntoView({ block: "start", behavior: calm ? "auto" : "smooth" });
  });
  node.append(el("span", "meter-label", el("span", "", label), el("span", "", "▾")), el("span", "meter-value", part >= 1 ? `✓ ${value}` : value), bar(part));
  return node;
}

function meters({ gear, skills, stats, tree }, sections) {
  const { right, change } = sortGear(gear);
  const counted = (label, [have, all], section) => (all ? [meter(label, have / all, `${have}/${all}`, section)] : []);
  const measured = (label, id) => {
    const stat = stats.find((one) => one.id === id);
    return stat && stat.target > 0 ? [meter(label, share(stat.live, stat.target), `${short(stat.live)} / ${short(stat.target)}`, sections.stats)] : [];
  };
  return el(
    "div",
    "meters",
    ...counted("Gear", [right.length, right.length + change.length], sections.gear),
    ...counted("Gems", gemCount(skills), sections.gems),
    ...(tree ? counted("Passives", treeCount(tree), sections.tree) : []),
    ...measured("Damage", "combined_dps"),
    ...measured("Survival", "total_ehp"),
  );
}

/**
 * Creates what draws the comparisons. `ctx`: `{ go(page, source), canMeasure(), canReplace(slot) }`, see
 * compare-gear.js.
 */
export function createComparison(invoke, { go, canMeasure, canReplace }) {
  const kept = { opened: new Set(), groups: new Map(), order: [] }; // from one save of the character to the next
  let shown = null; // { key, tree, node, measure }
  let held = null; // slot whose row had the keyboard before the comparison was drawn again

  return {
    /** The comparison, for a player of this `level`. The same one is not drawn again. */
    show(comparison, level) {
      const { gear, skills, stats, tree } = comparison;
      const key = JSON.stringify([gear, skills, stats, level]);
      if (shown?.key === key && shown.tree === tree) return shown.node;
      held = shown?.node.contains(document.activeElement) ? document.activeElement.dataset.slot : null;
      const gearPart = gearSection(gear, { invoke, go, level, canMeasure, canReplace, ...kept });
      const sections = { gear: gearPart.node, gems: gemsSection(skills), tree: treeSection(tree, go), stats: statsSection(stats) };
      const node = el("div", "comparison", meters(comparison, sections), sections.gear, el("div", "compare-columns", sections.gems, el("div", "compare-column", sections.tree, sections.stats)));
      shown = { key, tree, node, measure: gearPart.measure };
      return node;
    },
    /** Once the comparison is on screen: measures what is left to measure. */
    measure() {
      if (held && shown?.node.isConnected) {
        shown.node.querySelector(`[data-slot="${CSS.escape(held)}"]`)?.focus({ preventScroll: true });
        held = null;
      }
      shown?.measure();
    },
    /** Another build comes: what was open and the order were about the old one. */
    forget() {
      shown = null;
      kept.opened.clear();
      kept.groups.clear();
      kept.order.length = 0;
    },
  };
}
