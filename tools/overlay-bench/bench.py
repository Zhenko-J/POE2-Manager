"""Drives the real app in front of a made-up game, and says what happened.

    python bench.py --list
    python bench.py --app <poe2-desktop.exe> --out <folder> [--case card/currency prices ...]

It uses the keyboard, the mouse and the screen of this PC. It waits until nobody touches them, and
stops at the first key, click or move of a person. Answers 0: all right, 1: something was not as
expected, 2: nothing wrong, but something was not run.
"""

import argparse
import json
import sys
import tempfile
import time
import traceback
from contextlib import contextmanager
from pathlib import Path

import app as real_app
import cases
import cdp
import desktop
from fake_game import TITLE
from stage import CASES, InUse, Mismatch, NotRun, Stage

FUNCTIONS = {"card": "Item card", "keys": "Keys", "hideout": "Hideout", "prices": "Prices", "stash": "Stash mode", "guide": "Guide panel", "first": "First run"}
USUAL_NAME = "poe2-desktop.exe"
OLD_LOCK = 600  # seconds after which a lock was left by a program that stopped


class Bench:
    def __init__(self, options):
        self.options = options
        self.port = cdp.free_port()
        self.guard = desktop.Guard()
        self.app = None
        self.builds = tempfile.TemporaryDirectory(prefix="overlay-bench-")  # stays empty

    # --- The PC --------------------------------------------------------------------------------

    def others(self):
        """POE2 Manager started by somebody else: it takes the same keys over the made-up game."""
        ours = self.app.process.pid if self.app and self.app.is_alive() else None
        names = {self.options.app.name.lower()}
        if self.options.game_title == TITLE:
            names.add(USUAL_NAME)
        return [pid for pid in desktop.programs_named(names) if pid != ours]

    def in_the_way(self):
        """Why the desktop cannot be used now; empty: it can."""
        if others := self.others():
            return f"another POE2 Manager runs (process {others[0]}): the bench never stops it"
        return "the PC is in use" if self.guard.idle() < self.options.min_idle else ""

    def wait_until_free(self):
        end, said = time.monotonic() + self.options.patience, ""
        while why := self.in_the_way():
            if time.monotonic() > end:
                raise InUse(why)
            if why != said:
                print(f"waiting: {why}", flush=True)
            said = why
            time.sleep(0.5)

    @contextmanager
    def lock(self):
        """One program at a time on the desktop: they all agree on one file."""
        path, end = self.options.lock, time.monotonic() + max(self.options.patience, 2 * OLD_LOCK)
        mine = f"overlay-bench {time.strftime('%Y-%m-%d %H:%M:%S')} {self.port}"
        while True:
            try:
                with path.open("x") as file:
                    file.write(mine)
                break
            except FileExistsError:
                try:
                    if time.time() - path.stat().st_mtime > OLD_LOCK:
                        path.unlink()
                        continue
                except FileNotFoundError:
                    continue
            if time.monotonic() > end:
                raise InUse(f"another program holds {path.name}")
            time.sleep(1)
        try:
            yield
        finally:
            if path.exists() and path.read_text() == mine:
                path.unlink()

    @contextmanager
    def desk(self, name):
        """A `Stage`, once nobody uses the PC; then everything is put back."""
        while True:
            self.wait_until_free()
            with self.lock():
                if self.in_the_way():
                    continue  # somebody came while the lock was awaited
                if desktop.is_locked():
                    raise NotRun("the session of Windows is locked")
                with tempfile.TemporaryDirectory(prefix="overlay-bench-", ignore_cleanup_errors=True) as folder:
                    clipboard, cursor, front = desktop.ClipboardCopy(), desktop.cursor(), desktop.foreground()
                    stage = Stage(name, self.guard, self.app, self.options, Path(folder))
                    try:
                        yield stage
                    finally:
                        self.put_back(stage, clipboard, cursor, front)
                return

    def put_back(self, stage, clipboard, cursor, front):
        touched = self.guard.touched_at > stage.began

        def windows():
            for window in reversed(stage.windows):
                window.close()

        def in_front():
            if desktop.user32.IsWindow(front):
                desktop.force_foreground(front)

        steps = [desktop.release_all, windows, clipboard.restore, in_front]
        if not touched:  # a person who moves the mouse keeps it where it is
            steps.append(lambda: desktop.move_to(*cursor))
        for step in steps:
            try:
                step()
            except OSError as error:
                print(f"not put back: {error}")

    # --- The app -------------------------------------------------------------------------------

    def ready_app(self, kind):
        """The app started this way: the one that runs already, when it can be."""
        if self.app and self.app.kind == kind and self.app.is_alive():
            return
        self.stop_app()
        print(f"starting the app ({kind})")
        self.app = real_app.App(kind, self.options, self.port, Path(self.builds.name))
        try:
            with self.desk("start") as stage:
                self.app.start(stage)
            self.app.settle()
            if kind == "prices":
                self.get_prices()
        except BaseException:
            self.stop_app()
            raise

    def get_prices(self):
        """The app only gets the prices for a player who uses them: the game must be seen once."""
        with self.desk("prices") as stage:
            stage.game()
            stage.pause(1)
            if self.app.prices_state()[0] == "off":
                stage.press(self.app.keys["prices"])
                stage.wait_for("the prices on their way", lambda: self.app.prices_state()[0] != "off", 5)
                stage.press(self.app.keys["prices"])  # its mode is off again
        print("waiting for the prices and the pictures: a few minutes the first time")
        self.app.wait_for_prices()

    def stop_app(self):
        app, self.app = self.app, None
        if app:
            app.stop()

    # --- Cases ---------------------------------------------------------------------------------

    def run(self, chosen):
        """Runs these cases; answers their results."""
        results, broken = [], {}
        self.guard.start()
        try:
            for case in chosen:
                if case.app in broken:  # it would fail the same way, after the same time
                    results.append(self.keep(case, None, broken[case.app]))
                    continue
                try:
                    self.ready_app(case.app)
                except InUse as error:
                    results.append(self.keep(case, None, f"not run: {error}"))
                    break
                except (NotRun, Mismatch, cdp.PageError, OSError) as error:
                    broken[case.app] = f"not run: the app is not ready: {error}"
                    results.append(self.keep(case, None, broken[case.app]))
                    continue
                result, go_on = self.one(case)
                results.append(result)
                if not go_on:
                    break
        finally:
            self.stop_app()
            self.guard.stop()
            self.builds.cleanup()
        return results

    def one(self, case):
        """One case. Answers its result, and whether to go on."""
        told, go_on, stage, ok = len(self.app.told()), True, None, False
        start = time.monotonic()
        try:
            with self.desk(case.name) as stage:
                start = time.monotonic()
                try:
                    seen = case.function(stage)
                    ok = True
                    self.no_key_stuck(stage)
                except (Mismatch, cdp.PageError) as error:
                    ok, seen = False, str(error)
                    if stage.windows and stage.windows[0].client:
                        stage.proof()
        except InUse as error:
            ok, seen, go_on = None, f"not run: {error}", False
        except NotRun as error:
            ok, seen = None, f"not run: {error}"
        except Exception as error:  # a fault of the bench must not hide the other cases
            traceback.print_exc()
            ok, seen = None, f"not run: the bench failed: {error!r}"
        if not self.app.is_alive():
            ok, seen = False, f"the app stopped. {seen}"
        if stage and self.others():
            ok, seen = None, f"not run: another POE2 Manager started meanwhile. {seen}"
        return self.keep(case, ok, seen, stage, time.monotonic() - start, self.app.told()[told:]), go_on

    @staticmethod
    def no_key_stuck(stage):
        """The app presses and releases keys itself: none may stay down after it."""
        stage.pause(0.1)
        stuck = [name for name in ("shift", "ctrl", "alt") if desktop.is_held(name)]
        for name in stuck:
            desktop.key_up(name)
        stage.expect(not stuck, f"held after the end: {', '.join(stuck)}")

    # --- Results -------------------------------------------------------------------------------

    def keep(self, case, ok, seen, stage=None, seconds=0.0, told=""):
        result = {
            "case": case.name,
            "function": FUNCTIONS.get(case.name.split("/")[0], case.name),
            "situation": case.situation,
            "expected": case.expected,
            "seen": seen,
            "ok": ok,
            "picture": stage.picture if stage else None,
            "measured": stage.measured if stage else {},
            "reported": told.splitlines()[-20:],
            "seconds": round(seconds, 1),
            "build": self.options.app.name,
            "at": time.strftime("%Y-%m-%d %H:%M:%S"),
        }
        with (self.options.out / "results.jsonl").open("a", encoding="utf-8") as file:
            file.write(json.dumps(result, ensure_ascii=False) + "\n")
        write_table(self.options.out)
        print(f"{MARKS[ok]:8} {case.name}: {seen}", flush=True)
        return result


MARKS = {True: "ok", False: "NOT OK", None: "not run"}


def write_table(out):
    """`results.md`: the last result of each case of `results.jsonl`."""
    last = {}
    for line in (out / "results.jsonl").read_text("utf-8").splitlines():
        result = json.loads(line)
        last[result["case"]] = result
    order = list(CASES)
    rows = ["| Function | Case | Situation | Expected | Seen | Picture | Ok |", "|---|---|---|---|---|---|---|"]
    for one in sorted(last.values(), key=lambda one: order.index(one["case"]) if one["case"] in order else len(order)):
        picture = f"[{one['picture']}]({one['picture']})" if one["picture"] else ""
        cells = (one["function"], one["case"], one["situation"], one["expected"], one["seen"], picture, MARKS[one["ok"]])
        rows.append("| " + " | ".join(str(cell).replace("|", "/").replace("\n", " ") for cell in cells) + " |")
    (out / "results.md").write_text("\n".join(rows) + "\n", "utf-8")


def choose(names):
    """The cases of these names or groups, those of one way to start the app after another."""
    unknown = [name for name in names if not any(name in (one, one.split("/")[0]) for one in CASES)]
    if unknown:
        raise SystemExit(f"unknown case: {', '.join(unknown)} (see --list)")
    chosen = [one for one in CASES.values() if not names or one.name in names or one.name.split("/")[0] in names]
    return sorted(chosen, key=lambda one: list(real_app.ARGUMENTS).index(one.app))


def read_options():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--list", action="store_true", help="say the cases and stop")
    parser.add_argument("--app", type=Path, help="the program to try, built with the identifier of --identity")
    parser.add_argument("--out", type=Path, help="folder of the results, outside any repository: the pictures show the game's own")
    parser.add_argument("--case", nargs="+", default=[], metavar="NAME", help="cases (card/currency) or groups (card); all of them otherwise")
    parser.add_argument("--min-idle", type=float, default=45, help="seconds without any key or mouse before each case")
    parser.add_argument("--patience", type=float, default=300, help="seconds to wait for a PC nobody uses")
    parser.add_argument("--lock", type=Path, help="file held while the desktop is used (<out>/desktop-in-use.txt)")
    parser.add_argument("--game-title", default=TITLE, help="title of the made-up game, when the build has its own (POE2_BENCH_TITLE)")
    parser.add_argument("--identity", default="dev.poe2manager.overlaycheck", help="identifier of the build: its data folder")
    parser.add_argument("--pob-src", type=Path, help="src folder of Path of Building 2")
    parser.add_argument("--build", type=Path, help="a build of Path of Building 2, to have verdicts on the cards")
    parser.add_argument("--stash", type=Path, help="stash.json: pictures of a stash that answers the mouse, for the cases of its mode")
    parser.add_argument("--pictures", type=Path, help="folder of screenshots of the game: one more case for each")
    options = parser.parse_args()
    if options.pictures:
        cases.add_pictures(options.pictures.resolve())
    if options.list:
        return options
    if not options.app or not options.out:
        parser.error("--app and --out are needed")
    options.app, options.out = options.app.resolve(), options.out.resolve()
    options.stash = options.stash and options.stash.resolve()
    if any((folder / ".git").exists() for folder in (options.out, *options.out.parents)):
        parser.error("--out is inside a repository: the pictures of the game must never be committed")
    options.lock = (options.lock or options.out / "desktop-in-use.txt").resolve()
    return options


def main():
    sys.stdout.reconfigure(errors="replace")  # an item can be in any language
    options = read_options()
    chosen = choose(options.case)
    if options.list:
        for one in chosen:
            print(f"{one.name:32} {one.situation} Expected: {one.expected}.")
        return 0
    desktop.be_dpi_aware()
    real_app.check_build(options.app, options.identity)
    if desktop.user32.FindWindowW(None, TITLE):
        raise SystemExit("the game is open: the bench never runs beside it")
    options.out.mkdir(parents=True, exist_ok=True)
    results = Bench(options).run(chosen)
    counts = {mark: sum(one["ok"] is ok for one in results) for ok, mark in MARKS.items()}
    left = len(chosen) - len(results)
    print(f"{counts['ok']} ok, {counts['NOT OK']} not ok, {counts['not run'] + left} not run. {options.out / 'results.md'}")
    return 1 if counts["NOT OK"] else 2 if counts["not run"] + left else 0


if __name__ == "__main__":
    raise SystemExit(main())
