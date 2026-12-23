# ADR-0002 — Never automate trade actions

- Status: accepted on 2026-12-20; amended by ADR-0005 (price search as an option)
- Date: 2026-12-20

## Context

The need includes "manage my market". GGG's developer documentation describes no trade API, declares unsupported any
resource outside its reference, and puts the reverse engineering of endpoints under section 7i of the terms of use. The
rules on third-party tools require one action per manual key press and forbid automatic triggers. The announced penalty
goes as far as closing the account.

## Decision

The market module **estimates, follows and prepares**; it never performs a trade action. In practice: no call to the
internal endpoints of the trade site, no automatic purchase, whisper or listing for sale. It produces dated price
estimates and weighted searches that the user opens and runs.

## Consequences

- The tool does not expose the user's account to a penalty.
- Features given up: sniping, automatic relisting, continuous scan of the item market.
- The prices of rare items remain estimates (no official listing feed for PoE2); the interface must say so.
