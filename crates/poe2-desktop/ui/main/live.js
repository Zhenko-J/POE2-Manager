// Live source bar: where the live character comes from. Either the game's own `.build`
// file (type its path; the app reads it and reloads it when the game rewrites it) or,
// with the field empty, the PoB2 builds folder. The page never reads the file itself.

/**
 * Wires the bar built under `root` (see settings.js). `onChange()` runs after the source was set; `invoke` calls a Tauri
 * command. Returns `show(source)` to reflect the source the engine is on.
 */
export function setupLiveSourceBar(root, invoke, onChange) {
  const input = root.querySelector("#live-input");
  const useFile = root.querySelector("#live-use-file");
  const usePob2 = root.querySelector("#live-use-pob2");
  const status = root.querySelector("#live-status");
  const attribute = root.querySelector("#live-attribute");

  function say(text, kind = "") {
    status.textContent = text;
    status.className = kind ? `status ${kind}` : "status";
  }

  // True once the user typed a path or picked a rule: a late answer from the app must not
  // overwrite it (see `show(source, { initial: true })`).
  let touched = false;
  input.addEventListener("input", () => {
    touched = true;
  });
  attribute.addEventListener("change", () => {
    touched = true;
  });

  /** The app's answer is not known yet (it can still be starting). */
  function showUnknown() {
    usePob2.disabled = true;
    say("Live source unknown: the app is still starting", "warn");
  }

  /** Shows `source`. With `initial`, a field the user already touched is left alone. */
  function show(source, { initial = false } = {}) {
    if (!source) {
      showUnknown();
      return;
    }
    if (initial && touched) return;
    const path = source.game_build ?? "";
    input.value = path;
    attribute.value = source.attribute_choice ?? "auto";
    touched = false;
    usePob2.disabled = !path;
    say(path ? "Live character: game .build file" : "Live character: PoB2 builds folder");
  }

  async function apply(path, busy) {
    useFile.disabled = usePob2.disabled = true;
    say(busy);
    let message = null;
    let kind = "error";
    try {
      const outcome = await invoke("set_live_source", { path });
      show(outcome.source);
      if (outcome.warning) {
        message = outcome.warning;
        kind = "warn";
      }
    } catch (error) {
      // A refused source leaves the previous live character in place: say so.
      message = `${String(error).split("\n")[0].slice(0, 200)} (the previous live character is kept)`;
      usePob2.disabled = !input.value;
    }
    useFile.disabled = false;
    await onChange();
    if (message) say(message, kind);
  }

  attribute.addEventListener("change", async () => {
    say("Recomputing the live character…");
    try {
      const outcome = await invoke("set_attribute_choice", { choice: attribute.value });
      show(outcome.source);
      if (outcome.warning) say(outcome.warning, "warn");
    } catch (error) {
      say(String(error).split("\n")[0].slice(0, 200), "error");
      await onChange();
    }
  });

  useFile.addEventListener("click", () => {
    const path = input.value.trim();
    if (path) apply(path, "Loading the .build file…");
    else say("Type the path of the .build file first (or use the PoB2 folder)", "warn");
  });
  usePob2.addEventListener("click", () => apply("", "Switching to the PoB2 folder…"));
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") useFile.click();
  });
  return show;
}
