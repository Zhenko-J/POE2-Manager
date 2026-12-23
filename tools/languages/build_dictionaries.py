"""Builds crates/poe2-lang/data/<code>.tsv.gz from the game's own text files.

Usage: python -I build_dictionaries.py <folder where pathofexile-dat ran> <data folder>

Every foreign text is paired with the English one by the game's own identifier (row, or stat
and condition), never by likeness. See README.md for the format and how to refresh the data.
"""

import collections
import gzip
import json
import pathlib
import re
import sys

LANGUAGES = {
    "French": "fr",
    "German": "de",
    "Spanish": "es",
    "Portuguese": "pt-BR",
    "Russian": "ru",
    "Japanese": "ja",
    "Korean": "ko",
    "Thai": "th",
    "Traditional Chinese": "zh-Hant",
    "Turkish": "tr",
}

# Labels written "Label: value".
LABELS = [
    "ItemDisplayStringRarity", "ItemDisplayStringClass", "ItemDisplayStringItemLevel",
    "ItemDisplayStackSize", "ItemDisplayStringSockets", "Quality", "ItemRequirementsLabel",
    "ItemDisplayWeaponPhysicalDamage", "ItemDisplayWeaponElementalDamage",
    "ItemDisplayWeaponChaosDamage", "ItemDisplayWeaponCriticalStrikeChance",
    "ItemDisplayWeaponAttacksPerSecond", "ItemDisplayWeaponReloadTime",
    "ItemDisplayShieldBlockChance", "ItemDisplayArmourArmour", "ItemDisplayArmourEvasionRating",
    "ItemDisplayArmourEnergyShield", "ItemDisplayArmourWard", "ItemDisplayBeltCharmSlots",
    "ItemDisplaySpiritValue", "ItemDisplayMapTier", "ItemDisplayStringNote", "JewelRadiusLabel",
    "JewelItemLimit", "ItemPopupRequirements", "Level", "Strength", "Dexterity", "Intelligence",
    "StrengthShort", "DexterityShort", "IntelligenceShort", "ItemDisplayGrantsSkill",
    "ItemDisplayWeaponFireDamage", "ItemDisplayWeaponColdDamage",
    "ItemDisplayWeaponLightningDamage", "NumberOfPortalsPerWaystone",
]
# "(Tier: 3)", "(Rank: 2, Lvl: 40)": only the word is kept.
TIERS = ["ModDescriptionLineTier", "ModDescriptionLineRank", "ModDescriptionLineLevel"]
RARITIES = [
    "ItemDisplayStringNormal", "ItemDisplayStringMagic", "ItemDisplayStringRare",
    "ItemDisplayStringUnique", "ItemDisplayStringGem", "ItemDisplayStringCurrency",
    "ItemDisplayStringDivinationCard",
]
# Whole lines.
FLAGS = [
    "ItemPopupCorrupted", "ItemPopupDoubleCorrupted", "ItemPopupMirrored",
    "ItemPopupUnidentified", "ItemPopupUnmodifiable", "ItemPopupSanctified",
    "ItemPopupFracturedItem", "ItemPopupCannotUseItem",
]
# Pieces of the line above each affix in the detailed copy (Ctrl+Alt+C).
AFFIX_HEADERS = [
    "ModDescriptionLinePrefix", "ModDescriptionLineSuffix", "ModDescriptionLineImplicit",
    "ModDescriptionLineEnchantmentImplicit", "ModDescriptionLineCorruptedImplicit",
    "ModDescriptionLineUnique", "ModDescriptionLineCrafted", "ModDescriptionLineFractured",
    "ModDescriptionLineDesecrated", "ItemDisplayVeiledPrefix", "ItemDisplayVeiledSuffix",
]
# Names wrapped in a word ("Superior Gold Ring"), and grants written as templates.
WRAPPERS = ["QualityItem", "ExceptionalItem"]
GRANTS = ["ItemDisplayGrantedSkill", "ItemDisplayGrantedSkillNoScaling"]
# End of a line whose value cannot be changed.
FIXED_VALUE = "DescriptionLabelFixedValueStat"

# Mods found on gear, flasks, jewels, relics and tablets: their wording wins when one foreign
# line stands for several English ones.
ITEM_DOMAINS = {1, 2, 8, 10, 11, 30, 36, 40}
PREFIX, SUFFIX = 1, 2
UNIQUE_NAMES = 6
# Notes to the display code that change nothing to the number shown.
SILENT = {"canonical_line", "canonical_stat", "passive_hash"}
UNUSED = re.compile(r"\[DNT|\[UNUSED|NONEXISTENT|DNT-UNUSED", re.I)


def unstyled(text):
    """Without colours and underlines: <tag>{shown} or <tag>{{shown}}, one inside another."""
    while True:
        tag = re.search(r"<(?!if:|elif:|else>)[^<>]+>(?=\{)", text)
        if not tag:
            return text
        depth = 0
        end = tag.end()
        for end in range(tag.end(), len(text)):
            depth += {"{": 1, "}": -1}.get(text[end], 0)
            if depth == 0:
                break
        shown = text[tag.end() + 1: end]
        if shown.startswith("{") and shown.endswith("}") and not re.fullmatch(r"\{\d*\}", shown):
            shown = shown[1:-1]
        text = text[: tag.start()] + shown + text[end + 1:]


def plain(text):
    """Without the game's markup: [Tag|shown], [Tag], <tag>{{shown}}."""
    text = re.sub(r"\[([^\[\]|]*)\|([^\[\]]*)\]", r"\2", text)
    text = re.sub(r"\[([^\[\]|]*)\]", r"\1", text)
    text = unstyled(re.sub(r"<set:\w+>", "", text))
    return re.sub(r"[ \u00a0\u202f\u3000]+", " ", text.replace("\r", ""))


def forms(text):
    """Every gender and number of a text: <if:MS>{a}<elif:FS>{b}..."""
    block = re.search(r"<if:\w+>\{+[^{}]*(?:\{\}[^{}]*)?\}+(?:<(?:elif:\w+|else)>\{+[^{}]*\}+)*", text)
    if not block:
        return [text]
    found = []
    for choice in re.findall(r">\{+([^{}]*)\}+", block.group(0)):
        for rest in forms(text[: block.start()] + choice + text[block.end():]):
            if rest not in found:
                found.append(rest)
    return found


def names(text):
    return [
        name
        for name in (form.strip() for form in forms(plain(text)))
        if name and "\t" not in name and "\n" not in name and not UNUSED.search(name)
    ]


def table(folder, language, name):
    path = folder / "tables" / language / f"{name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def bounds(condition):
    """"1", "2|4", "1|#", "!0" as (low, high)."""
    if condition.startswith("!"):
        return (None, None)
    low, _, high = condition.partition("|")
    high = high or low
    return (None if low == "#" else int(low), None if high == "#" else int(high))


def overlap(one, other):
    return all(
        (a_low is None or b_high is None or a_low <= b_high)
        and (b_low is None or a_high is None or b_low <= a_high)
        for (a_low, a_high), (b_low, b_high) in zip(one, other)
    )


def changes(text):
    """What the game does to each number before showing it: "negate 1" gives {1: {"negate"}}."""
    found, words = collections.defaultdict(set), text.split()
    for word, slot in zip(words, words[1:]):
        if slot.isdigit() and not word.isdigit() and word not in SILENT:
            found[int(slot) - 1].add(word)
    return dict(found)


def variants(lines, position, stats):
    count = int(lines[position].strip())
    found = []
    for line in lines[position + 1: position + 1 + count]:
        match = re.match(r'\s*(.*?)\s*"(.*)"(.*)$', line)
        if not match:
            continue
        conditions = match.group(1).split()[:stats]
        try:
            limits = [bounds(c) for c in conditions]
        except ValueError:
            continue
        found.append((limits, plain(match.group(2).replace("\\n", "\n")).strip(),
                      changes(match.group(3))))
    return found, position + 1 + count


def descriptions(path):
    """Yields (stats, {language: variants}) of a .csd file."""
    lines = path.read_text(encoding="utf-16").splitlines()
    position = 0
    while position < len(lines):
        if lines[position].strip() != "description" and not lines[position].startswith("description "):
            position += 1
            continue
        head = lines[position + 1].split()
        stats = head[1:]
        position += 2
        texts = {}
        texts["English"], position = variants(lines, position, len(stats))
        while position < len(lines):
            language = re.match(r'\s*lang "(.*)"', lines[position])
            if not language:
                break
            texts[language.group(1)], position = variants(lines, position + 1, len(stats))
        yield stats, texts


def placeholders(text):
    """{} and {:+d} count from left to right."""
    order = iter(range(20))
    return re.sub(r"\{(\d*)(:[^}]*)?\}", lambda m: "{%s%s}" % (
        m.group(1) or next(order), "+" if m.group(2) and "+" in m.group(2) else ""), text)


def fixed(limits):
    """The numbers a variant is written for: {slot: value}."""
    return {i: low for i, (low, high) in enumerate(limits) if low is not None and low == high}


def negated(text, slots):
    """Marks the numbers whose sign changes from one language to the other."""
    return re.sub(r"\{(\d+)\+?\}", lambda m: "{%s-}" % m.group(1) if int(m.group(1)) in slots
                  else m.group(0), text)


def pair(foreign, english):
    """(foreign, English) templates of one description, matched by their conditions."""
    for limits, text, shown in foreign:
        fits = [e for e in english if e[0] == limits]
        if not fits:
            # The general wording first, then those English keeps for a single value.
            fits = [e for e in english if overlap(e[0], limits)]
            fits.sort(key=lambda e: len(set(fixed(e[0])) - set(fixed(limits))))
        source = placeholders(text)
        for index, (native_limits, native, native_shown) in enumerate(fits):
            only = {i: v for i, v in fixed(native_limits).items() if i not in fixed(limits)}
            if index and not only:
                continue
            own = source
            for i, value in only.items():
                own = re.sub(r"\{%d\+?\}" % i, str(abs(value)), own)
            if index and own == source:
                continue
            slots = set(shown) | set(native_shown)
            gap = {i: shown.get(i, set()) ^ native_shown.get(i, set()) for i in slots}
            used = {int(i) for i in re.findall(r"\{(\d+)", placeholders(native))}
            gap = {i: g for i, g in gap.items() if g and i in used}
            if any(g != {"negate"} for g in gap.values()):
                continue
            yield own, negated(placeholders(native), set(gap))


def usable(foreign, english):
    if not foreign or not english or UNUSED.search(foreign) or UNUSED.search(english):
        return False
    if "\t" in foreign or "\t" in english or "<" in foreign:
        return False
    slots = lambda text: set(re.findall(r"\{(\d+)", text))
    return slots(english) <= slots(foreign)


# Troops, battles and traits of the army (ADR-0016), all shown in the app.
ARMY = {"ConquerorsTroopTypes": ("Name",), "ConquerorsMissions": ("Name",),
        "ConquerorsTroopProperties": ("Name", "Description")}


def one_line(text):
    return re.sub(r"\s*\n\s*", " ", text or "")


def main(source, target):
    english = {
        name: table(source, "English", name)
        for name in ("BaseItemTypes", "Words", "ClientStrings", "ItemClasses", "ActiveSkills",
                     "Stats", "UniqueStashLayout", "Mods", "PassiveSkills", "Ascendancy",
                     "Characters", "WorldAreas", "Quest", "QuestStates", "MonsterVarieties",
                     *ARMY)
    }
    guide = json.loads((target / "../../poe2-guide/data/campaign.json").read_text(encoding="utf-8"))
    campaign = {quest[key] for area in guide["areas"] for quest in area["quests"] for key in ("name", "step")}
    campaign |= {area["name"] for area in guide["areas"]} | {bonus["who"] for bonus in guide["bonuses"]}
    strings = {row["Id"]: row["Text"] for row in english["ClientStrings"]}
    on_items = {
        english["Stats"][mod[f"Stat{i}"]]["Id"]
        for mod in english["Mods"] if mod["Domain"] in ITEM_DOMAINS
        for i in range(1, 9) if mod[f"Stat{i}"] is not None
    }
    blocks = list(descriptions(source / "files" / "data@StatDescriptions@stat_descriptions.csd"))
    blocks.sort(key=lambda block: not any(stat in on_items for stat in block[0]))

    for language, code in LANGUAGES.items():
        rows = collections.OrderedDict()

        def add(kind, foreign, native, *more):
            foreign, native = foreign.replace("\n", "\\n"), native.replace("\n", "\\n")
            # A name several things share keeps them all; the reader decides.
            several = (native, *more) if kind in "BPS" else ()
            rows.setdefault((kind, foreign, several), "\t".join([native, *map(str, more)]))

        local = {row["Id"]: row["Text"] for row in table(source, language, "ClientStrings")}
        for kind, keys in (("L", LABELS), ("R", RARITIES), ("F", FLAGS)):
            for key in keys:
                label = plain(strings[key]).strip(" :：")
                for name in names(local[key]):
                    add(kind, name.strip(" :：").strip(), label)
        for key in AFFIX_HEADERS + WRAPPERS + GRANTS:
            for form in forms(plain(local[key])):
                add("H" if key in AFFIX_HEADERS else "W" if key in WRAPPERS else "G",
                    placeholders(form).strip(), placeholders(plain(strings[key])).strip())
        for key in TIERS:
            word = lambda text: re.sub(r"\{\d\}|[():：]", "", plain(text)).strip()
            add("T", word(local[key]), word(strings[key]))
        for key in GRANTS:
            add("L", re.split("[:：]", plain(local[key]))[0].strip(), "Grants Skill")
        for key, text in strings.items():
            if key.startswith("ItemDisplay") and key in local:
                native, foreign = plain(text).strip(" :："), plain(local[key]).strip(" :：")
                if "{" in native:
                    if usable(placeholders(foreign), placeholders(native)):
                        add("M", placeholders(foreign), placeholders(native))
                elif native and foreign and "\n" not in native + foreign:
                    add("L", foreign, native)
        add("X", plain(local[FIXED_VALUE]).strip(), plain(strings[FIXED_VALUE]).strip())
        for one, other in zip(english["ItemClasses"], table(source, language, "ItemClasses")):
            for name in names(other["Name"]):
                for native in names(one["Name"])[:1]:
                    add("C", name, native)
        words = table(source, language, "Words")
        for layout in english["UniqueStashLayout"]:
            row = layout["WordsKey"]
            for native in names(english["Words"][row]["Text2"])[:1]:
                for name in names(words[row]["Text2"]):
                    add("U", name, native)
        for one, other in zip(english["Words"], words):
            if one["Wordlist"] == UNIQUE_NAMES:
                for native in names(one["Text2"])[:1]:
                    for name in names(other["Text2"]):
                        add("U", name, native)
        for one, other in zip(english["ActiveSkills"], table(source, language, "ActiveSkills")):
            for native in names(one["DisplayedName"] or "")[:1]:
                for name in names(other["DisplayedName"] or ""):
                    add("K", name, native)
        bases = [
            (name, native, one)
            for one, other in zip(english["BaseItemTypes"], table(source, language, "BaseItemTypes"))
            for native in names(one["Name"])[:1] for name in names(other["Name"])
        ]
        # The files still hold the items of the first game; those of this one say "Four".
        current = {name for name, _, one in bases if "/Four" in one["Id"]}
        for name, native, one in bases:
            if name in current and "/Four" not in one["Id"]:
                continue
            family = english["ItemClasses"][one["ItemClass"]]["Name"] if one["ItemClass"] is not None else ""
            add("B", name, native, (names(family) or [""])[0], one["DropLevel"])
        for one, other in zip(english["Mods"], table(source, language, "Mods")):
            if one["Domain"] in ITEM_DOMAINS and one["GenerationType"] in (PREFIX, SUFFIX):
                for native in names(one["Name"] or "")[:1]:
                    for name in names(other["Name"] or ""):
                        add("P" if one["GenerationType"] == PREFIX else "S", name, native)
        # Names shown in the app, never on an item.
        for sheet in ("Characters", "Ascendancy", "PassiveSkills"):
            for one, other in zip(english[sheet], table(source, language, sheet)):
                for native in names(one["Name"] or "")[:1]:
                    for name in names(other["Name"] or "")[:1]:
                        add("N", name, native)
        for sheet, column in (("WorldAreas", "Name"), ("Quest", "Name"), ("QuestStates", "Message"),
                              ("MonsterVarieties", "Name")):
            for one, other in zip(english[sheet], table(source, language, sheet)):
                for native in names(one[column] or "")[:1]:
                    for name in names(other[column] or "")[:1] if native in campaign else ():
                        add("N", name, native)
        for sheet, columns in ARMY.items():
            for one, other in zip(english[sheet], table(source, language, sheet)):
                for column in columns:
                    for native in names(one_line(one[column]))[:1]:
                        for name in names(one_line(other[column]))[:1]:
                            add("N", name, native)
        for _, texts in blocks:
            for foreign, native in pair(texts.get(language) or texts["English"], texts["English"]):
                if usable(foreign, native):
                    add("M", foreign, native)
        write(target, code, rows)
    # The client of mainland China is another program: its files only share the mod lines.
    rows = {}
    for _, texts in blocks:
        for foreign, native in pair(texts.get("Simplified Chinese", []), texts["English"]):
            if usable(foreign, native):
                rows.setdefault(("M", foreign.replace("\n", "\\n"), ()), native.replace("\n", "\\n"))
    write(target, "zh-Hans", rows)


def write(target, code, rows):
    lines = [f"{kind}\t{foreign}\t{native}" for (kind, foreign, _), native in rows.items()
             if foreign != native or kind in "LRFHWGXCBM"]
    out = target / f"{code}.tsv.gz"
    out.write_bytes(gzip.compress(("\n".join(lines) + "\n").encode("utf-8"), 9, mtime=0))
    counts = collections.Counter(line[0] for line in lines)
    print(code, out.stat().st_size // 1024, "KB", dict(counts))


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
