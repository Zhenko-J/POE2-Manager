# ADR-0005 — Search trade prices as an option, off by default

- Status: accepted on 2026-12-22 (amends ADR-0002); amended by ADR-0011 (a click in the window) and ADR-0022 (the mouse, as
  an option of its own)
- Date: 2026-12-22

## Context

Players want the price of a rare item in the overlay, without opening a window. poe.ninja has
no price for rares and GGG documents no trade API. Exiled Exchange 2 and Path of Assistant query
the trade site's own `api/trade2` endpoints. GGG has not approved that use: its developer
documentation supports only the documented resources.

## Options considered

- **Never call it** (ADR-0002 as written): no risk, but rares have no price in the overlay.
- **Always on**: best experience, but exposes players who did not choose the risk.
- **Option, off by default, with a clear notice**: chosen by the user on 2026-12-22.

## Decision

The price search exists as a setting, off by default. The notice is shown when it is turned on.
One key press makes at most one price check. No background or repeated scan. The
`X-Rate-Limit-*` headers are obeyed, with a margin left for the player's own browsing, and a
refusal (403, 429) stops the searches for a while. No session cookie (`POESESSID`) is asked for
or read. While it is off, the overlay offers a prefilled search to open in the browser.

ADR-0002 stands for everything else: no purchase, whisper or listing is ever automated.

## Consequences

- Prices shown are asking prices, not sales: the UI says so.
- The endpoints can change or close without notice: the overlay must keep working without them.
