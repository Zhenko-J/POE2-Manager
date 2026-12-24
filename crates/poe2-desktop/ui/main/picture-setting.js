// "Item pictures" in the Settings: whether the app downloads them.

import { el, onOff } from "./dom.js";
import { forgetItemPictures } from "./pictures.js";

/** Builds the setting. `invoke` calls a Tauri command. */
export function pictureSection(invoke) {
  const status = el("p", "status small error");
  const { row, show } = onOff(
    "Item pictures",
    "Downloaded once from the public RePoE site and kept on this computer. The site sees which pictures are asked, nothing about you.",
    async (on) => {
      try {
        await invoke("set_item_pictures_setting", { on });
        forgetItemPictures();
        show(on);
        status.textContent = "";
      } catch (error) {
        status.textContent = String(error).slice(0, 200);
      }
    },
  );
  show(true);
  invoke("get_item_pictures_setting")
    .then(show)
    .catch((error) => console.error("cannot read the picture setting", error));
  return el("section", "", row, status);
}
