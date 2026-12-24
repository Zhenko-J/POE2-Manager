# Links to a target build: what each site allows

Checked 2026-12-22. The app makes one request, when the player pastes the link (ADR-0018). What each site offers to a visitor: `2026-12-24-build-pages.md`.

| Site | What was read | What the app does |
|---|---|---|
| pobb.in | Already supported (P10b) | Downloads `https://pobb.in/<id>/raw` |
| poe.ninja, shared build (`/poe2/pob/<id>`) | `robots.txt` only blocks `/dev/`. PoB2 v0.27.0 imports these links itself from `/poe2/pob/raw/<id>` (`BuildSiteTools.lua`). The address answers our User-Agent (404 for a made-up id) | Downloads it |
| poe.ninja, character page | The profile service stays off limits (ARCHITECTURE.md) | Says to copy the Path of Building code |
| Maxroll | `robots.txt` header: automated retrieval "is prohibited without written permission from Ziff Davis" | Never requests it; says to copy the PoB2 code |
| Mobalytics | `robots.txt` allows `/poe-2/`; the terms and the build pages refused our reader (HTTP 403) | Never requests it; accepts the exported `.build` file or a PoB2 code |

Not read, because the pages refused automated reading: the terms of poe.ninja and Mobalytics. The Ziff Davis terms
were not read either.

Maxroll: PoB2 does import `maxroll.gg/poe2/pob/<id>` links, which suggests an agreement that covers PoB2, not this app.
Asking Maxroll for permission is the way to support them.

The Mobalytics export was not tried on the site: it is described by Path of Assistant (`build_guide.py`), which reads the
`.build` file, or a `.zip` holding several. The app reads the `.build` file only: a `.zip` must be extracted first.
