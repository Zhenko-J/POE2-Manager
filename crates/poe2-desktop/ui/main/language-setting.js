// Settings section of the interface language. Changing it reloads the windows.

import { el, option } from "./dom.js";
import { LANGUAGES } from "./language.js";

export function languageSection(invoke) {
  const select = el("select", "action");
  select.id = "language";
  const choice = (value, label) => {
    const node = el("option", "", label);
    node.value = value;
    return node;
  };
  select.append(choice("", "Automatic (language of Windows)"));
  for (const [code, name] of LANGUAGES) {
    const node = choice(code, name);
    node.translate = false; // each language in its own words, to be found by who reads it
    node.lang = code;
    select.append(node);
  }
  const status = el("p", "status small error");
  const fail = (error) => {
    status.textContent = String(error).slice(0, 200);
  };

  select.addEventListener("change", () => invoke("set_language", { language: select.value || null }).catch(fail));
  invoke("get_language").then((code) => { select.value = code ?? ""; }).catch(fail);

  return el("section", "panel", option("Language", select), status);
}
