# ADR-0007 — Game pictures stay out of the repository and of the app

- **Status**: accepted
- **Date**: 2026-12-23

## Context

The gear and the passive tree must look like the game. Every picture belongs to Grinding Gear Games, whose terms
of use give players a personal, non-commercial licence. The app will be open source: an MIT licence on the code cannot
cover their art.

## Options considered

1. Ship the pictures in the repository: simplest, but we would be distributing art that is not ours.
2. Draw our own icons: thousands of them, and not what the player knows.
3. Read them where the player already has them, or download them at run time.

## Decision

Option 3.

- **Passive tree**: read from the player's own PoB2 folder (`TreeData/<version>/*.dds.zst`), by `poe2-art`.
- **Items, gems, currencies**: downloaded from the public RePoE export (`repoe-fork.github.io/poe2`) when first shown,
  kept in the app's data folder. The player can turn this off in Settings.
- No game picture is ever committed, packaged or put in a test fixture.
- The page says that the pictures belong to Grinding Gear Games and that the app is not affiliated with them.

## Consequences

- Without PoB2's pictures the tree is drawn with dots; without network the items show their names. Nothing else changes.
- RePoE is run by volunteers: the address can change or close. It learns which pictures are asked, nothing about the player.
- This is the usual practice of community tools, not a permission from Grinding Gear Games. If they object, removing the
  download is one setting and one module.
