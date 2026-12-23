-- What crafting can do for one item, measured by PoB2. Runs AFTER helpers.lua.
--
-- PoB2 knows which affixes a base can roll and from which item level, not how likely each
-- one is: its weights only say yes or no. Odds come from elsewhere, when the player asks.

-- Beyond this many ways to read the affixes, the first ones are enough to answer.
local MAX_READINGS = 400

-- Text of a mod with every number as "#", to compare a line of an item with a mod.
local function stat_key(text)
  return (text:lower()
    :gsub("%(%-?[%d%.]+%-%-?[%d%.]+%)", "#")
    :gsub("%d+%.?%d*", "#")
    :gsub("[%+%-]#", "#")
    :gsub("%s+", " "))
end

-- Lowest and highest value of each number of a mod ("(5-8)", or a fixed "3").
local function ranges_of(text)
  local ranges = {}
  local rest = text:gsub("%((%-?[%d%.]+)%-(%-?[%d%.]+)%)", function(low, high)
    return "<" .. low .. "|" .. high .. ">"
  end)
  local position = 1
  while true do
    local range_at, range_end, low, high = rest:find("<(%-?[%d%.]+)|(%-?[%d%.]+)>", position)
    local number_at, number_end, number = rest:find("(%d+%.?%d*)", position)
    if range_at and range_at < number_at then
      low, high = tonumber(low), tonumber(high)
      ranges[#ranges + 1] = { math.min(low, high), math.max(low, high) }
      position = range_end + 1
    elseif number_at then
      ranges[#ranges + 1] = { tonumber(number), tonumber(number) }
      position = number_end + 1
    else
      return ranges
    end
  end
end

-- Whether `line`, as shown on an item, is a roll of `mod_line`.
local function is_roll_of(line, mod_line)
  if stat_key(line) ~= stat_key(mod_line) then return false end
  local values = ranges_of(line)
  for index, range in ipairs(ranges_of(mod_line)) do
    local value = values[index] and values[index][1]
    -- The sign may be outside the number ("-5" for a range of "-(5-8)").
    if not value or not ((value >= range[1] and value <= range[2])
      or (-value >= range[1] and -value <= range[2])) then
      return false
    end
  end
  return true
end

local function lines_of(mod)
  local lines = {}
  for _, text in ipairs(mod) do
    for line in text:gmatch("[^\n]+") do lines[#lines + 1] = line end
  end
  return lines
end

-- Tiers of the same mod share this key.
local function family_of(mod)
  return mod.type .. "|" .. (mod.group or "") .. "|" .. table.concat(mod.statOrder or {}, ",")
end

-- A line without the words the game puts after a value that nothing can raise, and these words.
local function without_ending(line)
  for _, mark in ipairs({ " — Unscalable Value", " - Unscalable Value" }) do
    if line:sub(-#mark) == mark then return line:sub(1, -#mark - 1), mark end
  end
  return line, ""
end

-- Whether a line that PoB2 keeps among the affixes is only information: the price the player
-- set, what a flask or a charm does, how to use it.
local function is_information(line)
  return line:match("^Note: ") or line:match("^Lasts [%d%.]+ Seconds?$")
    or line:match("^Recovers .+ over [%d%.]+ Seconds?$")
    or line:match("^Consumes %d+ of %d+ Charges on use$") or line:match("^Currently has %d+ Charges?$")
    or line:match("^Right click to ") or line:match("^Can only be ") or line:match("^Used when ")
end

-- The detailed copy of the game (Ctrl+Alt+C) names each affix above its lines and adds the
-- range after each value. Returns the ordinary text, and the affixes it names.
local function read_detailed_copy(raw)
  local named, kept, current, suffix = {}, {}, nil, ""
  for line in (raw:gsub("\r", "") .. "\n"):gmatch("(.-)\n") do
    local header = line:match("^{ (.-) }$")
    if header then
      local side = header:match("Prefix") or header:match("Suffix")
      suffix = header:match("Implicit") and " (implicit)" or ""
      current = side and { side = side, affix = header:match('"(.-)"'), lines = {} } or nil
      if current then named[#named + 1] = current end
    else
      if line:match("^%-%-%-") then current, suffix = nil, "" end
      if not line:match("^%(.*%)$") then
        local plain, ending = without_ending((line:gsub("(%d)%(%-?[%d%.]+%-%-?[%d%.]+%)", "%1")))
        if current and plain ~= "" then
          current.lines[#current.lines + 1] = (plain:gsub(" %(%l+%)$", ""))
        end
        if suffix ~= "" and not plain:find(suffix, 1, true) and not plain:match("^%-%-%-") and plain ~= "" then
          plain = plain .. suffix
        end
        kept[#kept + 1] = plain .. ending
      end
    end
  end
  return table.concat(kept, "\n"), named
end

-- Whether an orb can add `mod` to the item. PoB2 marks rings, amulets and belts with the tags
-- of the Genesis Tree too, whose affixes come from there only and never from an orb.
local function orb_can_add(item, mod)
  for index, key in ipairs(mod.weightKey or {}) do
    if item.base.tags[key] and not key:match("^genesis_tree") then
      return (mod.weightVal[index] or 0) > 0
    end
  end
  return false
end

-- Who gives the affixes that no orb gives, by the mark PoB2 puts on them.
local GIVERS = {
  Bloodmarked = {
    source = "bloodmark",
    conquerors_karui_mod = "karui", conquerors_ezomyte_mod = "ezomyte",
    conquerors_maraketh_mod = "maraketh", conquerors_vampire_mod = "vampire",
  },
  Desecrated = {
    source = "abyss",
    ulaman_mod = "ulaman", amanamu_mod = "amanamu", kurgal_mod = "kurgal", unveiled_mod = "any",
  },
}

-- Affixes of the item's base that come from a Bloodmark or a bone.
local function special_affixes(item)
  local result = {}
  for pool, givers in pairs(GIVERS) do
    for id, mod in pairs(data.itemMods[pool] or {}) do
      local from
      for _, tag in ipairs(mod.modTags or {}) do
        -- "unveiled_mod" stands beside the name of the lord: the name wins.
        if givers[tag] and (not from or from == "any") then from = givers[tag] end
      end
      if from and (mod.type == "Prefix" or mod.type == "Suffix") and orb_can_add(item, mod) then
        result[#result + 1] = { id = id, mod = mod, source = givers.source, from = from }
      end
    end
  end
  table.sort(result, function(a, b) return a.id < b.id end)
  return result
end

-- Which affix each alloy adds, by class of item (tables of the game, read on 2026-12-23); the
-- affix itself is in PoB2's data. "weapon": martial weapons.
local ALLOYS = {
  ["Runic Alloy"] = {
    Ring = "AlloyMaximumRunicWard1", Amulet = "AlloyMaximumRunicWardPercent1", Belt = "AlloyRunicWardRechargeRate1",
  },
  ["Adaptive Alloy"] = {
    Staff = "AlloyDamageAsExtraFireTwoHandWhileMissingRunicWard1", Wand = "AlloyDamageAsExtraFireWhileMissingRunicWard1",
    Gloves = "AlloyAttackSpeedIfMissingWardRecently1",
  },
  ["Protective Alloy"] = {
    Belt = "AlloyRecoverRunicWardOnCharmUse1", Shield = "AlloyRunicWardOnBlock1", weapon = "AlloyMaximumRunicWardWeapon1",
    Staff = "AlloyMaximumRunicWardWeapon1", Wand = "AlloyMaximumRunicWardWeapon1", Sceptre = "AlloyMaximumRunicWardWeapon1",
  },
  ["Expansive Alloy"] = {
    Gloves = "AlloyRemnantPickupRange1", ["Body Armour"] = "AlloyPresenceAreaOfEffect1",
    Helmet = "AlloyManaCostEfficiency1", Boots = "AlloyTemporaryMinionSkillLimit1",
  },
  ["Swift Alloy"] = {
    Gloves = "AlloyCastSpeedGloves1", Ring = "AlloyAttackSpeedRing1", Shield = "AlloyTotemPlacementSpeed1",
    Focus = "AlloyTotemPlacementSpeed1",
  },
  ["Cyclonic Alloy"] = {
    ["Body Armour"] = "AlloyReducedSlowPotency1", Boots = "AlloySkillEffectDuration1",
    Gloves = "AlloyDamagingAilmentDuration1", Helmet = "AlloyArchonDuration1",
  },
  ["Prismatic Alloy"] = {
    Gloves = "AlloyElementalPenetration1", weapon = "AlloyAilmentMagnitude1", Staff = "AlloyExposureEffect1",
    Wand = "AlloyExposureEffect1", Focus = "AlloyExposureEffect1", Sceptre = "AlloyMinionDamagingAilmentMagnitude1",
  },
  ["Mystic Alloy"] = {
    Helmet = "AlloySpellAreaOfEffect1", Gloves = "AlloyAttackAreaOfEffect1", Boots = "AlloySpiritOnBoots1",
    Quiver = "AlloyChanceToChain1", Staff = "AlloyMaximumElementalInfusions1",
    Wand = "AlloyMaximumElementalInfusions1", Sceptre = "AlloyMaximumElementalInfusions1",
  },
  ["Sovereign Alloy"] = {
    weapon = "AlloyEffectOfSocketedAugments1", Staff = "AlloyEffectOfSocketedAugments1",
    Wand = "AlloyEffectOfSocketedAugments1", Sceptre = "AlloyEffectOfSocketedAugments1",
    Helmet = "AlloyLocalWardIncreasePercent1", ["Body Armour"] = "AlloyLocalWardIncreasePercent1",
    Gloves = "AlloyLocalWardIncreasePercent1", Boots = "AlloyLocalWardIncreasePercent1",
    Shield = "AlloyLocalWardIncreasePercent1", Focus = "AlloyLocalWardIncreasePercent1",
    Ring = "AlloyEffectOfResistanceMods1", Amulet = "AlloyEffectOfResistanceMods1", Belt = "AlloyEffectOfResistanceMods1",
  },
  ["Celestial Alloy"] = {
    Staff = "AlloySpellLevelManaHybrid1", Wand = "AlloySpellLevelManaHybrid1", weapon = "AlloyAccuracyCritChanceHybrid1",
  },
  ["Transcendent Alloy"] = {
    Staff = "AlloyCastSpeedDamageAsExtraColdHybrid1", Wand = "AlloyCastSpeedDamageAsExtraColdHybridOneHand1",
    Focus = "AlloyCastSpeedDamageAsExtraColdHybridOneHand1", weapon = "AlloyAttributeIncreasedLocalPhysicalDamageHybrid1",
  },
  ["The Runebinder's Alloy"] = {
    Staff = "AlloyNaturesArchon1", Wand = "AlloyElementalSkillLimit1", Sceptre = "AlloyPuppeteerStacks1",
    Crossbow = "AlloyBallistaLimit1", Bow = "AlloyMarkEffect",
  },
  ["The Runefather's Alloy"] = {
    ["One Hand Mace"] = "AlloyRetainGlory1", ["Two Hand Mace"] = "AlloyRetainGlory1", Warstaff = "AlloyBellLimit1",
    Spear = "AlloyMeleeStrikeRange1", Talisman = "AlloyLightningDamageIgnites1",
  },
}
local CASTER = { Staff = true, Wand = true, Sceptre = true }

-- Class of the item, as essences name it ("Warstaff" for a quarterstaff).
local function kind_of(item)
  return (item.type == "Staff" and item.base.subType) or item.type
end

-- Whether essences of this type come in the ordinary grades (Lesser, plain, Greater).
local function poe2_has_lesser_essence(kind)
  for _, essence in pairs(build.data.essences) do
    if essence.type == kind and essence.name:match("^Lesser") then return true end
  end
  return false
end

-- What always adds the same affix to this item: essences, alloys, and liquid emotions for a
-- jewel. `replaces`: works on a rare item and removes an affix first.
local function sure_mods(item)
  local result, kind = {}, kind_of(item)
  local function add(name, source, mod, replaces)
    if mod and mod[1] and (mod.type == "Prefix" or mod.type == "Suffix") then
      result[#result + 1] = { name = name, source = source, mod = mod, replaces = replaces }
    end
  end
  for _, essence in pairs(build.data.essences) do
    local id = essence.mods[kind]
    -- "Lesser", plain and "Greater" essences of the ordinary kinds make a magic item rare; the
    -- "Perfect" ones and those of corruption replace a mod of a rare item.
    if id then
      add(essence.name, "essence", item.affixes[id] or data.itemMods.Exclusive[id],
        essence.name:match("^Perfect") ~= nil or not poe2_has_lesser_essence(essence.type))
    end
  end
  for name, classes in pairs(ALLOYS) do
    local id = classes[kind] or (item.base.weapon and not CASTER[kind] and classes.weapon) or nil
    if id then add(name, "alloy", data.itemMods.Item[id], true) end
  end
  if item.type == "Jewel" then
    local radius = item.base.subType and item.base.subType:match("Radius") ~= nil or false
    for _, colour in ipairs({ "Ruby", "Emerald", "Sapphire", "Diamond" }) do
      if item.baseName:match(colour) then
        for _, emotion in pairs(data.emotions) do
          if emotion.radiusJewel == radius then
            for _, id in pairs(emotion.mods[colour] or {}) do
              add(emotion.name, "emotion", data.itemMods.Jewel[id], true)
            end
          end
        end
      end
    end
  end
  table.sort(result, function(a, b)
    if a.name ~= b.name then return a.name < b.name end
    return a.mod.type < b.mod.type
  end)
  return result
end

-- Every affix that can be read on the item: those of its base, then the special ones.
local function readable_affixes(item)
  local result = {}
  for _, mod in pairs(item.affixes or {}) do
    if mod.type == "Prefix" or mod.type == "Suffix" then
      result[#result + 1] = { mod = mod, native = item:GetModSpawnWeight(mod) > 0 }
    end
  end
  for _, entry in ipairs(special_affixes(item)) do
    result[#result + 1] = { mod = entry.mod, native = false }
  end
  -- Some essences add an affix that is in no other list.
  local seen = {}
  for _, entry in ipairs(result) do seen[entry.mod] = true end
  for _, entry in ipairs(sure_mods(item)) do
    if not seen[entry.mod] then
      seen[entry.mod] = true
      result[#result + 1] = { mod = entry.mod, native = false }
    end
  end
  return result
end

-- Affixes orbs can add to the base, by family, highest tier first; and the tier of each mod.
local function affix_families(item)
  local families, places = {}, {}
  for id, mod in pairs(item.affixes or {}) do
    if (mod.type == "Prefix" or mod.type == "Suffix") and orb_can_add(item, mod) then
      local key = family_of(mod)
      families[key] = families[key] or {}
      table.insert(families[key], { id = id, mod = mod })
    end
  end
  for _, tiers in pairs(families) do
    table.sort(tiers, function(a, b)
      if a.mod.level == b.mod.level then return a.id < b.id end
      return (a.mod.level or 0) > (b.mod.level or 0)
    end)
    for tier, entry in ipairs(tiers) do places[entry.mod] = { tier = tier, tiers = #tiers } end
  end
  return families, places
end

-- Which affixes give the lines of an item. A line can come from a mod of its own or from a
-- mod with several lines: every combination is tried, and the reading is certain only when
-- the best ones agree on the number of prefixes and suffixes.
local function read_affixes(item, lines, limit)
  local candidates = {}
  for _, entry in ipairs(readable_affixes(item)) do
    local wanted, used, fits = lines_of(entry.mod), {}, true
    for _, text in ipairs(wanted) do
      local found
      for index, line in ipairs(lines) do
        if not used[index] and is_roll_of(line.text, text) then found = index break end
      end
      if not found then fits = false break end
      used[found] = true
    end
    if fits and next(used) then
      local first
      for index in pairs(used) do first = math.min(first or index, index) end
      candidates[first] = candidates[first] or {}
      table.insert(candidates[first], { mod = entry.mod, uses = used, native = entry.native })
    end
  end
  for _, list in pairs(candidates) do
    -- Mods the base rolls by itself first (the others come from bones or special bases),
    -- then those that explain the most lines, then the highest tier.
    local function size(entry) local n = 0 for _ in pairs(entry.uses) do n = n + 1 end return n end
    table.sort(list, function(a, b)
      if a.native ~= b.native then return a.native end
      if size(a) ~= size(b) then return size(a) > size(b) end
      if a.mod.level ~= b.mod.level then return (a.mod.level or 0) > (b.mod.level or 0) end
      return (a.mod.affix or "") < (b.mod.affix or "")
    end)
  end

  local best, certain, readings = nil, true, 0
  local chosen, taken, groups, count = {}, {}, {}, { Prefix = 0, Suffix = 0 }
  local function visit(index, unread, foreign)
    if readings >= MAX_READINGS then return end
    if index > #lines then
      readings = readings + 1
      local cost = unread * 100 + foreign
      if not best or cost < best.cost then
        best = { cost = cost, mods = copyTable(chosen, true), prefix = count.Prefix, suffix = count.Suffix }
        certain = true
      elseif cost == best.cost and (count.Prefix ~= best.prefix or count.Suffix ~= best.suffix) then
        certain = false
      end
      return
    end
    if taken[index] then return visit(index + 1, unread, foreign) end
    for _, entry in ipairs(candidates[index] or {}) do
      local group = entry.mod.group or family_of(entry.mod)
      local free = not groups[group] and count[entry.mod.type] < limit[entry.mod.type]
      for used in pairs(entry.uses) do free = free and not taken[used] end
      if free then
        groups[group] = true
        count[entry.mod.type] = count[entry.mod.type] + 1
        for used in pairs(entry.uses) do taken[used] = true end
        chosen[#chosen + 1] = entry
        visit(index + 1, unread, foreign + (entry.native and 0 or 1))
        chosen[#chosen] = nil
        for used in pairs(entry.uses) do taken[used] = nil end
        count[entry.mod.type] = count[entry.mod.type] - 1
        groups[group] = nil
      end
    end
    visit(index + 1, unread + 1, foreign)
  end
  visit(1, 0, 0)
  return best and best.mods or {}, certain and readings < MAX_READINGS
end

-- The same from the detailed copy, which says which lines go together and on which side. The
-- name settles between mods with the same lines; a name PoB2 does not know is no obstacle.
local function named_affixes(item, lines, named)
  local result, readable = {}, readable_affixes(item)
  for _, entry in ipairs(named) do
    local uses = {}
    for _, text in ipairs(entry.lines) do
      for index, line in ipairs(lines) do
        if not uses[index] and line.text == text then uses[index] = true break end
      end
    end
    local found, best = nil, -1
    for _, known in ipairs(readable) do
      local mod = known.mod
      if mod.type == entry.side then
        local wanted = lines_of(mod)
        local fits = #wanted == #entry.lines
        for index, text in ipairs(wanted) do
          fits = fits and entry.lines[index] and is_roll_of(entry.lines[index], text)
        end
        local likely = (mod.affix == entry.affix and 2 or 0)
          + (known.native and 1 or 0)
        if fits and likely > best then found, best = mod, likely end
      end
    end
    result[#result + 1] = { mod = found, side = entry.side, uses = uses }
  end
  return result
end

-- Attributes an armour is made for ("str", "dex_int"...), "" for another item.
local function attributes_of(base)
  for _, kind in ipairs({ "str_dex_int", "str_dex", "str_int", "dex_int", "str", "dex", "int" }) do
    if base.tags and base.tags[kind .. "_armour"] then return kind end
  end
  return ""
end

-- Lowest and highest value of the first number of `mod` that varies, and its value in `lines`.
local function first_range(mod, lines)
  for _, wanted in ipairs(lines_of(mod)) do
    for _, line in ipairs(lines) do
      if is_roll_of(line, wanted) then
        local values = ranges_of(line)
        for index, range in ipairs(ranges_of(wanted)) do
          if range[1] < range[2] and values[index] then return range[1], range[2], values[index][1] end
        end
      end
    end
  end
end

-- What each catalyst would bring at the ordinary limit of quality. The affixes it raises are
-- those with its tag; PoB2's own rule says how a value grows. `found`: affixes of the item.
local CATALYST_QUALITY = 20
local CATALYSTS = {
  { "Flesh", "life" }, { "Neural", "mana" }, { "Carapace", "defences", "armour", "evasion", "energy_shield" },
  { "Uul-Netol's", "physical" }, { "Xoph's", "fire" }, { "Tul's", "cold" }, { "Esh's", "lightning" },
  { "Chayula's", "chaos" }, { "Reaver", "attack" }, { "Sibilant", "caster" }, { "Skittering", "speed" },
  { "Adaptive", "attribute" }, { "Necrotic", "minion" },
}
local function catalyst_gains(item, lines, found, damage, ehp, measure)
  local gains = {}
  local jewel = item.type == "Jewel"
  if not (jewel or item.type == "Ring" or item.type == "Amulet") then return gains end
  if (item.catalystQuality or 0) > 0 then return gains end
  for _, catalyst in ipairs(CATALYSTS) do
    local raised, shown = {}, {}
    for _, entry in ipairs(found) do
      local fits = false
      for _, tag in ipairs(entry.mod and entry.mod.modTags or {}) do
        for index = 2, #catalyst do fits = fits or tag == catalyst[index] end
      end
      for index in pairs(fits and entry.uses or {}) do
        raised[index] = itemLib.applyRange(lines[index].text, 1, 1 + CATALYST_QUALITY / 100)
      end
    end
    if next(raised) then
      local all = {}
      for index, line in ipairs(lines) do
        all[index] = raised[index] or line.text
        if raised[index] then shown[#shown + 1] = raised[index] end
      end
      local new_damage, new_ehp = measure(all)
      gains[#gains + 1] = {
        source = "catalyst", from = (jewel and "Refined " or "") .. catalyst[1] .. " Catalyst", side = "Prefix",
        text = table.concat(shown, "\n"), damage = new_damage - damage, survival = new_ehp - ehp,
      }
    end
  end
  return gains
end

-- What each rune that fits the item would bring: in its first empty socket, or instead of the
-- one that brings the least. `measure(rune_lines)` returns damage and survival.
local function rune_gains(item, measure)
  local base_type, own_type = item:GetSocketedAugmentTypes()
  local count = item.itemSocketCount or 0
  if count == 0 then return {}, 0 end
  local damage, ehp = measure(item.runeModLines)
  local bench = new("Item"):Item(item:BuildRaw())
  local function with(place, name)
    bench.runes = {}
    for index = 1, count do bench.runes[index] = item.runes[index] or "None" end
    bench.runes[place] = name
    bench:UpdateRunes()
    return measure(bench.runeModLines)
  end
  local empty, place = 0, nil
  for index = count, 1, -1 do
    if not item.runes[index] or item.runes[index] == "None" then empty, place = empty + 1, index end
  end
  if not place then
    local least
    for index = 1, count do
      local left_damage, left_ehp = with(index, "None")
      local loss = (damage - left_damage) / math.max(damage, 1) + (ehp - left_ehp) / math.max(ehp, 1)
      if not least or loss < least then least, place = loss, index end
    end
  end
  local gains = {}
  for name, kinds in pairs(data.itemMods.Runes) do
    local shown = {}
    for _, kind in ipairs(base_type and base_type ~= own_type and { base_type, own_type } or { own_type }) do
      for _, line in ipairs(kinds[kind] or {}) do shown[#shown + 1] = line end
    end
    if #shown > 0 and name ~= item.runes[place] then
      local new_damage, new_ehp = with(place, name)
      gains[#gains + 1] = {
        source = "rune", from = name, side = "Prefix", text = table.concat(shown, "\n"),
        damage = new_damage - damage, survival = new_ehp - ehp,
      }
    end
  end
  return gains, empty
end

-- A jewel socket taken in the passive tree, an empty one first.
local function jewel_socket(item)
  local best
  for id, slot in pairs(build.itemsTab.sockets) do
    if build.spec.allocNodes[id] and build.itemsTab:IsItemValidForSlot(item, slot.slotName) then
      local rank = { slot.selItemId == 0 and 0 or 1, id }
      if not best or rank[1] < best[1] or (rank[1] == best[1] and rank[2] < best[2]) then
        best = { rank[1], rank[2], slot }
      end
    end
  end
  if not best then
    error("POE2_ITEM:take a jewel socket in your passive tree first: a jewel is measured there", 0)
  end
  return best[3]
end

-- Everything the crafting advice needs about the item `raw`, tried in `slot_name`: its
-- affixes with their tier and what each one brings, the affixes that can still be added with
-- what they would bring, and the essences that give one for sure. With `every_tier`, also what
-- each tier would bring. The build is not changed.
function poe2_craft(raw, slot_name, every_tier)
  local text, named = read_detailed_copy(raw)
  if text:match("\nUnidentified") then
    error("POE2_ITEM:identify this item first: its mods are not known yet", 0)
  end
  local item = new("Item"):Item(text)
  if not item.base then
    error("POE2_ITEM:PoB2 does not know the base type of this item", 0)
  end
  if item.rarity ~= "NORMAL" and item.rarity ~= "MAGIC" and item.rarity ~= "RARE" then
    error("POE2_ITEM:only normal, magic and rare items can be crafted", 0)
  end
  local slot = slot_name == "Jewel" and jewel_socket(item) or poe2_active_slot(slot_name)
  if not slot then error("unknown slot \"" .. slot_name .. "\"") end

  local lines = {}
  local limit = { Prefix = 0, Suffix = 0 }
  local per_side = item.rarity == "MAGIC" and 1 or item.rarity == "RARE" and 3 or 0
  if item.base.type == "Jewel" and per_side > 0 then per_side = math.min(per_side, 2) end
  limit.Prefix, limit.Suffix = per_side, per_side
  for _, line in ipairs(item.explicitModLines) do
    local shown = itemLib.applyRange(line.line, line.range or 0.5)
    for part in shown:gmatch("[^\n]+") do
      if not is_information(part) then
        lines[#lines + 1] = { text = part, fractured = line.fractured, crafted = line.crafted }
      end
      local change, side = part:match("^([%+%-]%d+) (%a+) Modifiers? allowed")
      if change and limit[side] then limit[side] = math.max(0, limit[side] + tonumber(change)) end
    end
  end

  local calculate = build.calcsTab:GetMiscCalculator()
  local trial = new("Item"):Item(text)
  local function measure(texts, rune_lines, base)
    local kept = {}
    for _, line in ipairs(texts) do kept[#kept + 1] = { line = line, custom = true } end
    trial.crafted = false
    trial.implicitModLines = copyTable(item.implicitModLines or {}, true)
    trial.runeModLines = copyTable(rune_lines or item.runeModLines or {}, true)
    trial.enchantModLines = copyTable(item.enchantModLines or {}, true)
    trial.explicitModLines = kept
    trial.base, trial.baseName = base or item.base, base and base.name or item.baseName
    trial:BuildAndParseRaw()
    local output = calculate({ repSlotName = slot.slotName, repItem = trial })
    local _, missing = poe2_missing(output)
    local dps, ehp = poe2_damage_and_ehp(output)
    return dps, ehp, missing
  end
  local function texts(without)
    local kept = {}
    for index, line in ipairs(lines) do
      if not (without and without[index]) then kept[#kept + 1] = line.text end
    end
    return kept
  end
  local damage, ehp, missing = measure(texts())

  local families, places = affix_families(item)
  local found, certain
  if #named > 0 then
    found, certain = named_affixes(item, lines, named), true
  else
    found, certain = read_affixes(item, lines, limit)
  end
  local result = {
    base = item.baseName or "", rarity = item.rarity, item_level = item.itemLevel,
    locked = (item.corrupted and "corrupted") or (item.mirrored and "mirrored")
      or (item.sanctified and "sanctified") or nil,
    can_be_rare = item.base.type ~= "Flask" and item.base.type ~= "Charm",
    max_prefix = limit.Prefix, max_suffix = limit.Suffix, certain = certain,
    affixes = {}, unread = {}, options = {}, essences = {}, perfect = nil, rolls = {},
    kind = kind_of(item), quality_kind = (item.catalystQuality or 0) > 0,
    attributes = attributes_of(item.base), extras = {}, desecrated = item.desecrated or false,
    sockets = item.itemSocketCount or 0, empty_sockets = 0, socket_limit = item.base.socketLimit or 0,
  }

  local origins = {}
  for _, entry in ipairs(special_affixes(item)) do
    origins[entry.mod] = { source = entry.source, from = entry.from }
  end
  local sure, makers = sure_mods(item), {}
  for _, entry in ipairs(sure) do
    makers[entry.mod] = makers[entry.mod] or {}
    table.insert(makers[entry.mod], entry.name)
  end

  local groups, read, best_texts = {}, {}, {}
  for _, entry in ipairs(found) do
    local mod, own, fractured, crafted = entry.mod, {}, false, false
    for index in pairs(entry.uses) do
      read[index] = true
      fractured = fractured or lines[index].fractured or false
      crafted = crafted or lines[index].crafted or false
    end
    for index, line in ipairs(lines) do
      if entry.uses[index] then own[#own + 1] = line.text end
    end
    if mod then
      groups[mod.group or family_of(mod)] = true
      for _, text_ in ipairs(mod) do best_texts[#best_texts + 1] = itemLib.applyRange(text_, 1) end
    else
      for _, line in ipairs(own) do best_texts[#best_texts + 1] = line end
    end
    local without_damage, without_ehp, without_missing = measure(texts(entry.uses))
    local place = mod and places[mod] or {}
    local origin = mod and origins[mod] or {}
    local low, high, value
    if mod then low, high, value = first_range(mod, own) end
    result.affixes[#result.affixes + 1] = {
      text = table.concat(own, "\n"), side = mod and mod.type or entry.side,
      tier = place.tier, tiers = place.tiers, level = mod and mod.level or nil,
      fractured = fractured, needed = without_missing > missing,
      group = mod and (mod.group or family_of(mod)) or nil,
      name = mod and mod.affix or nil, family = mod and family_of(mod) or nil,
      crafted = crafted, source = origin.source, from = origin.from or "",
      makers = mod and makers[mod] or {}, low = low, high = high, value = value,
      damage = damage - without_damage, survival = ehp - without_ehp,
    }
  end
  for index, line in ipairs(lines) do
    if not read[index] then
      result.unread[#result.unread + 1] = line.text
      best_texts[#best_texts + 1] = line.text
    end
  end
  if #result.affixes > 0 then
    local top_damage, top_ehp = measure(best_texts)
    result.perfect = { damage = top_damage - damage, survival = top_ehp - ehp }
  end

  local function gain_of(mod)
    local with, shown = texts(), {}
    for _, line in ipairs(mod) do
      local rolled = itemLib.applyRange(line, 0.5)
      with[#with + 1], shown[#shown + 1] = rolled, rolled
    end
    local new_damage, new_ehp = measure(with)
    return new_damage - damage, new_ehp - ehp, table.concat(shown, "\n")
  end
  local level = item.itemLevel or 100
  for family, tiers in pairs(families) do
    for tier, entry in ipairs(tiers) do
      if (entry.mod.level or 0) <= level then
        if not groups[entry.mod.group or family_of(entry.mod)] then
          local gained_damage, gained_ehp, shown = gain_of(entry.mod)
          result.options[#result.options + 1] = {
            text = shown, side = entry.mod.type, tier = tier, tiers = #tiers,
            level = entry.mod.level or 0, damage = gained_damage, survival = gained_ehp,
            family = family,
          }
        end
        break
      end
    end
    for _, entry in ipairs(every_tier and tiers or {}) do
      if (entry.mod.level or 0) <= level then
        local gained_damage, gained_ehp, shown = gain_of(entry.mod)
        result.rolls[#result.rolls + 1] = {
          name = entry.mod.affix or "", text = shown, side = entry.mod.type, family = family,
          group = entry.mod.group or family, level = entry.mod.level or 0,
          damage = gained_damage, survival = gained_ehp,
        }
      end
    end
  end
  table.sort(result.options, function(a, b)
    if a.side == b.side then return a.text < b.text end
    return a.side < b.side
  end)

  -- With every tier, what the item already has is there too: another affix can make way for it.
  local function taken(mod) return groups[mod.group or family_of(mod)] and not every_tier end
  for _, entry in ipairs(sure) do
    if not taken(entry.mod) then
      local gained_damage, gained_ehp, shown = gain_of(entry.mod)
      result.essences[#result.essences + 1] = {
        name = entry.name, source = entry.source, text = shown, side = entry.mod.type, replaces = entry.replaces,
        family = family_of(entry.mod), group = entry.mod.group or family_of(entry.mod), level = entry.mod.level or 0,
        affix = entry.mod.affix or "", damage = gained_damage, survival = gained_ehp,
      }
    end
  end
  if result.locked then return result end

  local function add_extra(source, from, mod)
    if (mod.level or 0) > level or taken(mod) then return end
    local gained_damage, gained_ehp, shown = gain_of(mod)
    result.extras[#result.extras + 1] = {
      source = source, from = from, side = mod.type == "Suffix" and "Suffix" or "Prefix",
      text = shown, damage = gained_damage, survival = gained_ehp,
      group = mod.group or family_of(mod), affix = mod.affix or "",
    }
  end
  for _, entry in ipairs(special_affixes(item)) do
    if item.rarity == "RARE" then add_extra(entry.source, entry.from, entry.mod) end
  end
  for _, mod in pairs(data.itemMods.Corruption) do
    if orb_can_add(item, mod) then add_extra("corruption", "", mod) end
  end
  local runes, empty = rune_gains(item, function(rune_lines) return measure(texts(), rune_lines) end)
  result.empty_sockets = empty
  for _, gained in ipairs(runes) do result.extras[#result.extras + 1] = gained end
  for _, gained in ipairs(catalyst_gains(item, lines, found, damage, ehp, measure)) do
    result.extras[#result.extras + 1] = gained
  end
  -- The Verisium Anvil changes the base; the affixes are measured as they are.
  for _, craft in ipairs(data.runeforgingCrafts[item.baseName] or {}) do
    local base = data.itemBases[craft.baseTypeId]
    if base and base.name:match("^Runeforged ") then
      local new_damage, new_ehp = measure(texts(), nil, base)
      result.extras[#result.extras + 1] = {
        source = "anvil", from = base.name, side = "Prefix", text = base.name,
        damage = new_damage - damage, survival = new_ehp - ehp,
      }
    end
  end
  table.sort(result.extras, function(a, b)
    if a.source ~= b.source then return a.source < b.source end
    if a.from ~= b.from then return a.from < b.from end
    return a.text < b.text
  end)
  return result
end
