# ADR-0006 — Connect AI providers without relaying subscription logins

- Status: replaced by ADR-0008 on 2026-12-23
- Date: 2026-12-22

## Context

The user wants an assistant inside the app, signed in with a Claude, ChatGPT or Gemini
subscription, or with an API key. The app will be shared with friends, then open source. The
providers' pages were read on 2026-12-22:

| Provider | Subscription login in a third-party app | API key |
|---|---|---|
| Claude | Forbidden. The user may sign in to the unmodified Claude Code program | Yes |
| ChatGPT | Official "Sign in with ChatGPT" flow for local open-source apps, in preview; open access to be confirmed | Yes |
| Gemini | Forbidden (Gemini CLI login used by third-party software) | Yes |

Sources: code.claude.com/docs/en/legal-and-compliance,
developers.openai.com/siwc/token-sharing-open-source,
github.com/google-gemini/gemini-cli (docs/resources/tos-privacy.md).

## Decision

- **Claude**: run the Claude Code program already installed and signed in by the user, or an API
  key. The app never sees the login.
- **ChatGPT**: the official sign-in flow if access is confirmed, or an API key.
- **Gemini**: API key only.
- Keys and tokens go to the Windows credential store, never to `settings.json` or a log.
- The assistant explains numbers computed by PoB2; it never invents one (ADR-0001).

## Consequences

- No single "sign in" button works the same way for the three providers.
- The terms must be read again before the public release.
