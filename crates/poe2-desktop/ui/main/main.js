// Main window: fetches the character sheets from the engine and renders the sidebar and
// the active tab. Tauri is injected as window.__TAURI__ (withGlobalTauri); no bundler.
//
// Two characters: the live one (the build PoB2 or the game saved) and the target build the
// user follows. The sidebar switcher picks which one the sidebar, Skills and Items show;
// Tree and Compare show what differs between them (Tree alone: the live tree).

import { createArmy } from "./army.js";
import { createAsk } from "./ask.js";
import { renderCompare } from "./compare.js";
import { createCraft } from "./craft.js";
import { button, el, swap } from "./dom.js";
import { warnOfFullScreen } from "./full-screen.js";
import { createGuide } from "./guide.js";
import { createHome } from "./home.js";
import { renderItems } from "./items.js";
import { setKeys } from "./keys.js";
import { startLanguage } from "./language.js";
import { createLoot } from "./loot.js";
import { createMarket } from "./market.js";
import { connectPictures } from "./pictures.js";
import { createSettings } from "./settings.js";
import { createSetup } from "./setup.js";
import { buildName, renderSidebar } from "./sidebar.js";
import { renderSkills } from "./skills.js";
import { createStash } from "./stash.js";
import { renderTabs } from "./tabs.js";
import { renderTree } from "./tree.js";
import { canReplace, createUpgrades } from "./upgrades.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);

startLanguage(invoke);
connectPictures(invoke);

const sidebarNode = document.getElementById("sidebar");
const tabsNode = document.getElementById("tabs");
const pagesNode = document.getElementById("pages");
const content = document.getElementById("content");

const WITHOUT_CHARACTER = ["home", "settings", "guide", "army"];

const state = {
  sheet: null, // live character
  target: null, // target build sheet, or null when none is set
  targetError: null,
  comparison: null,
  comparisonError: null,
  liveTree: null, // the live tree alone (Tree tab without a target)
  liveTreeError: null,
  liveTreeStale: false, // the build was saved again: reread, keep drawing the old one meanwhile
  comparisonStale: false, // same for the comparison
  view: "live", // which character the sidebar, Skills and Items show
  active: "home",
  status: { text: "Loading…", kind: "" },
  fatal: null, // why there is no character sheet, when the engine could not build one
  settingsWarning: null, // set when settings.json was unreadable and set aside
};
// Incremented per request: a slower, older answer must not overwrite a newer one.
const latest = { sheet: 0, comparison: 0, target: 0, liveTree: 0 };
const loading = { comparison: false, liveTree: false };
// The drawing is heavy: keep the last one while its data is the same object.
let treeTab = { data: null, node: null };

/** Opens a page, on an item when `source` names one (see item-picker.js). */
function go(page, source) {
  state.active = page;
  if (source && state.sheet) {
    const works = { upgrades, craft, market }[page];
    works.show(state.sheet);
    works.work(source);
  }
  renderAll();
  content.scrollTop = 0;
}

function openSettings(section) {
  go("settings");
  settings.reveal(section);
}

/** Opens the page of the build to follow, on the field for another one. */
function openTarget() {
  go("compare");
  settings.openTarget();
}
const ask = createAsk(invoke, () => openSettings("ai"));
const setup = createSetup(invoke, () => {
  installation.show();
  home.changed();
  renderSide();
});
const installation = setup.section();
const settings = createSettings(invoke, {
  installation: installation.node,
  async onTargetChange() {
    await refreshTarget({ reset: true });
    renderAll();
  },
  onAiChange: (saved) => ask.setSettings(saved),
  onKeys: setKeys,
});

const upgrades = createUpgrades(invoke, { go, onNews: () => home.changed() });
const craft = createCraft(invoke);
const stash = createStash(invoke, go);
const market = createMarket(invoke, () => settings.readPrices());
const guide = createGuide(invoke);
const loot = createLoot(invoke);
const army = createArmy(invoke, () => openSettings("keys"));
const home = createHome(invoke, { go, openSettings, openTarget, upgrades, setup });

let liveSourceKnown = false;

async function loadLiveSource() {
  try {
    settings.showLive(await invoke("get_live_source"), { initial: true });
    liveSourceKnown = true;
  } catch (error) {
    // At startup the command can run before the app state exists: the Settings tab says
    // "unknown" (never "PoB2 folder") and every sheet refresh retries.
    settings.showLive(null);
    console.error("cannot read the live source", error);
  }
}

function setStatus(text, kind = "") {
  state.status = { text, kind };
  renderSide();
}

function errorCard(message) {
  return el("div", "empty error-card", message);
}

const comparePage = el("div", "compare-page");

function compareContent() {
  const parts = [settings.targetNode];
  if (!state.target) parts.push(el("div", "empty", state.targetError ?? "Choose a build above: you will see what separates you from it, item by item."));
  else if (state.comparisonError) parts.push(errorCard(state.comparisonError));
  else {
    const [own, wanted] = [state.sheet.character.level, state.target.character.level];
    if (wanted < own - 5) parts.push(el("p", "notice warn", `This build is level ${wanted} and you are level ${own}: it shows what to have at that level, not what to give up.`));
    parts.push(state.comparison ? renderCompare(state.comparison, go) : el("div", "empty", "Comparing…"));
  }
  swap(comparePage, ...parts);
  return comparePage;
}

function treeContent() {
  const diff = Boolean(state.target);
  const data = diff ? state.comparison?.tree : state.liveTree;
  const error = diff ? state.comparisonError : state.liveTreeError;
  if (error) return errorCard(error);
  if (!data) {
    if (diff && state.comparison) return el("div", "empty", "No passive tree to compare: the live build is not loaded in the engine.");
    return el("div", "empty", diff ? "Comparing…" : "Reading the passive tree…");
  }
  if (treeTab.data !== data) treeTab = { data, node: renderTree(data, diff ? buildName(state.target) : null) };
  return treeTab.node;
}

function activeContent() {
  const shown = state.view === "target" && state.target ? state.target : state.sheet;
  switch (state.active) {
    case "home":
      if (state.sheet) upgrades.show(state.sheet);
      return home.show({ sheet: state.sheet, fatal: state.fatal, target: state.target, targetName: state.target && buildName(state.target) });
    case "tree":
      return treeContent();
    case "skills":
      return renderSkills(shown, shown === state.target ? "target" : "live");
    case "items":
      return renderItems(shown, shown === state.sheet ? { go, canReplace: (slot) => canReplace(state.sheet, slot) } : null);
    case "compare":
      return compareContent();
    case "stash":
      return stash.show(state.sheet);
    case "upgrades":
      return upgrades.show(state.sheet);
    case "craft":
      return craft.show(state.sheet);
    case "market":
      return market.show(state.sheet);
    case "guide":
      return guide.show();
    case "army":
      return army.show();
    case "loot":
      return loot.show(state.target);
    case "ask":
      return ask.node;
    case "settings":
      return settings.node;
    default:
      return el("div", "empty", `Unknown page ${state.active}`);
  }
}

function renderContent() {
  content.className = state.active === "tree" ? "fill" : "";
  if (!state.sheet) {
    // Home says what is missing, Settings is where it is fixed; the campaign pages need no character.
    if (WITHOUT_CHARACTER.includes(state.active)) swap(content, activeContent());
    else if (!state.fatal) content.replaceChildren(el("div", "empty", "Starting the PoB2 engine… this takes a few seconds."));
    else content.replaceChildren(el("div", "empty", el("p", "", "This page needs your character."), button("action primary", "See what is missing", () => go("home"))));
    return;
  }
  swap(content, activeContent());
}

function renderSide() {
  renderSidebar(sidebarNode, {
    ...state,
    // The home page has the whole message, and what to do about it.
    ...(state.fatal ? { status: { text: setup.lacksPob() ? "Path of Building 2 is missing" : "No character yet: see Home", kind: "error" } } : {}),
    setView(view) {
      state.view = view;
      // A page about the player's own character says nothing of the other one.
      if (view === "target" && !["items", "skills"].includes(state.active)) state.active = "items";
      renderAll();
    },
    openSource: () => openSettings("live"),
    openTarget,
  });
}

function renderAll() {
  renderSide();
  renderTabs(tabsNode, pagesNode, state.active, (page) => go(page));
  renderContent();
  loadWhatTheTabNeeds();
}

/** The Tree and Compare tabs need data the engine only computes on request. */
function loadWhatTheTabNeeds() {
  if (!state.sheet) return;
  const { active, target } = state;
  if (target && (active === "tree" || active === "compare")) {
    const missing = !state.comparison && !state.comparisonError;
    if ((missing || state.comparisonStale) && !loading.comparison) loadComparison();
  } else if (!target && active === "tree") {
    const missing = !state.liveTree && !state.liveTreeError;
    if ((missing || state.liveTreeStale) && !loading.liveTree) loadLiveTree();
  }
}

/** Whether two tree payloads have the same allocated and changed nodes (so the same drawing). */
function sameTree(a, b) {
  if (!a || !b) return false;
  const key = (t) => [t.shared, t.to_allocate, t.to_refund].map((ids) => ids.join(",")).join("|");
  return key(a) === key(b) && a.nodes.length === b.nodes.length;
}

async function loadLiveTree() {
  const request = ++latest.liveTree;
  loading.liveTree = true;
  let tree = null;
  let failure = null;
  try {
    tree = await invoke("get_live_tree");
  } catch (error) {
    failure = String(error);
  }
  if (request !== latest.liveTree) return;
  loading.liveTree = false;
  state.liveTreeStale = false;
  // The same allocated nodes: keep the object, so the drawing (zoom, pan, pin) is kept.
  state.liveTree = sameTree(state.liveTree, tree) ? state.liveTree : tree;
  state.liveTreeError = failure;
  if (state.active === "tree") renderContent();
}

async function loadComparison() {
  if (!state.target) return;
  const request = ++latest.comparison;
  loading.comparison = true;
  state.comparisonError = null;
  let fresh = null;
  try {
    fresh = await invoke("get_comparison");
    if (!fresh) state.comparisonError = "The engine has no target to compare with. Load the target again.";
  } catch (error) {
    state.comparisonError = String(error);
  }
  if (request !== latest.comparison) return;
  loading.comparison = false;
  state.comparisonStale = false;
  if (fresh?.tree && sameTree(state.comparison?.tree, fresh.tree)) fresh.tree = state.comparison.tree;
  state.comparison = fresh;
  if (["tree", "compare"].includes(state.active)) renderContent();
}

/** `reset`: the target itself changed, so the old comparison must not stay on screen. */
async function refreshTarget({ reset = false } = {}) {
  const request = ++latest.target;
  let source = null;
  let fresh = null;
  let failure = null;
  try {
    source = await invoke("get_target_source");
    fresh = await invoke("get_target_sheet");
  } catch (error) {
    failure = String(error);
  }
  // A slower, older answer must not bring back a target the user has since cleared.
  if (request !== latest.target) return;
  latest.comparison++;
  loading.comparison = false;
  state.comparisonError = null;
  // After a plain re-save the old comparison (and its tree drawing) stays until the new one arrives.
  if (reset || !fresh) state.comparison = null;
  state.comparisonStale = Boolean(fresh);
  state.target = fresh;
  state.targetError = failure;
  if (!fresh) state.view = "live";
  settings.showTarget(source, failure, fresh && buildName(fresh));
}

let settingsStatusKnown = false;
let keysKnown = false;

async function readKeys() {
  keysKnown = await settings.readKeys();
}

async function showSettingsWarning() {
  try {
    state.settingsWarning = await invoke("get_settings_warning");
    settingsStatusKnown = true;
  } catch (error) {
    // Same startup race as the live source: retried after the first sheet.
    state.settingsWarning = null;
    console.error("cannot read the settings status", error);
  }
  renderSide();
}

/** These commands can run before the app state exists; every sheet refresh retries them. */
function retryStartupReads() {
  if (!liveSourceKnown) loadLiveSource();
  if (!settingsStatusKnown) showSettingsWarning();
  if (!keysKnown) readKeys();
}

async function refresh() {
  const request = ++latest.sheet;
  setStatus("Loading…");
  try {
    const fresh = await invoke("get_character_sheet");
    if (request !== latest.sheet) return;
    state.sheet = fresh;
    state.fatal = null;
    state.status = { text: fresh.stale_warning ? "Your character is out of date" : "Read from your last save. If you changed your gear since, save the build again.", kind: fresh.stale_warning ? "warn" : "" };
  } catch (error) {
    if (request !== latest.sheet) return;
    state.sheet = null;
    state.fatal = String(error);
    renderSide();
    renderContent();
    retryStartupReads();
    return;
  }
  retryStartupReads();
  // The live tree may belong to the build that was just replaced: reread it, and keep
  // drawing the old one until the new one arrives.
  latest.liveTree++;
  loading.liveTree = false;
  state.liveTreeStale = true;
  state.liveTreeError = null;
  await refreshTarget();
  if (request === latest.sheet) renderAll();
}

renderAll();
setup.load();
readKeys();
showSettingsWarning();
loadLiveSource();
window.__TAURI__.event.listen("sheet-updated", refresh);
window.__TAURI__.event.listen("stash-updated", () => stash.changed());
window.__TAURI__.event.listen("army-updated", () => army.changed());
window.__TAURI__.event.listen("keys-updated", () => {
  readKeys();
  army.changed();
});
window.__TAURI__.event.listen("guide-updated", () => guide.changed());
warnOfFullScreen();
refresh();
