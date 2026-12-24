"""Pictures of an open stash and inventory, drawn when they are needed and never committed.

    python scenes.py <folder>    writes one scene per usual size, with made-up items

The sizes are those `crates/poe2-screen` reads: a case is 52.67 pixels in a window 1080 high.
"""

import json
import math
import sys
from pathlib import Path
from typing import NamedTuple

import numpy
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
DIGITS = ROOT / "crates/poe2-screen/data/digits.txt"
SHADES = " .:-=+*#%@"

CASE = 52.67 / 1080  # side of a case, for a window one pixel high
INVENTORY = 660 / 1080  # left edge of the inventory, from the right of the window
DRAWN, MARGIN = 104, 4  # pixels a case has in a picture of the game, and around the whole
FINE = 64  # pixels a case has where the digits were drawn
NUMBER_AT = (5, 4)  # of those, where a number starts
PANEL = (10, 10, 30)
# Corner of the first case in each panel, for a window one pixel high, then columns and rows.
GRIDS = {"stash": (14 / 1080, 126 / 1080, 12, 12), "inventory": (14 / 1080, 588 / 1080, 12, 5)}


class Item(NamedTuple):
    """An item to put on a scene."""

    name: str
    picture: Image.Image
    zone: str  # "stash" or "inventory"
    column: int
    row: int
    count: int | None = None  # the number of the stack
    version: int = 1  # 2 or 3: with strokes


class Placed(NamedTuple):
    """An item of a scene, and where it is, in pixels."""

    name: str
    zone: str
    left: float
    top: float
    width: float
    height: float
    count: int | None
    version: int


def stash_scene(size, items, pictures_folder=None, seed=1):
    """The picture of a screen of this size, and what is on it.

    An item can give the name of its file in `pictures_folder` in place of its picture.
    """
    width, height = size
    case = height * CASE
    scene = scenery(size, seed)
    placed = []
    for zone, (across, down, columns, rows) in GRIDS.items():
        panel = 0 if zone == "stash" else width - height * INVENTORY
        corner = (panel + across * height, down * height)
        draw_panel(scene, panel, corner, case, (columns, rows), seed)
        for item in items:
            if item.zone != zone:
                continue
            picture = item.picture
            if not isinstance(picture, Image.Image):
                picture = Image.open(Path(pictures_folder) / picture)
            wide, high = cases_of(picture)
            if item.column + wide > columns or item.row + high > rows:
                raise ValueError(f"{item.name} is out of the {zone}")
            left, top = corner[0] + item.column * case, corner[1] + item.row * case
            draw_item(scene, picture.convert("RGBA"), (left, top), case)
            if item.count is not None:
                put(scene, number(item.count), (left, top), FINE / case)
            if item.version > 1:
                put(scene, strokes(item.version), (left, top), FINE / case)
            placed.append(Placed(item.name, zone, left, top, wide * case, high * case, item.count, item.version))
    return scene.convert("RGB"), placed


def cases_of(picture):
    return tuple(max(1, side // DRAWN) for side in picture.size)


def scenery(size, seed):
    """Something brown and uneven, as the world behind the panels."""
    chance = numpy.random.default_rng(seed)
    coarse = chance.integers(18, 70, (size[1] // 40 + 2, size[0] // 40 + 2, 1))
    colours = (coarse * numpy.array([1.0, 0.85, 0.65])).astype(numpy.uint8)
    return Image.fromarray(colours).resize(size, Image.Resampling.BICUBIC).convert("RGBA")


def draw_panel(scene, left, corner, case, cells, seed):
    """A dark panel over the whole height, and the thin lines between its cases."""
    chance = numpy.random.default_rng(seed + 1)
    start = round(left)
    end = min(scene.width, round(left + scene.height * INVENTORY))
    dark = numpy.array(PANEL) + chance.integers(0, 4, (scene.height, end - start, 3))
    across, down = numpy.arange(start, end) - corner[0], numpy.arange(scene.height) - corner[1]
    inside_x = (across >= 0) & (across <= cells[0] * case + 1)
    inside_y = (down >= 0) & (down <= cells[1] * case + 1)
    lines = (across % case < 1) & inside_x & inside_y[:, None] | (down % case < 1)[:, None] & inside_x & inside_y[:, None]
    dark[lines] = (32, 29, 34)
    scene.paste(Image.fromarray(dark.astype(numpy.uint8)), (start, 0))


def draw_item(scene, picture, corner, case):
    wide, high = cases_of(picture)
    # The game hides the lines of the cases under the dark ground of an item. A line left there,
    # however faint, stands where a "1" would: the app then says the number is not clear.
    ends = [math.ceil(at + side * case) + 1 for at, side in zip(corner, (wide, high))]
    scene.paste(PANEL, (math.floor(corner[0]), math.floor(corner[1]), *ends))
    # A picture can be larger or smaller than usual: its own width says how much.
    grown = picture.width / (wide * DRAWN + MARGIN)
    put(scene, picture, corner, DRAWN * grown / case, MARGIN / 2 * grown)


def put(scene, picture, corner, scale, margin=0.0):
    """Draws `picture` so that `scale` of its pixels make one, its point (margin, margin) at
    `corner`: the corner of a case falls between two pixels."""
    room = math.ceil(scale) * 2 + 4
    padded = Image.new("RGBA", (picture.width + 2 * room, picture.height + 2 * room))
    padded.paste(picture, (room, room))
    starts = [max(0, math.floor(at - margin / scale)) for at in corner]
    ends = [math.ceil(at + (side - margin) / scale) for at, side in zip(corner, picture.size)]
    ends = [min(end, side) for end, side in zip(ends, scene.size)]
    source = [(edge - at) * scale + margin + room for edges in (starts, ends) for edge, at in zip(edges, corner)]
    size = [end - start for start, end in zip(starts, ends)]
    scene.alpha_composite(padded.resize(size, Image.Resampling.LANCZOS, source), tuple(starts))


def digit_shapes():
    """For each digit, how much the next one is moved, and its shades from 0 to 9."""
    shapes = {}
    for line in DIGITS.read_text("ascii").splitlines():
        if line.startswith("|"):
            shapes[digit][1].append([SHADES.index(shade) for shade in line.strip("|")])
        else:
            digit, advance = line.split(" ")
            shapes[digit] = (int(advance) + 1, [])
    return {digit: (advance, numpy.array(rows)) for digit, (advance, rows) in shapes.items()}


def written(shades):
    """White on the thin dark line the game draws around a sign; nothing elsewhere."""
    ink = numpy.pad(shades, 2) >= 3
    near = numpy.zeros_like(ink)
    for down in range(-2, 3):
        for across in range(-2, 3):
            near |= numpy.roll(ink, (down, across), (0, 1))
    white = numpy.pad(shades, 2) * 27
    opaque = near * 255
    return Image.fromarray(numpy.stack([white, white, white, opaque], axis=2).astype(numpy.uint8))


def number(count):
    """The number of a stack, with a case of `FINE` pixels around it."""
    shapes = digit_shapes()
    digits = [shapes[digit] for digit in str(count)]
    line = numpy.zeros((digits[0][1].shape[0], sum(shape.shape[1] for _, shape in digits)), int)
    x = 0
    for advance, shape in digits:
        part = line[:, x : x + shape.shape[1]]
        numpy.maximum(part, shape, out=part)
        x += advance
    return in_case(written(line), NUMBER_AT)


def strokes(version):
    """The II or III of the better versions of an orb."""
    line = numpy.zeros((12, version * 5), int)
    for stroke in range(version):
        line[:, stroke * 5 : stroke * 5 + 2] = 9
    return in_case(written(line), (44, 45))


def in_case(sign, corner):
    # `written` added two pixels on each side.
    whole = Image.new("RGBA", (max(FINE, sign.width + corner[0]), FINE))
    whole.paste(sign, (corner[0] - 2, corner[1] - 2))
    return whole


def read_index(pictures_folder):
    """`{name of an item: name of its file}`, for the pictures the app already downloaded."""
    folder = Path(pictures_folder)
    index = json.loads((folder / "index.json").read_text("utf-8"))
    files = {name: Path(path.replace("/", "~")).with_suffix(".webp").name for name, path in index.items()}
    there = {file.name for file in folder.glob("*.webp")}
    return {name: file for name, file in files.items() if file in there}


def scattered(pictures, zones, seed=1):
    """Items of one case at places drawn at random, always the same for the same seed.

    `pictures`: (name, picture or file, count, version) of each; `zones`: how many go in each.
    """
    chance = numpy.random.default_rng(seed)
    places = []
    for zone, wanted in zones.items():
        _, _, columns, rows = GRIDS[zone]
        chosen = chance.choice(columns * rows, wanted, replace=False)
        places += [(zone, int(place % columns), int(place // columns)) for place in chosen]
    return [Item(name, picture, *place, count, version) for (name, picture, count, version), place in zip(pictures, places)]


def made_up(seed, cases=(1, 1)):
    """A round picture like those of the game's files, for a scene without any of them."""
    width, height = (side * DRAWN + MARGIN for side in cases)
    across = numpy.linspace(-0.5, 0.5, width)[None, :]
    down = numpy.linspace(-0.5, 0.5, height)[:, None]
    # One of the three colours stays dark: white would be read as a part of the number.
    parts = numpy.random.default_rng(seed).permutation([1.0, 0.7, 0.2])
    waves = [(numpy.sin(across * (9 + seed % 5) + down * (4 + seed % 11) + seed * 7 + turn * 3) * 90 + 130) * part for turn, part in enumerate(parts)]
    inside = (across**2 + down**2 < 0.2) * 255
    layers = numpy.stack([*waves, inside * numpy.ones_like(waves[0])], axis=2)
    return Image.fromarray(layers.astype(numpy.uint8))


def write_examples(folder):
    folder.mkdir(parents=True, exist_ok=True)
    counts = [1, 7, 20, 35, 469, 1287, 5000, None]
    pictures = [(f"item {seed}", made_up(seed), counts[seed % 8], 1 + seed % 3) for seed in range(40)]
    for size in ((1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440)):
        scene, placed = stash_scene(size, scattered(pictures, {"stash": 28, "inventory": 12}))
        name = f"scene-{size[0]}x{size[1]}"
        scene.save(folder / f"{name}.png")
        (folder / f"{name}.json").write_text(json.dumps([one._asdict() for one in placed], indent=1), "utf-8")
        print(f"{name}: {len(placed)} items")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python scenes.py <folder outside the repository>")
    write_examples(Path(sys.argv[1]))
