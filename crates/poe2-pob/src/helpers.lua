-- Functions called from Rust, run AFTER HeadlessWrapper.lua.
--
-- Errors meant for Rust carry a leading marker (POE2_REJECTED:,
-- POE2_CORRUPTED:, POE2_NOBUILD:) that `classify` (lib.rs) turns into a
-- typed error. Without a marker, it is an internal PoB2 defect.

-- Loads an XML build. PoB2 reports its errors (invalid XML, missing
-- root…) by setting `promptMsg`, without raising an exception: we read it,
-- clear it (otherwise it blocks the following messages) and raise the error.
function poe2_load_xml(xml, name)
  -- Upfront validation with PoB2's parser: a file that is not a build is
  -- refused WITHOUT touching PoB2's state (a load that fails midway leaves
  -- it half-initialised).
  local parsed, parse_err = common.xml.ParseXML(xml)
  if parse_err then
    error("POE2_REJECTED:invalid XML: " .. tostring(parse_err), 0)
  elseif not parsed or not parsed[1] or parsed[1].elem ~= "PathOfBuilding2" then
    error("POE2_REJECTED:this file is not a PoB2 build: root element 'PathOfBuilding2' missing", 0)
  end
  -- PoB2 only shows a window for a passive tree it does not know, and is left half-loaded.
  for _, section in ipairs(parsed[1]) do
    for _, spec in ipairs(section.elem == "Tree" and section or {}) do
      local version = spec.elem == "Spec" and spec.attrib.treeVersion
      if version and not treeVersions[version] then
        error("POE2_REJECTED:this build was made with a newer Path of Building 2: update yours, then try again", 0)
      end
    end
  end

  __mainObject__.promptMsg = nil
  -- `convertBuild` (last argument): otherwise a build from another game version makes
  -- PoB2 open a "Convert to …" window that waits for a click, and nothing is computed.
  __mainObject__.main:SetMode("BUILD", false, name or "", xml, true)
  runCallback("OnFrame")
  local msg = __mainObject__.promptMsg
  if msg then
    __mainObject__.promptMsg = nil
    -- Strips PoB2's colour codes (^0..^9, ^xRRGGBB) and the interface help line.
    msg = msg:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")
    msg = msg:gsub("\nPress Enter.*$", "")
    -- Late refusal (well-formed XML but unusable build): PoB2 may have been left
    -- half-initialised. We try to go back to an empty build; if even that
    -- fails, the engine is unusable and Rust must know.
    -- The tabs of the refused build are half-filled, and PoB2 reads them when it starts another.
    build.treeTab, build.skillsTab, build.itemsTab = nil, nil, nil
    local ok, reset_err = pcall(newBuild)
    local reset_msg = __mainObject__.promptMsg
    __mainObject__.promptMsg = nil
    if not ok or reset_msg then
      error("POE2_CORRUPTED:" .. msg .. " / cannot go back to an empty build: "
        .. tostring(ok and reset_msg or reset_err), 0)
    end
    error("POE2_REJECTED:" .. msg, 0)
  end
end

-- The item PoB2 reads in `raw`.
local function poe2_read_item(raw)
  local item = new("Item"):Item(raw)
  if not item.base then
    error("PoB2 did not recognise the item")
  end
  return item
end

-- The slot called `name`. With the second weapon set in use, "Weapon 1" is the slot of that
-- set: callers never see PoB2's names for it ("Weapon 1 Swap").
function poe2_active_slot(name)
  local tab = build.itemsTab
  local active_set = tab.activeItemSet and tab.activeItemSet.weaponSet or 1
  for _, slot in ipairs(tab.orderedSlots) do
    if slot.weaponSet == active_set and baseWeaponSlotName(slot.slotName) == name then
      return slot
    end
  end
  return tab.slots[name]
end

-- Build slots where the item `raw` can go: no tree sockets, no inactive slots,
-- no slots of a weapon set other than the active one (their stats do not count).
function poe2_item_slots(raw)
  local tab = build.itemsTab
  local item = poe2_read_item(raw)
  local names = {}
  local active_set = tab.activeItemSet and tab.activeItemSet.weaponSet or 1
  for _, slot in ipairs(tab.orderedSlots) do
    if not slot.nodeId and not slot.inactive and slot:IsShown()
      and (not slot.weaponSet or slot.weaponSet == active_set)
      and tab:IsItemValidForSlot(item, slot.slotName) then
      names[#names + 1] = baseWeaponSlotName(slot.slotName)
    end
  end
  return names
end

-- Flasks and charms count only when they are switched on in PoB2, which many shared builds
-- never do. Switches `slot_name` on and tells whether that changed something, so that an
-- item tried there is compared with what is worn, both switched on.
function poe2_switch_on(slot_name)
  local tab = build.itemsTab
  local slot = tab.slots[slot_name]
  if not slot or slot.active or not (slot_name:match("^Flask") or slot_name:match("^Charm")) then
    return false
  end
  slot.active = true
  if tab.activeItemSet[slot_name] then tab.activeItemSet[slot_name].active = true end
  build.buildFlag = true
  runCallback("OnFrame")
  return true
end

-- Equips an item from its raw text (the game's clipboard format).
-- With `slot_name`: in that slot, replacing its item. Without: in the first empty slot it
-- fits, or in place of the item of the first slot it fits.
-- An item without runes (or without anoint) is measured with those of the item it replaces,
-- as PoB2 does: the player would put theirs on it. The second result tells it happened.
function poe2_equip_item(raw, slot_name)
  local tab = build.itemsTab
  local item = poe2_read_item(raw)
  local target
  if slot_name ~= nil then
    target = poe2_active_slot(slot_name)
    if not target or target.nodeId or not tab:IsItemValidForSlot(item, target.slotName) then
      error("slot \"" .. slot_name .. "\" unknown or incompatible with this item")
    end
  else
    local active_set = tab.activeItemSet and tab.activeItemSet.weaponSet or 1
    for _, slot in ipairs(tab.orderedSlots) do
      if not slot.nodeId and slot:IsShown() and (not slot.weaponSet or slot.weaponSet == active_set)
        and tab:IsItemValidForSlot(item, slot.slotName) then
        target = target or slot
        if slot.selItemId == 0 then
          target = slot
          break
        end
      end
    end
    if not target then
      error("no compatible slot in the build (tree jewel sockets are not supported)")
    end
  end
  local function extras()
    return table.concat(item.runes or {}, "|") .. "#" .. #(item.enchantModLines or {})
  end
  local own = extras()
  tab:CopyAnointsAndAugments(item, true, false, target.slotName)
  local borrowed = extras() ~= own
  tab:SetDisplayItem(item)
  tab:AddDisplayItem(true)
  target:SetSelItemId(item.id)
  tab:PopulateSlots()
  build.buildFlag = true
  runCallback("OnFrame")
  return baseWeaponSlotName(target.slotName), borrowed
end

-- Serialises the current build (PoB2 XML), without writing a file.
function poe2_export_xml()
  local xml = build:SaveDB("poe2")
  if not xml then error("PoB2 could not serialise the build") end
  return xml
end

-- Table of the computed statistics of the current build.
function poe2_main_output()
  if not build.calcsTab or not build.calcsTab.mainOutput then
    error("POE2_NOBUILD:", 0)
  end
  return build.calcsTab.mainOutput
end

-- Name of a gem instance: its `nameSpec`, or for granted effects without a gem
-- (e.g. Thorns) the name of the granted effect.
local function poe2_gem_name(gem, effect)
  if gem.nameSpec and gem.nameSpec ~= "" then
    return gem.nameSpec
  end
  return (effect and effect.name) or ""
end

local function poe2_gem_effect(gem)
  return (gem.gemData and gem.gemData.grantedEffect) or gem.grantedEffect
end

-- Active weapon set of the build (1, 2 or 3). Raises when PoB2 has none: the
-- weapon slots could not be told apart, and silently dropping them would
-- hide the character's weapons.
local function poe2_active_weapon_set()
  local item_set = build.itemsTab.activeItemSet
  if not item_set then
    error("PoB2 has no active item set")
  end
  return item_set.weaponSet or 1
end

-- Identity of the current character: class, ascendancy, level, main skill.
-- The main skill follows PoB2's own main-skill display (the selected active
-- skill of the main group, named after its source gem); when that is not computed, the first non-support
-- gem of the group.
function poe2_character()
  poe2_main_output() -- raises POE2_NOBUILD: when no build is loaded
  local spec = build.spec
  local ascendancy = spec.curAscendClassName
  if ascendancy == "" or ascendancy == "None" then
    ascendancy = nil
  end
  local main_skill
  local group = build.skillsTab.socketGroupList[build.mainSocketGroup]
  if group then
    local entry = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
    local active = entry and entry.activeEffect
    -- The source gem carries the name the player knows ("Skeletal Storm Mage");
    -- the granted effect can be a minion skill ("... Minion").
    local source = active and active.srcInstance
    local name = source and source.nameSpec
    if not name or name == "" then
      name = active and active.grantedEffect and active.grantedEffect.name
    end
    if name and name ~= "" then
      main_skill = name
    else
      for _, gem in ipairs(group.gemList) do
        local gem_effect = poe2_gem_effect(gem)
        if not (gem_effect and gem_effect.support) and poe2_gem_name(gem, gem_effect) ~= "" then
          main_skill = poe2_gem_name(gem, gem_effect)
          break
        end
      end
    end
  end
  return {
    class_name = spec.curClassName,
    ascendancy = ascendancy,
    level = build.characterLevel,
    main_skill = main_skill,
    tree_version = spec.treeVersion,
    current_tree_version = latestTreeVersion,
  }
end

-- The lines of an item as a player reads them: rolls applied, one entry per line, with what the
-- line is. Lines worth nothing are left out, as PoB2 does.
local function poe2_item_mods(item)
  local mods = {}
  for _, group in ipairs({
    { "enchant", item.enchantModLines },
    { "rune", item.runeModLines },
    { "implicit", item.implicitModLines },
    { "explicit", item.explicitModLines },
  }) do
    for _, line in ipairs(group[2] or {}) do
      local shown = item:CheckModLineVariant(line) and itemLib.formatModLine(line, false, true)
      if shown then
        mods[#mods + 1] = { kind = group[1], text = (shown:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")) }
      end
    end
  end
  return mods
end

-- Items worn in the active item set, in slot order. Tree jewel sockets, empty,
-- inactive or hidden slots and slots of the inactive weapon set are left out.
-- Weapon slot names are normalised to the base name ("Weapon 1 Swap" and
-- "Weapon 1 Set 3" become "Weapon 1") so callers never see the set suffix.
function poe2_equipped_items()
  poe2_main_output()
  local tab = build.itemsTab
  local active_set = poe2_active_weapon_set()
  local result = {}
  for _, slot in ipairs(tab.orderedSlots) do
    local item = tab.items[slot.selItemId]
    if not slot.nodeId and not slot.inactive and slot:IsShown()
      and slot.selItemId ~= 0 and item
      and (not slot.weaponSet or slot.weaponSet == active_set) then
      result[#result + 1] = {
        slot = baseWeaponSlotName(slot.slotName),
        name = item.name,
        base_name = item.baseName or "",
        rarity = item.rarity or "",
        raw = item.raw or "",
        level = item.requirements and item.requirements.level or 0,
        mods = poe2_item_mods(item),
      }
    end
  end
  return result
end

-- Socket groups of the active skill set with their gems. A gem is a support
-- when its granted effect says so (same test as PoB2's own gem list).
-- `active_in_current_set` follows PoB2 (SkillsTab:GetSocketGroupWeaponSet):
-- a group is usable unless its flag for the active weapon set is false.
function poe2_skill_groups()
  poe2_main_output()
  local active_set = poe2_active_weapon_set()
  local result = {}
  for index, group in ipairs(build.skillsTab.socketGroupList) do
    local gems = {}
    for _, gem in ipairs(group.gemList) do
      local effect = poe2_gem_effect(gem)
      gems[#gems + 1] = {
        name = poe2_gem_name(gem, effect),
        level = gem.level or 0,
        quality = gem.quality or 0,
        enabled = gem.enabled and true or false,
        is_support = (effect and effect.support) and true or false,
      }
    end
    result[#result + 1] = {
      label = (group.label ~= nil and group.label ~= "") and group.label or nil,
      slot = group.slot and baseWeaponSlotName(group.slot) or nil,
      enabled = group.enabled and true or false,
      is_main = index == build.mainSocketGroup,
      active_in_current_set = group["set" .. active_set] ~= false,
      gems = gems,
    }
  end
  return result
end

-- Passive tree of the active spec: allocated node ids, PoB2's own point counts, and the
-- nodes PoB2 draws (the main tree plus the spec's own ascendancy nodes) with their
-- position and links. Field names follow PassiveTree.lua / PassiveSpec.lua: `type`
-- (ClassStart, AscendClassStart, Socket, Keystone, Notable, Normal; OnlyImage nodes are
-- artwork and are left out), `ascendancyName`, `x`/`y` (derived from the node's group and
-- orbit), `linkedId` (links in both directions).
-- Where PoB2 keeps each tree picture: name -> { file, layer, width, height }. Same files as
-- PassiveTree.lua reads (ddsCoords), without the greyed copies of the icons.
local function poe2_tree_pictures(tree)
  local places = {}
  for file, names in pairs(tree.ddsCoords or {}) do
    if not file:find("disabled", 1, true) then
      for name, place in pairs(names) do
        local whole = type(place) == "number"
        places[name] = {
          name = name,
          file = file,
          layer = whole and place or place[5] or 1,
          width = whole and 0 or place[3],
          height = whole and 0 or place[4],
        }
      end
    end
  end
  return places
end

-- Centre of the circle a link follows, or nil for a straight one. Same geometry as
-- PassiveTreeClass:BuildConnector.
local function poe2_link_centre(tree, node, other, connection)
  local radius = connection.orbit and connection.orbit ~= 0
    and tree.orbitRadii[math.abs(connection.orbit) + 1]
  if radius then
    radius = radius * tree.scaleImage
    local dx, dy = other.x - node.x, other.y - node.y
    local distance = math.sqrt(dx * dx + dy * dy)
    if distance > 0 and distance < radius * 2 then
      local away = math.sqrt(radius * radius - distance * distance / 4) * (connection.orbit > 0 and 1 or -1)
      return node.x + dx / 2 + away * dy / distance, node.y + dy / 2 - away * dx / distance
    end
  elseif connection.orbit == 0 and node.group and node.g == other.g and node.o == other.o and node.o ~= 0 then
    return node.group.x * tree.scaleImage, node.group.y * tree.scaleImage
  end
end

function poe2_passive_tree()
  poe2_main_output()
  local spec = build.spec
  local tree = spec.tree
  local places = poe2_tree_pictures(tree)
  local pictures, listed = {}, {}
  -- The name if PoB2 has the picture, listed once.
  local function picture(name)
    if not name or not places[name] then
      return nil
    end
    if not listed[name] then
      listed[name] = true
      pictures[#pictures + 1] = places[name]
    end
    return name
  end
  local backdrops = {}
  local function backdrop(name, x, y, width, height, angle, faint)
    if picture(name) then
      backdrops[#backdrops + 1] = {
        picture = name, x = x, y = y, width = width, height = height,
        angle = angle or 0, faint = faint or false,
      }
    end
  end
  local class = tree.classes[spec.curClassId]
  local ascendancy = class and class.classes and spec.curAscendClassId ~= 0
    and class.classes[spec.curAscendClassId]
  if class and class.background then
    local centre = class.background
    local art = ascendancy and ascendancy.background and ascendancy.background.image or centre.image
    backdrop(art, centre.x, centre.y, centre.width, centre.height)
    local start = class.startNodeId and spec.nodes[class.startNodeId]
    if start and centre.active then
      backdrop("BGTreeActive", centre.x, centre.y, centre.active.width, centre.active.height,
        math.pi / 2 + math.atan2(start.y - centre.y, start.x - centre.x))
    end
    if centre.bg then
      backdrop("BGTree", centre.x, centre.y, centre.bg.width, centre.bg.height)
    end
  end
  if ascendancy and ascendancy.background then
    local art = ascendancy.background
    backdrop(art.image, art.x, art.y, art.width, art.height)
  end
  local function chosen(name)
    return name ~= nil and name ~= "" and name ~= "None"
  end
  local own_ascendancies = {}
  if chosen(spec.curAscendClassName) then
    own_ascendancies[spec.curAscendClassName] = true
  end
  if chosen(spec.curSecondaryAscendClassName) then
    own_ascendancies[spec.curSecondaryAscendClassName] = true
  end
  local kinds = {
    ClassStart = "class_start",
    AscendClassStart = "ascendancy_start",
    Socket = "jewel_socket",
    Keystone = "keystone",
    Notable = "notable",
    Mastery = "mastery",
    Normal = "normal",
  }
  local drawn = {}
  local ids = {}
  for id, node in pairs(spec.nodes) do
    if node.type == "OnlyImage" and node.x and node.y and not node.ascendancyName then
      local size = node.targetSize or { width = 0, height = 0 }
      backdrop(node.activeEffectImage, node.x, node.y, size.width, size.height, 0, true)
    end
    if kinds[node.type] and node.x and node.y
      and (not node.ascendancyName or own_ascendancies[node.ascendancyName]) then
      drawn[id] = true
      ids[#ids + 1] = id
    end
  end
  table.sort(ids)
  local nodes = {}
  for _, id in ipairs(ids) do
    local node = spec.nodes[id]
    local links = {}
    for _, other_id in ipairs(node.linkedId or {}) do
      if drawn[other_id] then
        links[#links + 1] = other_id
      end
    end
    local curves = {}
    for _, connection in pairs(node.connections or {}) do
      local other = drawn[connection.id] and spec.nodes[connection.id]
      if other then
        local x, y = poe2_link_centre(tree, node, other, connection)
        if x then
          curves[#curves + 1] = { to = connection.id, x = x, y = y }
        end
      end
    end
    local stats = {}
    for _, line in ipairs(node.sd or {}) do
      stats[#stats + 1] = tostring(line)
    end
    local size, frame = node.targetSize or {}, node.overlay or {}
    local frame_size = size.overlay and size.overlay.width or size.width or 0
    local start = node.type == "AscendClassStart" and picture("AscendancyMiddle") or nil
    local plain = node.type == "ClassStart" or node.type == "AscendClassStart"
    nodes[#nodes + 1] = {
      curves = curves,
      -- As PassiveTreeView.lua draws it: a socket has a frame and no icon.
      icon = not plain and node.type ~= "Socket" and picture(node.icon) or nil,
      icon_size = size.width or 0,
      frame_on = start or (not plain and picture(frame.alloc)) or nil,
      frame_off = start or (not plain and picture(frame.unalloc)) or nil,
      frame_size = frame_size,
      glow = not plain and node.type ~= "Socket" and picture(node.activeEffectImage) or nil,
      glow_size = size.effect and size.effect.width or 0,
      id = id,
      name = node.dn or node.name or "",
      kind = kinds[node.type],
      ascendancy = node.ascendancyName,
      x = node.x,
      y = node.y,
      links = links,
      stats = stats,
    }
  end
  local allocated = {}
  for id in pairs(spec.allocNodes) do
    allocated[#allocated + 1] = id
  end
  table.sort(allocated)
  local used, ascendancy_used, secondary_used = spec:CountAllocNodes()
  return {
    version = spec.treeVersion,
    class_name = spec.curClassName,
    ascendancy = chosen(spec.curAscendClassName) and spec.curAscendClassName or nil,
    allocated = allocated,
    points_used = used,
    ascendancy_points_used = ascendancy_used + secondary_used,
    nodes = nodes,
    backdrops = backdrops,
    pictures = pictures,
  }
end

-- ---------------------------------------------------------------------------
-- Game `.build` file import. Resolution of the game's ids is PoB2's own
-- (Modules/BuildExportPoE2.lua: stringId -> node, gem metadata id -> gem,
-- ascendancy internal id -> class); this code only adds what PoB2 does not
-- do for a whole file: gem levels, items, and a report of what was not found.
-- ---------------------------------------------------------------------------

-- PoB2 slot name of a game slot (inventory_id + slot_x), from PoB2's own table.
local function poe2_pob_slot_name(inventory_id, slot_x)
  for pob_slot, mapping in pairs(data.buildFileInventorySlotMap) do
    if mapping.id == inventory_id and mapping.slot_x == slot_x then
      return pob_slot
    end
  end
  return nil
end

-- Names of every unique PoB2 knows, read from its raw unique data (first line of each
-- entry). `main.uniqueDB` is filled in the background by PoB2 and is not ready headless.
local poe2_unique_names
local function poe2_is_unique_name(name)
  if not poe2_unique_names then
    poe2_unique_names = {}
    for _, list in pairs(data.uniques) do
      for _, raw in pairs(list) do
        local first = raw:match("[^\r\n]+")
        if first then poe2_unique_names[first] = true end
      end
    end
  end
  return poe2_unique_names[name] == true
end

-- The game's item text has no `Rarity:` line. Rarity is decided from PoB2's data:
-- a name found in its unique list is UNIQUE; a name followed by a known base type
-- is RARE; a lone line is NORMAL when it is a base type, otherwise MAGIC.
local function poe2_item_with_rarity(text)
  local lines = {}
  for line in text:gmatch("[^\r\n]+") do
    if line:match("%S") then lines[#lines + 1] = line end
  end
  local first, second = lines[1], lines[2]
  if not first then return nil, "empty item text" end
  local rarity
  if second and data.getItemBase(second) then
    rarity = poe2_is_unique_name(first) and "UNIQUE" or "RARE"
  elseif data.getItemBase(first) then
    rarity = "NORMAL"
  else
    rarity = "MAGIC"
  end
  return "Rarity: " .. rarity .. "\n" .. table.concat(lines, "\n"), nil, first, rarity
end

-- The attribute (PoB2 name) a character of the current class leans on: the highest of the
-- class's base attributes in the tree data. Ties (hybrid classes) are not decided by the
-- data: the first of Strength, Dexterity, Intelligence wins and `tie` is true.
local function poe2_primary_attribute(spec)
  local class = spec.tree.classes[spec.curClassId]
  local values = {
    { "Strength", class.base_str or 0 },
    { "Dexterity", class.base_dex or 0 },
    { "Intelligence", class.base_int or 0 },
  }
  local best, tie = values[1], false
  for i = 2, #values do
    if values[i][2] > best[2] then best, tie = values[i], false
    elseif values[i][2] == best[2] then tie = true end
  end
  return best[1], tie
end

-- Same test as PoB2's importer (BuildExportPoE2 `recommendedAttribute`): a note that names an
-- attribute, or one of the three attribute colours, states the choice.
local function poe2_note_states_attribute(note)
  if type(note) ~= "string" then return false end
  local lower = note:lower()
  return lower:match("strength") or lower:match("dexterity") or lower:match("intelligence")
    or note:match("<rgb%(200, 103, 110%)>") or note:match("<rgb%(134, 189, 163%)>")
    or note:match("<rgb%(162, 207, 251%)>")
end

-- PoB2's importer gives every attribute passive whose choice the file does not state the
-- Strength option, silently. The game's own file never states it, so the choice is made here,
-- by a rule the report names: the caller's fixed choice; else the target build's choice for
-- that node (`game.target_attributes`); else the class's primary attribute.
-- Returns counts per attribute, the rule used and whether the class default was a tie.
local function poe2_settle_attributes(spec, game)
  local fixed = game.attribute_choice ~= "auto" and game.attribute_choice or nil
  local primary, tie = poe2_primary_attribute(spec)
  local counts = { Strength = 0, Dexterity = 0, Intelligence = 0 }
  local settled, used_class_default = 0, false
  for _, passive in ipairs(game.passives) do
    local id = spec.tree.nodeIdByStringId[passive.id]
    local node = id and spec.nodes[id]
    if node and node.isAttribute and spec.allocNodes[id] and not poe2_note_states_attribute(passive.additional_text) then
      local wanted = fixed or game.target_attributes[id]
      if not wanted then wanted, used_class_default = primary, true end
      local index = spec:GetAttributeIndexForNodeId(id, wanted)
      if index > 0 and spec:IsUnlockedAttributeForNodeId(id, wanted) then
        spec:SwitchAttributeNode(id, index)
        if spec.hashOverrides[id] then spec:ReplaceNode(spec.nodes[id], spec.hashOverrides[id]) end
      end
      local chosen = spec.hashOverrides[id] and spec.hashOverrides[id].dn
      if counts[chosen] then counts[chosen] = counts[chosen] + 1 end
      settled = settled + 1
    end
  end
  return counts, settled, fixed, primary, tie and used_class_default
end

-- Replaces the current build by the character described by `game` (see
-- `PobEngine::import_game_build`) and returns what could not be resolved.
function poe2_import_game_build(game)
  local export = require("Modules.BuildExportPoE2")
  newBuild()
  __mainObject__.promptMsg = nil
  local report = {
    unknown_passives = {}, unknown_gems = {}, unparsed_items = {}, notes = {},
  }
  local function note(text) report.notes[#report.notes + 1] = text end

  -- Passives, class and ascendancy.
  local unknown, disconnected, found_ascendancy = export.ImportTree(build.spec, {
    ascendancy = game.ascendancy,
    passives = game.passives,
  })
  report.unknown_passives = unknown
  local counts, settled, fixed, primary, tie = poe2_settle_attributes(build.spec, game)
  report.attribute_counts = counts
  report.attribute_settled = settled
  report.attribute_rule = fixed and ("your setting (" .. fixed .. ")")
    or ("the target build's choice where it allocates the node, else the class's primary attribute (" .. primary .. ")")
  report.attribute_tie = tie and true or false
  if disconnected > 0 then
    note(disconnected .. " passive(s) are not connected to the class start in PoB2's tree and were not allocated")
  end
  if game.ascendancy and not found_ascendancy then
    note("Ascendancy '" .. game.ascendancy .. "' is unknown to PoB2: the class was guessed from the tree (" .. build.spec.curClassName .. ")")
  end

  -- Skills: PoB2 resolves the gems; the levels written in the file replace its defaults.
  local skills_tab = build.skillsTab
  local skill_set = skills_tab.skillSets[skills_tab.activeSkillSetId]
  local function apply_settings(gem, settings)
    if settings and settings.level then gem.level = settings.level end
    if settings and settings.quality then gem.quality = settings.quality end
  end
  for _, skill in ipairs(game.skills) do
    local before = #skill_set.socketGroupList
    local supports = {}
    for _, support in ipairs(skill.supports) do supports[#supports + 1] = { id = support.id } end
    local missing = export.ImportSkills(skills_tab, skill_set, {
      skills = { { id = skill.id, support_skills = supports } },
    })
    local missing_ids = {}
    for _, id in ipairs(missing) do
      report.unknown_gems[#report.unknown_gems + 1] = id
      missing_ids[id] = true
    end
    local group = skill_set.socketGroupList[before + 1]
    if group then
      apply_settings(group.gemList[1], skill)
      -- ImportSkills drops unknown supports, so the survivors keep the file's order.
      local index = 2
      for _, support in ipairs(skill.supports) do
        if not missing_ids[support.id] then
          apply_settings(group.gemList[index], support)
          index = index + 1
        end
      end
      skills_tab:ProcessSocketGroup(group)
    end
  end

  -- Items.
  local items_tab = build.itemsTab
  report.inferred_rarity = {}
  for _, entry in ipairs(game.items) do
    local slot_name = poe2_pob_slot_name(entry.inventory_id, entry.slot_x)
    local slot = slot_name and items_tab.slots[slot_name]
    local name = entry.text:match("[^\r\n]+") or ""
    local function skip(reason)
      report.unparsed_items[#report.unparsed_items + 1] = {
        slot = slot_name or (entry.inventory_id .. "#" .. entry.slot_x),
        name = name,
        reason = reason,
      }
    end
    -- One malformed item must not cost the whole character: a Lua error inside PoB2's item
    -- parser becomes a report entry.
    local ok, err = pcall(function()
      local raw, rarity_err, first, rarity = poe2_item_with_rarity(entry.text)
      if not slot_name or not slot then
        skip("PoB2 has no slot for " .. entry.inventory_id .. " #" .. entry.slot_x)
      elseif not raw then
        skip(rarity_err)
      else
        local item = new("Item"):Item(raw)
        if not item.base then
          skip("PoB2 does not know the base type of this item")
        elseif not items_tab:IsItemValidForSlot(item, slot_name) then
          skip("the item cannot go in " .. slot_name)
        else
          items_tab:AddItem(item, true)
          slot:SetSelItemId(item.id)
          if slot_name:match("^Flask") or slot_name:match("^Charm") then slot.active = true end
          local list = report.inferred_rarity[rarity] or {}
          list[#list + 1] = first
          report.inferred_rarity[rarity] = list
        end
      end
    end)
    if not ok then
      skip("PoB2 failed on this item: " .. tostring(err):gsub("^.-:%d+: ", ""))
    end
  end
  items_tab:PopulateSlots()

  build.characterLevelAutoMode = true
  build.buildFlag = true
  runCallback("OnFrame")
  local msg = __mainObject__.promptMsg
  if msg then
    __mainObject__.promptMsg = nil
    error("POE2_REJECTED:" .. msg:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""), 0)
  end
  report.level = build.characterLevel
  return report
end

-- The steps the author of the build prepared ("Levelling", "Endgame"): PoB2's loadouts, each a
-- passive tree with the items, the gems and the settings that carry the same name. Returns the
-- names shown to the player and, in the same order, PoB2's own.
local function poe2_loadouts()
  build:SyncLoadouts(true)
  local own, bare, seen, known = {}, {}, {}, {}
  for _, name in ipairs(build.controls.buildLoadouts.list) do
    -- PoB2 finds a loadout by its name: a second one of the same name cannot be shown.
    local loadout = not known[name] and not name:find("^%^7%^7") and build:GetLoadoutByName(name)
    if loadout and loadout.specId then
      known[name] = true
      own[#own + 1] = name
      -- Without PoB2's colour codes and the mark that ties the sets together ("Endgame {1}").
      local short = name:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")
      local plain = short:gsub("%s*{[%w,]+}%s*$", "")
      bare[#own] = { short = short, plain = plain ~= "" and plain or short }
      seen[bare[#own].plain] = (seen[bare[#own].plain] or 0) + 1
    end
  end
  local names = {}
  for index, name in ipairs(bare) do
    names[index] = seen[name.plain] == 1 and name.plain or name.short
  end
  return names, own
end

function poe2_steps()
  poe2_main_output()
  local names, own = poe2_loadouts()
  local current
  for index, name in ipairs(own) do
    local loadout = build:GetLoadoutByName(name)
    if loadout.specId == build.treeTab.activeSpec
      and loadout.itemSetId == build.itemsTab.activeItemSetId
      and loadout.skillSetId == build.skillsTab.activeSkillSetId then
      current = current or names[index]
    end
  end
  return { names = names, current = current }
end

-- Shows the step called `name` (a name of `poe2_steps`).
function poe2_show_step(name)
  local names, own = poe2_loadouts()
  for index, shown in ipairs(names) do
    if shown == name then
      build:SetActiveLoadout(build:GetLoadoutByName(own[index]))
      runCallback("OnFrame")
      return
    end
  end
  error("POE2_REJECTED:this build has no step called " .. name, 0)
end

-- Attribute chosen on each allocated attribute passive of the loaded build: node id ->
-- PoB2 attribute name ("Strength", "Dexterity", "Intelligence").
function poe2_attribute_choices()
  poe2_main_output()
  local spec = build.spec
  local result = {}
  for id, override in pairs(spec.hashOverrides) do
    local node = spec.tree.nodes[id]
    if node and node.isAttribute and spec.allocNodes[id] and override.dn then
      result[id] = override.dn
    end
  end
  return result
end

-- An item in the trade site's terms, for a search of similar items. Everything comes from
-- PoB2's own "Buy Similar" feature: category, stat ids, value and sign of each mod, and
-- the totals it lets the player filter. The build is not touched.
local poe2_trade_modules
function poe2_trade_item(raw)
  poe2_trade_modules = poe2_trade_modules or {
    helpers = LoadModule("Classes/TradeHelpers"),
    similar = LoadModule("Classes/CompareBuySimilar"),
  }
  local item = new("Item"):Item(raw)
  if not item.base then
    error("PoB2 does not know the base type of this item")
  end
  item:BuildModList()
  -- A jewel goes in the tree, not in a gear slot.
  local slot_name = item.base.type == "Jewel" and "Jewel" or poe2_item_slots(raw)[1]
  local result = { mods = {}, properties = {}, unmatched = 0 }
  result.category = poe2_trade_modules.helpers.getTradeCategory(slot_name, item)
  local entries = poe2_trade_modules.similar.addModEntries(item, {
    { list = item.enchantModLines, type = "enchant" },
    { list = item.implicitModLines, type = "implicit" },
    { list = item.explicitModLines, type = "explicit" },
  })
  for _, entry in ipairs(entries) do
    if #entry.tradeIds > 0 then
      result.mods[#result.mods + 1] = {
        ids = entry.tradeIds,
        value = tonumber(entry.value),
        inverted = entry.invert and true or false,
        is_option = entry.isOption and true or false,
        text = StripEscapes(table.concat(entry.formattedLines, "\n")),
      }
    else
      result.unmatched = result.unmatched + 1
    end
  end
  local function property(id, value)
    if value and value > 0 then
      result.properties[#result.properties + 1] = { id = id, value = value }
    end
  end
  if item.armourData and item.base.armour then
    property("ar", item.armourData.Armour)
    property("ev", item.armourData.Evasion)
    property("es", item.armourData.EnergyShield)
    property("ward", item.armourData.Ward)
  end
  local weapon = item.weaponData and item.weaponData[1]
  if weapon and item.base.weapon then
    property("dps", weapon.TotalDPS)
  end
  return result
end

-- Affixes tried on the example item: the best ones by PoB2's own weights, per side.
local EXAMPLE_CANDIDATES = 8
-- A rare item has at most three prefixes and three suffixes.
local AFFIXES_PER_SIDE = 3
-- Tier and roll of the example item: the middle, PoB2's own default for a crafted item.
local EXAMPLE_QUALITY = 0.5
-- Roll of every affix within its tier: a perfect roll is not something to count on.
local EXAMPLE_ROLL = 0.5
-- Affixes swapped at most once the item is full: the first pass finds nearly everything.
local EXAMPLE_SWAPS = 2

-- What PoB2's calculator says of an item: damage (minions included) and effective hit points.
function poe2_damage_and_ehp(output)
  local minion = output.Minion and output.Minion.CombinedDPS or 0
  return (output.CombinedDPS or 0) + minion, output.TotalEHP or 0
end

-- Affixes the base can roll and the character can wear, one tier per kind of mod
-- (`quality`: 0 the lowest, 1 the highest), with the total weight PoB2 gave to their trade
-- stats. Best first, per side. Resistances and attributes stay in the list whatever their
-- weight: they may be needed to keep what the worn item gave.
local function poe2_example_affixes(item, weights, level, quality)
  local tiers = {}
  for _, mod in pairs(item.affixes or {}) do
    -- An affix asks for 80% of its level (Item.lua, requirements).
    if (mod.type == "Prefix" or mod.type == "Suffix") and math.floor((mod.level or 0) * 0.8) <= level
      and item:GetModSpawnWeight(mod) > 0 then
      local key = mod.type .. "|" .. (mod.group or "") .. "|" .. table.concat(mod.statOrder or {}, ",")
      tiers[key] = tiers[key] or {}
      table.insert(tiers[key], mod)
    end
  end
  local sides = { Prefix = {}, Suffix = {} }
  local needed = { Prefix = {}, Suffix = {} }
  for key, list in pairs(tiers) do
    table.sort(list, function(a, b) return (a.level or 0) < (b.level or 0) end)
    local mod = list[1 + math.floor((#list - 1) * quality + 0.5)]
    local worth = 0
    for hash in pairs(mod.tradeHashes or {}) do
      worth = worth + (weights["explicit.stat_" .. hash] or 0)
    end
    local entry = { mod = mod, worth = worth, key = key }
    local text = mod[1] or ""
    if text:match("to %a+ Resistance$") or text:match("to all Elemental Resistances$")
      or text:match("to Strength$") or text:match("to Dexterity$") or text:match("to Intelligence$")
      or text:match("to all Attributes$") then
      table.insert(needed[mod.type], entry)
    elseif worth > 0 then
      table.insert(sides[mod.type], entry)
    end
  end
  for name, side in pairs(sides) do
    table.sort(side, function(a, b)
      if a.worth == b.worth then return a.key < b.key end
      return a.worth > b.worth
    end)
    for index = #side, EXAMPLE_CANDIDATES + 1, -1 do side[index] = nil end
    table.sort(needed[name], function(a, b) return a.key < b.key end)
    for _, entry in ipairs(needed[name]) do side[#side + 1] = entry end
  end
  return sides
end

-- What an unusable character costs, on the same scale as the score of `poe2-advisor`
-- (ranking.rs): elemental resistances under the cap, attributes and Spirit missing. Then
-- the attributes and Spirit missing alone, in points.
function poe2_missing(output)
  local resistances, requirements = 0, 0
  for _, name in ipairs({ "FireResist", "ColdResist", "LightningResist" }) do
    resistances = resistances + math.max(0, 75 - (output[name] or 0))
  end
  for _, name in ipairs({ "Str", "Dex", "Int" }) do
    requirements = requirements + math.max(0, (output["Req" .. name] or 0) - (output[name] or 0))
  end
  requirements = requirements + math.max(0, -(output.SpiritUnreserved or 0))
  return 0.5 * resistances / 100 + 2 * requirements / 100, requirements
end

-- Fills `context.testItem` with the six affixes that help most together, tried by PoB2 on
-- top of the ones already chosen, then swaps an affix as long as another one does better.
-- Returns its text and what each affix brings on the finished item. The implicits and runes
-- of the worn item are kept, so that only the affixes make the difference.
local function poe2_example_item(generator, worn, weights, quality)
  local context = generator.calcContext
  local item = context.testItem
  local sides = poe2_example_affixes(item, weights, build.characterLevel or 100, quality)
  item.quality = worn.quality
  local function lines_of(mod)
    local lines = {}
    for _, text in ipairs(mod) do lines[#lines + 1] = itemLib.applyRange(text, EXAMPLE_ROLL) end
    return lines
  end
  local function wear(chosen)
    local lines = {}
    for _, entry in ipairs(chosen) do
      for _, line in ipairs(lines_of(entry.mod)) do
        lines[#lines + 1] = { line = line, custom = true }
      end
    end
    -- Set again each time: PoB2 parses the item from its own text and refills these lists.
    item.implicitModLines = copyTable(worn.implicitModLines or {}, true)
    item.runeModLines = copyTable(worn.runeModLines or {}, true)
    item.explicitModLines = lines
    item:BuildAndParseRaw()
    local output = context.calcFunc({ repSlotName = context.slot.slotName, repItem = item })
    return generator.WeightedRatioOutputs(context.baseOutput, output, context.options.statWeights)
      - poe2_missing(output), output
  end
  local chosen, count = {}, { Prefix = 0, Suffix = 0 }
  -- Two mods of the same group never go together; `except` is about to leave.
  local function fits(candidate, except)
    for index, entry in ipairs(chosen) do
      if index ~= except and (entry.mod.group or entry.key) == (candidate.mod.group or candidate.key) then
        return false
      end
    end
    return true
  end
  local best = wear(chosen)
  for _ = 1, 2 * AFFIXES_PER_SIDE do
    local winner
    for side, list in pairs(sides) do
      if count[side] < AFFIXES_PER_SIDE then
        for _, candidate in ipairs(list) do
          if fits(candidate) then
            chosen[#chosen + 1] = candidate
            local worth = wear(chosen)
            chosen[#chosen] = nil
            -- `best` moves to the winner of the round only if it helps noticeably.
            if worth > best + 1e-3 then best, winner = worth, candidate end
          end
        end
      end
    end
    if not winner then break end
    chosen[#chosen + 1] = winner
    count[winner.mod.type] = count[winner.mod.type] + 1
  end
  if #chosen == 0 then return nil end
  for _ = 1, EXAMPLE_SWAPS do
    local place, winner
    for index, entry in ipairs(chosen) do
      for _, candidate in ipairs(sides[entry.mod.type]) do
        if candidate ~= entry and fits(candidate, index) then
          chosen[index] = candidate
          local worth = wear(chosen)
          chosen[index] = entry
          if worth > best + 1e-3 then best, place, winner = worth, index, candidate end
        end
      end
    end
    if not winner then break end
    chosen[place] = winner
  end

  local _, output = wear(chosen)
  local text = item:BuildRaw()
  local damage, ehp = poe2_damage_and_ehp(output)
  local _, missing = poe2_missing(output)
  local mods = {}
  for index, entry in ipairs(chosen) do
    table.remove(chosen, index)
    local _, without = wear(chosen)
    table.insert(chosen, index, entry)
    local without_damage, without_ehp = poe2_damage_and_ehp(without)
    local _, without_missing = poe2_missing(without)
    mods[index] = {
      needed = without_missing > missing,
      text = table.concat(lines_of(entry.mod), "\n"),
      damage = damage - without_damage, survival = ehp - without_ehp,
    }
  end
  return { text = text, mods = mods }
end

-- What would improve `slot_name` most, measured by PoB2's own trade query generator: the
-- mods with their effect, the weighted trade search, and an example item. The build is
-- not changed. `damage` and `survival` weigh the two goals.
function poe2_slot_upgrades(slot_name, damage, survival)
  local tab = build.itemsTab
  local slot = poe2_active_slot(slot_name)
  if not slot then error("unknown slot \"" .. slot_name .. "\"") end
  poe2_generator = poe2_generator or new("TradeQueryGenerator"):TradeQueryGenerator({ itemsTab = tab })
  local generator = poe2_generator
  generator.itemsTab = tab
  generator.tradeTypeIndex = 1
  local query, problem
  generator.requesterContext = {}
  generator.requesterCallback = function(_, table_, message) query, problem = table_, message end
  generator:StartQuery(slot, {
    statWeights = {
      { stat = "CombinedDPS", weightMult = damage },
      { stat = "TotalEHP", weightMult = survival },
    },
    includeMirrored = true,
    includeCorrupted = false,
    includeRunes = false,
    maxLevel = build.characterLevel,
  })
  local context = generator.calcContext
  if not context.co then error("PoB2 cannot search items for this slot") end

  -- PoB2 keeps only the weight of a mod. Its text and its two effects are noted on the
  -- way: a new entry in `modWeights` belongs to the calculation just before it.
  local base_damage, base_ehp = poe2_damage_and_ehp(
    context.calcFunc({ repSlotName = slot.slotName, repItem = context.testItem }))
  local calculate, last, seen = context.calcFunc, nil, 0
  local function note()
    if last and #generator.modWeights > seen then
      local entry = generator.modWeights[#generator.modWeights]
      entry.poe2 = last
    end
    seen = #generator.modWeights
  end
  context.calcFunc = function(override)
    note()
    local output = calculate(override)
    local dps, ehp = poe2_damage_and_ehp(output)
    last = {
      text = context.testItem.explicitModLines[1] and context.testItem.explicitModLines[1].line,
      damage = dps - base_damage,
      survival = ehp - base_ehp,
    }
    return output
  end
  local ran, failure = coroutine.resume(context.co, generator)
  while ran and coroutine.status(context.co) ~= "dead" do
    ran, failure = coroutine.resume(context.co, generator)
  end
  context.co = nil
  note()
  context.calcFunc = calculate
  local finished, finish_failure = pcall(generator.FinishQuery, generator)
  if not ran then error(failure) end
  if not finished then error(finish_failure) end

  local result = { mods = {}, query = nil, example = nil, best = nil }
  local weights = {}
  for _, entry in ipairs(generator.modWeights) do
    weights[entry.tradeModId] = entry.meanStatDiff
    -- Implicits belong to the base and cannot be looked for as a mod to get.
    if entry.poe2 and entry.poe2.text and entry.tradeModId:find("^explicit")
      -- An id with an option ("|7") is the special line of a unique.
      and not entry.tradeModId:find("|", 1, true) then
      result.mods[#result.mods + 1] = entry.poe2
    end
  end
  if not problem and query then
    result.query = require("dkjson").encode(query)
  end
  local worn = tab.items[slot.selItemId]
  if worn and worn.base and result.query then
    result.example = poe2_example_item(generator, worn, weights, EXAMPLE_QUALITY)
    result.best = poe2_example_item(generator, worn, weights, 1)
  end
  return result
end
