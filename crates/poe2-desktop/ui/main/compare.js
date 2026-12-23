// "Follow a build" page: what differs between the live character and the target build.
// All text goes through textContent (item text and gem names come from files and the web).

import { button, card, el } from "./dom.js";
import { signed, whole } from "./format.js";
import { rawText } from "./items.js";

const GEAR_LABELS = {
  same: "same",
  different: "different",
  same_name_different_mods: "same name, other mods",
  missing_in_live: "you have none",
  empty_in_target: "only you: keep it",
};

const SKILL_LABELS = {
  matched: "in both",
  target_only: "only the target",
  live_only: "only you",
};

function itemLine(item) {
  if (!item) return el("div", "muted", "—");
  const node = el("div", `cmp-item ${item.rarity}`);
  node.append(el("div", "item-name", ownName(item)), el("div", "item-base", item.base_name));
  return node;
}

/** The name without the base, which has its own line. */
function ownName(item) {
  const base = `, ${item.base_name}`;
  return item.name.endsWith(base) ? item.name.slice(0, -base.length) : item.name;
}

/** The lines of `item`, split in two: the ones `other` has as well, and its own. */
function splitLines(item, other) {
  const left = other ? [...rawText(other).children].map((line) => line.textContent) : [];
  const [own, both] = [[], []];
  for (const line of [...rawText(item).children]) {
    const place = left.indexOf(line.textContent);
    if (place < 0) own.push(line);
    else {
      left.splice(place, 1);
      both.push(line);
    }
  }
  return { own, both };
}

function rawPanel(go) {
  const actions = el("div", "setting-row");
  const title = el("h2", "card-title", "");
  const texts = el("div");
  const node = el("aside", "card detail cmp-detail", title, actions, texts);
  const side = (label, item, other) => {
    const head = el("h3", "stat-group-title", label);
    if (!item) return [head, el("p", "muted", "Nothing there")];
    const { own } = splitLines(item, other);
    return [head, itemLine(item), el("div", "item-raw", ...(own.length ? own : [el("p", "muted", "Nothing the other one does not have.")]))];
  };
  const inBoth = (one, other) => {
    const { both } = one && other ? splitLines(one, other) : { both: [] };
    return both.length ? [el("details", "", el("summary", "muted", `Lines both have: ${both.length}`), el("div", "item-raw", ...both))] : [];
  };
  return {
    node,
    show(diff) {
      actions.replaceChildren(
        ...(diff.status === "same" ? [button("action", "Price it", () => go("market", { slot: diff.slot }))] : []),
        ...(diff.target && diff.status !== "same" ? [button("action primary", "Price the target's item", () => go("market", { text: diff.target.raw }))] : []),
        ...(diff.live && diff.status !== "same" ? [button("action", "Price yours", () => go("market", { slot: diff.slot }))] : []),
      );
      title.textContent = diff.slot;
      const { live, target } = diff;
      if (diff.status === "same") texts.replaceChildren(el("h3", "stat-group-title", "You and the target"), itemLine(live), rawText(live));
      else if (live && target) texts.replaceChildren(...side("Only the target has", target, live), ...side("Only you have", live, target), ...inBoth(live, target));
      else texts.replaceChildren(...side("Target", target, null), ...side("You", live, null));
    },
  };
}

function gearRow(diff, show) {
  const row = el("button", `cmp-row status-${diff.status}`);
  row.type = "button";
  const badge = el("span", `tag tag-${diff.status}`, GEAR_LABELS[diff.status]);
  row.append(el("div", "slot-name", diff.slot), itemLine(diff.live), itemLine(diff.target), badge);
  // On a click, not under the mouse: the way to the buttons of the panel crosses other rows.
  row.addEventListener("click", () => show(diff));
  return row;
}

const toChange = (diff) => diff.status !== "same" && diff.status !== "empty_in_target";

function gearSection(gear, go) {
  const panel = rawPanel(go);
  const different = gear.filter(toChange).length;
  const rows = el("div", "cmp-rows");
  rows.append(el("div", "cmp-row cmp-head", null, el("div", "", "Slot"), el("div", "", "You"), el("div", "", "Target"), el("div", "", "")));
  // What is left to do first; what only the player wears is no reason to take it off.
  const place = (diff) => (toChange(diff) ? 0 : diff.status === "same" ? 1 : 2);
  const order = [...gear].sort((a, b) => place(a) - place(b));
  const drawn = new Map(order.map((diff) => [diff, gearRow(diff, show)]));
  function show(diff) {
    for (const [other, row] of drawn) row.classList.toggle("selected", other === diff);
    panel.show(diff);
  }
  rows.append(...drawn.values());
  if (order.length) show(order[0]);
  const body = el("div", "gear-layout", null, rows, panel.node);
  if (!different) return card("Gear", el("p", "positive", "You already wear everything the build you follow wears."), body);
  return card(`Gear · ${different} to change`, body);
}

function gemText(gem) {
  const quality = gem.quality ? `, quality ${gem.quality}%` : "";
  return `${gem.name} (level ${gem.level}${quality})`;
}

function listLine(label, className, names) {
  return el("div", className, `${label}: ${names.join(", ")}`);
}

function gapText(gap) {
  const parts = [];
  if (gap.live_level !== gap.target_level) parts.push(`level ${gap.live_level} → ${gap.target_level}`);
  if (gap.live_quality !== gap.target_quality) parts.push(`quality ${gap.live_quality}% → ${gap.target_quality}%`);
  return `${gap.name}: ${parts.join(", ")}`;
}

function skillCard(skill) {
  const node = el("section", `card skill cmp-skill status-${skill.status}`);
  const heading = el("h2", "card-title", skill.skill);
  heading.append(" ", el("span", `tag tag-${skill.status}`, SKILL_LABELS[skill.status]));
  node.append(heading);
  if (skill.status === "target_only") {
    node.append(el("div", "muted", "Your character does not run this skill. The target uses:"));
    node.append(el("ul", "gems", null, ...skill.target_gems.map((gem) => el("li", "gem", gemText(gem)))));
  } else if (skill.status === "live_only") {
    node.append(el("div", "muted", "The target does not run this skill. Your character uses:"));
    node.append(el("ul", "gems", null, ...skill.live_gems.map((gem) => el("li", "gem", gemText(gem)))));
  } else {
    if (skill.to_add.length) node.append(listLine("Add", "add", skill.to_add));
    if (skill.to_remove.length) node.append(skill.to_add.length ? listLine("Remove", "remove", skill.to_remove) : listLine("Only you", "muted", skill.to_remove));
    for (const gap of skill.gem_gaps.filter(isBehind)) node.append(el("div", "gap", gapText(gap)));
    const ahead = skill.gem_gaps.filter((gap) => !isBehind(gap));
    if (ahead.length) node.append(el("div", "muted", "Already better than the target:"), ...ahead.map((gap) => el("div", "muted", gapText(gap))));
    if (!isDifferent(skill) && !ahead.length && !skill.to_remove.length) node.append(el("div", "muted", "Identical."));
  }
  return node;
}

/** The target's gem has a higher level or quality. */
const isBehind = (gap) => gap.target_level > gap.live_level || gap.target_quality > gap.live_quality;

/** Whether something of the target is missing: what only the player has is not counted. */
function isDifferent(skill) {
  return skill.status === "target_only" || skill.to_add.length > 0 || skill.gem_gaps.some(isBehind);
}

function skillsSection(skills) {
  const different = skills.filter(isDifferent);
  const others = skills.filter((skill) => !isDifferent(skill));
  const grid = (some) => el("div", "grid skills", null, ...some.map(skillCard));
  if (!skills.length) return card("Skills & supports", el("div", "muted", "No skill groups on either side."));
  return card(
    `Skills & supports · ${different.length} to change`,
    ...(different.length ? [grid(different)] : [el("p", "positive", "You already have every gem of the build you follow.")]),
    ...(others.length ? [el("h3", "stat-group-title cmp-rest", "Nothing to change"), grid(others)] : []),
  );
}

function statsSection(stats) {
  const table = el("table", "stat-table");
  table.append(el("thead", "", null, el("tr", "", null, ...["Stat", "You", "Target", "Change"].map((h) => el("th", h === "Stat" ? "" : "num", h)))));
  const body = el("tbody");
  for (const stat of stats) {
    if (!Math.round(stat.live) && !Math.round(stat.target)) continue; // neither build has any
    const label = el("td", "", stat.label);
    const direction = stat.delta > 0 ? "up" : stat.delta < 0 ? "down" : "";
    body.append(
      el("tr", "", null, label, el("td", "num", whole(stat.live)), el("td", "num", whole(stat.target)), el("td", `num delta ${direction}`, signed(stat.delta))),
    );
  }
  table.append(body);
  return card("What the target has more or less than you", table);
}

/** Builds the page from the `Comparison` the engine computed; `go(page, source)` opens another one. */
export function renderCompare(comparison, go) {
  return el("div", "compare", null, gearSection(comparison.gear, go), skillsSection(comparison.skills), statsSection(comparison.stats));
}
