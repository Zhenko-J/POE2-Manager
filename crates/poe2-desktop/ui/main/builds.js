// The page `compare`: the player's character and the build to reach, side by side, each in a card
// where anything can be pasted; under them the comparison, or the only build there is.

import { createLook } from "./build-look.js";
import { createSlot } from "./build-slot.js";
import { createComparison } from "./compare.js";
import { canReplace } from "./upgrades.js";
import { el, failed, swap } from "./dom.js";
import { arrow, working } from "./tiles.js";

const LEVELS_BEHIND = 5; // a target this far below the player is a step already passed
const LEVELS_AHEAD = 10; // a target this far above the player is not for now

/** What to know before reading the comparison, or null. A build has one level for all its steps. */
function caution({ character: mine }, { character: wanted, steps }, stepChosen) {
  if (mine.class_name !== wanted.class_name) return `Not the same class: you are ${mine.class_name}, the target is ${wanted.class_name}.`;
  if (wanted.level < mine.level - LEVELS_BEHIND) return `The target is level ${wanted.level}, you are level ${mine.level}: keep what is already better.`;
  if (wanted.level <= mine.level + LEVELS_AHEAD) return null;
  if (steps.length > 1 && !stepChosen) return `The target is level ${wanted.level}, you are level ${mine.level}: look for an earlier step in the list “Step”.`;
  return `The target is level ${wanted.level}, you are level ${mine.level}: some of it is for later.`;
}

/**
 * Creates the page. `ctx`: `{ go(page, source), setup, onReplaced() }`; `onReplaced` runs when a
 * build was replaced, before the new one is read. `show(state)` takes the state of main.js: `read`
 * is the number of the last reading of both builds, `changeRead` of the last change of build it holds.
 */
export function createBuilds(invoke, { go, setup, onReplaced }) {
  let now = { sheet: null, target: null, fatal: null, targetError: null, comparison: null, comparisonError: null, read: 0, changeRead: 0 };
  let sources = {}; // `live` and `target`: undefined until the app has said
  let drawn = 0; // `read` at the last drawing
  let waiting = []; // `{ change, done }`: to call once this change of build is on screen

  /** Asks the app for another build; ends when it is on screen. */
  async function replace(which, command, args) {
    const { source, warning, change } = await invoke(command, args);
    sources = { ...sources, [which]: source };
    onReplaced();
    // The app says "sheet-updated", main.js reads both builds again and calls `show`.
    if (now.changeRead < change) await new Promise((done) => waiting.push({ change, done }));
    return warning;
  }

  /** A card has its answer: the other one is next when it is empty, and the measures can go on. */
  function ended(loaded, other) {
    if (loaded) other.invite();
    draw();
  }

  const mine = createSlot({
    title: "My character",
    help: ["Path of Building 2: “Import/Export Build”, “Generate”, “Copy”", "poe.ninja: open your character, copy its Path of Building code"],
    ownSave: true,
    load: (source, name) => replace("live", "set_live_source", { source, name }),
    onEnd: (loaded) => ended(loaded, target),
  });
  const target = createSlot({
    title: "Target build",
    help: ["pobb.in, poe.ninja: copy the link of the build", "Mobalytics: press “Copy Code”", "Maxroll: press “Download Build File”, then open that file here"],
    removable: true,
    load: (source, name) => replace("target", "set_target", { source, name }),
    chooseStep: (step) => replace("target", "set_target_step", { step }),
    onEnd: (loaded) => ended(loaded, mine),
  });
  const look = createLook(invoke);
  const comparison = createComparison(invoke, { go, canMeasure: () => !mine.isBusy() && !target.isBusy(), canReplace: (slot) => canReplace(now.sheet, slot) });

  const missing = el("div");
  const below = el("div", "builds-below");
  const node = el("div", "builds", missing, el("div", "slots", mine.node, arrow(), target.node), below);

  async function readSources() {
    const ask = (command) => invoke(command).catch((error) => {
      console.error(command, error); // the app may still be starting: asked again after the first sheet
      return undefined;
    });
    const [live, wanted] = await Promise.all([ask("get_live_source"), ask("get_target_source")]);
    sources = { live, target: wanted };
    draw();
  }

  function under() {
    if (!now.sheet || !now.target) {
      comparison.forget();
      const next = (text) => el("p", "muted builds-next", text);
      if (now.sheet) return [next("Add a target build to see what to change first."), look.show("live", now.sheet)];
      return now.target ? [next("Add your character to see what to change first."), look.show("target", now.target)] : [];
    }
    if (now.comparisonError) return [el("section", "panel", failed(now.comparisonError))];
    if (!now.comparison) {
      comparison.forget();
      return [working("Comparing…")];
    }
    const warning = caution(now.sheet, now.target, sources.target?.step_chosen);
    return [...(warning ? [el("p", "notice warn builds-caution", warning)] : []), comparison.show(now.comparison, now.sheet.character.level)];
  }

  function draw() {
    const starting = now.read === 0;
    mine.show({ sheet: now.sheet, error: now.fatal, source: sources.live, loading: starting && !now.sheet && !now.fatal, quiet: (sources.live?.kind ?? "folder") === "folder" });
    target.show({ sheet: now.target, error: now.targetError, source: sources.target, loading: starting && sources.target !== null && !now.target, quiet: false });
    swap(missing, ...(setup.lacksPob() ? [setup.missing()] : []));
    swap(below, ...under());
    comparison.measure();
  }

  readSources();

  return {
    /** The page for the `state` of main.js. */
    show(state) {
      now = state;
      const fresh = now.read !== drawn;
      drawn = now.read;
      draw();
      if (fresh) {
        waiting.filter(({ change }) => now.changeRead >= change).forEach(({ done }) => done());
        waiting = waiting.filter(({ change }) => now.changeRead < change);
        readSources();
      }
      // The page is put in place after this: only then can the measures start.
      queueMicrotask(() => comparison.measure());
      return node;
    },
    /** Opens the field of "live" or "target". */
    open: (which) => (which === "live" ? mine : target).open(),
  };
}
