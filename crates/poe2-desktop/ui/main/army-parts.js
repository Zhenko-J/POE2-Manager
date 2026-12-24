// Pieces shared by the Army page and the window over the game.

import { el } from "./dom.js";
import { troopPicture } from "./pictures.js";

const OUTLOOKS = {
  very_likely: ["Victory very likely", "positive"],
  likely: ["Victory likely", "army-likely"],
  close: ["Too close to call", "warn-text"],
  unlikely: ["Defeat likely", "negative"],
  very_unlikely: ["Defeat very likely", "negative"],
};
const COLUMNS = 4;
// From top to bottom, as the game shows them: the two front rows face each other.
const ENEMY_ROWS = [[true, "II"], [false, "I"]];
const OWN_ROWS = [[false, "I"], [true, "II"]];

/** The name of a troop, as the book writes it. */
export function troopName(name, className = "army-troop") {
  return el("span", className, name);
}

/** Names each group from one reading to the next: a troop can come several times. */
export function groupIds(groups) {
  const met = new Map();
  return groups.map(({ troop }) => {
    met.set(troop, (met.get(troop) ?? 0) + 1);
    return `${troop} ${met.get(troop)}`;
  });
}

/** The number of a group, "?" while it is not read. */
export function numberBox({ count }) {
  return el("b", count ? "army-number" : "army-number unread", count ? String(count) : "?");
}

/** A portrait with `number` on it; `order`: its place among the enemies to kill first. */
export function face(troop, number, order = 0) {
  // The name shows only when there is no portrait: pictures can be turned off.
  const node = el("div", "army-face", troopPicture(troop), troopName(troop, "army-no-picture"));
  if (number) node.append(number);
  if (order) node.append(el("span", "army-order", String(order)));
  return node;
}

/** The chance to win, in percent and in words; without colour while enemies may be missing. */
export function chance({ advice: { chance: percent, outlook }, partial }) {
  const [words, tone] = OUTLOOKS[outlook];
  const bar = el("span", "army-bar", el("i"));
  bar.firstChild.style.width = `${percent}%`;
  return el("div", `army-chance ${partial ? "muted" : tone}`, el("b", "army-percent", `${percent}%`), el("span", "army-words", words), bar);
}

/** What keeps the battle from starting, or null. */
export function tooWeak({ needed, power }) {
  if (needed <= power) return null;
  // Rounded down: 113.6 of 114 must not read "114 / 114".
  const figures = el("b", "army-figures", `${Math.floor(power)} / ${needed}`);
  figures.dir = "ltr";
  return el("div", "army-weak negative", el("span", "", "Not enough power"), figures);
}

const orderOf = ({ advice }, row) => (advice?.first ?? []).findIndex(([enemy]) => enemy === row) + 1;

/** Whether there are several enemies and none matters more than the others. */
export function isNoneFirst({ advice, enemies, partial }) {
  return !partial && enemies.length > 1 && !advice.first.length;
}

/** The first of the enemies to kill, or null. */
export function firstToKill({ advice, enemies }) {
  return advice?.first.length ? enemies[advice.first[0][0]] : null;
}

/** The player's troops that count but have no place. */
export function reserve({ own, advice }) {
  const placed = new Set(advice.placement.map((one) => one.group));
  return own.filter((one, row) => one.count && !one.away && !placed.has(row));
}

/**
 * The battlefield: the enemy's rows, then the player's troops where the advice puts them.
 * `cell(side, row, group)` answers the nodes of a place, `group` having `order` or `dead`.
 */
export function battlefield(army, cell) {
  const grid = el("div", "army-field");
  const place = (side, back, mark, at) => {
    for (let column = 0; column < COLUMNS; column += 1) {
      const found = at(back, column);
      grid.append(found ? el("div", `army-cell ${side}`, ...cell(side, ...found)) : el("div", `army-cell ${side} free`));
    }
    grid.append(el("span", "army-row", mark));
  };
  const enemyAt = (back, column) => {
    const row = army.enemies.findIndex((one) => one.back === back && one.column === column);
    return row < 0 ? null : [row, { ...army.enemies[row], order: orderOf(army, row) }];
  };
  const ownAt = (back, column) => {
    const seat = army.advice.placement.find(({ place: one }) => one.back === back && one.column === column);
    return seat ? [seat.group, { ...army.own[seat.group], dead: seat.dead }] : null;
  };
  for (const [back, mark] of ENEMY_ROWS) place("enemy", back, mark, enemyAt);
  if (army.advice) {
    grid.append(el("div", "army-line", el("span", "army-side enemy", "Enemy"), el("span", "army-side own", "Best placement")));
    for (const [back, mark] of OWN_ROWS) place("own", back, mark, ownAt);
  }
  return grid;
}
