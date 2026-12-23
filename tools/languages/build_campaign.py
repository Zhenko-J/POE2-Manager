"""Builds crates/poe2-guide/data/campaign.json from the game's own tables (ADR-0013).

Usage: python -I build_campaign.py <folder where pathofexile-dat ran> <data folder>

Areas, their links and the quest steps come from the tables. The tables give the permanent
bonuses but not where they are: `BONUSES` is written by hand, and checked against them.
Run it before build_dictionaries.py, which translates every text of the file.
"""

import json
import pathlib
import re
import sys

from_table = lambda folder, language, name: json.loads(
    (folder / "tables" / language / f"{name}.json").read_text(encoding="utf-8"))

CAMPAIGN = re.compile(r"G[1-6]_(?!WorldMap)")
FIRST = "G1_1"
# Quests of leagues and mechanics, met anywhere: they say nothing of the way.
OTHER_QUESTS = re.compile(r"Conquerors|Incursion|Ritual|Expedition|Abyss|sanctum|ultimatum|BlankRune|"
                          r"GreaterBlank|HideoutUnlock|Shadow|Endgame|TormentedSpirits|Act4Treasure")
UNUSED = re.compile(r"\[DNT|UNUSED", re.I)
POINTS = "Two weapon set passive points"

# (flag of the tables, area, who or which quest gives it, what it gives, given in town)
# Several effects: the player chooses one. A list in the list: one choice with several lines.
BONUSES = [
    ("CroneDropUsed", "G1_2", "Beira of the Rotten Pack", ["+10% to Cold Resistance"], False),
    ("CrowbellSkillBookUsed", "G1_11", "The Crowbell", POINTS, False),
    ("SpiritDraught1Used", "G1_12", "The King in the Mists", ["+30 to Spirit"], False),
    ("UnaSkillBookUsed", "G1_13_1", "The Lost Lute", POINTS, True),
    ("ManorGargoyleUsed", "G1_15", "Candlemass, the Living Rite", ["+20 to maximum Life"], False),
    ("SerpentClanCasterBossDropUsed", "G2_4_1", "Kabala, Constrictor Queen", POINTS, False),
    ("Medallion", "G2_6", "Ancient Vows",
     ["30% increased Charm Charges gained", "30% increased Charm Effect Duration"], False),
    ("FinalLetterSkillBookUsed", "G2_8", "Tradition's Toll", POINTS, True),
    ("KinarhaShrineActivated", "G2_9_2", "Sisters of Garukhan", ["+10% to Lightning Resistance"], False),
    ("QuadrillaBossSkillBookUsed", "G3_3", "Mighty Silverfist", POINTS, False),
    ("SnakeLadyPotion_", "G3_4", "The Slithering Dead",
     ["25% increased Stun Threshold", "30% increased Elemental Ailment Threshold",
      "25% increased Mana Regeneration Rate"], True),
    ("SoulCoreConsumableUsed", "G3_6_1", "Blackjaw, the Remnant", ["+10% to Fire Resistance"], False),
    ("SpiritDraught2Used", "G3_7", "Ignagduk, the Bog Witch", ["+30 to Spirit"], False),
    ("SacrificialHeartDestroyed", "G3_16", "Sacrificial Heart", POINTS, False),
    ("A4BlindBeastSkillBookUsed", "G4_2_2", "Dark Mists", POINTS, False),
    ("Act4Totem", "G4_3_1", "Tribal Medicine",
     ["30% increased Armour, Evasion and Energy Shield",
      "+15% of Armour also applies to Elemental Damage"], True),
    ("NavaliCorpseActivated", "G4_4_1", "Eye of Hinekora", ["5% increased maximum Mana"], False),
    ("Tattoo1_", "G4_4_2", "Tawhoa's Test", ["+5 to Dexterity", "+5% to Lightning Resistance"], False),
    ("Tattoo2", "G4_4_2", "Tasalio's Test", ["+5 to Intelligence", "+5% to Cold Resistance"], False),
    ("Tattoo3", "G4_4_2", "Ngamahu's Test", ["+5 to Strength", "+5% to Fire Resistance"], False),
    ("A4Tattoo4Used", "G4_4_3", "Trial of the Ancestors", POINTS, False),
    ("JusticeScaleActive", "G4_5_1", "Goddess of Justice",
     ["30% increased Life Recovery from Flasks", "30% increased Mana Recovery from Flasks"], False),
    ("WaterWheelVial-TitansHeadUsed", "G5_3_1", "Restoring the Supply", ["5% increased maximum Life"], True),
    ("CyclopsBoss-InterludePart1SkillBookUsed", "G5_6", "Dear Veronica", POINTS, True),
    ("GemcrustSkullUsed", "G5_8_2", "The Blighted", ["+40 to Spirit"], False),
    ("DwarvenPipeBoss-InterludePart2SkillBookUsed", "G5_4", "Pleasure and Pain", POINTS, False),
    ("Oriana-InterludePart3SkillBookUsed", "G6_5", "Oriana, the Fractured", POINTS, False),
    ("BeastKilled-InterludeFinalSkillBookUsed", "G6_6_2", "The Edge of Oblivion", POINTS, True),
]
# Rewards of the tables that are not bonuses of the campaign: the expeditions after it.
AFTER = re.compile(r"Logbook|FishCaught|SplitP|BogWitchSkill")
# Left out too: DominusEstateLibraryBookUsed (chaos resistance), in the tables but reported by no player.


def shown(text):
    text = re.sub(r"\[([^\[\]|]*)\|([^\[\]]*)\]", r"\2", text or "")
    return re.sub(r"\[([^\[\]|]*)\]", r"\1", text).strip()


def reached(links, start, without):
    seen, todo = set(start), list(start)
    while todo:
        for other in links.get(todo.pop(), ()):
            if other != without and other not in seen:
                seen.add(other)
                todo.append(other)
    return seen


def wordings(source, effects):
    """{English effect: its text in the other languages}, to find it in the log."""
    sys.path.insert(0, str(pathlib.Path(__file__).parent))  # not there with python -I
    from build_dictionaries import LANGUAGES, descriptions, pair

    found = {effect: [] for effect in effects}
    number = {effect: re.search(r"\d+", effect).group(0) for effect in effects}
    fill = lambda text, value: text.replace("{0+}", "+" + value).replace("{0}", value)
    for _, texts in descriptions(source / "files" / "data@StatDescriptions@stat_descriptions.csd"):
        for language in LANGUAGES:
            for foreign, native in pair(texts.get(language, []), texts["English"]):
                for effect, value in number.items():
                    said = fill(foreign, value)
                    if fill(native, value) == effect and "{" not in said and said not in found[effect]:
                        found[effect].append(said)
    return found


def main(source, target):
    table = lambda name: from_table(source, "English", name)
    rows, quests, states = table("WorldAreas"), table("Quest"), table("QuestStates")
    flags = [row["Id"] for row in table("QuestFlags")]
    kinds = [row["Id"] for row in table("QuestType")]

    # One entry per name of an act: an area visited twice in the story has two identifiers.
    areas, of_id = {}, {}
    for row in rows:
        if not CAMPAIGN.match(row["Id"]) or row["Act"] > 6 or UNUSED.search(row["Name"]) or not row["Name"]:
            continue
        area = areas.setdefault((row["Act"], row["Name"]), {
            "id": row["Id"], "also": [], "name": row["Name"], "act": row["Act"], "level": row["AreaLevel"],
            "town": row["IsTown"], "waypoint": False, "optional": False, "next": [], "quests": []})
        if area["id"] != row["Id"]:
            area["also"].append(row["Id"])
        area["waypoint"] |= row["HasWaypoint"]
        of_id[row["Id"]] = area
    links = {}
    for row in rows:
        one = of_id.get(row["Id"])
        for index in row["Connections"] if one else ():
            other = of_id.get(rows[index]["Id"])
            if other and other is not one:
                # A way goes both ways, whatever the side the table writes it on.
                for a, b in ((one, other), (other, one)):
                    links.setdefault(a["id"], [])
                    if b["id"] not in links[a["id"]]:
                        links[a["id"]].append(b["id"])

    of_flag = {}
    for row in rows:
        if row["Id"] in of_id:
            for index in row["FlagOnEntered"] or ():
                of_flag[flags[index]] = of_id[row["Id"]]
    needed = {FIRST}
    for state in sorted(states, key=lambda state: (state["Quest"], -state["Order"])):
        quest = quests[state["Quest"]]
        if not quest["Name"] or UNUSED.search(quest["Name"]) or OTHER_QUESTS.match(quest["Id"]):
            continue
        kind = kinds[quest["Type"]]
        for index in state["FlagsPresent"]:
            area = of_flag.get(flags[index])
            if not area or area["town"] or area["act"] != quest["Act"]:
                continue
            if kind == "Normal":
                needed.add(area["id"])
            step = shown(state["Message"])
            known = [one for one in area["quests"] if one["name"] == quest["Name"]]
            if not known:
                area["quests"].append({"name": quest["Name"], "optional": kind != "Normal", "step": step})
    for area in areas.values():
        area["next"] = links.get(area["id"], [])
        if area["town"] or area["id"] in needed:
            continue
        act = {a["id"] for a in areas.values() if a["act"] == area["act"]}
        inside = {k: [o for o in v if o in act] for k, v in links.items() if k in act}
        town = [a["id"] for a in areas.values() if a["act"] == area["act"] and a["town"]]
        area["optional"] = not (needed & act - reached(inside, town, area["id"]))

    # Places the story never sends to, with nothing to take: rooms of a boss, unused islands.
    worth = {of_id[area]["id"] for _, area, _, _, _ in BONUSES} | {a["id"] for a in areas.values()
                                                                   if a["town"] or a["quests"] or not a["optional"]}
    areas = {key: area for key, area in areas.items() if area["id"] in worth}
    for area in areas.values():
        area["next"] = [other for other in area["next"] if other in worth]

    known = {row["Name"] for row in table("MonsterVarieties")}
    known |= {quest["Name"] for quest in quests} | {area["name"] for area in areas.values()}
    unnamed = [who for _, _, who, _, _ in BONUSES if who not in known]
    print("not names of the game:", unnamed)
    rewards = {flags[row["QuestFlag"]]: row["WeaponPassives"] for row in table("QuestStaticRewards")}
    points = {flag for flag, count in rewards.items() if count and not AFTER.search(flag)}
    written = {flag for flag, _, _, gives, _ in BONUSES if gives == POINTS}
    if points != written:
        sys.exit(f"weapon set points: only in the tables {points - written}, only here {written - points}")
    given = {row["Id"].removeprefix("QuestFlagRewardPassive"): row["Name"] for row in table("PassiveSkills")
             if row["Id"].startswith("QuestFlagRewardPassive")}
    for flag, area, _, gives, _ in BONUSES:
        if area not in of_id or gives != POINTS and flag not in given:
            sys.exit(f"{flag}: not in the tables any more")
    # The other names are the choices of a bonus: "Tattoo1Used" of "Tattoo1_".
    choices = re.compile(r"Medallion.+|SnakeLadyPotionUsed|Act4(Kaom|Rakiata)|Tattoo\d(_2)?Used|JusticeScaleActive\d")
    missing = [flag for flag in given if flag not in {one[0] for one in BONUSES}
               and not AFTER.search(flag) and not choices.match(flag)]
    if missing:
        sys.exit(f"bonuses of the tables without a place here: {missing}")

    bonuses = [{"id": flag.strip("_"), "area": of_id[area]["id"], "who": who, "points": 2 if gives == POINTS else 0,
                "effects": [] if gives == POINTS else gives, "in_town": in_town}
               for flag, area, who, gives, in_town in BONUSES]
    said = wordings(source, {effect for bonus in bonuses for effect in bonus["effects"]})
    for bonus in bonuses:
        bonus["wordings"] = [text for effect in bonus["effects"] for text in said[effect]]
    print("few wordings:", {effect: len(texts) for effect, texts in said.items() if len(texts) < 10})
    words = []
    for language in json.loads((source / "config.json").read_text(encoding="utf-8"))["translations"]:
        for row in from_table(source, language, "ClientStrings"):
            if row["Id"] == "ItemFunctionCrowbellSkillBook":
                words.append(re.search(r"\|([^\]]*)\]", row["Text"]).group(1))
    natural = lambda text: [int(part) if part.isdigit() else part for part in re.split(r"(\d+)", text)]
    ordered = sorted(areas.values(), key=lambda a: (a["act"], not a["town"], a["level"], natural(a["id"])))
    lines = lambda rows: ",\n".join("    " + json.dumps(row, ensure_ascii=False) for row in rows)
    out = target / "campaign.json"
    out.write_text('{\n  "areas": [\n' + lines(ordered) + '\n  ],\n  "bonuses": [\n' + lines(bonuses)
                   + '\n  ],\n  "points_words": ' + json.dumps(words, ensure_ascii=False) + "\n}\n",
                   encoding="utf-8", newline="\n")
    print(len(ordered), "areas", len(bonuses), "bonuses", out.stat().st_size // 1024, "KB")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
