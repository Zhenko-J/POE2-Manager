// Target build bar: paste a PoB2 code, a build link or the path of a .build file, Load, Clear. The link is only
// fetched when the user clicks Load (the app downloads it, never the page).

/** Whether the remembered source is short enough to show: a link or a path, not a code. */
const isShown = (source) => source.length < 400 && /^http|^[^<{]*\.build"?$/i.test(source);

/**
 * Wires the bar built under `root` (see settings.js). `onChange()` runs after the target was set or cleared; `invoke` calls a
 * Tauri command. Returns `show(source, error)` to reflect the remembered source.
 */
export function setupTargetBar(root, invoke, onChange) {
  const input = root.querySelector("#target-input");
  const load = root.querySelector("#target-load");
  const clear = root.querySelector("#target-clear");
  const status = root.querySelector("#target-status");
  let edited = false; // the player is writing another one

  function say(text, kind = "") {
    status.textContent = text;
    status.className = kind ? `status ${kind}` : "status";
  }

  function show(source, error) {
    if (!edited) input.value = source && isShown(source) ? source : "";
    input.placeholder = source
      ? `Target loaded from a pasted code (${source.length.toLocaleString("en-US")} characters). Paste another to replace it.`
      : "PoB2 code, build link or .build file path";
    clear.disabled = !source;
    if (error) say(error.split("\n")[0].slice(0, 120), "error");
    else say("");
  }

  async function submit(text, busy) {
    load.disabled = clear.disabled = true;
    say(busy);
    let message = null;
    let kind = "error";
    let refreshed = false;
    try {
      try {
        const outcome = await invoke("set_target", { source: text });
        edited = false;
        if (outcome.warning) {
          message = outcome.warning;
          kind = "warn";
        }
      } catch (error) {
        message = String(error);
      }
      // Refresh on every path: a refused Load keeps the previous target, and the page must
      // show the engine's state, not guess it.
      await onChange();
      refreshed = true;
    } finally {
      load.disabled = false;
      // `show` sets Clear from the engine's state; if the refresh failed, do not leave it stuck.
      if (!refreshed) clear.disabled = false;
    }
    if (message) say(message.split("\n")[0].slice(0, 200), kind);
  }

  load.addEventListener("click", () => {
    const text = input.value.trim();
    if (text) submit(text, "Loading target…");
    else say("Paste a PoB2 code, a build link or a file path first", "warn");
  });
  clear.addEventListener("click", () => submit("", "Clearing…"));
  input.addEventListener("input", () => {
    edited = true;
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") load.click();
  });
  clear.disabled = true;
  return show;
}
