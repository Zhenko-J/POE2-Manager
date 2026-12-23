# Plan — choose the most advantageous slot (rings, flasks, weapons)

- Status: executed on 2026-12-20, requested by the user after phase 5.
- Problem: `poe2_equip_item` replaces the first valid slot (Ring 1, Flask 1…);
  the verdict is pessimistic if that is the best slot (ARCHITECTURE.md § 7).

## Approach

1. `poe2-pob`: `item_slots(raw)` lists the build's valid slots for the item
   (excluding passive tree sockets, inactive slots and swap weapon sets);
   `equip_item_in(raw, slot)` equips into a specific slot. `equip_item` does not change.
2. `poe2-assistant::placement`: `best_placement` evaluates **each** valid slot
   (build reloaded before each one), keeps the one with the best gain (`poe2-advisor::score`) and
   also returns the gains of the others. `ItemEvaluator::evaluate` and `poe2 bis` use it
   (and therefore also the MCP `rank_slot`).
3. Report: "replaces Ring 2" + a line "other slots: Ring 1 gain -0.20".

## Cost and rejected options

Time × number of slots (ring 2, flask 5, weapon 2): `poe2 bis ring` ≈ 2×. Acceptable.
Rejected: a slot parameter chosen by the user (to be added with the interface if
needed); summing the gains (not relevant: only one slot is replaced).
