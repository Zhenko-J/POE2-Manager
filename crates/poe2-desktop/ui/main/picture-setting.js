// "Item pictures" section of the Settings tab.

import { button, el } from "./dom.js";
import { forgetItemPictures } from "./pictures.js";

/** Builds the section. `invoke` calls a Tauri command. */
export function pictureSection(invoke) {
  let on = true;
  const state = el("span", "status");
  const status = el("p", "status small");
  const toggle = button("action", "", async () => {
    try {
      await invoke("set_item_pictures_setting", { on: !on });
      on = !on;
      forgetItemPictures();
      status.textContent = "";
    } catch (error) {
      status.textContent = String(error).slice(0, 200);
      status.className = "status small error";
    }
    show();
  });
  function show() {
    toggle.textContent = on ? "Turn off" : "Turn on";
    state.textContent = on ? "On" : "Off";
  }
  invoke("get_item_pictures_setting")
    .then((value) => {
      on = value;
      show();
    })
    .catch((error) => console.error("cannot read the picture setting", error));
  show();
  return el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Item pictures"),
    el("p", "muted", "Downloaded once from the public RePoE site and kept on this computer. The site sees which pictures are asked, nothing about you. The passive tree uses the pictures of your own PoB2."),
    el("p", "muted small", "All pictures belong to Grinding Gear Games. This app is not affiliated with or endorsed by them."),
    el("div", "setting-row", null, el("span", "setting-label", "Show item pictures"), toggle, state),
    status,
  );
}
