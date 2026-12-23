-- Runs BEFORE HeadlessWrapper.lua: adapts the embedded LuaJIT to what PoB2 expects.

-- The second pair: where an installed PoB2 keeps the same files.
package.path = "../runtime/lua/?.lua;../runtime/lua/?/init.lua;./lua/?.lua;./lua/?/init.lua;./?.lua"

-- PoB2 reads `arg` (command-line arguments of the Lua interpreter).
arg = {}

-- PoB2 output: kept (last lines) to explain a startup failure,
-- never written to standard output.
__poe2_log = {}
function print(...)
  local parts = {}
  for i = 1, select("#", ...) do parts[#parts + 1] = tostring((select(i, ...))) end
  __poe2_log[#__poe2_log + 1] = table.concat(parts, "\t")
  if #__poe2_log > 40 then table.remove(__poe2_log, 1) end
end

-- HeadlessWrapper waits for a key after a startup error: never block.
io.read = function() return nil end

-- PoB2 sources start with a `#@` line that this LuaJIT does not skip.
local function load_source(name)
  local f, open_err = io.open(name, "rb")
  if not f then return nil, open_err end
  local s = f:read("*a")
  f:close()
  s = s:gsub("^#[^\n]*", "", 1)
  return loadstring(s, "@" .. name)
end
function loadfile(name)
  local chunk, err = load_source(name)
  if not chunk then return nil, err end
  return chunk
end
function dofile(name)
  return assert(load_source(name))()
end

-- Native module `lua-utf8` not embedded.
-- TODO(2026-12-20): exact for ASCII only; compile the real C module
-- (luautf8) before displaying non-ASCII item names. See ARCHITECTURE.md § 7.
package.preload["lua-utf8"] = function()
  local t = {}
  for k, v in pairs(string) do t[k] = v end
  return t
end
