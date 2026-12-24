// One of the two builds of the page `compare`: a field where anything can be pasted, or the build
// once it is read. The nodes are made once and updated in place: a refresh of the page must not
// take away what the player is typing.

import { button, el, swap } from "./dom.js";
import { ageOf } from "./market-sort.js";
import { gemTile, working } from "./tiles.js";

const INVITE = "Paste a code or a link";
const FILE_LIMIT = 20_000_000; // characters: a build is a hundred times smaller

const age = (seconds) => ageOf(new Date(seconds * 1000).toISOString(), Date.now());

/** A name written by a player: never translated. */
function ownWords(tag, className, text) {
  const node = el(tag, className, text);
  node.translate = false;
  node.dir = "auto";
  return node;
}

/** Where the build comes from, in one small line. */
function origin({ source, sheet }) {
  const saved = source?.kind === "folder" ? sheet.build_file : null;
  const name = saved?.name ?? source?.name;
  const time = saved?.modified_unix ?? source?.time;
  const line = el("div", "muted small slot-origin", name ? ownWords("span", "", name) : el("span", "", source?.kind === "code" ? "Pasted code" : ""));
  if (time) line.append(" · ", el("span", "", age(time)));
  return line;
}

/** Who the build is: class, level and main skill. */
function identity(known) {
  const { class_name: klass, ascendancy, level, main_skill: skill } = known.sheet.character;
  const facts = el("div", "slot-facts", el("span", "", `Level ${level}`));
  if (skill) facts.append(" · ", el("span", "character-skill", skill));
  const text = el("div", "slot-text", el("div", `character-class cls-${klass.toLowerCase()}`, ascendancy ?? klass), facts, origin(known));
  return [...(skill ? [gemTile(skill)] : []), text];
}

/**
 * Creates the card. `load(source, name)` and `chooseStep(step)` ask the app and return its warning, or
 * throw the sentence to show; `load` also takes the name of the file the text comes from, or null.
 * `help`: where to find a build, one line per site. Without `chooseStep` the steps of the build are
 * not offered. `ownSave`: the card can go back to the last save of Path of Building; `removable`: it
 * can be emptied. `onEnd(loaded)` runs when the app has answered, `loaded` when another build is now
 * on screen.
 */
export function createSlot({ title, help, ownSave = false, removable = false, load, chooseStep, onEnd }) {
  let known = { sheet: null, error: null, source: null, loading: true };
  let editing = false; // the player asked for the field although there is a build
  let busy = false;
  let asked = false; // the player chose something here: from then on a failure is said
  let typed = false; // written by hand: nothing loads before Enter or the button
  let refused = false; // the app could not read what the field holds
  let message = null; // { text, kind }

  const input = el("input", "text-input slot-input");
  Object.assign(input, { type: "text", autocomplete: "off", spellcheck: false, placeholder: INVITE });
  input.setAttribute("aria-label", `${title}: ${INVITE}`);
  const go = button("action primary", "Load");
  go.type = "submit";
  const picker = el("input");
  Object.assign(picker, { type: "file", accept: ".build,.xml,.txt", hidden: true });
  const openFile = button("action", "Open a file…", () => picker.click());
  const useSave = button("link", "Use my last Path of Building save", () => read(""));
  // The file button stays beside the field: some sites only give a file.
  const form = el("form", "slot-form", input, go, openFile, picker);
  const hint = el("p", "muted small slot-hint", "Path of Building code, pobb.in, poe.ninja, .build file");
  const where = el("details", "small slot-help", el("summary", "", "Where do I find it?"), el("ul", "", ...help.map((line) => el("li", "", line))));
  const stillUsed = el("p", "muted small slot-still", "Still in use");
  const reading = working("Reading…");
  const said = el("p", "slot-message");
  said.setAttribute("role", "alert");
  const build = el("div", "slot-build");
  const steps = el("select", "action");
  steps.translate = false;
  steps.dir = "auto";
  const stepRow = el("label", "slot-steps", el("span", "muted", "Step"), steps);
  const change = button("link", "Replace", () => open());
  const cancel = button("link", "Cancel", close);
  const remove = button("link", "Remove", () => read(""));
  const node = el(
    "section",
    "card slot",
    el("div", "slot-head", el("h2", "slot-title", title), change, cancel, ...(removable ? [remove] : [])),
    form,
    reading,
    said,
    hint,
    ...(ownSave ? [useSave] : []),
    where,
    stillUsed,
    build,
    stepRow,
  );
  node.setAttribute("aria-label", title);
  node.tabIndex = -1; // takes the keyboard when the field it was in goes away

  function drawBuild() {
    swap(build, ...(known.sheet ? identity(known) : []));
    const names = (chooseStep && known.sheet?.steps) || [];
    stepRow.hidden = names.length < 2;
    const option = (name) => Object.assign(el("option", "", name), { value: name });
    // The list stays when it is the same: it can be open under the player's hand.
    if (names.join("\n") !== [...steps.options].map((one) => one.value).join("\n")) swap(steps, ...names.map(option));
    // On none of them when the build was saved between two steps: each one can then be chosen.
    steps.selectedIndex = names.indexOf(known.sheet?.step);
  }

  function draw() {
    const filled = known.sheet !== null;
    const asking = !filled || editing;
    const wait = busy || known.loading;
    form.hidden = !asking;
    input.disabled = openFile.disabled = useSave.disabled = steps.disabled = wait;
    go.hidden = !typed || wait || !input.value.trim();
    useSave.hidden = !asking || (known.source?.kind === "folder" && filled);
    reading.hidden = !wait;
    build.hidden = !filled;
    where.hidden = !asking || wait;
    stillUsed.hidden = !(asking && filled) || wait;
    if (asking) stepRow.hidden = true;
    change.hidden = asking || wait;
    cancel.hidden = !(filled && editing) || wait;
    // A target that can no longer be read must be possible to forget.
    remove.hidden = wait || editing || !(filled || known.error);
    const failure = known.error && (asked || !known.quiet) ? { text: known.error, kind: "error" } : null;
    const told = wait ? null : (message ?? failure);
    said.hidden = !told;
    said.textContent = told?.text ?? "";
    said.className = `slot-message ${told?.kind ?? ""}`;
    hint.hidden = !asking || wait || Boolean(told); // one line under the field at a time
    node.classList.toggle("vacant", !filled);
    node.classList.toggle("asking", asking && filled);
    node.classList.toggle("busy", wait);
  }

  /** Runs `ask`, with the field closed meanwhile; the keyboard comes back where it was. */
  async function run(ask) {
    if (busy) return false;
    const used = node.contains(document.activeElement) ? document.activeElement : null;
    busy = asked = true;
    message = null;
    draw();
    let done = true;
    try {
      const warning = await ask();
      if (warning) message = { text: warning, kind: "warn" };
    } catch (error) {
      message = { text: String(error), kind: "error" };
      done = false;
    }
    busy = false;
    if (done) editing = false;
    drawBuild();
    draw();
    // Not when the player has gone to the other card meanwhile.
    if (used && document.activeElement === document.body) (used.offsetParent ? used : node).focus({ preventScroll: true });
    return done;
  }

  /** Loads `source`; `name`: the file it comes from. */
  async function read(source, name = null) {
    if (await run(() => load(source, name))) {
      input.value = "";
      typed = false;
      draw();
      if (!known.sheet) input.focus({ preventScroll: true }); // emptied: ready for the next one
      onEnd(known.sheet !== null);
    } else {
      refused = true;
      if (document.activeElement === input) input.select();
      onEnd(false);
    }
  }

  async function readFile(chosen) {
    const text = await chosen.slice(0, FILE_LIMIT).text();
    if (text.trim()) await read(text, chosen.name);
    else {
      message = { text: "This file is empty.", kind: "error" };
      draw();
    }
  }

  function open() {
    if (known.sheet) editing = true;
    message = null;
    draw();
    input.focus({ preventScroll: true });
  }

  function close() {
    editing = typed = false;
    input.value = "";
    message = null;
    drawBuild();
    draw();
    change.focus({ preventScroll: true });
  }

  input.addEventListener("paste", (event) => {
    const [copied] = event.clipboardData.files;
    const text = event.clipboardData.getData("text/plain");
    if (!text.trim() && !copied) return;
    event.preventDefault();
    if (!text.trim()) {
      readFile(copied);
      return;
    }
    // Added to what is being typed; what was refused is replaced. The text itself is sent, not the
    // field's: a field drops the line breaks.
    const whole = typed && !refused ? input.value.slice(0, input.selectionStart) + text + input.value.slice(input.selectionEnd) : text;
    input.value = whole;
    typed = false;
    read(whole);
  });
  input.addEventListener("input", () => {
    typed = true;
    refused = false;
    message = null;
    draw();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && editing) close();
  });
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    if (input.value.trim()) read(input.value);
  });
  picker.addEventListener("change", () => {
    const [chosen] = picker.files;
    picker.value = ""; // the same file can be chosen again
    if (chosen) readFile(chosen);
  });
  steps.addEventListener("change", async () => {
    await run(() => chooseStep(steps.value));
    onEnd(false);
  });

  return {
    node,
    /** Whether the app is reading a build for this card. */
    isBusy: () => busy,
    /**
     * Shows what the app holds: `{ sheet, error, source, loading, quiet }`. `quiet`: having no
     * build is normal, so why is only said to a player who asked.
     */
    show(next) {
      // A build that comes by itself does not take the place of what the player is writing.
      if (!known.sheet && next.sheet && input.value && !busy) editing = true;
      const same = next.sheet === known.sheet && next.source === known.source;
      known = next;
      if (!same) drawBuild();
      draw();
    },
    /** Shows the field, ready for a paste. */
    open,
    /** Same, only when the card is empty and the keyboard is not used elsewhere. */
    invite() {
      const free = document.activeElement === document.body || document.activeElement?.classList.contains("slot");
      if (!known.sheet && !busy && free) input.focus({ preventScroll: true });
    },
  };
}
