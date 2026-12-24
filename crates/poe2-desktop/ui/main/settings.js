// Settings tab: where the live character comes from (the game's .build file or the PoB2
// builds folder), the attribute rule for attribute passives, the target build and the prices.
// The panel is built once and re-attached on each visit, so what was typed is kept.

import { aiSection } from "./ai-setting.js";
import { button, el, fold } from "./dom.js";
import { keysSection } from "./keys-setting.js";
import { languageSection } from "./language-setting.js";
import { setupLiveSourceBar } from "./live.js";
import { pictureSection } from "./picture-setting.js";
import { pricesSection } from "./prices.js";
import { setupTargetBar } from "./target.js";

function field(id, label, ...controls) {
  const input = el("label", "setting-label", label);
  input.htmlFor = id;
  return el("div", "setting-row", null, input, ...controls);
}

function textInput(id, placeholder) {
  const input = el("input", "text-input");
  Object.assign(input, { id, type: "text", autocomplete: "off", spellcheck: false, placeholder });
  return input;
}

function liveSection() {
  const select = el("select", "action");
  select.id = "live-attribute";
  select.title = "Auto: the target build's choice where it has the node, else the class's main attribute";
  for (const [value, label] of [["auto", "Auto"], ["str", "Strength"], ["dex", "Dexterity"], ["int", "Intelligence"]]) {
    const option = el("option", "", label);
    option.value = value;
    select.append(option);
  }
  const useFile = button("action", "Use file");
  useFile.id = "live-use-file";
  const usePob2 = button("action", "Use PoB2 folder");
  usePob2.id = "live-use-pob2";
  const status = el("span", "status");
  status.id = "live-status";
  return el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Where your character comes from"),
    el("p", "muted small", "From the .build file the game writes or, with the field empty, from the build you last saved in Path of Building 2."),
    field("live-input", "The game's .build file", textInput("live-input", "Path of the game's .build file (empty: PoB2 builds folder)")),
    el("div", "setting-row", null, useFile, usePob2, status),
    field("live-attribute", "Attribute passives", select),
    el("p", "muted small", "The game's file does not say which attribute each attribute passive gives."),
  );
}

/** The build to follow: its name and, on a click once there is one, the field for another. */
function targetSection() {
  const load = button("action", "Load");
  load.id = "target-load";
  const clear = button("action", "Clear");
  clear.id = "target-clear";
  const status = el("span", "status");
  status.id = "target-status";
  const form = el(
    "div",
    "target-form",
    el("p", "muted small", "Paste a PoB2 code or a link from pobb.in or poe.ninja (poe.ninja/poe2/pob/…). A link is downloaded only when you click Load."),
    el("p", "muted small", "Mobalytics: export the build there and paste the path of the .build file. Maxroll, poe.ninja characters: copy the PoB2 code there and paste it here."),
    field("target-input", "Target build", textInput("target-input", "PoB2 code, build link or .build file path")),
    el("div", "setting-row", null, load, clear),
  );
  const another = button("action", "Follow another build", () => open(form.hidden));
  function open(on) {
    form.hidden = !on;
    another.setAttribute("aria-expanded", String(on));
    if (on) form.querySelector("#target-input").focus();
  }
  const name = el("span", "target-name");
  let shown = null;
  return {
    node: el("section", "panel target-box", el("div", "setting-row", el("h2", "panel-title", "The build you follow"), name, another), form, status),
    open,
    /** `build`: its name, null when there is none. The field stays while a build is refused. */
    show(build) {
      name.textContent = build ?? "none yet";
      another.hidden = !build;
      if (build !== shown || !build) form.hidden = Boolean(build);
      shown = build;
    },
  };
}

/** The end of the page: the version, and whose game and pictures these are (ADR-0007). */
function about(invoke) {
  const version = el("p");
  invoke("get_setup")
    .then((setup) => { version.textContent = `Version ${setup.version}${setup.updates ? "" : " · built from the sources, it does not update itself"}`; })
    .catch((error) => console.error("cannot read the version", error));
  return el(
    "footer",
    "settings-about muted small",
    version,
    el("p", "", "All pictures belong to Grinding Gear Games."),
    el("p", "", "Not affiliated with or endorsed by Grinding Gear Games."),
  );
}

/**
 * Builds the settings, and `targetNode`, shown by the "Follow a build" page. `onTargetChange()`
 * runs after the target was set or cleared, `onAiChange(settings)` with the AI settings now saved,
 * `onKeys(keys)` with the keys in use. `installation`: the section made by setup.js.
 */
export function createSettings(invoke, { installation, onTargetChange, onAiChange, onKeys }) {
  const keys = keysSection(invoke, onKeys);
  const prices = pricesSection(invoke);
  const parts = { language: languageSection(invoke), keys: keys.node, live: liveSection(), prices: prices.node, pictures: pictureSection(invoke), ai: aiSection(invoke, onAiChange), installation };
  const target = targetSection();
  const advanced = fold("Advanced", prices.league, parts.pictures, parts.ai, parts.installation);
  advanced.classList.add("panel", "settings-advanced");
  const node = el("div", "settings-tab", null, parts.language, parts.keys, parts.live, parts.prices, advanced, about(invoke));
  // The engine reloads the live character after a source change and emits "sheet-updated",
  // so the live bar only needs to show the source it is now on.
  const showLive = setupLiveSourceBar(node, invoke, async () => {});
  const showTargetBar = setupTargetBar(target.node, invoke, onTargetChange);
  return {
    node,
    showLive,
    readKeys: keys.read,
    readPrices: prices.read,
    targetNode: target.node,
    /** Shows the field for another build. */
    openTarget: () => target.open(true),
    /** `name`: what the build is, once it is loaded. */
    showTarget(source, error, name) {
      showTargetBar(source, error);
      target.show(name || null);
    },
    /** Brings a section into view, ready for the keyboard: a name of `parts`. */
    reveal(section) {
      const part = parts[section];
      if (!part) return;
      const closed = part.closest("details");
      if (closed) closed.open = true;
      part.scrollIntoView({ block: "start" });
      part.querySelector("select, input, .action")?.focus({ preventScroll: true });
    },
  };
}
