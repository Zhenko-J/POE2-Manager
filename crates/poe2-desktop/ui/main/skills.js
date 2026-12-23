// Skills tab, PoB2 style: the socket groups on the left, the gems of the selected group
// on the right. The selection survives re-renders (a sheet refresh) while it still exists.

import { button, el } from "./dom.js";
import { picture } from "./pictures.js";

let selected = null; // index into skill_groups; null = the main group
let selectedView = null; // the view ("live" or "target") `selected` belongs to

function groupTitle(group) {
  const [first] = group.gems;
  return group.label || (first ? first.name : "Empty group");
}

function groupRow(group, index, isSelected, onSelect) {
  const supports = group.gems.filter((gem) => gem.is_support).length;
  const classes = ["group-row"];
  if (isSelected) classes.push("selected");
  if (!group.enabled || !group.active_in_current_set) classes.push("disabled");
  const row = button(classes.join(" "), null, onSelect);
  const name = el("span", "group-name", groupTitle(group));
  if (group.is_main) name.append(" ", el("span", "badge main-badge", "main"));
  const meta = [group.slot, `${group.gems.length - supports} skill${group.gems.length - supports === 1 ? "" : "s"}`, supports ? `${supports} support${supports === 1 ? "" : "s"}` : null];
  if (!group.active_in_current_set) meta.push("inactive weapon set");
  row.append(name, el("span", "group-meta", meta.filter(Boolean).join(" · ")));
  return row;
}

function gemRow(gem) {
  const row = el("tr", `gem-row${gem.enabled ? "" : " disabled"}`);
  row.append(
    el("td", `gem-name ${gem.is_support ? "support" : "active"}`, null, picture([gem.name], "inline"), gem.name),
    el("td", "num", `${gem.level}`),
    el("td", "num", gem.quality ? `${gem.quality}%` : ""),
    el("td", "muted", gem.is_support ? "Support" : "Skill"),
  );
  return row;
}

function gemTable(group) {
  const head = el("tr", "", null, ...["Gem", "Level", "Quality", "Type"].map((text, i) => el("th", i === 1 || i === 2 ? "num" : "", text)));
  const table = el("table", "stat-table gem-table");
  table.append(el("thead", "", null, head), el("tbody", "", null, ...group.gems.map(gemRow)));
  return table;
}

/** Builds the Skills tab for `sheet`, the sheet of `view` ("live" or "target"). */
export function renderSkills(sheet, view) {
  // Another character has other groups: start again on its main one.
  if (view !== selectedView) {
    selected = null;
    selectedView = view;
  }
  const groups = sheet.skill_groups;
  if (groups.length === 0) return el("div", "empty", "No skill groups in this build.");
  const mainIndex = Math.max(0, groups.findIndex((group) => group.is_main));
  const chosen = selected !== null && selected < groups.length ? selected : mainIndex;
  const list = el("div", "group-list");
  const detail = el("section", "panel group-detail");
  const draw = (index) => {
    selected = index;
    list.replaceChildren(...groups.map((group, i) => groupRow(group, i, i === index, () => draw(i))));
    const group = groups[index];
    const meta = [group.slot, group.enabled ? null : "disabled"].filter(Boolean).join(" · ");
    detail.replaceChildren(el("h2", "panel-title", groupTitle(group)), el("div", "muted small", meta), gemTable(group));
  };
  draw(chosen);
  return el("div", "split skills-tab", null, el("section", "panel list-panel", null, el("h2", "panel-title", "Socket groups"), list), detail);
}
