// What a fresh installation needs: Path of Building 2, and the new versions of the app (ADR-0017).

import { button, el, fold, help, iconButton, onOff, option } from "./dom.js";
import { icon } from "./icons.js";

const failure = (error) => String(error).slice(0, 300);

/** Creates it; `onNews()` runs when something to show has changed. */
export function createSetup(invoke, onNews) {
  let setup = null; // the answer of get_setup
  let version = null; // a newer version
  let looked = false;
  // Drawn once: the page around them is drawn again at any time, while the player types or waits.
  let missingNode = null;
  let newsNode = null;

  async function load() {
    try {
      setup = await invoke("get_setup");
    } catch (error) {
      console.error("cannot read the installation", error);
      return;
    }
    onNews();
    if (looked || !setup.updates || !setup.look_for_updates) return;
    looked = true;
    try {
      version = await invoke("look_for_update");
      if (!version) return;
      newsNode = newsPanel();
      onNews();
    } catch (error) {
      console.error("cannot look for a new version", error); // offline: nothing to say
    }
  }

  /** The folder field, with the result of what was tried. `use` answers whether it was found. */
  function folderPart() {
    const status = el("p", "status small");
    status.setAttribute("role", "status");
    const say = (text, bad) => {
      status.className = `status small${bad ? " error" : ""}`;
      status.textContent = text;
    };
    const folder = el("input", "text-input");
    Object.assign(folder, { type: "text", spellcheck: false, dir: "ltr", placeholder: "Folder of Path of Building 2", value: setup?.pob_found ? setup.pob : "" });
    folder.setAttribute("aria-label", "Folder of Path of Building 2");
    async function use(path) {
      say("Looking for Path of Building 2…");
      try {
        await invoke("set_pob_folder", { folder: path });
        say("Found: the app starts again.");
        return true;
      } catch (error) {
        say(failure(error), true);
        return false;
      }
    }
    folder.addEventListener("keydown", (event) => event.key === "Enter" && use(folder.value));
    return { status, folder, use, say };
  }

  function missingPanel() {
    const { status, folder, use, say } = folderPart();
    const elsewhere = fold("Already installed elsewhere", el("div", "row", folder, button("action", "Use this folder", () => use(folder.value))));
    const step = (number, text, action) => el("li", "setup-step", el("span", "setup-number", number), el("span", "", text), action);
    return el(
      "section",
      "panel setup-missing",
      el("h2", "setup-title", el("span", "", "Path of Building 2 is missing"), help("This free program does all the calculations. The app uses the one installed on this computer and never changes it.")),
      el(
        "ol",
        "setup-way",
        step("1", "Download and install it", button("action primary", "Open the download page", () => invoke("open_pob_page").catch((error) => say(failure(error), true)))),
        step("2", "Come back here", button("action", "Look for it", async () => {
          if (!(await use(""))) elsewhere.open = true; // not in the usual places: the player says where
        })),
      ),
      status,
      elsewhere,
    );
  }

  function newsPanel() {
    const status = el("span", "muted small", "Close the game first");
    status.setAttribute("role", "status");
    const install = button("action primary", "Install it now", async () => {
      install.disabled = true;
      status.className = "muted small";
      status.textContent = "Downloading… the app closes, then comes back by itself.";
      try {
        await invoke("install_update");
      } catch (error) {
        status.className = "negative small";
        status.textContent = failure(error);
        install.disabled = false;
      }
    });
    return el("section", "panel also", icon("upgrade"), el("div", "row also-text", el("b", "", `Version ${version} of the app is ready`), status), install);
  }

  return {
    load,
    /** Whether the app has no Path of Building 2 to compute with. */
    lacksPob: () => setup !== null && !setup.pob_found,

    /** The way out when Path of Building 2 is missing. */
    missing: () => (missingNode ??= missingPanel()),

    /** The newer version to install, or null. */
    news: () => newsNode,

    /** The part of the advanced settings. */
    section() {
      const { status, folder, use, say } = folderPart();
      const updates = onOff("Look for a new version at each start", null, async (on) => {
        try {
          await invoke("set_look_for_updates", { on });
          updates.show(on);
          say("");
        } catch (error) {
          say(failure(error), true);
        }
      });
      return {
        node: el(
          "section",
          "",
          option("Path of Building 2", folder, null, button("action", "Use this folder", () => use(folder.value)), iconButton("search", "Look for it", () => use(""))),
          updates.row,
          status,
        ),
        show() {
          if (!setup) return;
          folder.value = setup.pob;
          updates.show(setup.look_for_updates);
          updates.row.hidden = !setup.updates;
        },
      };
    },
  };
}
