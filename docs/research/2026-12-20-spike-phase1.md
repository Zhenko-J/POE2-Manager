# Spike result — phase 1 (headless PoB2 in Rust)

_Carried out on 2026-12-20. Historical document. Code: `spike/pob-headless/` (removed in phase 2)
(marked PROTOTYPE, throwaway)._

## Verdict

**Partial GO.** PoB2 v0.27.0 runs without an interface, embedded in a Rust
binary (mlua 0.12.3 + vendored LuaJIT), and its stats react to a
change of gear. **The criterion "values identical to PoB2's
interface on 3 reference builds" is not verified**: the user's
`Documents/Path of Building (PoE2)/Builds` folder is empty and the
PoB2 repository contains no test build. To be done as soon as the user
saves three builds in PoB2.

## What is proven (command: `pob-headless-spike C:\dev\pob2\src`)

| Measure | Value |
|---|---|
| Empty character, life / mana / resistances | 42 / 48 / −60 % |
| After equipping a robe `+95 to maximum Life`, `Energy Shield: 116` | life 137 (+95), energy shield 103 |
| PoB2 startup (loading tree, uniques, rares) | ~4 s (debug build) |
| `newBuild()` then recalculation after equipping | 0.10 s then 0.045 s (debug build) |

The recalculation at ~45 ms makes the "try N items" loop practicable
(≈ 20 evaluations/s in debug, before any optimisation or parallelism).

## What had to be worked around (to be redone properly in phase 2)

1. **`#@` on the first line** of all PoB2's Lua files: this LuaJIT does not
   skip it. `dofile` and `loadfile` are replaced to remove it.
2. **Global `arg`** missing: `Modules/Main.lua` indexes it. Defined as `{}`.
3. **Native module `lua-utf8`** missing: replaced by a copy of `string`
   (exact in ASCII only). Production: compile the real C module.
4. **`Inflate` / `Deflate`**: `_SimpleGraphic.def.lua` provides
   stubs which return `""`. It is therefore impossible to decode a build code
   (base64 + zlib) as is. Production: provide them from Rust (compression
   crate) before loading a build.
5. **Windows build trap**: the environment variable
   `NoDefaultCurrentDirectoryInExePath=1` (present in the assistant's
   session) makes the LuaJIT compilation fail (`'minilua' is not
   recognized`). Remove it before `cargo build`. Prerequisite: Visual Studio
   Build Tools (present on this machine).
6. `HeadlessWrapper.lua` prints `missing node …` (12 nodes of the 1.0 tree)
   on loading: message emitted by PoB2 itself, not analysed.
7. `AddDisplayItem(true)` **does not equip** the item (`noAutoEquip`);
   `AddDisplayItem(false)` equips it. PoB2's tests use it the
   opposite way from what we want here.

## PoB2 API useful for what follows (read in the code, v0.27.0)

- `loadBuildFromXML(xmlText, name)` and `loadBuildFromJSON(characterJSON)`:
  the latter accepts the response of the GGG API `GET /character/poe2/<name>`.
- `build.calcsTab.mainOutput.<Stat>`: `Life`, `EnergyShield`, `Mana`,
  `Spirit`, `Str`, `Dex`, `Int`, `FireResist`, `ColdResist`,
  `LightningResist`, `ChaosResist`, … (keys confirmed by execution).
- `build.itemsTab:CreateDisplayItemFromRaw(text)` accepts the raw text
  of an item: it is the format the game puts in the clipboard.
