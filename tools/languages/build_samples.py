"""Writes crates/poe2-lang/tests/samples/<code>.txt: the same items as the game would copy them
in each language.

Usage: python -B -X utf8 build_samples.py <folder where pathofexile-dat ran> <samples folder>

These are RECONSTRUCTED from the game's text files, not copied from a running game: they check
the reader, not that the game writes exactly this. Replace them with real copies when possible.
"""

import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from build_dictionaries import LANGUAGES, descriptions, forms, overlap, plain, table  # noqa: E402

RING = """Item Class: Rings
Rarity: Rare
Viper Loop
Ruby Ring
--------
Requires: Level 40
--------
Item Level: 79
--------
{ Implicit Modifier }
+28(20-30)% to Fire Resistance (implicit)
--------
{ Prefix Modifier "Rotund" (Tier: 3) }
+78(70-84) to maximum Life
{ Prefix Modifier "Chilled" (Tier: 6) }
Adds 5(4-6) to 8(7-11) Cold damage to Attacks
{ Suffix Modifier "of the Kaleidoscope" (Tier: 4) }
+9(9-11)% to all Elemental Resistances
{ Desecrated Suffix Modifier "of Grounding" (Tier: 3) }
+34(31-35)% to Lightning Resistance"""
ARMOUR = """Item Class: Body Armours
Rarity: Rare
Grim Shell
Soldier Cuirass
--------
Quality: +12% (augmented)
Armour: 1,254 (augmented)
--------
Requires: Level 45, 60 Str
--------
Sockets: S S
--------
Item Level: 52
--------
+12% to Fire Resistance (rune)
--------
+85 to Armour
40% increased Armour
+64 to maximum Life
+23% to Chaos Resistance (fractured) — Unscalable Value
--------
Corrupted"""
BOW = """Item Class: Bows
Rarity: Normal
Superior Shortbow
--------
Quality: +7% (augmented)
Physical Damage: 7-14 (augmented)
Critical Hit Chance: 5.00%
Attacks per Second: 1.25
--------
Requires: Level 5
--------
Item Level: 6"""
MAGIC = """Item Class: Rings
Rarity: Magic
Ruby Ring
--------
Item Level: 12
--------
+21% to Fire Resistance (implicit)
--------
10% increased Rarity of Items found"""
UNIQUE = """Item Class: Helmets
Rarity: Unique
Goldrim
Felt Cap
--------
Evasion Rating: 45 (augmented)
--------
Item Level: 30
--------
+35% to all Elemental Resistances
Unidentified"""
WAND = """Item Class: Wands
Rarity: Normal
Withered Wand
--------
Grants Skill: Level 11 Chaos Bolt
--------
Item Level: 6"""
ORB = """Item Class: Stackable Currency
Rarity: Currency
Exalted Orb
--------
Stack Size: 15/20"""
ITEMS = [RING, ARMOUR, BOW, MAGIC, UNIQUE, WAND, ORB]

LABELS = {
    "Item Class": "ItemDisplayStringClass", "Rarity": "ItemDisplayStringRarity",
    "Item Level": "ItemDisplayStringItemLevel", "Quality": "Quality",
    "Armour": "ItemDisplayArmourArmour", "Evasion Rating": "ItemDisplayArmourEvasionRating",
    "Sockets": "ItemDisplayStringSockets", "Stack Size": "ItemDisplayStackSize",
    "Physical Damage": "ItemDisplayWeaponPhysicalDamage",
    "Critical Hit Chance": "ItemDisplayWeaponCriticalStrikeChance",
    "Attacks per Second": "ItemDisplayWeaponAttacksPerSecond",
}
FLAGS = {"Corrupted": "ItemPopupCorrupted", "Unidentified": "ItemPopupUnidentified"}
NUMBER = re.compile(r"[+-]?(\d+)(\(\d+-\d+\))?")


class Game:
    def __init__(self, folder):
        self.folder = folder
        self.tables = {}
        self.wordings = {}
        for _, texts in descriptions(folder / "files" / "data@StatDescriptions@stat_descriptions.csd"):
            for limits, text, _ in texts["English"]:
                key = re.sub(r"\{\d*(:[^}]*)?\}", "#", text).lower()
                self.wordings.setdefault(key, (limits, texts))

    def rows(self, language, name):
        key = (language, name)
        if key not in self.tables:
            self.tables[key] = table(self.folder, language, name)
        return self.tables[key]

    def string(self, language, key):
        text = next(row["Text"] for row in self.rows(language, "ClientStrings") if row["Id"] == key)
        return forms(plain(text))[0]

    def name(self, language, sheet, english, column="Name", keep=lambda row: True):
        for one, other in zip(self.rows("English", sheet), self.rows(language, sheet)):
            if one[column] and plain(one[column]) == english and keep(one):
                return forms(plain(other[column]))[0].strip()
        raise KeyError(english)

    def mod(self, language, line):
        numbers = NUMBER.findall(line)
        key = re.sub(NUMBER, "#", line).lower()
        limits, texts = self.wordings[key]
        values = [(int(n), int(n)) for n, _ in numbers]
        wanted = texts.get(language) or texts["English"]
        text = next(t for l, t, _ in wanted if overlap(l[: len(values)], values))
        order = iter(range(9))

        def fill(match):
            digits, rolled = numbers[int(match.group(1) or next(order))]
            return ("+" if match.group(2) and "+" in match.group(2) else "") + digits + rolled

        return re.sub(r"\{(\d*)(:[^}]*)?\}", fill, text)

    def line(self, language, line, item):
        rarity = re.search("Rarity: (.*)", item).group(1)
        lines = item.split("\n")
        if line == "--------":
            return line
        if line in FLAGS:
            return self.string(language, FLAGS[line])
        if line.startswith("{"):
            return self.header(language, line)
        if line.startswith("Requires: "):
            words = []
            for piece in line[len("Requires: "):].split(", "):
                one, two = piece.split()
                if one == "Level":
                    words.append(self.string(language, "Level") + " " + two)
                else:
                    words.append(one + " " + self.string(language, "StrengthShort").strip())
            return self.string(language, "ItemRequirementsLabel").strip() + " " + ", ".join(words)
        if line.startswith("Grants Skill: "):
            level, skill = re.match(r"Grants Skill: Level (\d+) (.*)", line).groups()
            name = self.name(language, "ActiveSkills", skill, "DisplayedName")
            return self.string(language, "ItemDisplayGrantedSkill").replace("{0}", name).replace("{1}", level)
        if ": " in line:
            label, value = line.split(": ", 1)
            if label == "Item Class":
                value = self.name(language, "ItemClasses", value)
            if label == "Rarity":
                value = self.string(language, "ItemDisplayString" + value)
            return self.string(language, LABELS[label]) + ": " + value
        if line in lines[2:4]:
            if rarity == "Unique" and line == lines[2]:
                return self.name(language, "Words", line, "Text2")
            if rarity == "Rare" and line == lines[2]:
                return line
            base = line.removeprefix("Superior ")
            name = self.name(language, "BaseItemTypes", base,
                             keep=lambda row: rarity == "Currency" or "/Four" in row["Id"])
            if base != line:
                return self.string(language, "QualityItem").replace("{0}", name)
            if rarity == "Magic":
                return self.name(language, "Mods", "Magpie's") + " " + name
            return name
        body, ending = re.match(r"(.*?)((?: \([a-z]+\))?(?: — Unscalable Value)?)$", line).groups()
        ending = ending.replace(" — Unscalable Value", " " + self.string(
            language, "DescriptionLabelFixedValueStat").strip())
        return self.mod(language, body) + ending

    def header(self, language, line):
        kind, name, tier = re.match(r'\{ (.*?)(?: "(.*)" \(Tier: (\d+)\))? \}', line).groups()
        if not name:
            return "{ " + self.string(language, "ModDescriptionLineImplicit") + " }"
        side = "Prefix" if "Prefix" in kind else "Suffix"
        number = 1 if side == "Prefix" else 2
        affix = self.name(language, "Mods", name,
                          keep=lambda row: row["Domain"] == 1 and row["GenerationType"] == number)
        text = self.string(language, "ModDescriptionLine" + side).replace("{0}", affix)
        if kind.startswith("Desecrated"):
            text = self.string(language, "ModDescriptionLineDesecrated").replace("{0}", text)
        text += self.string(language, "ModDescriptionLineTier").replace("{0}", tier)
        return "{ " + text + " — X }"


def main(source, target):
    game = Game(source)
    target.mkdir(parents=True, exist_ok=True)
    (target / "en.txt").write_text("\n=====\n".join(ITEMS) + "\n", encoding="utf-8", newline="\n")
    for language, code in LANGUAGES.items():
        items = ["\n".join(game.line(language, line, item) for line in item.split("\n")) for item in ITEMS]
        (target / f"{code}.txt").write_text("\n=====\n".join(items) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
