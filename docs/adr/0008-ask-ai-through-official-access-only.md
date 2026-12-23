# ADR-0008 — Ask an AI through official access only

- Status: accepted on 2026-12-23
- Date: 2026-12-23
- Replaces: ADR-0006

## Context

ADR-0006 planned to run the player's installed Claude Code, and to keep secrets in the Windows
credential store. Both points were checked before writing the code:

- Anthropic's legal page (code.claude.com/docs/en/legal-and-compliance, read 2026-12-23) forbids
  third-party developers to route requests through Free, Pro, Max or Ultra plan credentials on
  behalf of their users. An app that runs Claude Code with the player's login does that.
- The credential store limits a secret to 2,560 bytes, too short for the ChatGPT tokens.
- OpenAI's "Sign in with ChatGPT" is open to local open-source apps, which register themselves.
  It is a preview.

## Decision

| The player has | What the app offers |
|---|---|
| A ChatGPT plan | The official sign-in, in the browser |
| An API key (Claude, OpenAI, Gemini) | The key, sent only to its provider |
| A Claude or Gemini subscription | "Copy for my AI app": the facts and the question, to paste. Or the MCP server (`poe2 mcp`), added by the player to their own AI app |

- The app never runs another AI program and never reads, stores or relays a Claude or Gemini
  subscription login.
- Keys and the ChatGPT session are in one file encrypted by Windows for the current account
  (DPAPI), never in `settings.json`, a log or the page.
- Off by default. Nothing is sent before the player chooses a provider and asks a question.
- What is sent: the character's numbers, gear, skills, target, stash list and the question. No
  account name, no file name.
- The AI explains numbers computed by PoB2 and is told never to invent one (ADR-0001).
- It is one tab among others: no other feature depends on it.

## Consequences

- Claude and Gemini subscribers have one more step (paste).
- The Claude model used needs 30-day data retention at Anthropic; a declined request may be
  answered by another Claude model (`fallbacks`), and the page shows which one answered.
- The providers' terms must be read again before the public release.
- Someone running programs under the player's Windows account can decrypt the file, as with any
  secret kept by Windows for that account.
