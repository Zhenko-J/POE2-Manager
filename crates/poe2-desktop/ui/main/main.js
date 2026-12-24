// Main window: fetches the character sheets from the engine and shows the page the player opened
// (ADR-0021). Tauri is injected as window.__TAURI__ (withGlobalTauri); no bundler.
//
// Two characters: the player's own (the build PoB2 or the game saved) and the build they follow,
// the target. Home puts them face to face, the pages of Compare go into the detail: Gear and Skills
// show one or the other, Tree and Compare what differs between them (Tree alone: the player's tree).

import { createArmy } from "./army.js";
import { createAsk } from "./ask.js";
import { renderCompare } from "./compare.js";
import { createCraft } from "./craft.js";
import { button, el, empty, failed, loading, renew, segments, swap } from "./dom.js";
import { createGuide } from "./guide.js";
import { createHome } from "./home.js";
import { renderItems } from "./items.js";
import { setKeys } from "./keys.js";
import { startLanguage } from "./language.js";
import { createLoot } from "./loot.js";
import { createMarket } from "./market.js";
import { renderMore } from "./more.js";
import { renderNotices } from "./notices.js";
import { connectPictures } from "./pictures.js";
import { createSettings } from "./settings.js";
import { createSetup } from "./setup.js";
import { renderSkills } from "./skills.js";
import { createStash } from "./stash.js";
import { renderTabs } from "./tabs.js";
import { renderTree } from "./tree.js";
import { canReplace, createUpgrades } from "./upgrades.js";
import { buildName } from "./versus.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);

startLanguage(invoke);
connectPictures(invoke);

const tabsNode = document.getElementById("tabs");
const pagesNode = document.getElementById("pages");
const noticesNode = document.getElementById("notices");
const content = document.getElementById("content");

// They have nothing to say before the player's character is loaded.
const NEEDS_CHARACTER = ["tree", "items", "skills", "upgrades", "craft", "market"];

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
  view: "live", // which character Gear and Skills show
  active: "home",
  fatal: null, // why there is no character sheet, when the engine could not build one
  settingsWarning: null, // set when settings.json was unreadable and set aside
};
// Incremented per request: a slower, older answer must not overwrite a newer one.
const latest = { sheet: 0, comparison: 0, target: 0, liveTree: 0 };
const pending = { comparison: false, liveTree: false };
// The drawing is heavy: keep the last one while its data is the same object.
let treeTab = { data: null, node: null };

/** Opens a page, on an item when `source` names one (see item-picker.js; in the stash, by its `id`). */
function go(page, source) {
  state.active = page;
  if (source && state.sheet) {
    const works = { upgrades, craft, market, stash }[page];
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

/** Opens the choice of the player's own character. */
const openSource = () => openSettings("live");

const ask = createAsk(invoke, () => openSettings("ai"));
const setup = createSetup(invoke, () => {
  installation.show();
  home.changed();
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

/** What the target wears in a slot, for the pages that speak of the player's own item. */
const targetItem = (slot) => state.target?.items.find((item) => item.slot === slot);
const upgrades = createUpgrades(invoke, { go, targetItem, onNews: () => home.changed() });
const craft = createCraft(invoke, { go });
const stash = createStash(invoke, go, () => openSettings("keys"));
const market = createMarket(invoke, () => settings.readPrices());
const guide = createGuide(invoke);
const loot = createLoot(invoke);
const army = createArmy(invoke, () => openSettings("keys"));
const home = createHome(invoke, { go, openSource, openTarget, targetItem, upgrades, setup });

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

const showNotices = () => renderNotices(noticesNode, state);

const comparePage = el("div", "compare-page");

function compareContent() {
  if (!state.sheet && setup.lacksPob()) return noCharacter();
  const parts = [settings.targetNode];
  if (!state.target) parts.push(state.targetError ? failed(state.targetError) : empty("target", "Paste a build above to see what separates you from it"));
  else if (!state.sheet) parts.push(noCharacter());
  else if (state.comparisonError) parts.push(failed(state.comparisonError));
  else {
    const [own, wanted] = [state.sheet.character.level, state.target.character.level];
    if (wanted < own - 5) parts.push(el("p", "notice warn", `This build is level ${wanted} and you are level ${own}: it shows what to have at that level, not what to give up.`));
    parts.push(state.comparison ? renderCompare(state.comparison, go) : loading("Comparing…"));
  }
  swap(comparePage, ...parts);
  return comparePage;
}

function treeContent() {
  const diff = Boolean(state.target);
  const data = diff ? state.comparison?.tree : state.liveTree;
  const error = diff ? state.comparisonError : state.liveTreeError;
  if (error) return failed(error);
  if (!data) {
    if (diff && state.comparison) return empty("tree", "No passive tree to compare");
    return loading("Reading the passive tree…");
  }
  if (treeTab.data !== data) treeTab = { data, node: renderTree(data, diff ? buildName(state.target) : null) };
  return treeTab.node;
}

/** What a page that needs the player's character shows without it. */
function noCharacter() {
  if (!state.fatal) return loading("Reading your character…");
  if (setup.lacksPob()) return empty("character", "Path of Building 2 is missing", button("action primary", "See what to do", () => go("home")));
  return empty("character", "Load your character first", button("action primary", "Load my character", openSource));
}

/** Gear and Skills: the player's or the target's, on a switch once there are two; each page gets the other one to compare. */
function oneOfTwo(page) {
  if (!state.target) return page(state.sheet, "live", null);
  const options = [
    ...(state.sheet ? [{ id: "live", label: "You", icon: "character" }] : []),
    { id: "target", label: "Target", icon: "target" },
  ];
  const current = state.sheet ? state.view : "target";
  const change = segments("Whose", options, current, (view) => {
    state.view = view;
    renderContent();
    content.querySelector(".whose .active")?.focus();
  });
  change.classList.add("whose");
  const [shown, other] = current === "target" ? [state.target, state.sheet] : [state.sheet, state.target];
  return el("div", "stack", el("div", "", change), page(shown, current, other));
}

function activeContent() {
  switch (state.active) {
    case "home":
      if (state.sheet) upgrades.show(state.sheet);
      return home.show(state);
    case "tree":
      return treeContent();
    case "skills":
      return oneOfTwo(renderSkills);
    case "items":
      return oneOfTwo((sheet, view, other) => renderItems(sheet, view === "live" ? { go, canReplace: (slot) => canReplace(sheet, slot) } : null, other));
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
    case "more":
      return renderMore(go);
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
      return failed(`Unknown page ${state.active}`);
  }
}

function renderContent() {
  content.className = state.active === "tree" ? "fill" : "";
  const ofTarget = state.target && ["items", "skills"].includes(state.active);
  if (!state.sheet && !ofTarget && NEEDS_CHARACTER.includes(state.active)) swap(content, noCharacter());
  // The same page drawn again, after a save for instance: the keyboard stays where it was.
  else (content.dataset.shows === state.active ? renew : swap)(content, activeContent());
  content.dataset.shows = state.active;
}

function renderAll() {
  showNotices();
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
    if ((missing || state.comparisonStale) && !pending.comparison) loadComparison();
  } else if (!target && active === "tree") {
    const missing = !state.liveTree && !state.liveTreeError;
    if ((missing || state.liveTreeStale) && !pending.liveTree) loadLiveTree();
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
  pending.liveTree = true;
  let tree = null;
  let failure = null;
  try {
    tree = await invoke("get_live_tree");
  } catch (error) {
    failure = String(error);
  }
  if (request !== latest.liveTree) return;
  pending.liveTree = false;
  state.liveTreeStale = false;
  // The same allocated nodes: keep the object, so the drawing (zoom, pan, pin) is kept.
  state.liveTree = sameTree(state.liveTree, tree) ? state.liveTree : tree;
  state.liveTreeError = failure;
  if (state.active === "tree") renderContent();
}

async function loadComparison() {
  if (!state.target) return;
  const request = ++latest.comparison;
  pending.comparison = true;
  state.comparisonError = null;
  let fresh = null;
  try {
    fresh = await invoke("get_comparison");
    if (!fresh) state.comparisonError = "The engine has no target to compare with. Load the target again.";
  } catch (error) {
    state.comparisonError = String(error);
  }
  if (request !== latest.comparison) return;
  pending.comparison = false;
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
  pending.comparison = false;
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
  showNotices();
}

/** These commands can run before the app state exists; every sheet refresh retries them. */
function retryStartupReads() {
  if (!liveSourceKnown) loadLiveSource();
  if (!settingsStatusKnown) showSettingsWarning();
  if (!keysKnown) readKeys();
}

async function refresh() {
  const request = ++latest.sheet;
  try {
    const fresh = await invoke("get_character_sheet");
    if (request !== latest.sheet) return;
    state.sheet = fresh;
    state.fatal = null;
  } catch (error) {
    if (request !== latest.sheet) return;
    state.sheet = null;
    state.fatal = String(error);
    await refreshTarget();
    if (request === latest.sheet) renderAll();
    retryStartupReads();
    return;
  }
  retryStartupReads();
  // The live tree may belong to the build that was just replaced: reread it, and keep
  // drawing the old one until the new one arrives.
  latest.liveTree++;
  pending.liveTree = false;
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
window.__TAURI__.event.listen("stash-updated", () => {
  stash.changed();
  home.played();
});
window.__TAURI__.event.listen("army-updated", () => army.changed());
window.__TAURI__.event.listen("keys-updated", () => {
  readKeys();
  army.changed();
});
window.__TAURI__.event.listen("guide-updated", () => {
  guide.changed();
  home.played();
});
refresh();
