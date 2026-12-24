// Army page: what was read in the game, the battle and the player's troops (ADR-0016). Nothing to
// choose here: the army mode fills it in, the player only corrects a number, a rank, or removes.

import { battlefield, chance, face, groupIds, isNoneFirst, numberBox, reserve, tooWeak, troopName } from "./army-parts.js";
import { button, el, swap } from "./dom.js";

const WHAT_FOR = "Your chance to win the battles of the Conquerors, whom to kill first, and where to place your troops.";
const RANKS = ["regular", "veteran", "elite"];
const RANK_NAMES = { regular: "Regular", veteran: "Veteran", elite: "Elite" };
const MOST_DIGITS = 5;
const SURE_MS = 5000;

/** Creates the page. `invoke` calls a Tauri command; `openKeys()` shows where keys are chosen. */
export function createArmy(invoke, openKeys) {
  const root = el("div", "army-tab");
  let ranked = null; // names of the troops that have ranks
  let army = null;
  let key = null;
  let problem = "";
  let sure = 0; // the time left to confirm that all the troops go
  let editing = null; // the number being typed: `{ side, id, input }`

  // -------------------------------------------------------------------------- commands

  let queue = Promise.resolve();
  let waiting = 0;

  /** Asks one thing at a time: the last answer is the newest. */
  function run(work) {
    waiting += 1;
    queue = queue.then(async () => {
      let fresh = null;
      try {
        fresh = await work();
      } catch (error) {
        problem = String(error).slice(0, 300);
        // The page may be behind the game.
        fresh = await invoke("get_army").catch(() => null);
      }
      waiting -= 1;
      if (waiting) return; // a newer answer is coming
      army = fresh ?? army;
      draw();
    });
  }

  function load() {
    problem = "";
    run(async () => {
      ranked ??= new Set((await invoke("get_army_book")).troops.filter((one) => one.ranks).map((one) => one.name));
      key = (await invoke("get_keys")).find((one) => one.action === "army")?.label ?? null;
      return invoke("get_army");
    });
  }

  const groups = (side) => (side === "own" ? army.own : army.enemies);
  /** Where a group is now: the game may have been read since its button was drawn. */
  const rowOf = (side, id) => groupIds(groups(side)).indexOf(id);

  /** Changes a group; the page shows it at once. */
  function change(side, id, wanted) {
    const row = rowOf(side, id);
    if (row < 0) return;
    const group = Object.assign(groups(side)[row], wanted);
    problem = "";
    run(() => invoke("set_troop", { side, row, troop: group.troop, count: group.count, rank: group.rank ?? "regular" }));
    draw();
  }

  function remove(side, id) {
    const row = rowOf(side, id);
    if (row < 0) return;
    // Out of the page's list at once: the next command speaks of the rows that will be left.
    const [{ troop }] = groups(side).splice(row, 1);
    army.advice = null;
    problem = "";
    run(() => invoke("remove_troop", { side, row, troop }));
  }

  /** The first click asks, the second one does it: the troops would have to be read again. */
  function removeAll() {
    clearTimeout(sure);
    if (sure) {
      sure = 0;
      army.own = [];
      army.advice = null;
      problem = "";
      run(() => invoke("remove_troops"));
    } else {
      sure = setTimeout(() => { sure = 0; draw(); }, SURE_MS);
    }
    draw();
  }

  // -------------------------------------------------------------------------- numbers

  /** Ends the typing; `keep`: the number is saved. The same number, confirmed, brings back a troop that was away. */
  function finish(keep, confirmed = false) {
    const { side, id, input } = editing;
    editing = null;
    const count = Number(input.value);
    const group = groups(side)[rowOf(side, id)];
    if (keep && group && count && (count !== group.count || (confirmed && group.away))) change(side, id, { count });
    else draw();
  }

  function edit(side, id, count) {
    const input = el("input", "army-number army-typing");
    input.type = "text";
    input.inputMode = "numeric";
    input.maxLength = MOST_DIGITS;
    input.value = count ? String(count) : "";
    input.dataset.focus = `number ${side} ${id}`;
    input.setAttribute("aria-label", "How many");
    input.addEventListener("input", () => { input.value = input.value.replace(/\D/g, ""); });
    input.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== "Escape") return;
      event.preventDefault(); // or Enter would press the button that comes back
      finish(event.key === "Enter", true);
    });
    // Drawing the page again takes the field out for a moment: the player has not left it.
    input.addEventListener("blur", () => !drawing && editing?.input === input && finish(true));
    editing = { side, id, input, fresh: true };
    draw();
  }

  /** The number of a group: a click makes it a field. */
  function number(side, row, id) {
    if (editing?.side === side && editing.id === id) return editing.input;
    const { count, troop } = groups(side)[row];
    const node = button(count ? "army-number" : "army-number unread", count ? String(count) : "?", () => edit(side, id, count));
    node.dataset.focus = `number ${side} ${id}`;
    node.title = "Correct the number";
    node.setAttribute("aria-label", `How many: ${troop}: ${count || "?"}`);
    return node;
  }

  function removeButton(side, row, id) {
    const node = button("army-remove", "×", () => remove(side, id));
    node.dataset.focus = `remove ${side} ${id}`;
    node.setAttribute("aria-label", `Remove: ${groups(side)[row].troop}`);
    return node;
  }

  // -------------------------------------------------------------------------- parts

  const keyButton = () => button("action primary", "Choose the key", openKeys);

  /** How to have the troops read. */
  function steps() {
    const start = key ? el("span", "", el("kbd", "", key), " ", el("span", "", "Press this key in the game")) : keyButton();
    const texts = [start, el("span", "", "Move the mouse over your troops"), el("span", "", "Then over the enemy's troops")];
    const list = el("ol", "army-steps", ...texts.map((text, place) =>
      el("li", "", el("span", "army-step", String(place + 1)), text)));
    return el("section", "panel army-how", el("p", "army-what", WHAT_FOR), list);
  }

  /** The key, and which side is still to be read. */
  function keyLine() {
    if (!key) return el("div", "tip", el("span", "", "Choose the key that starts the reading in the game."), " ", keyButton());
    let what = "In the game, this key starts and stops the reading of the troops.";
    if (!army.enemies.length) what = "In the game, press this key, then move the mouse over the enemy's troops.";
    else if (army.own.every((one) => one.away)) what = "In the game, press this key, then move the mouse over your troops.";
    return el("div", "tip", el("kbd", "", key), " ", el("span", "", what));
  }

  function losses({ dead }) {
    const lost = Math.round(dead);
    return el("span", lost ? "army-lost negative" : "army-lost muted", lost ? `about ${lost} lost` : "no loss");
  }

  function battlePanel() {
    const ids = groupIds(army.enemies);
    const title = el("h2", "panel-title", army.battle ?? "Last battle");
    const field = battlefield(army, (side, row, group) =>
      side === "enemy"
        ? [face(group.troop, number(side, row, ids[row]), group.order), troopName(group.troop), removeButton(side, row, ids[row])]
        : [face(group.troop, numberBox(group)), troopName(group.troop), losses(group)]);
    return el("section", "panel", title, el("div", "army-battle", field, el("div", "army-advice", ...advice())));
  }

  function advice() {
    if (army.enemies.some((one) => !one.count)) return [el("p", "warn-text", "The number of an enemy is missing: click on its “?” to write it, or move the mouse over it again in the game.")];
    if (!army.advice) return [];
    const { first, chance: now } = army.advice;
    const parts = [tooWeak(army), chance(army)];
    if (army.partial) parts.unshift(el("p", "warn-text", "Move the mouse over the other enemies too."));
    if (isNoneFirst(army)) parts.push(el("p", "muted", "No enemy to kill first."));
    if (first.length) {
      const list = el("ol", "army-kills", ...first.map(([row, better], place) => {
        const gain = el("span", "army-gain", `${now}% → ${better}%`);
        gain.dir = "ltr";
        gain.title = "Your chance to win if it dies early";
        return el("li", "", el("span", "army-order", String(place + 1)), troopName(army.enemies[row].troop), gain);
      }));
      parts.push(el("h3", "stat-group-title", "Kill first:"), list);
    }
    const left = reserve(army).map((one) => {
      const node = face(one.troop, numberBox(one));
      node.title = one.troop;
      return node;
    });
    if (left.length) parts.push(el("h3", "stat-group-title", "In reserve:"), el("div", "army-reserve", ...left));
    if (army.siege) parts.push(el("p", "muted", "A siege weapon takes one of your eight places: protect it."));
    parts.push(el("p", "muted small", "An estimate, without your own fighting: you can turn a close battle."));
    return parts.filter(Boolean);
  }

  function rankButton({ rank }, id) {
    const level = RANKS.indexOf(rank);
    const node = button(`army-rank ${rank}`, undefined, () => change("own", id, { rank: RANKS[(level + 1) % RANKS.length] }));
    const pips = el("span", "army-pips", ...RANKS.map((_, place) => el("i", place <= level ? "on" : "")));
    node.append(pips, el("span", "", RANK_NAMES[rank]));
    node.dataset.focus = `rank own ${id}`;
    node.title = "Change the rank";
    return node;
  }

  function troopsPanel() {
    const ids = groupIds(army.own);
    const cards = army.own.map(({ troop }, row) => {
      const line = el("div", "army-edit", number("own", row, ids[row]));
      if (ranked.has(troop)) line.append(rankButton(army.own[row], ids[row]));
      return el("div", "army-card", face(troop), el("div", "army-about", troopName(troop), line), removeButton("own", row, ids[row]));
    });
    const of = (away) => cards.filter((_, row) => Boolean(army.own[row].away) === away);
    const all = button(sure ? "army-all sure" : "army-all", sure ? "Remove all your troops?" : "Remove all", removeAll);
    all.dataset.focus = "remove all";
    const title = el("h2", "panel-title army-title", el("span", "", "Your troops"), el("span", "muted small", `Power ${Math.floor(army.power)}`), all);
    const panel = el("section", "panel", title, el("div", "army-cards", ...of(false)));
    const away = of(true);
    if (away.length) panel.append(el("h3", "stat-group-title army-away-title", "Not seen in the last battle: not counted"), el("div", "army-cards away", ...away));
    return panel;
  }

  // -------------------------------------------------------------------------- drawing

  let drawing = false;
  let pressed = false; // a click lands on nothing when its button is drawn again before its end
  let late = false;
  root.addEventListener("pointerdown", () => { pressed = true; });
  root.addEventListener("click", () => { pressed = false; }, true); // before the button acts
  for (const end of ["pointerup", "pointercancel"]) {
    window.addEventListener(end, () => setTimeout(() => {
      pressed = false;
      if (late) draw();
    }));
  }

  function content() {
    if (!ranked || !army) return [el("div", problem ? "empty error-card" : "empty", problem || "Loading…")];
    const parts = [army.own.length || army.enemies.length ? keyLine() : steps()];
    if (problem) {
      const node = el("p", "notice warn", problem);
      node.setAttribute("role", "alert");
      parts.unshift(node);
    }
    if (army.enemies.length) parts.push(battlePanel());
    if (army.own.length) parts.push(troopsPanel());
    return parts;
  }

  function draw() {
    late = pressed;
    if (late) return;
    const used = root.contains(document.activeElement) ? document.activeElement : null;
    const crosses = () => [...root.querySelectorAll(".army-remove")];
    const place = crosses().indexOf(used);
    const typing = editing && (editing.fresh || used === editing.input) ? editing.input : null;
    const [from, to] = editing?.fresh ? [0, MOST_DIGITS] : [typing?.selectionStart, typing?.selectionEnd];
    drawing = true;
    swap(root, ...content());
    drawing = false;
    if (editing && !root.contains(editing.input)) editing = null; // its troop is gone
    if (editing) editing.fresh = false;
    if (typing && editing) {
      typing.focus({ preventScroll: true });
      typing.setSelectionRange(from, to);
    } else if (used?.dataset.focus) {
      // After a removal: the troop that took its place.
      const next = root.querySelector(`[data-focus="${CSS.escape(used.dataset.focus)}"]`) ?? crosses()[place];
      next?.focus({ preventScroll: true });
    }
  }

  return {
    show() {
      load();
      return root;
    },
    /** The game was read, or a key changed. */
    changed() {
      if (root.isConnected) load();
    },
  };
}
