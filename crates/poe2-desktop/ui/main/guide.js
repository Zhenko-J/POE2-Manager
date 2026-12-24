// Campaign page: where the character is, where to go next, and the permanent bonuses left behind.
// Follows the game's log once the player agreed (ADR-0013).

import { button, el, failed, field, fold, help, loading, swap, tip } from "./dom.js";
import { icon } from "./icons.js";

const GIVES = [
  ["campaign", "Where to go next"],
  ["tree", "Bonuses you missed"],
  ["check", "Ticked while you play"],
];
/** All of it is shown before the player agrees: what is read, kept, ignored and sent. */
const CONSENT = [
  ["search", "Reads the game's log on this computer: logs\\Client.txt"],
  ["check", "Keeps areas entered, connections to the game and bonuses received, with dates"],
  ["close", "Ignores chat and character names, in the same file"],
  ["survival", "Sends nothing, online or to the game"],
];
const PLACES = [
  ["middle_left", "On the left"],
  ["middle_right", "On the right"],
  ["top_left", "Top left"],
  ["top_right", "Top right"],
];
/** The picture of a bonus, from the first words found in its English text. */
const KINDS = [
  [/Fire Resistance/, "survival", "c-fire"],
  [/Cold Resistance/, "survival", "c-cold"],
  [/Lightning Resistance/, "survival", "c-lightning"],
  [/Chaos Resistance/, "survival", "c-chaos"],
  [/Spirit/, "spirit", "c-spirit"],
  [/Life/, "life", "c-life"],
  [/Mana/, "spirit", "c-mana"],
  [/Armour|Threshold/, "survival", "c-defence"],
];
const MARKS = { here: ["campaign", "you are here"], visited: ["check", "visited"] };

const failure = (error) => String(error).slice(0, 300);

/** A text of the game: a name, a quest, an effect. */
function game(tag, className, text) {
  const node = el(tag, className, text);
  node.dataset.game = "";
  return node;
}

/**
 * Shows what `make()` gives in `parent`. The control in use keeps the keyboard, or the one with
 * the same `data-key` gets it. `make` can move a control that is kept: it is looked at before.
 */
function redraw(parent, make) {
  const used = parent.contains(document.activeElement) ? document.activeElement : null;
  const [from, to] = [used?.selectionStart, used?.selectionEnd];
  swap(parent, ...make());
  if (!used || parent.contains(document.activeElement)) return;
  if (used.isConnected) {
    used.focus({ preventScroll: true });
    if (typeof from === "number") used.setSelectionRange(from, to);
  } else if (used.dataset.key) {
    [...parent.querySelectorAll("[data-key]")].find((node) => node.dataset.key === used.dataset.key)?.focus({ preventScroll: true });
  }
}

function kindIcon({ points, effects }) {
  if (points) return icon("tree", "guide-kind c-offence");
  const [, name, colour] = KINDS.find(([words]) => words.test(effects[0] ?? "")) ?? [null, "add", "c-offence"];
  return icon(name, `guide-kind ${colour}`);
}

/** What a bonus gives: points, or one effect to choose among several. */
function gives({ points, effects }) {
  if (points) return el("span", "guide-gives", `${points} weapon set passive points`);
  const node = el("span", "guide-gives");
  effects.forEach((effect, place) => {
    if (place) node.append(" ", el("span", "muted", "or"), " ");
    node.append(game("span", "", effect));
  });
  return node;
}

/** Words side by side with a dot between them. */
function line(className, nodes) {
  const node = el("span", className);
  nodes.forEach((one, place) => {
    if (place) node.append(" · ");
    node.append(one);
  });
  return node;
}

/** A button that asks once more before `act`, and forgets the question when left. */
function sure(text, again, act) {
  let asked = false;
  const ask = (now) => {
    asked = now;
    node.textContent = now ? again : text;
    node.classList.toggle("negative", now);
  };
  const node = button("action", text, () => (asked ? act() : ask(true)));
  node.addEventListener("blur", () => asked && ask(false));
  return node;
}

/** Creates the page. `invoke` calls a Tauri command. */
export function createGuide(invoke) {
  const parts = Object.fromEntries(["alert", "start", "way", "missed", "acts", "settings"].map((name) => [name, el("div", "guide-part")]));
  const root = el("div", "guide-tab stack");
  const drawn = new Map(); // part -> what it was drawn from
  let answer = null;
  let problem = "";
  let latest = 0;
  let shownAct = null; // the act whose areas are listed
  let settingsOpen = false;
  let olderOpen = null; // null: the player did not choose
  let doubts = new Set(); // bonuses that may be the ones already taken
  const ticked = new Set(); // ticked in the list during this visit: a wrong click can be undone there

  // --- Log of the game: one field for good, so that nothing interrupts who types in it ---

  const path = el("input", "text-input");
  path.dir = "ltr";
  path.addEventListener("keydown", (event) => event.key === "Enter" && chooseLog(path.value));
  const logStatus = el("p", "status error");
  const logRow = el(
    "div",
    "guide-log",
    field("Log of the game", path, button("action", "Use this file", () => chooseLog(path.value)), button("action", "Look for it", () => chooseLog("")), help("The folder of the game works too.")),
    logStatus,
  );
  let givenLog = "";

  function showLog({ log }) {
    // Not over what the player is writing.
    if (path.value === givenLog) path.value = log;
    givenLog = log;
  }

  async function chooseLog(value) {
    logStatus.textContent = "";
    const fresh = await run("set_guide_log", { path: value }, (why) => { logStatus.textContent = why; });
    if (!fresh) return;
    path.value = givenLog = fresh.log;
    if (!fresh.found) logStatus.textContent = "Still not found";
  }

  /** Runs a command that answers with the whole guide; `refused(why)`: says a failure elsewhere. */
  async function run(command, args, refused) {
    const current = ++latest;
    try {
      const fresh = await invoke(command, args);
      if (current !== latest) return fresh;
      showLog(fresh);
      answer = fresh;
      problem = "";
    } catch (error) {
      if (refused) refused(failure(error));
      if (current !== latest || refused) return null;
      problem = failure(error);
      drawn.clear(); // what was ticked or chosen goes back to what is saved
    }
    draw();
    return answer;
  }

  // --- A bonus ---

  /**
   * Where the points of unknown origin can come from: the areas visited, and those from before the
   * log when that is not enough. The player ticks: a box ticked by hand before the points were
   * used leaves `unplaced` too high, and a wrong tick would hide a bonus that is really missed.
   */
  function doubtful() {
    const { here, left, unplaced, acts } = answer.guide;
    if (!unplaced) return new Set();
    const open = (bonuses) => bonuses.filter((bonus) => bonus.points && !bonus.taken).map((bonus) => bonus.id);
    const been = new Set(open([...left, ...(here?.bonuses ?? [])]));
    if (been.size > unplaced) return been;
    const before = acts.flatMap((one) => one.areas).filter((area) => area.reach === "unknown");
    return new Set([...been, ...open(before.flatMap((area) => area.bonuses))]);
  }

  /** A bonus with its box. `list`: where it is shown; `where`: the words after what it gives. */
  function bonusRow(bonus, list, where) {
    const box = el("input");
    box.type = "checkbox";
    box.checked = bonus.taken;
    box.dataset.key = `${list} ${bonus.id}`;
    box.addEventListener("change", () => {
      if (list === "missed") ticked.add(bonus.id);
      run("tick_guide_bonus", { bonus: bonus.id, taken: box.checked });
    });
    const words = [...where];
    if (bonus.in_town) words.push(el("span", "", "reward in town"));
    const node = el("label", bonus.taken ? "guide-bonus taken" : "guide-bonus", box, kindIcon(bonus), el("span", "", gives(bonus), ...(words.length ? [line("muted small", words)] : [])));
    if (list !== "act" && doubts.has(bonus.id)) {
      node.classList.add("guide-doubt");
      node.append(el("span", "tag gap", "taken?"));
    }
    return node;
  }

  const who = (bonus) => game("span", "", bonus.who);
  /** The area first: it is where to go. */
  const areaAndWho = (bonus) => (bonus.who === bonus.area ? [who(bonus)] : [game("span", "guide-place", bonus.area), who(bonus)]);

  // --- Where the character is, and the way on ---

  function whoButton() {
    const { runs, current } = answer.guide;
    if (runs.length < 2) return [];
    const node = button("action quiet guide-who", null, () => {
      settingsOpen = true;
      drawn.delete("settings");
      draw();
      parts.settings.querySelector("select")?.focus();
    });
    node.append(icon("character"), el("span", "", `Character ${current}`));
    return [tip(node, "The one read in the game's log, not the one of Home. Click to choose another.")];
  }

  function step(quest) {
    return el("div", "guide-step", icon("target"), el("span", "", game("span", "", quest.step), " ", el("span", "muted small", "Quest:", " ", game("span", "", quest.name))));
  }

  function hereStop() {
    const { here, act, acts, left } = answer.guide;
    // In a town, the rewards of the areas already visited are given there.
    const names = new Set(acts.find((one) => one.act === act)?.areas.map((area) => area.name));
    const bonuses = here.town ? left.filter((bonus) => bonus.in_town && names.has(bonus.area)) : here.bonuses;
    const about = [el("span", "guide-act-now", `Act ${act}`)];
    if (!here.town) about.push(el("span", "", `Area level ${here.level}`));
    const name = el("div", "row", game("h2", "guide-name", here.name));
    if (here.optional) name.append(el("span", "tag muted", "optional"));
    // The name of a quest is already said just above.
    const quests = new Set(here.quests.map((quest) => quest.name));
    const rows = bonuses.map((bonus) => bonusRow(bonus, "here", quests.has(bonus.who) ? [] : [who(bonus)]));
    return el("div", "guide-stop here", line("muted", about), name, ...here.quests.map(step), ...rows);
  }

  /** An area to go to: what to do there, and what it gives. */
  function nextArea(area, place) {
    const name = el("div", "row", game("span", place ? "guide-side" : "guide-main", area.name));
    if (area.optional) name.append(el("span", "tag muted", "optional"));
    const quest = area.quests.find((one) => !one.optional) ?? area.quests[0];
    const open = area.bonuses.filter((bonus) => !bonus.taken);
    return el("div", "guide-next", name, ...(quest ? [game("div", "muted", quest.step)] : []), ...open.map((bonus) => el("div", "guide-reward", kindIcon(bonus), gives(bonus))));
  }

  /** Out of the campaign the app names no next area: the first main one not entered yet. */
  function nextFromAfar() {
    const { acts, act } = answer.guide;
    const areas = acts.filter((one) => one.act >= act).flatMap((one) => one.areas);
    return areas.filter((area) => area.reach === "ahead" && !area.optional && !area.town).slice(0, 1);
  }

  function wayPanel() {
    const { here, next, runs } = answer.guide;
    if (here) {
      const stops = next.length ? [el("div", "guide-stop", el("span", "muted", "Next"), ...next.map(nextArea))] : [];
      return el("section", "panel guide-way", hereStop(), ...stops, ...whoButton());
    }
    const [title, more] = runs.length ? ["Outside of the campaign", nextFromAfar()] : ["Waiting for the game", []];
    const words = [el("b", "", title)];
    if (more.length) words.push(el("span", "muted", "Next"), game("span", "", more[0].name));
    if (!runs.length) words.push(el("span", "muted", "Enter an area: it shows here"));
    return el("section", "panel guide-away", icon("campaign"), el("div", "row", ...words), ...whoButton());
  }

  // --- Bonuses left behind ---

  /** `[act, bonuses]` for the acts where `keep(area, act)` gives some. */
  function byAct(keep) {
    return answer.guide.acts.map(({ act, areas }) => [act, areas.flatMap((area) => keep(area, act))]).filter(([, bonuses]) => bonuses.length);
  }

  function actLists(groups, list, where) {
    const lists = groups.map(([act, bonuses]) => el("div", "", el("h3", "guide-act-title", `Act ${act}`), ...bonuses.map((bonus) => bonusRow(bonus, list, where(bonus)))));
    return el("div", "guide-lists", ...lists);
  }

  /** Bonuses nobody can call missed: in an area of an act already passed that the log never named. */
  function olderFold() {
    const { acts } = answer.guide;
    const been = (area) => area.reach === "visited" || area.reach === "here";
    const furthest = Math.max(...acts.filter((one) => one.areas.some(been)).map((one) => one.act), 1);
    const reasons = new Map();
    const groups = byAct((area, act) => {
      const unknown = area.reach === "unknown";
      if (!unknown && !(area.reach === "ahead" && act < furthest)) return [];
      const open = area.bonuses.filter((bonus) => !bonus.taken);
      for (const bonus of open) reasons.set(bonus.id, unknown ? "before the log" : "not visited");
      return open;
    });
    if (!reasons.size) return [];
    const node = fold(`${reasons.size} more to check`, actLists(groups, "older", (bonus) => [...areaAndWho(bonus), el("span", "gap", reasons.get(bonus.id))]));
    const asked = [...reasons.keys()].some((id) => doubts.has(id));
    node.open = olderOpen ?? asked;
    node.addEventListener("toggle", () => { if (olderOpen !== null || node.open !== asked) olderOpen = node.open; });
    return [node];
  }

  function missedPanel() {
    const { left, unplaced } = answer.guide;
    const missing = new Set(left.map((bonus) => bonus.id));
    const groups = byAct((area) => area.bonuses.filter((bonus) => missing.has(bonus.id) || (bonus.taken && ticked.has(bonus.id))));
    const about = help("Permanent bonuses of the areas you have been to. They are ticked by themselves when the game says that you received them.");
    const title = left.length
      ? el("h2", "panel-title", el("span", "", "Missed bonuses"), el("span", "guide-count", String(left.length)), about)
      : el("h2", "panel-title guide-none", icon("check"), el("span", "", "No bonus missed"), about);
    const head = el("div", "guide-head", title);
    if (doubts.size) {
      const some = unplaced === 1 ? `1 of these ${doubts.size} is taken: tick which` : `${unplaced} of these ${doubts.size} are taken: tick which`;
      const text = doubts.size > unplaced ? some : "Tick those you already took";
      head.append(el("div", "guide-doubt gap row", icon("warning"), el("span", "", text), help("The game's log says that you received these points, not where.")));
    }
    const node = el("section", "panel", head);
    if (groups.length) node.append(actLists(groups, "missed", areaAndWho));
    node.append(...olderFold());
    return node;
  }

  // --- The acts ---

  function areaRow(area) {
    const [name, words] = MARKS[area.reach] ?? [null, area.reach === "unknown" ? "before the log" : null];
    const mark = el("span", "guide-mark", ...(name ? [icon(name)] : []));
    if (area.reach === "unknown") mark.append(el("span", "", "?"));
    if (words) {
      mark.title = words;
      mark.append(el("span", "sr-only", words));
    }
    const about = [el("span", "", area.town ? "town" : `Level ${area.level}`)];
    if (area.optional) about.push(el("span", "", "optional"));
    const title = el("div", "guide-area-title", game("span", "guide-place", area.name), line("muted small", about));
    return el("div", `guide-area ${area.reach}`, mark, el("div", "", title, ...area.bonuses.map((bonus) => bonusRow(bonus, "act", [who(bonus)]))));
  }

  function actButton({ act, areas }) {
    const all = areas.flatMap((area) => area.bonuses);
    const taken = all.filter((bonus) => bonus.taken).length;
    const node = button(act === shownAct ? "guide-act active" : "guide-act", null, () => {
      shownAct = act === shownAct ? null : act;
      draw();
      parts.acts.querySelector(".guide-areas")?.scrollIntoView({ block: "nearest" });
    });
    node.dataset.key = `act ${act}`;
    node.setAttribute("aria-expanded", String(act === shownAct));
    const done = el("span", "guide-done");
    done.style.width = `${all.length ? (100 * taken) / all.length : 0}%`;
    const name = el("span", "guide-act-name", el("span", "", `Act ${act}`));
    if (act === answer.guide.act) name.prepend(icon("campaign"));
    node.append(name, el("span", "guide-tally", `${taken}/${all.length}`), el("span", "guide-bar", done));
    return tip(node, `Permanent bonuses taken: ${taken} of ${all.length}`);
  }

  function actsPanel() {
    const { acts } = answer.guide;
    const open = acts.find((one) => one.act === shownAct);
    return el("section", "panel", el("h2", "panel-title", "All bonuses"), el("div", "guide-acts", ...acts.map(actButton)), ...(open ? [el("div", "guide-areas", ...open.areas.map(areaRow))] : []));
  }

  // --- Settings ---

  const erase = () => sure("Erase everything the guide remembers", "Erase, it cannot be undone", () => run("forget_guide_run", { number: null }));

  function characterRow() {
    const { runs, current } = answer.guide;
    if (!runs.length) return [];
    const picker = el("select", "action");
    picker.dataset.key = "run";
    for (const one of runs) {
      const node = el("option", "", `Character ${one.number}, act ${one.act}, since ${one.first_seen.slice(0, 10).replaceAll("/", "-")}`);
      node.value = String(one.number);
      picker.append(node);
    }
    picker.value = String(current);
    picker.addEventListener("change", () => run("choose_guide_run", { number: Number(picker.value) }));
    return [field("Character followed", picker, sure("Forget this character", "Forget it, it cannot be undone", () => run("forget_guide_run", { number: current })))];
  }

  function panelRow() {
    const box = el("input");
    box.type = "checkbox";
    box.checked = answer.panel;
    box.dataset.key = "panel";
    const place = el("select", "action");
    place.dataset.key = "place";
    place.setAttribute("aria-label", "Place of the panel");
    for (const [value, text] of PLACES) {
      const node = el("option", "", text);
      node.value = value;
      place.append(node);
    }
    place.value = answer.place;
    const save = () => run("set_guide_panel", { on: box.checked, place: place.value });
    box.addEventListener("change", save);
    place.addEventListener("change", save);
    return el("div", "setting-row", el("label", "loot-tick", box, el("span", "", "Show a small panel over the game")), place, help("Only in the areas of the campaign, with the game in a window or in windowed fullscreen."));
  }

  function settingsFold(...rows) {
    const node = fold("Settings", ...rows);
    node.open = settingsOpen;
    node.addEventListener("toggle", () => { settingsOpen = node.open; });
    return node;
  }

  // --- Before the player agreed ---

  function startPanel() {
    const { found, guide } = answer;
    const lines = (className, list) => el("ul", className, ...list.map(([name, text]) => el("li", "", icon(name), el("span", "", text))));
    const agree = button("action primary", "I agree, turn the guide on", () => run("set_guide", { on: true }));
    return [
      el("section", "panel guide-start", lines("guide-gifts", GIVES), ...(found ? [] : [lostLog()]), el("div", "guide-consent", lines("", CONSENT), agree)),
      ...(found || guide.runs.length ? [settingsFold(...(found ? [logRow] : []), ...(guide.runs.length ? [erase()] : []))] : []),
    ];
  }

  /** The guide cannot read: why, and where to say it. */
  function lostLog() {
    return el("div", "guide-lost", el("p", "gap row", icon("warning"), el("span", "", answer.problem ?? "Game log not found: start the game once, or give its folder")), logRow);
  }

  // --- Drawing ---

  /** Draws a part again only when `from` changed: what the player reads or uses stays as it is. */
  function fill(name, from, make) {
    const said = JSON.stringify(from);
    if (drawn.get(name) === said) return;
    drawn.set(name, said);
    redraw(parts[name], make);
  }

  function draw() {
    if (!answer) {
      swap(root, problem ? failed(problem, button("action", "Try again", open)) : loading("Reading the guide…"));
      return;
    }
    // Drawn again at each area entered: the reader keeps their place.
    const scroller = root.parentElement;
    const top = scroller?.scrollTop;
    const { on, found, guide, panel, place } = answer;
    doubts = doubtful();
    const lost = on && (!found || Boolean(answer.problem));
    const known = on && guide.runs.length > 0;
    fill("alert", [problem, lost, answer.problem], () => [...(problem ? [el("p", "status error", problem)] : []), ...(lost ? [el("section", "panel", lostLog())] : [])]);
    fill("start", !on && [found, answer.problem, guide.runs.length], () => (on ? [] : startPanel()));
    fill("way", on && guide, () => (on ? [wayPanel()] : []));
    fill("missed", known && [guide, [...ticked]], () => (known ? [missedPanel()] : []));
    fill("acts", on && [guide.acts, guide.act, shownAct], () => (on ? [actsPanel()] : []));
    fill("settings", on && [guide.runs, guide.current, panel, place, lost], () =>
      on ? [settingsFold(...characterRow(), panelRow(), ...(lost ? [] : [logRow]), el("div", "setting-row", button("action", "Turn the guide off", () => run("set_guide", { on: false })), erase()))] : [],
    );
    swap(root, ...Object.values(parts));
    if (scroller) scroller.scrollTop = top;
  }

  function open() {
    problem = "";
    draw();
    run("get_guide");
  }

  return {
    show() {
      if (!answer) open();
      else if (!root.isConnected && ticked.size) {
        ticked.clear();
        draw();
      }
      return root;
    },
    /** The log said something new. */
    changed() {
      if (answer) run("get_guide");
    },
  };
}
