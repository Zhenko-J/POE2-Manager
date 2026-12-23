// Army page: the player's troops, the battle to come, and what the app estimates of it
// (ADR-0016). A key pressed in the game fills it in from the screen.

import { field, killFirst, outlook, placement, tooWeak } from "./army-parts.js";
import { button, el } from "./dom.js";
import { troopPicture } from "./pictures.js";

const RANKS = [
  ["regular", "Regular"],
  ["veteran", "Veteran"],
  ["elite", "Elite"],
];
const OTHER = "other";
const WHAT_FOR = "For the battles of the Conquerors, where you send an army you have hired: your chance to win, the enemies to kill first, and where to place each troop.";
const SAVE_AFTER_MS = 250;

const option = (value, label, chosen = false) => {
  const node = el("option", "", label);
  node.value = value;
  node.selected = chosen;
  return node;
};

/** Creates the page. `invoke` calls a Tauri command; `openKeys()` shows where keys are chosen. */
export function createArmy(invoke, openKeys) {
  const root = el("div", "army-tab");
  let book = null;
  let answer = null;
  let key = null;
  let problem = "";
  let latest = 0;
  let timer = null;

  const troop = (name) => book.troops.find((one) => one.name === name);
  const failure = (error) => String(error).slice(0, 300);

  async function run(command, args) {
    const current = ++latest;
    try {
      const fresh = await invoke(command, args);
      if (current !== latest) return;
      answer = fresh;
      problem = "";
    } catch (error) {
      if (current !== latest) return;
      problem = failure(error);
    }
    draw();
  }

  /** Keeps what the page shows; `later`: while a number is being typed. */
  function save(later = false) {
    clearTimeout(timer);
    latest += 1; // an answer on its way is about the old army
    const { own, battle, enemies } = answer;
    timer = setTimeout(() => run("set_army", { army: { own, battle, enemies } }), later ? SAVE_AFTER_MS : 0);
  }

  /** A list of the troops: those of the campaign first. */
  function troopPicker(label, onPick) {
    const node = el("select", "action");
    node.setAttribute("aria-label", label);
    const groups = [
      ["Troops you can hire in the campaign", book.troops.filter((one) => one.hired)],
      ["Other troops", book.troops.filter((one) => !one.hired)],
    ];
    node.append(option("", label, true));
    for (const [title, troops] of groups) {
      const group = el("optgroup", "");
      group.label = title;
      group.append(...troops.map((one) => option(one.name, one.name)));
      node.append(group);
    }
    node.addEventListener("change", () => node.value && onPick(node.value));
    return node;
  }

  function countInput(one, focusKey) {
    const node = el("input", "text-input army-count");
    node.type = "number";
    node.min = "0";
    node.max = "99999";
    node.value = String(one.count);
    node.dataset.focus = focusKey;
    node.setAttribute("aria-label", "How many");
    node.addEventListener("input", () => {
      one.count = Math.max(0, Math.min(99999, Math.trunc(Number(node.value)) || 0));
      save(true);
    });
    return node;
  }

  function traitsOf(name) {
    const { traits, power } = troop(name);
    const line = el("span", "muted small army-traits", el("span", "", `Power ${power}`));
    for (const id of traits) {
      const trait = book.traits.find((one) => one.id === id);
      const node = el("span", "", trait.name);
      node.title = trait.text;
      line.append(" · ", node);
    }
    return line;
  }

  function ownPanel() {
    const rows = answer.own.map((one, place) => {
      const rank = el("select", "action");
      rank.setAttribute("aria-label", "Rank");
      rank.append(...RANKS.map(([value, label]) => option(value, label, value === one.rank)));
      rank.disabled = !troop(one.troop).ranks && one.rank === "regular";
      rank.addEventListener("change", () => {
        one.rank = rank.value;
        save();
      });
      const remove = button("action small-action", "Remove", () => {
        answer.own.splice(place, 1);
        save();
      });
      return el("div", "army-own", troopPicture(one.troop), el("div", "army-name", el("b", "", one.troop), traitsOf(one.troop)), countInput(one, `own-${place}`), rank, remove);
    });
    const panel = el("section", "panel", el("h2", "panel-title", "Your troops"));
    if (!rows.length) panel.append(el("p", "muted", "No troops yet. Add them here, or read them in the game."));
    panel.append(...rows, troopPicker("Add a troop…", (name) => {
      answer.own.push({ troop: name, rank: "regular", count: 10 });
      save();
    }));
    return panel;
  }

  function battlePicker() {
    const node = el("select", "action");
    node.setAttribute("aria-label", "Battle");
    node.append(option(OTHER, "Another battle, enemy by enemy", !answer.battle));
    for (const act of [...new Set(book.battles.map((one) => one.act))]) {
      const group = el("optgroup", "");
      group.label = `Act ${act}`;
      group.append(...book.battles.filter((one) => one.act === act).map((one) => option(one.name, one.name, one.name === answer.battle)));
      node.append(group);
    }
    node.addEventListener("change", () => {
      answer.battle = node.value === OTHER ? null : node.value;
      save();
    });
    return node;
  }

  function enemyPanel() {
    const panel = el("section", "panel", el("h2", "panel-title", "The battle"), battlePicker());
    if (answer.battle) {
      if (answer.needed) panel.append(el("p", "muted", `Power needed to start: ${answer.needed}`));
      if (answer.siege) panel.append(el("p", "muted", "A siege weapon takes one of your eight places: protect it."));
    }
    const at = (back, column) => answer.enemies.find((one) => one.back === back && one.column === column);
    if (answer.enemies.length) panel.append(field(at, undefined, "Placement of the enemy"));
    if (answer.battle) return panel;
    answer.enemies.forEach((one, place) => {
      panel.append(el("div", "army-own", troopPicture(one.troop), el("div", "army-name", el("b", "", one.troop), traitsOf(one.troop)), countInput(one, `enemy-${place}`), button("action small-action", "Remove", () => {
        answer.enemies.splice(place, 1);
        save();
      })));
    });
    if (answer.enemies.length < 8) {
      panel.append(troopPicker("Add an enemy…", (name) => {
        const back = !troop(name).tags.includes("Melee");
        const free = [back, !back].flatMap((row) => [0, 1, 2, 3].map((column) => ({ back: row, column }))).find((place) => !at(place.back, place.column));
        answer.enemies.push({ troop: name, count: 10, ...free });
        save();
      }));
    }
    return panel;
  }

  function resultPanel() {
    const panel = el("section", "panel army-result", el("h2", "panel-title", "What to expect"));
    if (problem) panel.append(el("p", "negative", problem));
    const { advice } = answer;
    if (answer.enemies.some((one) => !one.count)) {
      panel.append(el("p", "warn-text", "The number of an enemy is missing: write it to see your chance to win."));
      return panel;
    }
    if (!advice) {
      panel.append(el("p", "muted", answer.own.some((one) => one.count) ? "Choose the battle to see your chance to win." : "Add your troops to see your chance to win."));
      return panel;
    }
    panel.append(...[tooWeak(answer), outlook(advice), killFirst(answer)].filter(Boolean));
    panel.append(el("h3", "stat-group-title", "Best placement of your troops"), placement(answer, (one) => {
      const dead = Math.round(one.dead);
      return el("span", dead ? "negative small" : "muted small", dead ? `about ${dead} lost` : "no loss");
    }));
    const placed = new Set(advice.placement.map((one) => one.group));
    const reserve = answer.own.filter((one, place) => one.count && !placed.has(place));
    if (reserve.length) {
      const line = el("p", "", el("span", "muted", "In reserve:"));
      reserve.forEach((one, place) => line.append(place ? ", " : " ", el("span", "", one.troop)));
      panel.append(line);
    }
    panel.append(el("p", "muted small", "An estimate by the app, from the life, damage and traits of the troops. The game does not say how it counts, and your own fighting is not in it: you can turn a close battle."));
    return panel;
  }

  function keyLine() {
    const line = el("div", "tip");
    if (key) {
      line.append(el("span", "", "In the game, on the page of a mission or on the battlefield, press"), " ", el("kbd", "", key), el("span", "", ": the app fills this in and says what to expect over the game."));
    } else {
      line.append(el("span", "", "The app can fill this in from the game: choose a key for it."), " ", button("action", "Choose the key", openKeys));
    }
    return line;
  }

  function draw() {
    if (!book || !answer) {
      root.replaceChildren(el("div", problem ? "empty error-card" : "empty", problem || "Loading…"));
      return;
    }
    const focused = root.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
    root.replaceChildren(el("p", "muted", WHAT_FOR), keyLine(), el("div", "army-columns", el("div", "army-side", enemyPanel(), ownPanel()), resultPanel()));
    if (focused) root.querySelector(`[data-focus="${focused}"]`)?.focus();
  }

  async function load() {
    try {
      book ??= await invoke("get_army_book");
      const keys = await invoke("get_keys");
      key = keys.find((one) => one.action === "army")?.label ?? null;
    } catch (error) {
      problem = failure(error);
    }
    await run("get_army");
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
