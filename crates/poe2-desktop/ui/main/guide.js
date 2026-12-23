// Guide tab: where the character is in the campaign, where to go next, the permanent bonuses
// left behind. Follows the game's log once the player agreed (ADR-0013).

import { button, el } from "./dom.js";
import { bonusRow, stopLine } from "./guide-parts.js";

const WHAT_IS_READ = [
  "To follow you, the app reads the log the game writes on this computer, logs\\Client.txt.",
  "It keeps three things: the areas you enter, the logins, and the permanent bonuses you receive.",
  "The chat and the names of characters are in the same file: they are ignored and never kept. Nothing is sent, and nothing is sent to the game either.",
];
const PLACES = [
  ["middle_left", "On the left"],
  ["middle_right", "On the right"],
  ["top_left", "Top left"],
  ["top_right", "Top right"],
];

const failure = (error) => String(error).slice(0, 300);

/** Creates the tab. `invoke` calls a Tauri command. */
export function createGuide(invoke) {
  const root = el("div", "guide-tab");
  let answer = null;
  let problem = "";
  let latest = 0;
  let shownAct = null; // the act opened by the player; null: the one of the character
  let logOpen = false;

  /** Runs a command that answers with the whole guide. */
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

  const tick = (bonus, taken) => run("tick_guide_bonus", { bonus: bonus.id, taken });

  function logPanel() {
    const path = el("input", "text-input");
    path.value = answer.log;
    path.dir = "ltr";
    path.setAttribute("aria-label", "Log of the game");
    const choose = (value) => {
      logOpen = true;
      run("set_guide_log", { path: value });
    };
    const place = el(
      "details",
      "",
      el("summary", "muted", "Log of the game"),
      el("div", "setting-row", path, button("action", "Use this file", () => choose(path.value)), button("action", "Look for it", () => choose(""))),
      el("p", "muted small", "The folder of the game works too."),
    );
    place.open = logOpen || !answer.found || Boolean(problem);
    place.addEventListener("toggle", () => { logOpen = place.open; });
    return place;
  }

  function startPanel() {
    const agree = el("div", "consent", ...WHAT_IS_READ.map((text) => el("p", "", text)), el("div", "setting-row", button("action primary", "I agree, turn the guide on", () => run("set_guide", { on: true }))));
    const step = (text) => el("h3", "stat-group-title", text);
    return el(
      "section",
      "panel",
      el("h2", "panel-title", "Campaign guide"),
      el("p", "", "Where you are, where to go next, and the permanent bonuses you have not taken yet. It ticks them by itself while you play."),
      ...(answer.found
        ? [agree, logPanel()]
        : [
            step("First, the log of the game"),
            el("p", "gap", "It was not found: start the game once and press “Look for it”, or give the folder of the game."),
            logPanel(),
            step("Then, turn the guide on"),
            agree,
          ]),
    );
  }

  function characterRow() {
    const { runs, current } = answer.guide;
    if (!runs.length) return null;
    const picker = el("select", "action");
    picker.id = "guide-run";
    for (const one of runs) {
      const node = el("option", "", `Character ${one.number}, act ${one.act}, since ${one.first_seen.slice(0, 10).replaceAll("/", "-")}`);
      node.value = String(one.number);
      picker.append(node);
    }
    picker.value = String(current);
    picker.addEventListener("change", () => run("choose_guide_run", { number: Number(picker.value) }));
    const label = el("label", "muted", "Character followed");
    label.htmlFor = picker.id;
    return el("div", "setting-row", label, picker, sure("Forget this character", "Forget it, it cannot be undone", () => run("forget_guide_run", { number: current })));
  }

  /** A button that asks once more before `act`. */
  function sure(text, again, act) {
    const node = button("action", text, () => {
      if (node.dataset.asked) act();
      node.dataset.asked = "yes";
      node.textContent = again;
    });
    return node;
  }

  function panelSetting() {
    const box = el("input");
    box.type = "checkbox";
    box.checked = answer.panel;
    const place = el("select", "action");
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
    return el(
      "div",
      "setting-row",
      el("label", "loot-tick", box, el("span", "", "Show a small panel over the game")),
      place,
      el("span", "muted small", "Only in the areas of the campaign, with the game in a window or in windowed fullscreen."),
    );
  }

  function herePanel() {
    const { here, act, next, unplaced, runs } = answer.guide;
    const node = el("section", "panel guide-here");
    if (!here) {
      node.append(
        el("h2", "panel-title", runs.length ? "Outside of the campaign" : "Waiting for the game"),
        el("p", "muted", runs.length ? "You are in a map or a hideout: the guide goes on when you enter an area of the campaign." : "Enter an area in the game: it appears here within a second or two."),
      );
    } else {
      node.append(
        el("h2", "panel-title", here.name),
        el("p", "muted", here.town ? `Act ${act}` : `Act ${act} · Area level ${here.level}`),
        ...here.quests.map((quest) => el("div", "guide-step", el("span", "", quest.step), el("span", "muted small", " · "), el("span", "muted small", quest.name))),
        ...here.bonuses.map((bonus) => bonusRow(bonus, tick)),
      );
    }
    if (next.length) node.append(el("h3", "guide-sub", "Next"), ...next.map(stopLine));
    if (unplaced) node.append(el("p", "gap", "You received weapon set points the guide could not place: tick the bonus they come from."));
    return node;
  }

  function leftPanel() {
    const { left, runs } = answer.guide;
    if (!runs.length) return null;
    return el(
      "section",
      "panel",
      el("h2", "panel-title", "Left behind"),
      ...(left.length
        ? [el("p", "muted", "Areas you have been to, with a permanent bonus not ticked yet."), ...left.map((bonus) => bonusRow(bonus, tick, true))]
        : [el("p", "muted", "Nothing: every bonus of the areas you have been to is taken.")]),
    );
  }

  function areaRow(area) {
    const row = el("div", `guide-area ${area.reach}${area.optional ? " optional" : ""}`);
    const mark = { here: "➤", visited: "✓", unknown: "?", ahead: "" }[area.reach];
    const sign = el("span", "guide-mark", mark);
    sign.setAttribute("aria-hidden", "true");
    const title = el("div", "", el("span", "guide-place", area.name));
    const notes = [];
    if (area.town) notes.push("town");
    else notes.push(`Area level ${area.level}`);
    if (area.optional) notes.push("optional");
    if (area.reach === "here") notes.push("you are here");
    if (area.reach === "visited") notes.push("visited");
    if (area.reach === "unknown") notes.push("before the log");
    for (const note of notes) title.append(el("span", "muted small", " · "), el("span", "muted small", note));
    row.append(sign, el("div", "", title, ...area.bonuses.map((bonus) => bonusRow(bonus, tick))));
    return row;
  }

  function campaignPanel() {
    const { acts, act } = answer.guide;
    const active = shownAct ?? act;
    const open = acts.find((one) => one.act === active) ?? acts[0];
    const bar = el("div", "switcher");
    for (const one of acts) {
      const all = one.areas.flatMap((area) => area.bonuses);
      const taken = all.filter((bonus) => bonus.taken).length;
      const node = button(one === open ? "choice active" : "choice", "", () => {
        shownAct = one.act;
        draw();
      });
      node.append(el("span", "", `Act ${one.act}`), el("span", "muted small", ` ${taken}/${all.length}`));
      node.title = `Permanent bonuses taken: ${taken} of ${all.length}`;
      bar.append(node);
    }
    return el("section", "panel", el("h2", "panel-title", "The whole campaign"), bar, ...open.areas.map(areaRow));
  }

  function draw() {
    if (!answer) {
      root.replaceChildren(el("div", problem ? "empty error-card" : "empty", problem || "Reading the guide…"));
      return;
    }
    const error = problem || answer.problem;
    const parts = answer.on
      ? [
          herePanel(),
          leftPanel(),
          campaignPanel(),
          el(
            "section",
            "panel",
            el("h2", "panel-title", "Settings of the guide"),
            ...[characterRow(), panelSetting(), logPanel()].filter(Boolean),
            el("div", "setting-row", button("action", "Turn the guide off", () => run("set_guide", { on: false })), sure("Erase everything the guide remembers", "Erase, it cannot be undone", () => run("forget_guide_run", { number: null }))),
          ),
        ]
      : [startPanel()];
    if (error) parts.unshift(el("p", "status error", error));
    else if (answer.on && !answer.found) parts.unshift(el("p", "gap", "The log of the game was not found: start the game once, or give its folder below, under Log of the game."));
    // Drawn again at each area entered: the reader keeps their place.
    const scroller = root.parentElement;
    const top = scroller?.scrollTop;
    root.replaceChildren(...parts.filter(Boolean));
    if (scroller) scroller.scrollTop = top;
  }

  return {
    show() {
      if (!answer) {
        draw();
        run("get_guide");
      }
      return root;
    },
    /** The log said something new. */
    changed() {
      // Typing a path must not be interrupted.
      if (answer && !root.contains(document.activeElement?.closest("input.text-input"))) run("get_guide");
    },
  };
}
