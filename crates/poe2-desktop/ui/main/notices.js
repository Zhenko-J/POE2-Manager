// What is wrong with the app itself, above every page: one line each, the detail on a click.

import { el } from "./dom.js";

function notice(summary, detail) {
  if (!detail) return el("div", "notice warn", summary);
  return el("details", "notice warn", el("summary", "", summary), el("div", "notice-detail", detail));
}

/** Shows them in `root`; `sheet` is the player's character, or null. */
export function renderNotices(root, { sheet, settingsWarning }) {
  const out = [];
  if (settingsWarning) out.push(notice("Settings problem", settingsWarning));
  if (sheet?.stale_warning) out.push(notice("Showing the previous build: the newest save could not be loaded", sheet.stale_warning));
  root.hidden = !out.length;
  root.replaceChildren(...out);
}
