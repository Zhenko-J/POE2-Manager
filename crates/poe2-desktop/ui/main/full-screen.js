// The game hides every window of the app in exclusive full screen: said here, over any page.

import { button, el } from "./dom.js";

/** Shows the advice when a key was pressed over such a game, until the player closes it. */
export function warnOfFullScreen() {
  const banner = el(
    "div",
    "full-screen-advice",
    el("span", "", "The game hides the app. In its display options, choose Windowed Fullscreen."),
    button("action", "OK", () => banner.remove()),
  );
  banner.setAttribute("role", "alert");
  window.__TAURI__.event.listen("game-in-full-screen", () => document.body.append(banner));
}
