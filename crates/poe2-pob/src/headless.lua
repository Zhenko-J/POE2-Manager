-- Runs PoB2 without a window when its folder has no HeadlessWrapper.lua: an installed PoB2 leaves
-- it out, with the file of dummy drawing functions it needs. Written after those two files.
--
-- Path of Building Community, copyright (c) 2016 David Gowor, MIT License: permission is hereby
-- granted, free of charge, to any person obtaining a copy of this software and associated
-- documentation files, to deal in the Software without restriction, including without limitation
-- the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
-- the Software, provided that this notice is included in all copies or substantial portions of it.
-- The Software is provided "as is", without warranty of any kind.

local callbacks, main_object = {}, nil

function SetCallback(name, func) callbacks[name] = func end
function GetCallback(name) return callbacks[name] end
function SetMainObject(object)
  main_object = object
  __mainObject__ = object
end
function runCallback(name, ...)
  if callbacks[name] then return callbacks[name](...) end
  if main_object and main_object[name] then return main_object[name](main_object, ...) end
end

-- What draws, listens or writes: nothing happens.
for _, name in ipairs({
  "NewArtHandle", "SetClearColor", "SetDrawLayer", "GetDrawLayer", "SetViewport", "SetBlendMode", "SetDrawColor",
  "GetDrawColor", "SetDPIScaleOverridePercent", "DrawImage", "DrawImageQuad", "DrawString", "RenderInit",
  "NewFileSearch", "GetCloudProvider", "SetWindowTitle", "SetCursorPos", "ShowCursor", "IsKeyDown", "Copy", "Paste",
  "MakeDir", "RemoveDir", "SetWorkDir", "LaunchSubScript", "AbortSubScript", "IsSubScriptRunning",
  "ConPrintTable", "ConExecute", "ConClear", "SpawnProcess", "OpenURL", "SetProfiling", "Restart", "Exit",
  "TakeScreenshot", "SetForeground",
}) do
  _G[name] = function() end
end

function ConPrintf(format, ...) print(string.format(format, ...)) end

local function always(name, ...)
  local values = { ... }
  _G[name] = function() return unpack(values) end
end
always("GetScreenSize", 1920, 1080)
always("GetVirtualScreenSize", 1920, 1080)
always("GetScreenScale", 1)
always("GetDPIScaleOverridePercent", 1)
always("DrawStringWidth", 1)
always("DrawStringCursorIndex", 0)
always("GetAsyncCount", 0)
always("GetCursorPos", 0, 0)
always("GetTime", 0)
always("Deflate", "")
always("Inflate", "")
always("GetScriptPath", "")
always("GetRuntimePath", "")
always("GetUserPath", "")
always("GetWorkDir", "")

function StripEscapes(text)
  return (text:gsub("%^%d", ""):gsub("%^x%x%x%x%x%x%x", ""))
end

local image = {}
image.__index = image
function NewImageHandle() return setmetatable({}, image) end
function image:Load() self.valid = true end
function image:Unload() self.valid = false end
function image:IsValid() return self.valid end
function image:IsLoading() return false end
function image:SetLoadingPriority() end
function image:LoadArtRectangle() end
function image:LoadArtArcBand() end
function image:ImageSize() return 1, 1 end
Texture = { new = function() end }

local function file_of(name)
  return name:match("%.lua") and name or name .. ".lua"
end
function PCall(func, ...)
  local results = { pcall(func, ...) }
  if results[1] then
    table.remove(results, 1)
    return nil, unpack(results)
  end
  return results[2]
end
function LoadModule(name, ...)
  local func, problem = loadfile(file_of(name))
  if not func then error("LoadModule() error loading '" .. name .. "': " .. problem) end
  return func(...)
end
function PLoadModule(name, ...)
  local func, problem = loadfile(file_of(name))
  if not func then error("PLoadModule() error loading '" .. name .. "': " .. problem) end
  return PCall(func, ...)
end

-- PoB2 only downloads with it.
local load = require
function require(name)
  if name ~= "lcurl.safe" then return load(name) end
end

dofile("Launch.lua")
runCallback("OnInit")
runCallback("OnFrame") -- everything is ready after one frame
if __mainObject__.promptMsg then
  print(__mainObject__.promptMsg)
  return
end
build = __mainObject__.main.modes["BUILD"]

function newBuild()
  if GlobalCache and GlobalCache.cachedData then wipeGlobalCache() end
  __mainObject__.main:SetMode("BUILD", false, "")
  runCallback("OnFrame")
end
function loadBuildFromXML(xml, name)
  __mainObject__.main:SetMode("BUILD", false, name or "", xml)
  runCallback("OnFrame")
end
