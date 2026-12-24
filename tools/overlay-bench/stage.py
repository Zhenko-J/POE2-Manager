"""What a case can do: show the made-up game, press, click, wait, look, keep a picture.

Every wait goes through `Stage.pause`, which stops everything as soon as a person uses the PC.
"""

import io
import json
import subprocess
import sys
import time
from pathlib import Path
from typing import NamedTuple

from PIL import Image

import desktop
from desktop import Rect

FAKE_GAME = Path(__file__).with_name("fake_game.py")
LONGEST = 40  # seconds a case may take on the screen


class Mismatch(Exception):
    """The app did something else than expected."""


class NotRun(Exception):
    """Nothing can be said about the app: something the case needs is missing."""


class InUse(NotRun):
    """A person uses the PC: the whole run stops."""


class Case(NamedTuple):
    name: str  # "group/name"
    expected: str
    situation: str
    app: str  # how the app is started: see `app.ARGUMENTS`
    function: object


CASES = {}


def case(name, expected, app="plain", situation=None):
    """Makes a case of a function: it takes a `Stage`, and answers what was seen.

    The situation is the first line of its description, unless it is given.
    """

    def keep(function):
        CASES[name] = Case(name, expected, situation or function.__doc__.split("\n")[0], app, function)
        return function

    return keep


class Card(NamedTuple):
    """The card of an item, as it is read on the screen."""

    title: str
    base: str
    notes: str
    candidates: str
    price: str
    hint: str
    rect: Rect
    first: float  # seconds between the key and the first card
    whole: float  # and the last answer on it

    def said(self):
        return " / ".join(part for part in (self.title, self.base, self.notes, self.candidates, self.price, self.hint) if part)


class GameWindow:
    """One running `fake_game.py`."""

    def __init__(self, folder, number, options):
        self.log = folder / f"window-{number}.jsonl"
        arguments = [part for name, value in options.items() for part in (f"--{name.replace('_', '-')}", str(value))]
        # Its window closes when this end of its input does, even if the bench is killed.
        self.process = subprocess.Popen(
            [sys.executable, "-B", str(FAKE_GAME), "--log", str(self.log), *arguments],
            stdin=subprocess.PIPE,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        self.hwnd, self.client, self.columns = 0, None, 1

    def events(self, after=0, kind=None):
        """What it received, after the first `after` lines."""
        lines = self.log.read_text("utf-8").split("\n")[:-1] if self.log.exists() else []
        return [one for one in map(json.loads, lines[after:]) if kind in (None, one["event"])]

    def is_ready(self):
        if self.process.poll() is not None:
            raise NotRun("the made-up game could not start")
        for one in self.events(kind="ready"):
            left, top, width, height = one["client"]
            self.hwnd, self.client = one["hwnd"], Rect(left, top, left + width, top + height)
        return self.hwnd

    def over(self, number=0):
        """A place of the screen over the item `number`."""
        width = self.client.width / self.columns
        return round(self.client.left + width * (number + 0.5)), (self.client.top + self.client.bottom) // 2

    def close(self):
        try:
            self.process.stdin.close()
            self.process.wait(3)
        except (OSError, subprocess.TimeoutExpired):
            self.process.kill()


class Stage:
    """The screen during one case. The bench puts everything back after it."""

    def __init__(self, name, guard, app, options, folder):
        self.name, self.guard, self.app, self.options = name, guard, app, options
        self.folder = folder  # erased after the case: the logs of the windows can hold typed keys
        self.windows = []
        self.measured = {}
        self.picture = None
        self.began = time.monotonic()

    # --- Waiting and judging -------------------------------------------------------------------

    def pause(self, seconds):
        end = time.monotonic() + seconds
        while True:
            if self.guard.touched_at > self.began:
                raise InUse("somebody used the PC")
            now = time.monotonic()
            if now - self.began > LONGEST:
                raise Mismatch(f"not finished after {LONGEST} seconds")
            if now >= end:
                return
            time.sleep(min(end - now, 0.01))

    def wait_for(self, what, look, seconds=3):
        """The first answer of `look` that is not empty."""
        end = time.monotonic() + seconds
        while not (found := look()):
            if time.monotonic() > end:
                raise Mismatch(f"not seen after {seconds} s: {what}")
            self.pause(0.02)
        return found

    def expect(self, right, seen):
        """`seen`: what is said when it is not right."""
        if not right:
            raise Mismatch(seen)

    def measure(self, **values):
        self.measured.update({name: round(value, 3) if isinstance(value, float) else value for name, value in values.items()})

    # --- Windows -------------------------------------------------------------------------------

    def game(self, texts=(), rect=None, **options):
        """Shows the made-up game, and waits until the app holds its keys.

        `texts`: items side by side, each on a column of the window. `rect`: what it draws, on the
        screen (the whole main screen). Other options: those of `fake_game.py`.
        """
        area = rect or desktop.primary_screen()
        if texts:
            width = area.width / len(texts)
            items = [{"rect": [width * number, 0, width, area.height], "text": text} for number, text in enumerate(texts)]
            options["items"] = self.folder / f"items-{len(self.windows)}.json"
            options["items"].write_text(json.dumps(items), "utf-8")
        options.setdefault("colour", "grey")
        is_the_game = "title" not in options
        options.setdefault("title", self.options.game_title)
        window = GameWindow(self.folder, len(self.windows), {"rect": f"{area.left},{area.top},{area.width},{area.height}", **options})
        window.columns = max(1, len(texts))
        self.windows.append(window)
        self.wait_for("the made-up window", window.is_ready, 10)
        self.front(window)
        if is_the_game:
            self.keys_taken()
        self.aim(*window.over())
        return window

    def other(self, **options):
        """Shows a window that is not the game, over the middle of the screen."""
        screen = desktop.primary_screen()
        across, down = screen.width // 4, screen.height // 4
        area = Rect(screen.left + across, screen.top + down, screen.right - across, screen.bottom - down)
        return self.game(rect=area, title="Another window", colour="white", **options)

    def front(self, window):
        if not desktop.force_foreground(window.hwnd):
            raise NotRun("Windows did not put the made-up window in front")

    def keys_taken(self):
        """Waits until the app holds the keys, as it does while the game is in front."""
        self.pause(0.3)  # looking at a key takes it for an instant: not while the app takes it
        for action, key in self.app.keys.items():
            if key:
                self.wait_for(f"the key {key} ({action}) held by the app", lambda key=key: not desktop.hotkey_is_free(key), 3)

    # --- Hands ---------------------------------------------------------------------------------

    def aim(self, x, y):
        desktop.move_to(round(x), round(y))
        self.pause(0.1)

    def only_ours(self):
        """No key and no click may go to a window of the person."""
        front = desktop.foreground()
        if front not in [window.hwnd for window in self.windows]:
            raise NotRun(f"another window came in front: {desktop.class_of(front)}")

    def press(self, combination, hold=0.15):
        """Answers when the last key went down."""
        self.only_ours()
        return desktop.press(combination, hold, self.pause)

    def click(self, x, y, button="left", hold=0.03):
        self.aim(x, y)
        self.only_ours()
        desktop.click(button, hold, self.pause)

    # --- The card of an item -------------------------------------------------------------------

    def check(self, hold=0.15, key=None):
        """Presses the key of the card over the item under the cursor, and waits for the answer."""
        reports, lines = len(self.app.reports()), len(self.windows[0].events())
        pressed = self.press(key or self.app.keys["check"], hold)
        new = lambda: self.app.reports()[reports:]
        first = self.wait_for("a card", new, 3)[0]
        self.wait_for("the last answer on the card", lambda: is_whole(new()[-1]["payload"]), 15)
        self.wait_for("the window of the card", lambda: self.app.shown("overlay"), 2)
        self.pause(0.2)  # it takes the size of what it shows
        copies = len(self.windows[0].events(lines, "copy"))
        self.expect(copies == 1, f"one press asked the game for {copies} copies")
        window = self.app.shown("overlay")
        self.expect(window, "the card left at once")
        times = (one["at"] / 1000 - pressed for one in (first, new()[-1]))
        return Card(**self.app.card_texts(), rect=window.rect, first=next(times), whole=next(times))

    def well_placed(self, card):
        """In the game, beside the cursor, and the game keeps the keyboard."""
        area, (x, y) = self.windows[0].client, desktop.cursor()
        self.expect(area.contains(card.rect), f"the card {tuple(card.rect)} goes out of the game {tuple(area)}")
        self.expect(not card.rect.contains(Rect(x, y, x + 1, y + 1)), "the card is over the item")
        self.expect(desktop.foreground() == self.windows[0].hwnd, "the game lost the keyboard")

    # --- Proof ---------------------------------------------------------------------------------

    def proof(self, rect=None):
        """Keeps a picture of the made-up game, or of the part around `rect`: nothing else."""
        area = self.windows[0].client.clipped(desktop.primary_screen())
        if rect:
            area = rect.grown(80).clipped(area)
        self.picture = f"{self.name.replace('/', '-')}.png"
        desktop.screenshot(area, self.options.out / self.picture)

    def proof_with(self, page, name=""):
        """The same, with what this page draws over the game: during the stash mode, the windows of the app are on no picture of the screen."""
        game = self.windows[0].client
        drawn = Image.open(io.BytesIO(page.picture())).convert("RGBA").resize((game.width, game.height))
        whole = desktop.screenshot(game).convert("RGBA")
        whole.alpha_composite(drawn)
        self.picture = f"{self.name.replace('/', '-')}{name}.png"
        whole.convert("RGB").save(self.options.out / self.picture)


def is_whole(report):
    """Whether nothing more is to come on this card."""
    loading = (report.get("price") or {}).get("state") == "loading"
    return not report.get("waiting") and not loading and not report["title"].startswith("Evaluating")
