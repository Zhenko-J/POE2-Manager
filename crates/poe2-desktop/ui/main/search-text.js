// A short text for the search box of the game's stash: the player picks mods to have and mods
// to avoid, or takes the ones PoB2 finds useful for a slot, and pastes the text in the game.
// Nothing is sent to the game by the app.

import { button, el, field, fold, help, iconButton, segments, swap } from "./dom.js";
import { keyCap } from "./keys.js";
import { LANGUAGES, closest } from "./language.js";

/** The game has no Arabic, and its client of mainland China is another program. */
const GAME_LANGUAGES = LANGUAGES.filter(([code]) => code !== "ar" && code !== "zh-Hans");
/** Mods taken from the advice for a slot: more would hide everything else. */
const TAKEN = 6;
const TYPING_MS = 250;

function option(value, label) {
  const node = el("option", "", label);
  node.value = value;
  return node;
}

/** Creates the panel, closed. `invoke` calls a Tauri command. */
export function createSearchText(invoke) {
  let mods = []; // { text (English), shown, min, avoid }
  let all = false;
  let writes = 0;
  let finds = 0;
  let timer = null;

  const slots = el("select", "action");
  slots.setAttribute("aria-label", "Slot");
  const game = el("select", "action");
  game.translate = false; // each language in its own words
  game.append(...GAME_LANGUAGES.map(([code, name]) => option(code, name)));
  game.addEventListener("change", () => {
    words.value = "";
    found.replaceChildren();
    write();
  });
  const words = el("input", "text-input");
  words.type = "search";
  words.placeholder = "Find a mod";
  words.setAttribute("aria-label", "Words of a mod, as your game writes it");
  words.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(find, TYPING_MS);
  });
  const found = el("div", "search-found");
  const list = el("div", "search-mods");
  const how = el("div");
  const output = el("textarea", "text-input search-output");
  output.readOnly = true;
  output.rows = 2;
  output.dir = "ltr";
  output.setAttribute("aria-label", "Text to paste in the game");
  const length = el("span", "status");
  const status = el("p", "status");
  const copy = button("action primary", "Copy", async () => {
    try {
      await navigator.clipboard.writeText(output.value);
      say("Copied: click the search box of your stash in the game and press Ctrl+V.");
    } catch {
      output.focus();
      output.select();
      say("Press Ctrl+C to copy the selected text.");
    }
  });
  const take = button("action", "Add what helps this slot", takeSlot);
  const result = el("div", "stack", how, el("div", "search-result", output, copy, length));
  const root = fold(
    "Find items in your game's stash",
    el(
      "div", "stack",
      el("div", "row", words, slots, take, help("Choose mods, copy the text, and paste it in the search box of your stash or of a merchant: the game lights up the items that match.")),
      found,
      list,
      result,
      status,
      el("div", "row search-foot", field("Language of your game", game), el("div", "row muted", el("span", "", "Prices of a whole stash tab"), keyCap("prices"))),
    ),
  );
  root.classList.add("panel", "search-text");
  root.addEventListener("toggle", () => write(), { once: true });

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status ${kind}`.trim();
  }

  function add(texts) {
    const have = new Set(mods.map((mod) => mod.text));
    mods.push(...texts.filter((text) => !have.has(text)).map((text) => ({ text, shown: null, min: null, avoid: false })));
    write();
  }

  async function takeSlot() {
    take.disabled = true;
    say("PoB2 is testing mods on this slot…");
    try {
      const report = await invoke("get_slot_upgrades", { slotName: slots.value, goal: "balanced" });
      say(report.mods.length ? "" : "PoB2 found no mod that helps here.");
      add(report.mods.slice(0, TAKEN).map((mod) => mod.text.split("\n")[0]));
    } catch (error) {
      say(String(error).slice(0, 200), "error");
    }
    take.disabled = false;
  }

  async function find() {
    const current = ++finds;
    let lines = [];
    try {
      lines = await invoke("find_game_mods", { language: game.value, words: words.value });
    } catch (error) {
      say(String(error).slice(0, 200), "error");
    }
    if (current !== finds) return;
    found.replaceChildren(
      ...lines.map(({ shown, english }) => {
        const node = button("action", shown, () => {
          words.value = "";
          found.replaceChildren();
          add([english]);
          words.focus();
        });
        node.translate = false;
        return node;
      }),
    );
    if (!lines.length && words.value.trim()) found.replaceChildren(el("span", "muted", "No mod of the game has these words."));
  }

  function row(mod) {
    const line = el("div", "raw-line mod", mod.shown ?? mod.text);
    const name = el("div", "search-mod-name", line);
    if (mod.shown) line.translate = false;
    else name.append(el("div", "gap small", "Your game has no such line: left out."));
    const min = el("input", "text-input");
    min.type = "number";
    min.min = "0";
    min.max = "99999";
    min.placeholder = "any";
    min.value = mod.min ?? "";
    min.setAttribute("aria-label", "Smallest number");
    min.addEventListener("change", () => {
      mod.min = Math.min(99999, Math.max(0, Math.round(Number(min.value)))) || null;
      write();
    });
    const sides = [{ id: false, label: "Want" }, { id: true, label: "Avoid" }];
    const side = segments("Want", sides, mod.avoid, (avoid) => {
      mod.avoid = avoid;
      write();
    });
    const remove = iconButton("close", "Remove", () => {
      mods = mods.filter((other) => other !== mod);
      write();
    });
    return el("div", "search-mod", side, name, el("span", "muted small", "at least"), min, remove);
  }

  function draw() {
    list.replaceChildren(...mods.map(row));
    const several = mods.filter((mod) => !mod.avoid).length > 1;
    const options = [{ id: false, label: "Any wanted mod" }, { id: true, label: "All of them" }];
    const pick = (value) => {
      all = value;
      write();
    };
    swap(how, ...(several ? [segments("Any wanted mod", options, all, pick)] : []));
    result.hidden = !mods.length;
    copy.disabled = !output.value;
  }

  async function write() {
    const current = ++writes;
    const want = mods.filter((mod) => !mod.avoid);
    const avoid = mods.filter((mod) => mod.avoid);
    const sent = (entries) => entries.map(({ text, min }) => ({ text, min }));
    try {
      const written = await invoke("write_stash_search", { language: game.value, want: sent(want), avoid: sent(avoid), all });
      if (current !== writes) return;
      [...want, ...avoid].forEach((mod, index) => { mod.shown = written.lines[index]; });
      output.value = written.text;
      const long = written.length > written.max;
      length.textContent = written.text ? `${written.length} of ${written.max} characters` : "";
      length.className = long ? "status error" : "status";
      if (long) say("Too long for the search box: remove a mod.", "error");
      else if (status.classList.contains("error")) say("");
    } catch (error) {
      if (current === writes) say(String(error).slice(0, 200), "error");
    }
    if (current === writes) draw();
  }

  draw();
  invoke("get_language")
    .catch(() => null)
    .then((code) => {
      const own = code ?? closest(navigator.languages);
      game.value = GAME_LANGUAGES.some(([known]) => known === own) ? own : "en";
    });

  return {
    root,
    /** Offers the slots of the player's `sheet`. */
    show(sheet) {
      const before = slots.value;
      slots.replaceChildren(...sheet.grid_slots.map((slot) => option(slot, slot)));
      if (sheet.grid_slots.includes(before)) slots.value = before;
    },
  };
}
