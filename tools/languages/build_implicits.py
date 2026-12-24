"""Builds crates/poe2-lang/data/implicits.tsv from the item bases of PoB2.

Usage: python -I build_implicits.py <PoB2's src folder> <data folder>

One base per line: its name, then each line of its implicit mod, in English, separated by tabs; a line
the game writes in two ways is there twice. A panel of the game does not say which lines are implicit:
this does (ADR-0022).
"""

import pathlib
import re
import sys

BASE = re.compile(r'^itemBases\["[^"]+"\] = \{(.*?)^\}', re.S | re.M)
NAME = re.compile(r'^\s*name = "([^"]+)"', re.M)
IMPLICIT = re.compile(r'^\s*implicit = "([^"]*)"', re.M)
# PoB2's own marks: `{variant:1}`.
MARK = re.compile(r"\{[^}]*\}")
# Shown among the properties of the item, not among its mods.
SKILL = "Grants Skill:"
# PoB2 writes this one as if there were always one of them.
SLOT = re.compile(r"^Has \(\d+-\d+\) Charm Slot$")


def main(source, data):
    lines = set()
    for file in sorted((pathlib.Path(source) / "Data" / "Bases").glob("*.lua")):
        for body in BASE.findall(file.read_text("utf-8")):
            name, implicit = NAME.search(body), IMPLICIT.search(body)
            if name and implicit:
                texts = [MARK.sub("", text) for text in implicit.group(1).split(r"\n")]
                texts = [text for text in texts if text and not text.startswith(SKILL)]
                texts += [f"{text}s" for text in texts if SLOT.match(text)]
                if texts:
                    lines.add("\t".join([name.group(1), *texts]))
    out = pathlib.Path(data) / "implicits.tsv"
    out.write_text("\n".join(sorted(lines)) + "\n", "utf-8", newline="\n")
    print(f"{len(lines)} bases with an implicit in {out.name}")


main(*sys.argv[1:])
