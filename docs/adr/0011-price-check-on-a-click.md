# ADR-0011 — Search trade prices from the app's window, one request per click

- Status: accepted on 2026-12-23 (amends ADR-0005); amended by ADR-0022 (the mouse in the stash mode, as an option of its own)
- Date: 2026-12-23

## Context

ADR-0005 allows one price check per key press, in the overlay. The Market tab shows the cheapest
listings beside the player's item, lets the player tick mods and move values, and reads further
listings. Other tools send a new search at each change.

## Options considered

- **A new search at each change**: always exact, but many requests for one item.
- **Only open the site in the browser**: no request, but nothing to compare in the app.
- **One search per click, everything else sorted from what was read**: chosen.

## Decision

The option of ADR-0005 (off by default) also covers the Market tab. A click on *Search* makes one
search and reads its first ten listings; a click on *Read ten more* reads the next ten of the same
search. Ticking a mod, moving a value and sorting send nothing: when the choices accept more than
what was searched, the page says so and waits for a click. The same limits, pause and cache as the
overlay apply, counted together. The notice says "per key press or click".

A listing is read for its item, price and date. The seller's name is never read, kept or shown.
Buying stays in the player's hands (ADR-0002): the app only opens the search in the browser.

## Consequences

- The listings shown can miss cheaper ones after a value is lowered, until the next search.
- With the option off, the tab still prepares the search and opens it in the browser.
