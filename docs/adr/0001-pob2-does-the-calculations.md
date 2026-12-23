# ADR-0001 — Leave every stat calculation to Path of Building 2

- Status: accepted on 2026-12-20
- Date: 2026-12-20

## Context

Advice on a build needs exact stats (DPS, EHP, resistances, attributes, spirit) and a way to measure what changing
an item does. The formulas of PoE2 change at each patch; PoB2 (MIT, Lua, actively maintained, v0.27.0 on 2026-12-20)
is the reference of the community. Its repository holds `src/HeadlessWrapper.lua`, but its use without the window had
not been checked yet.

PoB Redux (MIT) already runs this engine, exposes the open build through an MCP server, and offers a gear optimiser and
trade searches.

## Options considered

- **A. Write the formulas again**: refused. Huge cost, and a guaranteed gap at each patch.
- **B. Embed PoB2, without its window, in our binary** (LuaJIT through `mlua`, or `lupa` in Python): full control,
  depends on a successful spike.
- **C. Rely on PoB Redux and its MCP server**, our project adding only the market and the budget BIS: less code, but it
  depends on a third-party tool and on its MCP interface.

## Decision

Option **B**, chosen by the human on 2026-12-20: PoB2 is embedded without its window. It remained subject to the spike of
phase 1; had the spike failed, a replacement decision (option C) would have been opened.

## Consequences

- No game formula in our code: a gap in the stats is an integration bug, never a formula bug.
- Updating PoB2 means moving up the version of an embedded dependency, validated by non-regression tests on reference
  builds.
- Accepted cost: a Lua runtime in the binary, and a coupling to the internals of PoB2, which are not a stable API.
