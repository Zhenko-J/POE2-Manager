// Pieces shared by the Guide tab and the panel over the game.

import { el } from "./dom.js";

/** What a bonus gives: points, or one effect to choose among several. */
function gives(bonus) {
  if (bonus.points) return el("span", "guide-gives", `${bonus.points} weapon set passive points`);
  const node = el("span", "guide-gives");
  bonus.effects.forEach((effect, place) => {
    if (place) node.append(" ", el("span", "muted", "or"), " ");
    node.append(el("span", "", effect));
  });
  return node;
}

/** A bonus with its box; `onTick(bonus, taken)`. `withArea`: also say where it is. */
export function bonusRow(bonus, onTick, withArea = false) {
  const box = el("input");
  box.type = "checkbox";
  box.checked = bonus.taken;
  box.addEventListener("change", () => onTick(bonus, box.checked));
  const from = el("span", "small", el("span", "", bonus.who));
  if (withArea) from.append(el("span", "muted", " · "), el("span", "muted", bonus.area));
  if (bonus.in_town) from.append(el("span", "muted", " · "), el("span", "muted", "reward in town"));
  return el("label", bonus.taken ? "guide-bonus taken" : "guide-bonus", box, el("span", "", gives(bonus), from));
}

/** An area to go to, on one line. */
export function stopLine(area) {
  const line = el("div", "guide-stop", el("span", "", area.name));
  const notes = [];
  if (area.optional) notes.push("optional");
  const open = area.bonuses.filter((bonus) => !bonus.taken).length;
  if (open) notes.push(`permanent bonuses: ${open}`);
  for (const note of notes) line.append(el("span", "muted small", " · "), el("span", "muted small", note));
  return line;
}
