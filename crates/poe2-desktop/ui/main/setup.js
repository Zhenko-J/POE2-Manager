// What a fresh installation needs: Path of Building 2, and the new versions of the app (ADR-0017).

import { button, el } from "./dom.js";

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

  /** The folder field, with the result of what was tried. */
  function folderPart() {
    const status = el("p", "status small");
    const folder = el("input", "text-input");
    Object.assign(folder, { type: "text", spellcheck: false, dir: "ltr", placeholder: "Folder of Path of Building 2", value: setup?.pob_found ? setup.pob : "" });
    folder.setAttribute("aria-label", "Folder of Path of Building 2");
    const use = async (path) => {
      status.className = "status small";
      status.textContent = "Looking for Path of Building 2…";
      try {
        await invoke("set_pob_folder", { folder: path });
        status.textContent = "Found: the app starts again.";
      } catch (error) {
        status.className = "status small error";
        status.textContent = failure(error);
      }
    };
    return { status, folder, use };
  }

  function missingPanel() {
    const { status, folder, use } = folderPart();
    return el(
      "section",
      "panel setup-missing",
      el("h2", "panel-title", "One thing is missing: Path of Building 2"),
      el("p", "", "This free program does all the calculations. The app uses the one installed on this computer and never changes it."),
      el(
        "ol",
        "setup-steps",
        el("li", "", el("span", "", "Download it and install it, with the choices it proposes."), " ", button("action primary", "Open the download page", () => invoke("open_pob_page").catch((error) => { status.textContent = failure(error); }))),
        el("li", "", el("span", "", "Come back here."), " ", button("action", "It is installed: look for it", () => use(""))),
      ),
      el("details", "", el("summary", "muted", "It is already installed somewhere else"), el("div", "setting-row", folder, button("action", "Use this folder", () => use(folder.value)))),
      status,
    );
  }

  function newsPanel() {
    const status = el("p", "status small");
    const install = button("action primary", "Install it now", async () => {
      install.disabled = true;
      status.className = "status small";
      status.textContent = "Downloading… the app closes, then comes back by itself.";
      try {
        await invoke("install_update");
      } catch (error) {
        status.className = "status small error";
        status.textContent = failure(error);
        install.disabled = false;
      }
    });
    return el("section", "panel todo", el("h2", "panel-title", `Version ${version} of the app is ready`), el("p", "muted", "It takes about a minute. Close the game first."), el("div", "setting-row", install), status);
  }

  return {
    load,
    /** Whether the app has no Path of Building 2 to compute with. */
    lacksPob: () => setup !== null && !setup.pob_found,

    /** The way out when Path of Building 2 is missing. */
    missing: () => (missingNode ??= missingPanel()),

    /** The newer version to install, or null. */
    news: () => newsNode,

    /** The section of the settings. */
    section() {
      const node = el("section", "panel", el("h2", "panel-title", "Installation"));
      const { status, folder, use } = folderPart();
      const about = el("p", "muted small");
      const box = el("input");
      box.type = "checkbox";
      box.addEventListener("change", async () => {
        try {
          await invoke("set_look_for_updates", { on: box.checked });
        } catch (error) {
          status.className = "status small error";
          status.textContent = failure(error);
        }
      });
      const updates = el("label", "loot-tick", box, el("span", "", "Look for a new version at each start"));
      node.append(
        el("div", "setting-row", el("span", "setting-label", "Path of Building 2"), folder, button("action", "Use this folder", () => use(folder.value)), button("action", "Look for it", () => use(""))),
        updates,
        about,
        status,
      );
      return {
        node,
        show() {
          if (!setup) return;
          folder.value = setup.pob;
          box.checked = setup.look_for_updates;
          updates.hidden = !setup.updates;
          about.textContent = setup.updates ? `Version ${setup.version}` : `Version ${setup.version} · built from the sources, it does not update itself`;
        },
      };
    },
  };
}
