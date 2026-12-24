"""The real app: started with its debugging port, asked through its own pages, stopped."""

import os
import re
import socketserver
import subprocess
import threading
import time
from pathlib import Path

import cdp
import desktop
from stage import Mismatch, NotRun

PLAYER = "dev.poe2manager.desktop"  # the identifier of the released app: its settings are the player's
TITLE = "POE2 Manager"
CARD, PRICES, GUIDE, ARMY, MAIN = "index.html", "prices.html", "guide.html", "army.html", "main/index.html"
# How the app starts. `starting`: judged while its engine loads. `offline`: nothing answers.
ARGUMENTS = {"plain": ["--no-prices"], "prices": [], "no-character": ["--no-prices"], "starting": ["--no-prices"], "offline": []}
# Older builds give these actions no key.
OTHERWISE = {"prices": "f7", "hideout": "f8"}

# Keeps every message the card receives, and when.
WATCH = """(async () => {
  if (window.benchReports) return;
  window.benchReports = [];
  await window.__TAURI__.event.listen("report", ({ payload }) => window.benchReports.push({ at: Date.now(), payload }));
})()"""
# The page is known to the debugger before its document is there.
LOADED = """document.readyState === "complete" && !!document.getElementById("card")"""
TEXTS = r"""Object.fromEntries(["title", "base", "notes", "candidates", "price", "hint"].map((id) => {
  const node = document.getElementById(id);
  return [id, node && !node.hidden ? node.innerText.replace(/\s+/g, " ").trim() : ""];
}))"""


class NoNetwork(socketserver.ThreadingTCPServer):
    """A proxy on this computer that refuses everything, and writes down which site was asked."""

    daemon_threads = True

    class Refusal(socketserver.StreamRequestHandler):
        timeout = 5

        def handle(self):
            asked = self.rfile.readline(4096).decode("ascii", "replace").split()
            while self.rfile.readline(4096).strip():
                pass  # its headers
            if len(asked) > 1:
                self.server.asked.append(asked[1].split(":")[0])
            self.wfile.write(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")

    def __init__(self):
        super().__init__(("127.0.0.1", 0), self.Refusal)
        self.asked = []
        threading.Thread(target=self.serve_forever, daemon=True).start()

    @property
    def address(self):
        return f"http://127.0.0.1:{self.server_address[1]}"


def check_build(exe, identity):
    """Refuses a build that would open the settings of the player."""
    content = exe.read_bytes()
    if PLAYER.encode() in content or identity.encode() not in content:
        raise SystemExit(f"{exe.name} must be built with the identifier {identity}, not with the one of the released app: see README.md")
    for one in (PLAYER, identity):
        if desktop.user32.FindWindowW(f"{one}-sic", None):
            raise SystemExit("POE2 Manager is running: close it first, it would hold the keys")


def combination_of(label):
    """`Shift + ² (left of 1)`, as the app says it, for `desktop.press`; `None` for no key."""
    if not label:
        return None
    *held, key = label.removesuffix(" (left of 1)").lower().split(" + ")
    if label.endswith("(left of 1)") or not re.fullmatch(r"f\d+|[a-z0-9]", key):
        key = "left_of_one"
    return "+".join([*held, key])


class App:
    def __init__(self, kind, options, port, folder):
        self.kind, self.options, self.port, self.folder = kind, options, port, folder
        self.data = Path(os.environ["APPDATA"]) / options.identity
        self.keys = {}  # {action: "shift+left_of_one"}
        self.process = self.tree = self.network = None
        self._views, self._pages, self._windows = {}, {}, {}
        self._undo = []  # settings to put back

    # --- Start and stop ------------------------------------------------------------------------

    def start(self, stage):
        """Its main window comes in front for a moment, then goes to the task bar."""
        options = self.options
        arguments = [*ARGUMENTS[self.kind], "--builds-dir", str(self.folder)]  # empty: no build
        if options.build and self.kind != "no-character":
            arguments += ["--build", str(options.build)]
        if options.pob_src:
            arguments += ["--pob-src", str(options.pob_src)]
        debugging = {"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={self.port}"}
        if self.kind == "offline":
            self.network = NoNetwork()
            debugging |= dict.fromkeys(("HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"), self.network.address)
        console = options.out / f"app-{self.kind}.txt"
        self._told = {path: path.stat().st_size if path.exists() else 0 for path in (console, self.data / "report.txt")}
        with console.open("a") as output:
            self.process = subprocess.Popen([str(options.app), *arguments], env=os.environ | debugging, stdin=subprocess.DEVNULL, stdout=output, stderr=output)
        self.tree = desktop.ProgramTree(self.process)
        stage.wait_for("the windows and the pages of the app", self._is_open, 30)
        desktop.user32.ShowWindow(self._windows["main"], 6)  # SW_MINIMIZE
        self.page(CARD).evaluate(WATCH)

    def _is_open(self):
        if not self.is_alive():
            raise Mismatch(f"the app stopped at once: {self.told()[-300:]}")
        for one in self._own_windows():
            self._windows["overlay" if one.topmost else "main"] = one.hwnd
        try:
            ready = {CARD, MAIN} <= cdp.list_pages(self.port).keys()
            return ready and len(self._windows) == 2 and self.read_keys()["check"] and self.page(CARD).evaluate(LOADED)
        except (OSError, ValueError, cdp.PageError, cdp.http.client.HTTPException):
            return False

    def settle(self):
        """Off the screen: the engine starts, the texts are in English, each action has a key."""
        try:
            if self.kind != "starting":
                self.main("get_character_sheet")
        except cdp.PageError:
            pass  # without a build there is no sheet; the engine answered
        language = self.main("get_language")
        if language != "en":
            self.main("set_language", language="en")
            self._undo.append(lambda: self.main("set_language", language=language))
        for action, key in OTHERWISE.items():
            if not self.keys[action]:
                self.main("set_key", action=action, key=key)
                self._undo.append(lambda action=action: self.main("set_key", action=action, key=None))
        for action, key in self.read_keys().items():
            if key and not desktop.hotkey_is_free(key):
                raise NotRun(f"another program uses the key {key} ({action})")

    def is_alive(self):
        return self.process is not None and self.process.poll() is None

    def stop(self):
        for undo in reversed(self._undo):
            try:
                undo()
            except cdp.PageError as error:
                print(f"a setting of the test app was not put back: {error}")
        for page in self._pages.values():
            page.close()
        if self.tree:
            self.tree.end()
            self.process.wait(5)
        if self.network:
            self.network.shutdown()
            self.network.server_close()

    def told(self):
        """What the app reported since it started: a file in its folder, or its console."""
        texts = []
        for path, start in self._told.items():
            if path.exists():
                content = path.read_bytes()
                texts.append(content[start if start <= len(content) else 0 :].decode("utf-8", "replace"))
        return "".join(texts)

    # --- Pages ---------------------------------------------------------------------------------

    def page(self, path):
        if path not in self._pages:
            self._pages[path] = cdp.Page(self.port, path, timeout=120)
        return self._pages[path]

    def main(self, command, **arguments):
        """Calls a command of the app as its main page does."""
        try:
            return self.page(MAIN).invoke(command, **arguments)
        except cdp.PageError as error:
            if "context was destroyed" not in str(error):
                raise
            time.sleep(1)  # the page was loading again, in another language
            return self.page(MAIN).invoke(command, **arguments)

    def reports(self):
        """`[{at, payload}]`: the messages the card received since the start."""
        self.page(CARD).evaluate(WATCH)
        return self.page(CARD).evaluate("window.benchReports")

    def card_texts(self):
        return self.page(CARD).evaluate(TEXTS)

    # --- Keys ----------------------------------------------------------------------------------

    def read_keys(self):
        self._views = {one["action"]: one for one in self.main("get_keys")}
        self.keys = {action: combination_of(one["label"]) for action, one in self._views.items()}
        return self.keys

    def set_key(self, action, key):
        """`key`: as the app writes it, `ctrl+shift+f8`; `None`: the usual one."""
        self.main("set_key", action=action, key=key)
        return self.read_keys()[action]

    def is_usual(self, action):
        return self._views[action]["usual"]

    # --- Windows -------------------------------------------------------------------------------

    def _own_windows(self):
        return [one for one in desktop.windows_of(self.process.pid) if one.title == TITLE]

    def shown(self, name):
        """The window `overlay`, `prices`, `guide` or `army` if it is on the screen.

        All but the first are only made when they are needed: the first new window is taken for the
        one asked.
        """
        if not desktop.user32.IsWindow(self._windows.get(name)):
            if name in self._windows:  # closed since: its page too
                self._pages.pop({"prices": PRICES, "guide": GUIDE, "army": ARMY}.get(name), None)
                del self._windows[name]
            new = [one.hwnd for one in self._own_windows() if one.topmost and one.hwnd not in self._windows.values()]
            if not new:
                return None
            self._windows[name] = new[0]
        hwnd = self._windows[name]
        return desktop.describe(hwnd) if desktop.is_visible(hwnd) else None

    def prices_state(self):
        """`off`, `preparing`, `ready` or `failed`, with its reason."""
        state = self.main("get_screen_state")
        return state["state"], state.get("reason", "")

    def wait_for_prices(self, seconds=600):
        """The first time, the app downloads about a thousand small pictures."""
        end = time.monotonic() + seconds
        while (state := self.prices_state())[0] not in ("ready", "failed"):
            if time.monotonic() > end:
                raise NotRun(f"the prices were not ready after {seconds // 60} minutes")
            time.sleep(1)
        if state[0] == "failed":
            raise NotRun(f"no prices: {state[1]}")
