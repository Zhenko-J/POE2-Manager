# ADR-0009 — Read and show every language of the game

- Status: accepted on 2026-12-23
- Date: 2026-12-23

## Context

The text copied from the game is in the language of the client. PoB2, the trade site's search and this app
only understood the English one. The game exists in English, French, German, Spanish, Portuguese, Russian,
Turkish, Japanese, Korean, Thai and Traditional Chinese; Simplified Chinese is a separate client, run by
Tencent. Players also want the app itself in their language, Arabic included, which the game does not have.

## Decision

- A crate, `poe2-lang`, turns a copied item into the English text **before** anything reads it. Nothing else
  in the code knows about languages, and an English item goes through unchanged.
- Its dictionaries come from the game's own files, paired by identifiers (`tools/languages`). A line it does
  not know stays as it is and is reported on the card: it is never guessed.
- The interface is written in English in the code. One module (`ui/main/language.js`) replaces the texts as
  they appear, from one catalogue per language; words of the game (mods, bases, passives) come from
  `poe2-lang`. A text neither knows stays in English.
- The language is the one of Windows unless the player chooses another in Settings.

## Alternatives

- Asking players to switch the game to English: most would not.
- The dictionaries of other tools (Exile Exchange 2, RePoE): made for a price search, without every line, and
  dependent on their upkeep.
- Translating by an online service: network, cost, and words that are not the game's.

## Consequences

- About 5.5 MB of dictionaries in the repository and the program. These texts belong to Grinding Gear Games:
  they are used for interoperability, as other community tools do, without an agreement. Looked at again on
  2026-12-23, before opening the code: they stay, outside the MIT licence, and would be removed if Grinding Gear
  Games asked for it.
- The dictionaries follow a patch only when someone runs the tool again.
- The interface was translated by an AI, without a native reader: corrections are welcome.
- Simplified Chinese and Arabic are for the interface only; copied items are not read in them.
