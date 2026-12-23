// The panel of the campaign guide, over the game: the area, its bonuses, the next stops.
import { el } from "./main/dom.js";
import { bonusRow, stopLine } from "./main/guide-parts.js";
import { startLanguage } from "./main/language.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const panel = document.getElementById("panel");

function draw({ guide }) {
  const { here } = guide;
  if (!here) return; // hidden by the app
  const head = el("div", "guide-head", el("span", "guide-name", here.name));
  if (!here.town) head.append(el("span", "muted small", `Area level ${here.level}`));
  const tick = async (bonus, taken) => draw(await invoke("tick_guide_bonus", { bonus: bonus.id, taken }));
  // In town, the rewards of the areas already visited.
  const bonuses = here.town ? guide.left.filter((bonus) => bonus.in_town) : here.bonuses;
  const steps = here.quests.map((quest) => el("div", "guide-step small", quest.step));
  const next = el("div", "guide-next", ...guide.next.map(stopLine));
  panel.replaceChildren(head, ...steps, ...bonuses.map((bonus) => bonusRow(bonus, tick)));
  if (guide.next.length) panel.append(el("div", "guide-next", el("div", "muted small", "Next"), ...next.childNodes));
}

async function refresh() {
  try {
    draw(await invoke("get_guide"));
  } catch (error) {
    console.error("cannot read the guide", error);
  }
}

// The words change length with the language: the window follows what is shown.
new ResizeObserver(() => invoke("fit_guide_panel", { height: Math.ceil(panel.getBoundingClientRect().height) })).observe(panel);
startLanguage(invoke);
window.__TAURI__.event.listen("guide-updated", refresh);
refresh();
