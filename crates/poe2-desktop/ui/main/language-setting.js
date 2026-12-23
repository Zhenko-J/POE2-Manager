// Settings section of the interface language. Changing it reloads the windows.

import { el } from "./dom.js";
import { LANGUAGES } from "./language.js";

export function languageSection(invoke) {
  const select = el("select", "action");
  select.id = "language";
  const option = (value, label) => {
    const node = el("option", "", label);
    node.value = value;
    return node;
  };
  select.append(option("", "Automatic (language of Windows)"));
  for (const [code, name] of LANGUAGES) {
    const node = option(code, name);
    node.translate = false; // each language in its own words, to be found by who reads it
    node.lang = code;
    select.append(node);
  }
  const label = el("label", "setting-label", "Language");
  label.htmlFor = select.id;
  const status = el("p", "status small error");
  status.hidden = true;
  const fail = (error) => {
    status.textContent = String(error).slice(0, 200);
    status.hidden = false;
  };

  select.addEventListener("change", () => invoke("set_language", { language: select.value || null }).catch(fail));
  invoke("get_language").then((code) => { select.value = code ?? ""; }).catch(fail);

  return el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Language"),
    el("div", "setting-row", null, label, select),
    el("p", "muted small", "The game itself can be in any of its languages: copied items are recognised by themselves. Texts of the game shown here are the official ones, when the game has your language."),
    status,
  );
}
