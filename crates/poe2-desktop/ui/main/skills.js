// Skills page: the skills on the left, the gems of the selected one on the right. With the other
// character at hand, both lists say what the target has more (+) and what only the player has (−).

import { button, el, empty } from "./dom.js";
import { icon } from "./icons.js";
import { picture } from "./pictures.js";

let selected = null; // name of the skill shown, kept across re-renders and from one character to the other

/** The gem that names a group: its first skill in use, as in the comparison of the app (compare.rs). */
function mainGem({ gems }) {
  const used = gems.filter((gem) => gem.enabled);
  return used.find((gem) => !gem.is_support) ?? used[0] ?? gems[0];
}

/** The groups of `sheet` by the name of their skill; the second of a name is "Fireball 2". */
function byName(sheet) {
  const found = new Map();
  for (const group of sheet?.skill_groups ?? []) {
    // A group that is off is not compared with one that is on.
    const name = `${group.enabled ? "" : "off "}${mainGem(group)?.name ?? ""}`;
    let key = name;
    for (let count = 2; found.has(key); count++) key = `${name} ${count}`;
    found.set(key, group);
  }
  return found;
}

/** The gems of both groups, those of the first one in their order: `{ mine, theirs }`. */
function gemPairs({ mine, theirs }, view) {
  const [first, second] = view === "live" ? [mine, theirs] : [theirs, mine];
  const left = [...(second?.gems ?? [])];
  const pairs = (first?.gems ?? []).map((gem) => {
    const place = left.findIndex((one) => one.name === gem.name);
    return [gem, place < 0 ? null : left.splice(place, 1)[0]];
  });
  for (const gem of left) pairs.push([null, gem]);
  return pairs.map(([one, other]) => (view === "live" ? { mine: one, theirs: other } : { mine: other, theirs: one }));
}

const isBehind = ({ mine, theirs }) => Boolean(mine && theirs) && (theirs.level > mine.level || theirs.quality > mine.quality);

/** What the player still has to do for a skill: what only they have is no reason to remove it. */
function markOf(skill, view) {
  if (!skill.mine) return "+";
  if (!skill.theirs) return null;
  return gemPairs(skill, view).some((pair) => !pair.mine || isBehind(pair)) ? "≠" : null;
}

/** The picture of a gem, or the icon of a skill when it has none. */
const gemPicture = (gem) => el("span", "gem-picture", picture([gem?.name], ""), icon("skill"));

const SIGNS = { "+": "only the target", "−": "only you", "≠": "different" };

/** A sign for the eyes, with its words read aloud and under the pointer. */
function sign(mark) {
  const node = el("span", `skill-mark ${{ "+": "up", "−": "down", "≠": "" }[mark]}`, mark, el("span", "sr-only", SIGNS[mark]));
  node.title = SIGNS[mark];
  return node;
}

function skillRow(skill, group, mark) {
  const { is_main: isMain, label, slot, enabled, active_in_current_set: active } = group;
  const gem = mainGem(group);
  const row = button(`skill-row${enabled && active ? "" : " off"}${mark === "+" ? " missing" : ""}`, null);
  const notes = [slot, enabled ? null : "disabled", active ? null : "inactive weapon set"].filter(Boolean);
  const name = el("span", "skill-title", el("span", "group-name", label || gem?.name || "Empty group"));
  if (isMain) name.append(el("span", "badge main-badge", "main"));
  if (notes.length) name.append(el("span", "muted small", notes.join(" · ")));
  row.append(gemPicture(gem), name, el("span", "skill-state", ...(mark ? [sign(mark)] : [])));
  return row;
}

/** A number of a gem, and the target's when it is higher. */
function numberCell(mine, theirs, view, unit = "") {
  const cell = el("td", "num");
  const own = view === "live" ? (mine ?? theirs) : (theirs ?? mine);
  if (mine === undefined || theirs === undefined || theirs <= mine) {
    if (own) cell.textContent = `${own}${unit}`;
    return cell;
  }
  const both = el("span", "gem-gap", `${mine} → `, el("b", "delta up", `${theirs}${unit}`));
  both.dir = "ltr";
  cell.append(both);
  return cell;
}

function gemRow(pair, view, withQuality, compared) {
  const { mine, theirs } = pair;
  const gem = (view === "live" ? mine : theirs) ?? mine ?? theirs;
  const mark = compared && !mine ? "+" : compared && !theirs ? "−" : null;
  const missing = view === "live" ? !mine : !theirs;
  // A support has a rank in its name and no level: "1" on each of them says nothing.
  const level = (one) => (one && !(one.is_support && one.level <= 1) ? one.level : undefined);
  const kind = gem.is_support ? "support" : "active";
  const name = el("div", `gem-cell ${kind}`, gemPicture(gem), el("span", `gem-name ${kind}`, gem.name));
  if (!gem.enabled) name.append(el("span", "muted small", "disabled"));
  return el(
    "tr",
    `${gem.enabled ? "" : "off"}${compared && missing ? " missing" : ""}`.trim(),
    el("td", "", name),
    numberCell(level(mine), level(theirs), view),
    ...(withQuality ? [numberCell(mine?.quality, theirs?.quality, view, "%")] : []),
    ...(compared ? [el("td", "gem-mark", ...(mark ? [sign(mark)] : []))] : []),
  );
}

function gemTable(skill, view, compared) {
  const pairs = gemPairs(skill, view);
  const withQuality = pairs.some(({ mine, theirs }) => mine?.quality || theirs?.quality);
  const head = el("tr", "", el("th", "", el("span", "sr-only", "Gem")), el("th", "num", "Level"), ...(withQuality ? [el("th", "num", "Quality")] : []), ...(compared ? [el("th", "gem-mark")] : []));
  return el("table", "stat-table gem-table", el("thead", "", head), el("tbody", "", ...pairs.map((pair) => gemRow(pair, view, withQuality, compared))));
}

/**
 * Builds the page for `sheet`, the sheet of `view` ("live" or "target"). `other`: the sheet of the
 * other character, when there is one.
 */
export function renderSkills(sheet, view, other = null) {
  const [shown, facing] = [byName(sheet), byName(other)];
  if (!shown.size && !facing.size) return empty("skill", "No skills in this build");
  // Then what only the other one has.
  const names = [...shown.keys(), ...[...facing.keys()].filter((name) => !shown.has(name))];
  const skills = new Map(
    names.map((name) => {
      const [one, two] = [shown.get(name) ?? null, facing.get(name) ?? null];
      return [name, view === "live" ? { mine: one, theirs: two } : { mine: two, theirs: one }];
    }),
  );
  if (!skills.has(selected)) selected = names.find((name) => shown.get(name)?.is_main) ?? names[0];

  const detail = el("section", "panel skill-detail");
  const rows = new Map(names.map((name) => [name, skillRow(skills.get(name), shown.get(name) ?? facing.get(name), other && markOf(skills.get(name), view))]));
  const pick = (name) => {
    selected = name;
    for (const [one, row] of rows) {
      row.classList.toggle("selected", one === name);
      row.setAttribute("aria-pressed", String(one === name));
    }
    const skill = skills.get(name);
    const isSame = skill.mine && skill.theirs && gemPairs(skill, view).every((pair) => pair.mine && pair.theirs && !isBehind(pair));
    detail.replaceChildren(...(isSame ? [el("p", "skill-same muted small", icon("check"), el("span", "", "Same as the target"))] : []), gemTable(skill, view, Boolean(other)));
  };
  for (const [name, row] of rows) row.addEventListener("click", () => pick(name));
  pick(selected);
  const legend = ["≠", "+"].filter((mark) => [...rows.values()].some((row) => row.querySelector(".skill-mark")?.firstChild.data === mark));
  const key = el("div", "skill-legend muted small", ...legend.flatMap((mark) => [sign(mark), el("span", "", SIGNS[mark])]));
  key.setAttribute("aria-hidden", "true"); // each sign says it already
  return el("div", "skills-tab", el("section", "panel skill-list", ...rows.values(), ...(legend.length ? [key] : [])), detail);
}
