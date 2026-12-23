# ADR-0017 — An installer that updates itself, without Path of Building 2 inside

- Status: accepted on 2026-12-23
- Date: 2026-12-23

## Context

Friends of the author, then anyone, should be able to install the app without Git, Rust or a command line. The app needs
Path of Building 2, which weighs about 470 MB and has its own installer and updates. Patches of the game come every
few weeks: an app nobody updates is soon wrong.

## Options considered

- **Ship PoB2 with the app**: refused. Ten times our size, its pictures belong to Grinding Gear Games (ADR-0007), and it
  would age between two of our versions.
- **Download PoB2's sources at the first start**: refused. It downloads a second copy most players already have.
- **Use the PoB2 the player installed**: chosen.
- **Our own code for updates**: refused, checking a signature is not a place to be original. Tauri's updater: chosen.

## Decision

- An NSIS installer for the current user, without administrator rights, made by `.github/workflows/release.yml` when a
  tag is pushed. The release stays a draft until a person publishes it.
- PoB2's folder is looked for in this order: `--pob-src` or `POB2_SRC`, the settings, the place its installer wrote in
  the registry, `%APPDATA%\Path of Building Community (PoE2)`. When it is missing, the app starts all the same and says
  where to get it. Nothing is written in that folder.
- An installed PoB2 has neither `HeadlessWrapper.lua` nor its dummy drawing functions. `crates/poe2-pob/src/headless.lua`
  stands for them, written after those files (MIT, notice kept).
- New versions are signed. The app holds the public key and refuses anything else. It asks GitHub for the last version
  at each start, which can be turned off, and installs it only on a click and while the game is closed. This request is
  the one exception to "only `poe2-market` and `poe2-ai` do HTTP".
- The signature names the version (`requireSignedVersion`): an old installer cannot be announced as a new version.
- The release is made by two jobs. The first compiles, with the code of every library, and holds no secret. The second
  packs and signs what the first one made, and compiles nothing.
- A second start of the app brings the first one back: two copies would write the same settings.

## Consequences

- The signing key is created and kept by the owner of the repository, never by a tool. Until it is set in GitHub, and
  while the repository is private, the installer works but the installed app does not update itself.
- The installer itself is not signed with a paid certificate: Windows shows a warning at the first install.
- Tried on 2026-12-23 on one PC: install, first start without PoB2, folder given by hand, second start, uninstall. An
  update from one version to the next was never tried: it needs a published release and the signing key.
- PoB2 updates itself, possibly to a version we have not tested (tested: 0.27.0).
- The engine tests pass on a folder laid out as an installed PoB2, rebuilt from its `manifest.xml`. The real installer of
  PoB2 was not run.
