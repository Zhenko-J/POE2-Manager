# ADR-0004 — English as the project language

- Status: accepted on 2026-12-20; completed on 2026-12-23: the remaining French (first ADRs and plans, comments, test
  names) was translated in one pass before opening the source, so the exceptions below no longer apply
- Date: 2026-12-20

## Context

Until now the project wrote comments, commit messages and documentation in French,
with English identifiers (CLAUDE.md, rule 5). The project is becoming a desktop
application meant to be shared with other Path of Exile 2 players. Every game term
(item names, mods, stats, skills) is English in the game and in Path of Building 2,
and the user asked on 2026-12-20 for "everything in English".

## Options considered

- **Keep French for the repository, English for the UI only** — no rewrite, but the
  repository mixes two languages and other players cannot read it.
- **English everywhere, existing text translated progressively** — new code, comments,
  commits, docs and UI in English; existing French text translated when touched.
- **English everywhere, translate everything now** — consistent at once, but a large
  diff with no functional value, and a high risk of losing meaning.

## Decision

English everywhere for everything written from 2026-12-20 on: UI, code comments,
rustdoc, commit messages, documentation, plans and ADRs. Existing French text is
translated when a change touches it; ADR-0001 to ADR-0003 and executed plans stay as
written (historical record). CLAUDE.md rule 5 is updated in the same commit.

## Consequences

- The UI and any user-facing message is English; French messages in the existing CLI
  are translated as the code is touched.
- For a while the repository contains both languages; ARCHITECTURE.md § 7 records it.
- Behavioural test names written in French stay until their module is reworked.
