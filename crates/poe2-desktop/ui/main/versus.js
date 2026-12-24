// The two characters face to face: the player's own and the build they follow, with the numbers
// that decide a fight between them. Values come from PoB2, nothing is computed here.

import { button, el, fold, iconButton, note, tip } from "./dom.js";
import { ago, dateTime, percent, whole } from "./format.js";
import { icon } from "./icons.js";
import { picture } from "./pictures.js";

/** A build in one line: `Deadeye · Level 96 · Lightning Arrow`. */
export function buildName({ character }) {
  return [character.ascendancy ?? character.class_name, `Level ${character.level}`, character.main_skill].filter(Boolean).join(" · ");
}

const STATS = [
  ["Damage", "damage", (sheet) => sheet.combined_dps, "Main skill, computed by PoB2 (minions included)"],
  ["Survival", "survival", (sheet) => sheet.defences.total_ehp, "How much damage you can take before you die"],
  ["Life", "life", (sheet) => sheet.defences.life],
  ["Energy Shield", "es", (sheet) => sheet.defences.energy_shield],
  ["Spirit", "spirit", (sheet) => sheet.defences.spirit],
];
// Useful now and then: behind a click.
const MORE_STATS = [
  ["Strength", "str", (sheet) => sheet.attributes.strength],
  ["Dexterity", "dex", (sheet) => sheet.attributes.dexterity],
  ["Intelligence", "int", (sheet) => sheet.attributes.intelligence],
  ["Mana", "mana", (sheet) => sheet.defences.mana],
  ["Unreserved Spirit", "spirit", (sheet) => sheet.defences.spirit_unreserved],
];
const RESISTANCES = [
  ["Fire", "fire"],
  ["Cold", "cold"],
  ["Lightning", "lightning"],
  ["Chaos", "chaos"],
];

let moreOpen = false;

/** A class name as a CSS class suffix (`Dark Witch` -> `dark-witch`). */
const slug = (name) => name.toLowerCase().replace(/[^a-z0-9]+/g, "-");

/** What is wrong with a character, in one mark; the words under the pointer or the keyboard. */
function trouble(warnings, isMine) {
  if (!warnings.length) return [];
  // Red is for the player's own character: the target is only read.
  const worst = isMine && warnings.some((one) => one.severity === "critical") ? "critical" : "warning";
  const node = button(`trouble ${worst}`, null);
  node.append(icon("warning"), el("span", "", warnings.length === 1 ? "1 warning" : `${warnings.length} warnings`));
  return [tip(node, warnings.map((one) => one.message).join("\n"))];
}

function face(role, sheet, onChange) {
  const { character, build_file: file } = sheet;
  const target = role === "target";
  const head = el(
    "div",
    "face-head",
    icon(target ? "target" : "character"),
    el("span", "", target ? "Target" : "You"),
    ...trouble(sheet.warnings, !target),
    iconButton("edit", target ? "Follow another build" : "Where it comes from", onChange),
  );
  const name = character.ascendancy ?? character.class_name;
  const parts = [head, el("div", `face-class cls-${slug(character.class_name)}`, name), el("div", "", `Level ${character.level}`)];
  if (character.main_skill) parts.push(el("div", "face-skill", picture([character.main_skill], "inline"), el("span", "gem-name active", character.main_skill)));
  else parts.push(el("div", "face-skill gap", "No main skill"));
  if (file && !target) {
    const saved = el("div", "muted small", `Saved ${ago(file.modified_unix * 1000)}`);
    parts.push(note(saved, `${file.name}\n${dateTime(file.modified_unix)}\nChanged your gear since? Save the build again in Path of Building 2.`));
  }
  const notes = sheet.conversion_warnings ?? [];
  if (notes.length) {
    parts.push(fold(`Game .build file: ${notes.length} note${notes.length === 1 ? "" : "s"}`, el("div", "notice-detail", notes.map((line) => `• ${line}`).join("\n"))));
  }
  return el("section", `face ${role}`, ...parts);
}

function bar(value, most, className) {
  const node = el("span", `versus-bar ${className}`);
  const fill = el("span", "versus-fill");
  fill.style.width = `${most > 0 ? Math.max(0, Math.min(100, (value / most) * 100)) : 0}%`;
  node.append(fill);
  return node;
}

/** One stat, the player's on the left and the target's on the right, each with its bar. */
function statRow([label, name, read, why], sheet, target) {
  const [mine, theirs] = [read(sheet), target ? read(target) : 0];
  if (name !== "damage" && !Math.round(mine) && !Math.round(theirs)) return [];
  const title = el("span", `versus-label c-${name}`, label);
  if (why) title.title = why;
  if (!target) return [el("span", "versus-value", whole(mine)), title];
  const most = Math.max(mine, theirs);
  return [
    el("span", "versus-value", whole(mine)),
    bar(mine, most, `mine fill-${name}`),
    title,
    bar(theirs, most, `fill-${name}`),
    el("span", "versus-value theirs", whole(theirs)),
  ];
}

/** The four resistances; the ones lower than the target's stand out. */
function resistances({ resistances: all }, className, target) {
  return el(
    "span",
    `versus-resistances ${className}`,
    ...RESISTANCES.map(([label, name]) => {
      const isLow = target && target.resistances[name] - all[name] >= 1;
      const node = el("span", `c-${name}${isLow ? " low" : ""}`, icon(name), el("span", "sr-only", label), percent(all[name]));
      node.title = isLow ? `${label}\nlower than the target` : label;
      return node;
    }),
  );
}

function numbers(sheet, target) {
  const grid = (...parts) => el("div", target ? "versus-numbers" : "versus-numbers alone", ...parts);
  const rows = (stats) => stats.flatMap((stat) => statRow(stat, sheet, target));
  const rest = fold("More numbers", grid(...rows(MORE_STATS)));
  // Drawn again at each save: open stays open.
  rest.open = moreOpen;
  rest.addEventListener("toggle", () => { moreOpen = rest.open; });
  return [
    grid(...rows(STATS), resistances(sheet, "mine", target), el("span", "versus-label muted", "Resistances"), ...(target ? [resistances(target, "")] : [])),
    rest,
  ];
}

/** The place of a character that is not there yet. `problem`: why it could not be read. */
function invitation(role, name, text, problem, label, onClick) {
  return el("section", `face ${role} missing`, icon(name), el("p", problem ? "negative small" : "", problem ?? text), button("action primary", label, onClick));
}

/**
 * The panel. `sheet`, `target`: null when there is none yet, and then `targetError` can say why.
 * `does`: `{ openSource(), openTarget(), compare() }`.
 */
export function renderVersus({ sheet, target, targetError }, does) {
  const you = sheet
    ? face("you", sheet, does.openSource)
    : invitation("you", "character", "Your character, from Path of Building 2 or the game", null, "Load my character", does.openSource);
  const other = target
    ? face("target", target, does.openTarget)
    : invitation("target", "target", "A build from pobb.in, poe.ninja or Path of Building 2", targetError, "Choose a target", does.openTarget);
  const middle = el("div", "versus-middle", ...(sheet ? numbers(sheet, target) : [el("div", "versus-vs muted", "VS")]));
  if (sheet && target) middle.append(button("action", "See the differences", does.compare));
  return el("section", sheet ? "panel versus" : "panel versus waiting", you, middle, other);
}
