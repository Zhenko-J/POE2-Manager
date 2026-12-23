// Pieces shared by the Army page and the window over the game.

import { el } from "./dom.js";

export const OUTLOOKS = {
  very_likely: "Victory very likely",
  likely: "Victory likely",
  close: "Too close to call",
  unlikely: "Defeat likely",
  very_unlikely: "Defeat very likely",
};
const GOOD = { very_likely: "positive", likely: "positive", close: "warn-text", unlikely: "negative", very_unlikely: "negative" };
const ROWS = [
  [true, "Back row (II)"],
  [false, "Front row (I)"],
];
const COLUMNS = 4;

/** The chance, in words and rounded. */
export function outlook(advice) {
  return el("div", "army-outlook", el("b", GOOD[advice.outlook], OUTLOOKS[advice.outlook]), el("span", "muted", `about ${advice.chance}%`));
}

/** The battlefield: `at(back, column)` gives what stands there, or null. */
export function field(at, more = () => null, name = "Your placement") {
  const grid = el("div", "army-field");
  grid.setAttribute("role", "group");
  grid.setAttribute("aria-label", name);
  for (const [back, label] of ROWS) {
    grid.append(el("span", "army-row-name muted small", label));
    for (let column = 0; column < COLUMNS; column += 1) {
      const one = at(back, column);
      const cell = el("div", one ? "army-cell" : "army-cell free");
      if (one) cell.append(el("b", "", String(one.count)), el("span", "army-troop", one.troop), ...[more(one)].filter(Boolean));
      grid.append(cell);
    }
  }
  return grid;
}

/** Where the advice puts each of `own`. */
export function placement(answer, more) {
  const at = (back, column) => {
    const seat = answer.advice.placement.find((one) => one.place.back === back && one.place.column === column);
    return seat ? { ...answer.own[seat.group], dead: seat.dead } : null;
  };
  return field(at, more);
}

/** The enemies worth killing first, by name. */
export function killFirst(answer) {
  const names = [...new Set(answer.advice.first.map(([row]) => answer.enemies[row].troop))];
  if (!names.length) return null;
  const line = el("p", "army-first", el("span", "muted", "Kill first:"));
  names.forEach((name, place) => line.append(place ? ", " : " ", el("b", "", name)));
  return line;
}

/** What keeps the battle from starting, or null. */
export function tooWeak({ needed, power }) {
  return needed > power ? el("p", "negative", `This battle asks for a power of ${needed}: you have ${Math.round(power)}.`) : null;
}
