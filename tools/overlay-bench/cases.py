"""The cases of the bench: each one shows something, acts, and answers what it saw.

To add one, write a function under `@case(name, what is expected)`; the first line of its
description is the situation. It takes a `Stage` (see `stage.py`): `game` shows the made-up game,
`check` presses the key of the card, `expect` judges, `proof` keeps a picture. The bench closes the
windows and puts the PC back as it was.
"""

import json
import os
import random
import re
import time
from contextlib import contextmanager
from functools import lru_cache
from itertools import count
from pathlib import Path

from PIL import Image

import cdp
import desktop
import scenes
from app import ARMY, GUIDE, MAIN, PRICES
from desktop import Rect
from stage import Mismatch, NotRun, case, is_whole

SAMPLES = scenes.ROOT / "crates/poe2-lang/tests/samples"

CURRENCY = """Item Class: Stackable Currency
Rarity: Currency
Exalted Orb
--------
Stack Size: 15/20"""

UNIDENTIFIED = """Item Class: Helmets
Rarity: Unique
Felt Cap
--------
Item Level: 30
--------
Unidentified"""

UNREADABLE = """Item Class: Rings
--------
This text has no line for its rarity"""


def sample(language, number):
    """An item as the game writes it in this language: 0 is a rare ring, 4 the unique Goldrim."""
    return (SAMPLES / f"{language}.txt").read_text("utf-8").split("=====")[number].strip()


def names(text):
    """The lines between the rarity and the first separator."""
    return text.split("--------")[0].strip().splitlines()[2:]


# --- The card of an item ---------------------------------------------------------------------------


def expect_names(stage, card, wanted):
    stage.expect([card.title, card.base] == wanted, f"names on the card: {card.title!r}, {card.base!r}")
    stage.well_placed(card)
    stage.measure(first_card_s=card.first, whole_card_s=card.whole)


@case("card/rare-french", "its name and its base in English, beside the cursor; the game keeps the keyboard")
def rare_in_french(stage):
    """A rare ring, copied by a game in French."""
    stage.game([sample("fr", 0)])
    card = stage.check()
    stage.proof(card.rect)
    expect_names(stage, card, names(sample("en", 0)))
    return card.said()


@case("card/currency", "its name")
def currency(stage):
    """A stack of Exalted Orbs."""
    stage.game([CURRENCY])
    card = stage.check()
    stage.proof(card.rect)
    expect_names(stage, card, ["Exalted Orb", ""])
    return card.said()


@case("card/unique", "its name and its base")
def unique(stage):
    """An identified unique."""
    text = sample("en", 4).removesuffix("Unidentified").strip()
    stage.game([text])
    card = stage.check()
    stage.proof(card.rect)
    expect_names(stage, card, names(text))
    return card.said()


@case("card/unidentified-unique", "that it is not identified, and the uniques it can be")
def unidentified_unique(stage):
    """A unique that is not identified: only its base is known."""
    if not stage.app.main("get_setup")["pob_found"]:
        raise NotRun("Path of Building 2 is needed: --pob-src")
    stage.game([UNIDENTIFIED])
    card = stage.check()
    stage.proof(card.rect)
    stage.expect("Not identified" in card.notes and "Goldrim" in card.said(), f"the card says: {card.said()}")
    stage.well_placed(card)
    return card.said()


@case("card/unreadable", "one sentence that says so, without a technical word")
def unreadable(stage):
    """A text that is not an item."""
    stage.game([UNREADABLE])
    card = stage.check()
    stage.proof(card.rect)
    stage.expect("not an item" in card.said(), f"the card says: {card.said()}")
    stage.well_placed(card)
    return card.said()


@case("card/nothing", "one sentence that says so; the clipboard is left alone")
def nothing(stage):
    """No item under the cursor."""
    stage.game()
    before = desktop.clipboard_sequence()
    card = stage.check()
    stage.proof(card.rect)
    stage.expect("item" in card.said().lower(), f"the card says: {card.said()}")
    stage.expect(desktop.clipboard_sequence() == before, "the clipboard changed")
    stage.well_placed(card)
    stage.measure(first_card_s=card.first)
    return card.said()


@case("card/languages", "the same English names for each")
def languages(stage):
    """The same ring in German, Japanese and Russian."""
    spoken = ("de", "ja", "ru")
    game = stage.game([sample(language, 0) for language in spoken])
    for number, language in enumerate(spoken):
        stage.aim(*game.over(number))
        card = stage.check()
        stage.proof(card.rect)
        stage.expect([card.title, card.base] == names(sample("en", 0)), f"in {language}: {card.title!r}, {card.base!r}")
    return f"{card.title}, {card.base} for {', '.join(spoken)}"


@case("card/twice", "a card each time; nothing else opens")
def twice(stage):
    """The key pressed again on the same item, without a trade search to open."""
    stage.game([sample("en", 0)])
    first = stage.check()
    stage.pause(0.3)
    second = stage.check()
    stage.proof(second.rect)
    stage.expect(first.title == second.title, f"{first.title!r}, then {second.title!r}")
    stage.well_placed(second)
    stage.measure(first_s=first.whole, second_s=second.whole)
    return f"{second.title} both times"


@case("card/second-press", "its search on the trade site, once, and the card leaves", app="prices")
def second_press(stage):
    """The key pressed again on the same item, once its card is whole."""
    stage.game([sample("en", 0)])  # a rare: what poe.ninja lists has no search
    first = stage.check()
    stage.proof(first.rect)
    stage.expect(first.hint, f"the card says: {first.said()}")
    opened = lambda: re.findall(r"^browser: (.*)$", stage.app.told()[told:], re.M)
    stage.pause(0.3)
    told = len(stage.app.told())
    stage.press(stage.app.keys["check"])
    stage.wait_for("a page of the trade site", opened, 3)
    stage.wait_for("the card gone", lambda: not stage.app.shown("overlay"), 2)
    stage.pause(1)
    pages = opened()
    stage.expect(len(pages) == 1 and pages[0].startswith("https://www.pathofexile.com/trade2/"), f"opened: {pages}")
    return f"{first.said()} → {pages[0].split('?')[0]}"


@case("card/modifier-held", "a card for each press")
def modifier_held(stage):
    """Shift stays down while the other key is pressed twice, on two items."""
    held, _, key = (stage.app.keys["check"] or "").rpartition("+")
    if held not in ("shift", "ctrl"):
        raise NotRun("the key of the card has no Shift nor Ctrl here")
    game = stage.game([sample("en", 0), CURRENCY])
    seen = []
    try:
        desktop.key_down(held)
        for number in range(2):
            stage.aim(*game.over(number))
            seen.append(stage.check(key=key).title)
    finally:
        desktop.key_up(held)
    stage.proof()
    stage.expect(seen == ["Viper Loop", "Exalted Orb"], f"cards: {seen}")
    return " then ".join(seen)


@case("card/held-long", "one card; the game never receives the key alone, and the next press works")
def held_long(stage):
    """The key held for a second and a half, repeated by the keyboard; then pressed again."""
    combination = stage.app.keys["check"] or ""
    names = combination.split("+")
    game = stage.game([CURRENCY])
    reports = len(stage.app.reports())
    try:
        for name in names:
            desktop.key_down(name)
        stage.pause(0.5)
        for _ in range(30):
            desktop.repeat(names[-1])
            stage.pause(0.033)
    finally:
        for name in reversed(names):
            desktop.key_up(name)
    stage.pause(0.3)
    stage.proof()
    copies = len(game.events(kind="copy"))
    stage.expect(copies == 1, f"the game was asked for {copies} copies")
    stage.expect(len(stage.app.reports()) > reports, "no card")
    number = desktop.virtual_key(names[-1])
    leaked = [one for one in game.events(kind="key") if one["vk"] == number and one["down"]]
    stage.expect(not leaked, f"the game received the key {len(leaked)} times")
    stage.expect(not desktop.is_held("shift"), "Shift stays down")
    again = stage.check()
    return f"one card for the long press, then {again.title}"


@case("card/quick-press", "the card of the item each time; no key stays down")
def quick_press(stage):
    """The key pressed eight times, for 0 to 40 thousandths of a second."""
    stage.game([CURRENCY])
    said = []
    for hold in (0, 0, 0.001, 0.002, 0.005, 0.01, 0.02, 0.04):
        lines = len(stage.windows[0].events())
        reports = len(stage.app.reports())
        stage.press(stage.app.keys["check"], hold=hold)
        new = lambda: stage.app.reports()[reports:]
        stage.wait_for("a card", new, 3)
        # A press on the same item while its answer is on its way does nothing.
        # The first one reads the character: slow in a build made for debugging.
        stage.wait_for("the last answer on the card", lambda: is_whole(new()[-1]["payload"]), 15 if said else 60)
        stage.pause(0.2)
        said.append(stage.app.card_texts()["title"])
        stage.expect(not desktop.is_held("shift"), f"Shift stays down after a press of {hold * 1000:.0f} ms")
        alone = [one for one in stage.windows[0].events(lines, "key") if one["vk"] == ord("C") and one["down"] and not one["ctrl"]]
        stage.expect(not alone, "the game received a C without Ctrl: it opens a panel")
    stage.proof()
    stage.expect({*said} == {"Exalted Orb"}, f"cards: {said}")
    return f"read {len(said)} times of {len(said)}"


def at_each_place(stage, places):
    """Checks the item with the cursor at each place, given as shares of the window."""
    area = stage.windows[0].client
    closest = None
    for across, down in places:
        stage.aim(area.left + 4 + across * (area.width - 8), area.top + 4 + down * (area.height - 8))
        card = stage.check(hold=0.1)
        stage.proof()
        try:
            stage.well_placed(card)
        except Mismatch as error:
            raise Mismatch(f"cursor at {across:.0%} across, {down:.0%} down: {error}") from None
        edges = zip(card.rect, area)
        closest = min([abs(ours - theirs) for ours, theirs in edges] + ([closest] if closest is not None else []))
    stage.measure(closest_to_an_edge_px=closest)
    return f"whole and beside the cursor at the {len(places)} places"


@case("card/edges", "whole, in the game, never over the item")
def edges(stage):
    """The cursor near each corner and each edge of the screen."""
    stage.game([sample("en", 0)])
    return at_each_place(stage, [(0, 0), (0.5, 0), (1, 0), (1, 0.5), (1, 1), (0.5, 1), (0, 1), (0, 0.5)])


@case("card/windowed", "whole, inside what the game draws, never over the item")
def windowed(stage):
    """The game in a window with a frame, the cursor near its corners."""
    screen = desktop.primary_screen()
    left, top = (screen.width - 1280) // 2, (screen.height - 720) // 2
    stage.game([sample("en", 0)], rect=Rect(left, top, left + 1280, top + 720), mode="windowed")
    return at_each_place(stage, [(0, 0), (1, 0), (1, 1), (0, 1)])


@case("card/leaves-by-itself", "it leaves between 8 and 15 seconds after its last answer")
def leaves_by_itself(stage):
    """Nobody touches anything after the card came."""
    stage.game([CURRENCY])
    card = stage.check()
    stage.proof(card.rect)
    last = stage.app.reports()[-1]["at"] / 1000
    stage.wait_for("the card gone", lambda: not stage.app.shown("overlay"), 20)
    stayed = time.time() - last
    stage.measure(stayed_s=stayed)
    stage.expect(8 <= stayed <= 15, f"gone after {stayed:.1f} s")
    return f"gone after {stayed:.1f} s"


# What the player does next, and how it is said.
WAYS_OUT = {
    "click": ("a click of 30 ms", lambda stage: stage.click(*stage.windows[0].over())),
    "escape": ("Escape", lambda stage: stage.press("escape", hold=0.06)),
    "other-window": ("another window that comes in front", lambda stage: stage.other()),
}


def time_to_leave(stage, name, way):
    """Does something, and answers how long the window `name` stayed after it."""
    WAYS_OUT[way][1](stage)
    done = time.monotonic()
    stage.wait_for(f"nothing left over the game after {WAYS_OUT[way][0]}", lambda: not stage.app.shown(name), 2)
    return time.monotonic() - done


def card_hidden_by(way):
    def hidden(stage):
        stage.game([CURRENCY])
        times = []
        for _ in range(1 if way == "other-window" else 4):
            card = stage.check()
            stage.proof(card.rect)
            stage.pause(0.3)
            times.append(time_to_leave(stage, "overlay", way))
        stage.measure(slowest_s=max(times))
        return f"gone each time, {max(times):.2f} s at most"

    return hidden


for _way, (_words, _) in WAYS_OUT.items():
    case(f"card/hidden-by-{_way}", "the card leaves within 2 seconds", situation=f"A card, then {_words}.")(card_hidden_by(_way))


# --- Keys ------------------------------------------------------------------------------------------


@case("keys/other-window", "nothing is copied nor shown; the other program receives the key")
def other_window(stage):
    """The key of the card pressed while another window is in front."""
    stage.game([CURRENCY])
    other = stage.other()
    key = stage.app.keys["check"]
    stage.wait_for("the key given back", lambda: desktop.hotkey_is_free(key), 2)
    reports = len(stage.app.reports())
    stage.press(key)
    stage.pause(1)
    stage.proof()
    stage.expect(len(stage.app.reports()) == reports, "a card was shown")
    received = [one for one in other.events(kind="key") if one["down"] and one["vk"] == desktop.virtual_key(key.split("+")[-1])]
    stage.expect(received, "the other window did not receive the key")
    stage.expect(not other.events(kind="copy") and not stage.windows[0].events(kind="copy"), "a copy was asked")
    return "no card, no copy, and the other window had the key"


@case("keys/given-back", "every key is free for other programs, then taken again")
def given_back(stage):
    """The game leaves the front, then comes back."""
    game = stage.game()
    other = stage.other()
    keys = [key for key in stage.app.keys.values() if key]
    left = time.monotonic()
    stage.wait_for("the keys free for the others", lambda: all(map(desktop.hotkey_is_free, keys)), 2)
    given = time.monotonic() - left
    stage.proof()
    stage.front(game)
    back = time.monotonic()
    stage.keys_taken()
    taken = time.monotonic() - back
    stage.expect(other.hwnd != desktop.foreground(), "the game did not come back")
    stage.measure(given_back_s=given, taken_again_s=taken)
    return f"{len(keys)} keys given back in {given:.2f} s, taken again in {taken:.2f} s"


@case("keys/changed", "the new key works at once; the former one goes to the game")
def changed(stage):
    """The key of the hideout changed while the game is in front."""
    game = stage.game()
    former = stage.app.keys["hideout"]
    with key_for(stage, "hideout", "ctrl+shift+f9") as key:
        stage.press(former)
        stage.pause(0.5)
        received = [one for one in game.events(kind="key") if one["down"] and one["vk"] == desktop.virtual_key(former)]
        stage.expect(received and not chat(game), f"the former key: the game received {len(received)}, chat: {chat(game)}")
        stage.press(key)
        stage.wait_for("a line sent in the chat", lambda: "/hideout" in chat(game), 3)
    stage.keys_taken()
    stage.proof()
    return f"{former} went to the game, {key} opened the way to the hideout"


@case("keys/refused", "refused with a reason; the former key still works")
def refused(stage):
    """Keys that cannot be chosen: a letter, a copy, one already used here, one of another program."""
    app = stage.app
    former, said = app.keys["hideout"], []
    with desktop.another_program_has("ctrl+shift+f10"):
        for key in ("h", "ctrl+c", app.keys["prices"], "ctrl+shift+f10"):
            try:
                app.set_key("hideout", key)
            except cdp.PageError as error:
                said.append(f"{key}: {error}")
            else:
                raise Mismatch(f"{key} was accepted")
            stage.expect(app.read_keys()["hideout"] == former, f"after {key}, the key is {app.keys['hideout']}")
    game = stage.game()
    stage.press(former)
    stage.wait_for("a line sent in the chat", lambda: "/hideout" in chat(game), 3)
    stage.proof()
    return " · ".join(said)


@case("keys/of-another-program", "said once over the game, for long enough; the key works again when it is free")
def of_another_program(stage):
    """Another program holds the key of the hideout when the game comes in front, then leaves it."""
    app = stage.app
    key = app.keys["hideout"]
    with desktop.another_program_has(key):
        stage.game()
        window = stage.wait_for("a sentence over the game", lambda: app.shown("overlay"), 3)
        stage.click(*stage.windows[0].over())
        stage.pause(1)
        said = app.card_texts()["title"]
        stage.proof(window.rect)
        stage.expect(app.shown("overlay"), "the click that brings the game back took the sentence away")
        app.read_keys()
        problem = app._views["hideout"]["problem"]
        stage.expect(problem, "the page of the keys says nothing")
    other = stage.other()
    stage.pause(0.5)
    game = stage.windows[0]
    stage.front(game)
    stage.keys_taken()
    stage.press(key)
    stage.wait_for("a line sent in the chat", lambda: "/hideout" in chat(game), 3)
    stage.expect(other.hwnd != desktop.foreground(), "the game did not come back")
    return f"{said} / {problem}"


@case("keys/battle", "what to do, in a sentence; the game keeps the keyboard; the same key takes it away")
def battle(stage):
    """The key of the army mode where there is no battle, then the same key again."""
    stage.game()
    at = stage.press(stage.app.keys["army"])
    stage.wait_for("the panel of the army", lambda: stage.app.shown("army"), 5)
    seen = time.time() - at
    said = stage.wait_for("a sentence in it", lambda: stage.app.page(ARMY).evaluate("document.querySelector('.army-hint')?.innerText.trim()"), 5)
    stage.pause(0.3)
    stage.proof()
    stage.expect(desktop.foreground() == stage.windows[0].hwnd, "the game lost the keyboard")
    at = stage.press(stage.app.keys["army"])
    stage.wait_for("the panel to leave", lambda: not stage.app.shown("army"), 2)
    gone = time.time() - at
    stage.pause(1)
    stage.expect(not stage.app.shown("army"), "the panel came back by itself")
    stage.measure(shown_after_s=seen, gone_after_s=gone)
    return f"{said} (gone after {gone:.2f} s)"


# --- The first run ---------------------------------------------------------------------------------


@case("first/no-character", "the item, its name, and what to do", app="no-character")
def no_character(stage):
    """The key of the card before any character was added."""
    stage.game([sample("en", 0)])
    card = stage.check()
    stage.proof(card.rect)
    expect_names(stage, card, names(sample("en", 0)))
    stage.expect("character" in card.said(), f"the card says: {card.said()}")
    return card.said()


@case("first/at-once", "a card at once, completed when the engine is ready", app="starting")
def at_once(stage):
    """The key of the card as soon as the app is started."""
    stage.game([sample("en", 0)])
    reports = len(stage.app.reports())
    at = stage.press(stage.app.keys["check"])
    first = stage.wait_for("a card", lambda: stage.app.reports()[reports:], 3)[0]
    window = stage.wait_for("the window of the card", lambda: stage.app.shown("overlay"), 2)
    stage.wait_for("the last answer on the card", lambda: is_whole(stage.app.reports()[-1]["payload"]), 30)
    last = stage.app.reports()[-1]
    stage.pause(0.2)
    stage.proof(window.rect)
    stage.expect(last["payload"].get("verdict"), f"no verdict: {last['payload']}")
    stage.measure(first_card_s=first["at"] / 1000 - at, whole_card_s=last["at"] / 1000 - at)
    return " ".join(filter(None, stage.app.card_texts().values()))


@case("first/offline-card", "the verdict; a few words in place of the price", app="offline")
def offline_card(stage):
    """The key of the card without any network."""
    stage.game([CURRENCY, sample("en", 0)])
    seen = []
    for number in range(2):
        stage.aim(*stage.windows[0].over(number))
        card = stage.check()
        stage.proof(card.rect)
        seen.append(card.said())
    return " / ".join(seen)


@case("first/offline-prices", "a short sentence that says to try again", app="offline")
def offline_prices(stage):
    """The key of the prices without any network."""
    stage.game()
    with stash_mode(stage) as page:
        stage.wait_for("the reason", lambda: "again" in page.evaluate(TOTALS), 20)
        stage.pause(0.3)
        stage.proof_with(page)
        return page.evaluate(TOTALS)


# --- The way to the hideout ------------------------------------------------------------------------


@contextmanager
def key_for(stage, action, key):
    """Another key for this action, during one case."""
    app = stage.app
    before = None if app.is_usual(action) else app.keys[action]
    app.set_key(action, key)
    try:
        yield app.keys[action]
    finally:
        app.set_key(action, before)


def chat(window, after=0):
    return [one.get("text", one["what"]) for one in window.events(after, "chat")]


@case("keys/exclusive-full-screen", "the main window says which display option to choose; the way to the hideout still works")
def exclusive_full_screen(stage):
    """The game in *Fullscreen*, where nothing can be shown over it."""
    game = stage.game([CURRENCY], mode="exclusive")
    advice = lambda: stage.app.page(MAIN).evaluate('document.querySelector(".full-screen-advice")?.innerText')
    stage.press(stage.app.keys["check"])
    stage.wait_for("the advice in the main window", advice, 5)
    said = " ".join(advice().split())
    stage.expect(not stage.app.shown("overlay") and not game.events(kind="copy"), "a card was made that nobody can see")
    stage.expect("Windowed Fullscreen" in said, f"it says: {said}")
    stage.press(stage.app.keys["hideout"])
    stage.wait_for("a line sent in the chat", lambda: len(chat(game)) > 1, 3)
    stage.expect(chat(game) == ["opened", "/hideout"], f"chat: {chat(game)}")
    return said


@case("hideout/command", "the chat opens once, and exactly /hideout is sent")
def hideout(stage):
    """The key of the hideout, in the game."""
    game = stage.game()
    at = stage.press(stage.app.keys["hideout"])
    stage.wait_for("a line sent in the chat", lambda: "/hideout" in chat(game) or len(chat(game)) > 1, 3)
    stage.pause(0.5)
    stage.proof()
    stage.expect(chat(game) == ["opened", "/hideout"], f"chat: {chat(game)}")
    sent = [one["t"] for one in game.events(kind="chat")][-1] - at
    stage.measure(sent_after_s=sent)
    return f"/hideout sent {sent:.2f} s after the key"


@case("hideout/keys-held", "nothing before the keys are released, then exactly /hideout")
def hideout_with_keys_held(stage):
    """Ctrl, Shift and F8 for the hideout, held for almost a second."""
    with key_for(stage, "hideout", "ctrl+shift+f8") as key:
        game = stage.game()
        stage.press(key, hold=0.8)
        released = time.time()
        stage.wait_for("a line sent in the chat", lambda: len(chat(game)) > 1, 3)
        stage.pause(0.3)
        stage.proof()
        early = [one for one in game.events(kind="chat") if one["t"] < released - 0.05]
        stage.expect(not early, "the app wrote while the keys were held")
        stage.expect(chat(game) == ["opened", "/hideout"], f"chat: {chat(game)}")
    return "/hideout, once the keys were released"


@case("hideout/keys-never-released", "a sentence that says to release them; nothing is written")
def hideout_with_keys_stuck(stage):
    """Ctrl, Shift and F8 for the hideout, held for more than two seconds."""
    with key_for(stage, "hideout", "ctrl+shift+f8") as key:
        game = stage.game()
        stage.press(key, hold=2.3)
        window = stage.wait_for("a sentence", lambda: stage.app.shown("overlay"), 2)
        stage.pause(0.3)
        said = stage.app.card_texts()
        stage.proof(window.rect)
        stage.expect(not chat(game), f"chat: {chat(game)}")
        stage.expect("elease" in " ".join(said.values()), f"the card says: {said}")
    return said["title"]


@case("hideout/other-window", "nothing is written, neither in the game nor in the other window")
def hideout_then_away(stage):
    """Another window comes in front while the keys of the hideout are still held."""
    with key_for(stage, "hideout", "ctrl+shift+f8") as key:
        game = stage.game()
        other = stage.other()
        stage.front(game)
        stage.keys_taken()
        held = key.split("+")
        try:
            for name in held:
                desktop.key_down(name)
            stage.pause(0.3)
            stage.front(other)
        finally:
            for name in reversed(held):
                desktop.key_up(name)
        stage.pause(1.2)
        stage.proof()
        stage.expect(not chat(game) and not chat(other), f"chat of the game: {chat(game)}, of the other: {chat(other)}")
        written = [one for one in other.events(kind="key") if one["down"] and one["vk"] in (0x0D, 0xE7)]
        stage.expect(not written, "the other window received what was meant for the game")
    return "nothing written anywhere"


# --- The prices on the screen ----------------------------------------------------------------------

VERSIONS = {"Greater": 2, "Perfect": 3}  # better versions of an orb share its picture
LABELS = """(() => {
  const scale = window.devicePixelRatio;
  return [...document.querySelectorAll("#labels .price")].map((node) => {
    const { left, top } = node.getBoundingClientRect();
    return { left: left * scale, top: top * scale, text: node.innerText.trim() };
  });
})()"""


TOTALS = "(document.getElementById('totals')?.innerText ?? '').trim().replaceAll('\\n', ' · ')"


@contextmanager
def stash_mode(stage):
    """The mode, from a press of its key to the next one. Answers the page that draws over the game."""
    key = stage.app.keys["prices"]
    stage.press(key, hold=0.08)
    try:
        stage.wait_for("something over the game", lambda: stage.app.shown("prices"), 10)
        yield stage.app.page(PRICES)
    finally:
        if stage.app.shown("prices") and stage.windows[0].is_ready():
            stage.front(stage.windows[0])
            stage.keys_taken()
            stage.press(key, hold=0.08)
    stage.wait_for("nothing left over the game", lambda: not stage.app.shown("prices"), 2)


def written(page):
    """The labels with a price: the others are only marks."""
    return [one for one in page.evaluate(LABELS) if one["text"]]


def wait_for_prices(stage, page):
    """The prices, once no more of them come, and how long the first ones took."""
    start = time.monotonic()
    labels = stage.wait_for("a price", lambda: written(page), 15)
    seen = time.monotonic() - start
    while True:
        stage.pause(0.8)
        now = written(page)
        if len(now) == len(labels):
            return now, seen
        labels = now


@lru_cache
def priced_items(app):
    """`[(name, picture, count, version)]` of items of one case, their prices, and a divine orb."""
    folder = app.data / "pictures"
    if not (folder / "index.json").exists():
        raise NotRun("the app has no picture of the items yet")
    files = scenes.read_index(folder)
    sharing = {}
    for name, file in files.items():
        sharing.setdefault(file, []).append(name)
    version = lambda name: VERSIONS.get(name.split(" ")[0], 1)
    usable = []
    for name, file in sorted(files.items()):
        if len({version(other) for other in sharing[file]}) == len(sharing[file]) and Image.open(folder / file).size == (108, 108):
            usable.append(name)
    random.Random(7).shuffle(usable)
    asked = usable[:59]
    prices = app.main("get_material_prices", names=[*asked, "Divine Orb"])
    values = {name: line["exalted"] for name, line in prices.items() if line["state"] == "known" and line["exalted"]}
    if "Divine Orb" not in values:
        raise NotRun("the price of a Divine Orb is not known")
    counts = random.Random(8)
    good = [(name, Image.open(folder / files[name]), counts.choice((1, 3, 7, 12, 20, 48, 135, 469)), version(name)) for name in asked if values.get(name, 0) >= 0.05]
    if len(good) < 8:
        raise NotRun(f"only {len(good)} items with a price and a picture")
    return good, values, values["Divine Orb"]


def amounts(text, divine):
    """What a label is worth, in exalted orbs: two amounts when it says two prices."""
    found = re.findall(r"([\d.]+) ?(ex|div)?", text)
    last = found[-1][1] if found else ""  # `1.5–11 ex`: the currency is said once
    return [float(number) * (1 if (unit or last) == "ex" else divine) for number, unit in found]


def stash(stage, wanted=24, rect=None, **options):
    """Shows a stash and an inventory of real items; answers their places and the prices."""
    items, values, divine = priced_items(stage.app)
    items = items[:wanted]
    area = rect or desktop.primary_screen()
    in_stash = len(items) * 2 // 3
    scene, placed = scenes.stash_scene((area.width, area.height), scenes.scattered(items, {"stash": in_stash, "inventory": len(items) - in_stash}))
    file = stage.folder / "stash.png"
    scene.save(file, compress_level=1)
    stage.game(picture=file, rect=rect, **options)
    # Away from the items: the game would show the description of the one under the cursor.
    stage.aim((area.left + area.right) / 2, area.top + 20)
    return placed, values, divine


def compare(placed, labels, values, divine, case_side):
    """Sorts the items: right, wrong price, missed; then the labels on nothing."""
    right, wrong, missed, left_over = [], [], [], list(labels)
    for one in placed:
        near = [label for label in left_over if abs(label["left"] - one.left) < case_side / 4 and abs(label["top"] - one.top) < case_side / 4]
        if not near:
            missed.append(one.name)
            continue
        left_over.remove(near[0])
        if "×?" in near[0]["text"]:  # the price of one, and that their number was not read
            missed.append(f"{one.name} ×{one.count}: {near[0]['text']}")
            continue
        truth = values[one.name] * one.count
        said = amounts(near[0]["text"], divine)
        # Two readings of the prices can be a few minutes apart, and a label is rounded.
        good = said and min(said) * 0.9 - 0.06 <= truth <= max(said) * 1.1 + 0.06
        (right if good else wrong).append(f"{one.name} ×{one.count}: {near[0]['text']} for {truth:.2f} ex")
    return right, wrong, missed, [label["text"] for label in left_over]


def expect_totals(stage, labels, said, divine):
    """The total of the tab, and of the inventory, is the sum of the prices written there."""
    width = stage.windows[0].client.width
    for part, is_inside in (("This tab", lambda left: left < width * 0.4), ("Inventory", lambda left: left > width * 0.6)):
        prices = [min(amounts(one["text"], divine)) for one in labels if is_inside(one["left"]) and amounts(one["text"], divine)]
        found = re.search(rf"{part} · ([^·]+)", said)
        told, right = amounts(found[1], divine)[0] if found else 0, sum(prices)
        stage.expect(abs(told - right) <= right * 0.06 + len(prices) * 0.06, f"{part}: {told:.2f} ex said for {right:.2f} written")


def judge_prices(stage, placed, values, divine):
    with stash_mode(stage) as page:
        labels, seen = wait_for_prices(stage, page)
        said = page.evaluate(TOTALS)
        stage.proof_with(page)
    height = stage.windows[0].client.height
    right, wrong, missed, extra = compare(placed, labels, values, divine, height * scenes.CASE)
    stage.measure(shown_after_s=seen, right=len(right), wrong=wrong, missed=missed, on_nothing=extra, totals=said)
    summary = f"{len(right)} right of {len(placed)}, {len(wrong)} wrong, {len(missed)} missed, {len(extra)} on nothing, after {seen:.1f} s"
    stage.expect(not wrong and not extra and len(missed) <= len(placed) // 10, f"{summary}. {'; '.join(wrong[:3] + missed[:3])} {said if not labels else ''}".strip())
    expect_totals(stage, labels, said, divine)
    return f"{summary}. {said}"


@case("prices/labels", "the right price on each item, for the whole stack; at most 1 in 10 missed", app="prices")
def labels(stage):
    """A stash and an inventory with 24 items on the whole screen."""
    return judge_prices(stage, *stash(stage))


@case("prices/windowed", "the right price on each item, for the whole stack; at most 1 in 10 missed", app="prices")
def labels_in_a_window(stage):
    """The same in a window of 1600 by 900 with a frame."""
    screen = desktop.primary_screen()
    left, top = (screen.width - 1600) // 2, (screen.height - 900) // 2
    return judge_prices(stage, *stash(stage, rect=Rect(left, top, left + 1600, top + 900), mode="windowed"))


@case("prices/interrupted", "the item's card each time; one press more or less changes nothing to the next", app="prices")
def interrupted(stage):
    """The key of the prices, and the key of the item before the prices came: five times."""
    stage.game([CURRENCY])
    key = stage.app.keys["prices"]
    for wait in (0.02, 0.1, 0.2, 0.3, 0.45):
        stage.press(key, hold=0.02)
        stage.pause(wait)
        stage.check()
        stage.press("escape")
        stage.wait_for("the mark of the mode", lambda: stage.app.shown("prices"), 3)
        stage.press(key, hold=0.02)
        stage.wait_for("nothing left over the game", lambda: not stage.app.shown("prices"), 2)
        stage.pause(0.3)
        stage.expect(not stage.app.shown("prices"), "the prices came back")
    return "five times out of five"


@case("prices/black", "a sentence that says which display option to choose", app="prices")
def black(stage):
    """A game whose picture is black, as in exclusive full screen."""
    return sentence(stage, "black", "indowed")


@case("prices/nothing-priced", "the mark of the mode alone, with the key that stops it", app="prices")
def nothing_priced(stage):
    """A game that shows no item."""
    return sentence(stage, "grey", "Stop it with")


def sentence(stage, colour, words):
    stage.game(colour=colour)
    with stash_mode(stage) as page:
        stage.pause(0.8)
        said = page.evaluate(TOTALS)
        stage.proof_with(page)
    stage.expect(words in said, f"it says: {said!r}")
    return said


@case("prices/other-window", "nothing over the other window; the prices again with the game", app="prices")
def prices_beside(stage):
    """Another window comes in front of the prices, then the game again."""
    stash(stage, wanted=8)
    with stash_mode(stage) as page:
        wait_for_prices(stage, page)
        left = time_to_leave(stage, "prices", "other-window")
        stage.pause(0.5)
        stage.expect(not stage.app.shown("prices"), "the prices came back over the other window")
        stage.front(stage.windows[0])
        back = time.monotonic()
        stage.wait_for("the prices again", lambda: stage.app.shown("prices") and written(page), 3)
        back = time.monotonic() - back
        stage.measure(gone_after_s=left, back_after_s=back)
    return f"gone after {left:.2f} s, back after {back:.2f} s"


def add_pictures(folder):
    """One case for each picture of this folder: real screens, whose items nobody listed."""
    for file in sorted(path for path in Path(folder).iterdir() if path.suffix.lower() in (".jpg", ".jpeg", ".png")):
        case(f"prices/picture-{file.stem}", "prices on the items: to be judged on the picture", app="prices", situation=f"The picture {file.name}, as large as the screen allows.")(prices_on(file))


def prices_on(file):
    def on_picture(stage):
        screen = desktop.primary_screen()
        with Image.open(file) as picture:
            width, height = picture.size
        smaller = min(1, screen.width / width, screen.height / height)
        stage.game(picture=file, rect=Rect(screen.left, screen.top, screen.left + round(width * smaller), screen.top + round(height * smaller)))
        with stash_mode(stage) as page:
            labels, seen = wait_for_prices(stage, page)
            said = page.evaluate(TOTALS)
            stage.proof_with(page)
        stage.measure(shown_after_s=seen, labels=[one["text"] for one in labels], drawn_at=round(smaller, 3))
        stage.expect(labels, f"no price: {said}")
        return f"{len(labels)} prices after {seen:.1f} s. {said}"

    return on_picture


# --- The stash mode --------------------------------------------------------------------------------

CARD_TEXT = "document.getElementById('card').hidden ? '' : document.getElementById('card').innerText"
CARD_BOX = """(() => {
  const card = document.getElementById("card");
  if (card.hidden) return null;
  const { left, top, right, bottom } = card.getBoundingClientRect(), scale = window.devicePixelRatio;
  return [left, top, right, bottom].map((side) => side * scale);
})()"""
MARKS = "document.querySelectorAll('#labels .unseen').length"


@contextmanager
def open_stash(stage):
    """The mode over the pictures of `--stash`, with an empty list. Answers the page, and the tabs."""
    file = stage.options.stash
    if not file:
        raise NotRun("no pictures of a stash (--stash)")
    tabs = json.loads(file.read_text("utf-8"))["tabs"]
    with Image.open(file.parent / tabs[0]["picture"]) as picture:
        width, height = picture.size
    screen = desktop.primary_screen()
    if screen.width < width or screen.height < height:
        raise NotRun("the pictures of the stash are larger than the screen")
    stage.app.main("remove_from_stash")
    stage.game(stash=file, rect=Rect(screen.left, screen.top, screen.left + width, screen.top + height))
    away(stage)
    with stash_mode(stage) as page:
        yield page, tabs


def is_over(label, rect, edge=4):
    left, top, width, height = rect
    return left + edge < label["left"] < left + width - edge and top + edge < label["top"] < top + height - edge


def away(stage):
    game = stage.windows[0].client
    stage.aim((game.left + game.right) / 2, game.top + game.height * 0.6)


def next_tab(stage):
    game = stage.windows[0].client
    stage.click(game.left + 300, game.top + 60)
    away(stage)


def tab_of(stage, name):
    return next((tab for tab in stage.app.main("get_stash")["tabs"] if tab["name"] == name), None)


def item_at(stage, place, title):
    """The item of the list the app has there."""
    for item in stage.app.main("get_stash")["items"]:
        there = item["place"] or {}
        if item["title"] == title and all(there.get(side) == value for side, value in (place or {}).items()):
            return item
    return None


@case("stash/tab", "its name, its size, a mark on each item not seen yet; recorded in the app", app="prices")
def stash_tab(stage):
    """A tab of gear, just opened."""
    with open_stash(stage) as (page, tabs):
        start = time.monotonic()
        name = tabs[0]["name"]
        tab = stage.wait_for(f"the tab {name} in the list of the app", lambda: tab_of(stage, name), 10)
        known = time.monotonic() - start
        marks = stage.wait_for("a mark on the items", lambda: page.evaluate(MARKS), 3)
        stage.proof_with(page)
        said = page.evaluate(TOTALS)
        width = stage.windows[0].client.width
        prices = page.evaluate(LABELS)
        lost = [one for one in prices if width * 0.36 < one["left"] < width * 0.65]
        stage.expect(not lost, f"on the scenery, between the stash and the inventory: {lost}")
        expect_totals(stage, prices, said, stage.app.main("get_material_prices", names=["Divine Orb"])["Divine Orb"]["exalted"])
        stage.expect(tab["columns"] == tabs[0]["columns"], f"{tab['columns']} columns")
        stage.expect(marks == len(tab["unknown"]), f"{marks} marks for {len(tab['unknown'])} places not read")
        stage.measure(recorded_after_s=known, marks=marks)
    return f"{name}, {marks} items to look at, after {known:.1f} s. {said}"


@case("stash/hover", "a card with its name in 3 seconds, away from the game's own; kept at its place, at once the second time", app="prices")
def stash_hover(stage):
    """The mouse goes on each item, leaves, and comes back."""
    with open_stash(stage) as (page, tabs):
        stage.wait_for("the tab in the list of the app", lambda: tab_of(stage, tabs[0]["name"]), 10)
        seen = []
        for number, item in enumerate(tabs[0]["hovered"]):
            game, (left, top, width, height) = stage.windows[0].client, item["rect"]
            on = (game.left + left + width / 2, game.top + top + height / 2)
            shown = lambda: item["title"].lower() in page.evaluate(CARD_TEXT).lower()
            times = []
            for _ in range(2):
                stage.aim(*on)
                start = time.monotonic()
                stage.wait_for(f"the card of {item['title']}", shown, 6)
                times.append(time.monotonic() - start)
                stage.pause(0.3)
                box = page.evaluate(CARD_BOX)
                over = box[0] < left + width and left < box[2] and box[1] < top + height and top < box[3]
                stage.expect(not over, f"the card {box} is over the item {item['rect']}")
                on_panel = [one for one in page.evaluate(LABELS) if is_over(one, item["panel"])]
                stage.expect(not on_panel, f"over the panel of the game: {on_panel}")
                if len(times) == 1:
                    stage.proof_with(page, f"-{number}")
                text = page.evaluate(CARD_TEXT)
                away(stage)
                stage.wait_for("the card gone", lambda: not page.evaluate(CARD_TEXT), 2)
            if item["place"]:
                kept = item_at(stage, item["place"], item["title"])
                stage.expect(kept, f"{item['title']} is not in the list of the app, or not at its place")
                missing = [mod for mod in item["mods"] if mod not in kept["text"]]
                stage.expect(not missing, f"not read: {missing}")
            seen.append(f"{item['title']}: {times[0]:.1f} s, then {times[1]:.1f} s ({' / '.join(text.split(chr(10)))})")
            stage.measure(**{f"card_{number}_s": times[0], f"card_{number}_again_s": times[1]})
    return "; ".join(seen)


@case("stash/key", "one copy, its card; the item stays at its place in the list, once", app="prices")
def stash_key(stage):
    """The key of the item, pressed on an item of the stash while the mode is on."""
    with open_stash(stage) as (page, tabs):
        stage.wait_for("the tab in the list of the app", lambda: tab_of(stage, tabs[0]["name"]), 10)
        item = next(one for one in tabs[0]["hovered"] if "text" in one and one["place"])
        game, (left, top, width, height) = stage.windows[0].client, item["rect"]
        stage.aim(game.left + left + width / 2, game.top + top + height / 2)
        stage.wait_for("its card", lambda: item["title"].lower() in page.evaluate(CARD_TEXT).lower(), 6)
        card = stage.check()
        stage.expect(item["title"] in card.said(), f"the card says: {card.said()}")
        kept = item_at(stage, item["place"], item["title"])
        alike = [one for one in stage.app.main("get_stash")["items"] if one["title"] == item["title"]]
        stage.expect(kept and kept["source"] == "copied", f"in the list: {[(one['source'], one['place']) for one in alike]}")
        stage.expect(len(alike) == 1, f"{len(alike)} times in the list")
        stage.proof_with(page)
    return f"{card.said()} · in the list: {kept['source']}, {kept['place']}"


TRADE_SITE = "www.pathofexile.com"


@contextmanager
def price_search(stage, on_hover):
    """The search on the trade site, accepted; `on_hover`: the one the mouse starts too."""
    league = stage.app.main("get_price_settings")["league"]
    choose = lambda search, hover, league: stage.app.main("set_price_settings", league=league, tradeSearch=search, hoverSearch=hover)
    choose(True, on_hover, league or "Standard")
    try:
        yield
    finally:
        choose(False, False, league)


@case("stash/price-on-hover", "one search once the mouse rests on a rare item: none in passing, none again, none without the option", app="offline")
def stash_price_on_hover(stage):
    """No network: a proxy of the bench refuses everything and counts what is asked."""
    asked = lambda: stage.app.network.asked.count(TRADE_SITE)
    with open_stash(stage) as (page, tabs):
        stage.wait_for("the tab in the list of the app", lambda: tab_of(stage, tabs[0]["name"]), 10)
        game, items = stage.windows[0].client, [one for one in tabs[0]["hovered"] if one["mods"]]

        def on(item):
            left, top, width, height = item["rect"]
            stage.aim(game.left + left + width / 2, game.top + top + height / 2)

        def card_of(item, words):
            on(item)
            try:
                stage.wait_for(f"the card of {item['title']}: {words}", lambda: words in page.evaluate(CARD_TEXT), 8)
            except Mismatch as error:
                raise Mismatch(f"{error}; it says {page.evaluate(CARD_TEXT)!r}") from None

        before = asked()
        with price_search(stage, on_hover=False):
            for item in items:
                card_of(item, item["title"])
                stage.pause(2.5)
            stage.expect(asked() == before, "the site was asked without the option")
        unread = {item["title"]: item_at(stage, item["place"], item["title"])["unread"] for item in items}
        sure, unsure = ([item for item in items if bool(unread[item["title"]]) == lacks] for lacks in (False, True))
        if not sure:
            raise NotRun(f"no item read to the last line: {unread}")
        with price_search(stage, on_hover=True):
            for _ in range(4):
                for item in items:
                    on(item)
                    stage.pause(0.45)
            away(stage)
            stage.pause(1)
            for item in unsure:
                card_of(item, "could not be read")
                stage.pause(2.5)
            stage.expect(asked() == before, "the site was asked for an item only passed over, or not read to the last line")
            card_of(sure[0], "Looking for its price")
            stage.proof_with(page, "-looking")
            card_of(sure[0], "the trade site does not answer")
            stage.proof_with(page, "-refused")
            stage.expect(asked() == before + 1, f"{asked() - before} searches for one rest")
            away(stage)
            stage.pause(0.5)
            card_of(sure[0], "the trade site does not answer")
            stage.pause(2)
            stage.expect(asked() == before + 1, f"{asked() - before} searches for the same item")
            stage.expect(not any(one["waiting"] for one in stage.app.main("get_stash")["items"]), "an item still waits for its price")
        text = " / ".join(page.evaluate(CARD_TEXT).splitlines())
    return f"one search asked; {len(unsure)} item with a line not read, never asked. {text}"


@case("stash/tabs", "no price of the last tab left on the next one; each tab kept, and known again", app="prices")
def stash_tabs(stage):
    """From a tab to the next ones, then the first one again."""
    with open_stash(stage) as (page, tabs):
        seen, first = [], None
        for turn in [*tabs, tabs[0]]:
            left_at = lambda: [one for one in page.evaluate(LABELS) if one["left"] < stage.windows[0].client.height * 0.6]
            if turn["name"] is None:
                stage.wait_for("nothing left on the closed stash", lambda: not left_at(), 3)
            else:
                tab = stage.wait_for(f"the tab {turn['name']} in the list", lambda: tab_of(stage, turn["name"]), 12)
                stage.pause(1.5)
                held = [one for one in stage.app.main("get_stash")["items"] if (one["place"] or {}).get("tab") == tab["id"]]
                stage.proof_with(page, f"-{turn['name']}")
                seen.append(f"{turn['name']}: {len(held)} items, {len(tab['unknown'])} to look at, {len(left_at())} marks")
                stage.measure(**{turn["name"]: sorted(f"{one['title']} ×{one['count']}" for one in held)})
                first = first or tab["id"]
            before = [(round(one["left"]), round(one["top"])) for one in left_at()]
            start = time.monotonic()
            next_tab(stage)
            stage.wait_for("the last prices gone", lambda: not before or [(round(one["left"]), round(one["top"])) for one in left_at()] != before, 3)
            seen[-1] += f", gone {time.monotonic() - start:.2f} s after the mouse went to click" if turn["name"] else ""
        names = [tab["name"] for tab in stage.app.main("get_stash")["tabs"]]
        stage.expect(sorted(names) == sorted(one["name"] for one in tabs if one["name"]), f"the tabs of the list: {names}")
        stage.expect(tab_of(stage, tabs[0]["name"])["id"] == first, "the first tab was taken for another one")
    return "; ".join(seen)


@case("stash/mouse-stays", "the tab without a grid is priced and kept, the mouse still on its name", app="prices")
def stash_mouse_stays(stage):
    """A click on the name of each tab, down to one without a grid, and the mouse left there."""
    with open_stash(stage) as (page, tabs):
        game = stage.windows[0].client
        for at, turn in enumerate(tabs):
            if at:
                stage.click(game.left + 300, game.top + 60)
            tab = stage.wait_for(f"the tab {turn['name']} in the list", lambda turn=turn: tab_of(stage, turn["name"]), 12)
            if tab["columns"] == 0:
                break
        stage.expect(tab["columns"] == 0, "no tab without a grid in the pictures")
        kept = lambda: [one for one in stage.app.main("get_stash")["items"] if (one["place"] or {}).get("tab") == tab["id"]]
        stage.wait_for("its items in the list", kept, 8)
        stage.pause(0.5)
        stage.proof_with(page)
        return f"{turn['name']}: {len(kept())} items, {len(written(page))} prices over the game"


@case("stash/own-drawing", "each item in the slot that is for it, or where it was seen in a tab the app does not know", app="prices")
def stash_own_drawing(stage):
    """The tabs without a grid: the app knows the drawing of some of them."""
    with open_stash(stage) as (page, tabs):
        if not any("slots" in tab for tab in tabs):
            raise NotRun("no tab with `slots` in the pictures")
        seen = []
        for turn in tabs:
            if turn["name"] is None:
                continue
            tab = stage.wait_for(f"the tab {turn['name']} in the list", lambda turn=turn: tab_of(stage, turn["name"]), 12)
            stage.pause(2)
            tab = tab_of(stage, turn["name"])
            slots, pages = tab.get("slots", []), tab.get("pages", [])
            stage.expect((len(slots), len(pages)) == (turn.get("slots", 0), turn.get("pages", 0)), f"{turn['name']}: {len(slots)} slots, {len(pages)} pages")
            held = [one for one in stage.app.main("get_stash")["items"] if (one["place"] or {}).get("tab") == tab["id"]]
            for one in held:
                there = tuple(one["place"].get(side) for side in "xywh")
                if slots:
                    fit = [slot for slot in slots if tuple(slot[side] for side in "xywh") == there and slot["item"] in (None, one["title"])]
                    stage.expect(len(fit) == 1, f"{one['title']} is not in a slot for it: {there}")
                else:
                    stage.expect(None not in there and all(0 <= side <= 1 for side in there), f"{one['title']} is at {there}")
            ghosts = {one["title"] for one in held} & set(turn.get("absent", []))
            stage.expect(not ghosts, f"{turn['name']}: {ghosts} only drawn in an empty slot")
            stage.proof_with(page, f"-{turn['name']}")
            stage.measure(**{turn["name"]: sorted(f"{one['title']} ×{one['count']}" for one in held)})
            seen.append(f"{turn['name']}: {len(held)} items, {len(tab['unknown'])} to look at")
            for item in turn["hovered"]:
                game, (left, top, width, height) = stage.windows[0].client, item["rect"]
                stage.aim(game.left + left + width / 2, game.top + top + height / 2)
                stage.wait_for(f"the card of {item['title']}", lambda item=item: item["title"].lower() in page.evaluate(CARD_TEXT).lower(), 6)
                stage.wait_for(f"{item['title']} in its slot", lambda item=item: item_at(stage, item["place"], item["title"]), 3)
                stage.proof_with(page, f"-{turn['name']}-card")
                away(stage)
                stage.pause(1.5)
                after = [one for one in stage.app.main("get_stash")["items"] if (one["place"] or {}).get("tab") == tab["id"]]
                lost = {one["id"] for one in held} - {one["id"] for one in after}
                stage.expect(not lost, f"behind the panel of {item['title']}, the app lost {lost}")
            next_tab(stage)
    return "; ".join(seen)


@case("stash/cost", "less than a tenth of the processor at rest, less than a quarter while hovering", app="prices")
def stash_cost(stage):
    """The processor used by the app: without the mode, with it, and while the mouse goes over the items."""

    def used(seconds, act=lambda: None):
        before, start = stage.app.tree.busy(), time.monotonic()
        while time.monotonic() - start < seconds:
            act()
            stage.pause(0.1)
        return (stage.app.tree.busy() - before) / (time.monotonic() - start) / os.cpu_count() * 100

    with open_stash(stage) as (page, tabs):
        stage.wait_for("the tab in the list of the app", lambda: tab_of(stage, tabs[0]["name"]), 10)
        stage.pause(3)
        rest = used(6)
        places, turn = [item["rect"] for item in tabs[0]["hovered"]], count()

        def hover():
            left, top, width, height = places[next(turn) % len(places)]
            game = stage.windows[0].client
            stage.aim(game.left + left + width / 2, game.top + top + height / 2)
            stage.pause(1)

        busy = used(9, hover)
    without = used(4)
    stage.measure(without=without, at_rest=rest, hovering=busy)
    stage.expect(rest - without < 10 and busy - without < 25, f"{rest:.1f} % at rest, {busy:.1f} % while hovering, {without:.1f} % without the mode")
    return f"{without:.1f} % of the processor without the mode, {rest:.1f} % with it, {busy:.1f} % while hovering"


# --- The panel of the guide ------------------------------------------------------------------------

# Clearfell has a bonus to tick.
CLEARFELL = '2026/01/02 09:43:{second:02} 1786135093 2caa22d2 [DEBUG Client 4438] Generating level 2 area "G1_2" with seed 25\n'
_seconds = count()
BOX = """(() => {
  const box = document.querySelector("#panel input");
  if (!box) return null;
  const { left, top, width, height } = box.getBoundingClientRect(), scale = window.devicePixelRatio;
  return { x: (left + width / 2) * scale, y: (top + height / 2) * scale, ticked: box.checked };
})()"""


@contextmanager
def guide_panel(stage, place="top_left"):
    """The panel, for a player in Clearfell. Answers a function that gives its window."""
    app = stage.app
    was_on = app.main("get_guide")["on"]
    log = stage.folder / "Client.txt"
    log.write_text("", "utf-8")
    try:
        app.main("set_guide_log", path=str(log))
        app.main("set_guide", on=True)
        app.main("set_guide_panel", on=True, place=place)
        with log.open("a", encoding="utf-8", newline="") as lines:
            lines.write(CLEARFELL.format(second=next(_seconds) % 60))
        yield lambda: app.shown("guide")
    finally:
        app.main("set_guide_panel", on=False, place="middle_left")
        app.main("set_guide", on=was_on)
        app.main("set_guide_log", path="")


@case("guide/places", "at each place, in the game and close to its edge")
def guide_places(stage):
    """The panel at its four places."""
    with guide_panel(stage) as panel:
        game = stage.game().client
        stage.wait_for("the panel", panel, 6)
        gaps = {}
        for place in ("top_right", "middle_right", "middle_left", "top_left"):
            stage.app.main("set_guide_panel", on=True, place=place)
            stage.pause(0.8)
            window = stage.wait_for("the panel", panel, 2)
            rect, unit = window.rect, max(window.scale, game.height / 1080)
            stage.proof()
            across = rect.left - game.left if place.endswith("left") else game.right - rect.right
            down = rect.top - game.top if place.startswith("top") else abs((rect.top + rect.bottom) - (game.top + game.bottom)) / 2
            gaps[place] = [across, down]
            stage.expect(game.contains(rect), f"{place}: {tuple(rect)} goes out of the game")
            near = across <= 40 * unit and (down <= 40 * unit if place.startswith("top") else down <= 3)
            stage.expect(near, f"{place}: {across} px from the side, {down} px from the top or the middle")
        stage.measure(gaps_px=gaps, size_px=[rect.width, rect.height])
    return ", ".join(f"{place} {across:.0f} px from the side" for place, (across, _) in gaps.items())


@case("guide/clicks", "a click on a box ticks it and does not reach the game; beside the panel it does")
def guide_clicks(stage):
    """A click on a box to tick, on the title of the panel, then beside the panel."""
    with guide_panel(stage) as panel:
        game = stage.game()
        window = stage.wait_for("the panel", panel, 6)
        page = stage.app.page(GUIDE)
        box = stage.wait_for("a box to tick", lambda: page.evaluate(BOX), 3)
        stage.pause(0.5)
        window = panel()
        clicks = lambda: len([one for one in game.events(kind="button") if one["down"]])

        stage.click(window.rect.left + box["x"], window.rect.top + box["y"])
        stage.pause(0.6)
        after = page.evaluate(BOX)
        reached = clicks()
        if after and after["ticked"] != box["ticked"]:  # put back
            stage.click(window.rect.left + after["x"], window.rect.top + after["y"])
            stage.pause(0.4)
        stage.proof(window.rect)
        stage.expect(after and after["ticked"] != box["ticked"], "the box did not change")
        stage.expect(reached == 0, "the click on the box also reached the game")

        before = clicks()
        stage.click(window.rect.left + 8, window.rect.top + 8)
        stage.pause(0.3)
        through = clicks() - before
        before = clicks()
        stage.click(window.rect.right + 40, window.rect.top + 8)
        stage.pause(0.3)
        stage.expect(clicks() == before + 1, "the click beside the panel did not reach the game")
        stage.expect(desktop.foreground() == game.hwnd, "the game lost the keyboard")
        stage.measure(click_on_the_title_reaches_the_game=bool(through))
    return f"the box took its click; the title {'lets it through' if through else 'keeps it'}; beside, the game had it"


@case("guide/other-window", "it leaves with the game, and comes back with it")
def guide_hidden(stage):
    """Another window comes in front, then the game again."""
    with guide_panel(stage) as panel:
        game = stage.game()
        stage.wait_for("the panel", panel, 6)
        stage.other()
        left = time.monotonic()
        stage.wait_for("the panel gone", lambda: not panel(), 2)
        gone = time.monotonic() - left
        stage.front(game)
        back = time.monotonic()
        window = stage.wait_for("the panel again", panel, 2)
        came = time.monotonic() - back
        stage.pause(0.2)
        stage.proof(window.rect)
        stage.measure(gone_after_s=gone, back_after_s=came)
    return f"gone after {gone:.2f} s, back after {came:.2f} s"
