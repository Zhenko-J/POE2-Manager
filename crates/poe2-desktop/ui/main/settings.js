// Settings tab: language, keys, the attribute rule for attribute passives, prices, pictures, AI
// and installation. The builds themselves are chosen on their own page (builds.js).
// The panel is built once and re-attached on each visit, so what was typed is kept.

import { aiSection } from "./ai-setting.js";
import { el } from "./dom.js";
import { keysSection } from "./keys-setting.js";
import { languageSection } from "./language-setting.js";
import { pictureSection } from "./picture-setting.js";
import { pricesSection } from "./prices.js";

const ATTRIBUTES = [["auto", "Auto"], ["str", "Strength"], ["dex", "Dexterity"], ["int", "Intelligence"]];

/** Which attribute the attribute passives of the game's `.build` file give: the file does not say. */
function attributeSection(invoke) {
  const select = el("select", "action", null, ...ATTRIBUTES.map(([value, label]) => Object.assign(el("option", "", label), { value })));
  select.id = "live-attribute";
  select.title = "Auto: the target build's choice where it has the node, else the class's main attribute";
  const label = el("label", "setting-label", "Attribute passives");
  label.htmlFor = select.id;
  const status = el("span", "status");
  let saved = null; // the choice the app holds; null: not known yet
  let touched = false; // a late answer must not undo what the player just chose

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status ${kind}`.trim();
  }

  function show(source, { initial = false } = {}) {
    if (!source || (initial && touched)) return;
    saved = source.attribute_choice ?? "auto";
    select.value = saved;
  }

  select.addEventListener("change", async () => {
    touched = true;
    select.disabled = true;
    say("Recomputing…");
    try {
      // The app then emits "sheet-updated": the rest of the window follows by itself.
      const { source, warning } = await invoke("set_attribute_choice", { choice: select.value });
      show(source);
      say(warning ?? "", "warn");
    } catch (error) {
      select.value = saved ?? "auto";
      say(String(error).split("\n")[0].slice(0, 200), "error");
    }
    select.disabled = false;
  });

  const node = el(
    "section",
    "panel",
    el("h2", "panel-title", "Attribute passives"),
    el("div", "setting-row", label, select, status),
    el("p", "muted small", "The game's file does not say which attribute each attribute passive gives."),
  );
  return { node, show };
}

/**
 * Builds the settings. `onAiChange(settings)` runs with the AI settings now saved, `onKeys(keys)`
 * with the keys in use. `installation`: the section made by setup.js.
 */
export function createSettings(invoke, { installation, onAiChange, onKeys }) {
  const keys = keysSection(invoke, onKeys);
  const prices = pricesSection(invoke);
  const attribute = attributeSection(invoke);
  const parts = { language: languageSection(invoke), keys: keys.node, live: attribute.node, prices: prices.node, pictures: pictureSection(invoke), ai: aiSection(invoke, onAiChange), installation };
  return {
    node: el("div", "settings-tab", null, ...Object.values(parts)),
    /** Shows the choice held in the answer of `get_live_source`. */
    showLive: attribute.show,
    readKeys: keys.read,
    readPrices: prices.read,
    /** Brings a section into view: a name of `parts`. */
    reveal(section) {
      parts[section]?.scrollIntoView({ block: "start" });
    },
  };
}
