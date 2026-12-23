"""Writes THIRD-PARTY-NOTICES.txt: the licences of what is inside the installed app.

    python tools/notices/build_notices.py <Path of Building 2 folder>

Run it from the root of the repository after a change of Cargo.lock. It reads the sources cargo already
downloaded, and the licence of Path of Building 2, whose start file `headless.lua` is adapted.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

APP = "poe2-desktop"
TARGET = "x86_64-pc-windows-msvc"
OUTPUT = Path("THIRD-PARTY-NOTICES.txt")
NAMES = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense)", re.IGNORECASE)
RULE = "=" * 100

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


def shipped_packages():
    """The libraries compiled into the app, plus LuaJIT, which a build script compiles."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
    data = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
    packages = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    ours = set(data["workspace_members"])
    waiting = [key for key in ours if packages[key]["name"] == APP]
    seen = set(waiting)
    while waiting:
        for dependency in nodes[waiting.pop()]["deps"]:
            key = dependency["pkg"]
            compiled_in = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if key not in seen and (compiled_in or packages[key]["name"] == "luajit-src"):
                seen.add(key)
                waiting.append(key)
    return sorted((packages[key] for key in seen - ours), key=lambda package: package["name"])


def licence_texts(package):
    """The licence files of a library; the MIT one alone when it offers a choice."""
    folder = Path(package["manifest_path"]).parent
    files = sorted(path for path in folder.iterdir() if path.is_file() and NAMES.match(path.name))
    files += sorted(folder.glob("luajit2/COPYRIGHT"))
    if package["license_file"]:
        files.append(folder / package["license_file"])
    mit = [path for path in files if "mit" in path.name.lower()]
    if mit and re.search(r"\bOR\b|/", package["license"] or ""):
        files = mit
    texts = [path.read_text(encoding="utf8", errors="replace") for path in dict.fromkeys(files)]
    return ["\n".join(line.rstrip() for line in text.splitlines()).strip() for text in texts]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    path_of_building = Path(sys.argv[1], "LICENSE.md").read_text(encoding="utf8").strip()
    groups, without_file = {}, []
    packages = shipped_packages()
    for package in packages:
        name = f"{package['name']} {package['version']} ({package['license']})"
        texts = licence_texts(package)
        if not texts:
            without_file.append((name, package))
        for text in texts:
            groups.setdefault(text, []).append(name)

    parts = [
        "POE2 Manager: licences of the software it includes\n\n"
        "The code of POE2 Manager is under the MIT licence (LICENSE). This file is written by\n"
        "tools/notices/build_notices.py: do not edit it by hand.",
        f"Path of Building 2 (start file adapted in crates/poe2-pob/src/headless.lua)\n\n{path_of_building}",
    ]
    for text, names in groups.items():
        parts.append("\n".join(names) + "\n\n" + text)
    if without_file:
        lines = [
            f"{name}\n    by {', '.join(package['authors']) or 'its contributors'}, {package['repository'] or 'crates.io'}"
            for name, package in without_file
        ]
        parts.append("These libraries come without a licence file; each names its licence in brackets:\n\n"
                     + "\n".join(lines) + "\n\nText of the MIT licence:\n\n" + MIT)
    OUTPUT.write_text(f"\n\n{RULE}\n".join(parts) + "\n", encoding="utf8", newline="\n")
    print(f"{len(packages)} libraries, {len(groups)} texts, {len(without_file)} without a file")
    for name, _ in without_file:
        print("  no file:", name)


if __name__ == "__main__":
    main()
