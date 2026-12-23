// "Ask AI" section of the Settings tab: who answers (ADR-0008). A saved key never comes back
// to this page: it only knows whether there is one.

import { button, el } from "./dom.js";

export const PROVIDERS = [
  { id: "chatgpt", label: "ChatGPT plan (sign in)" },
  { id: "claude", label: "Claude (API key)", keys: "platform.claude.com", note: " Anthropic keeps requests for 30 days." },
  { id: "openai", label: "OpenAI (API key)", keys: "platform.openai.com" },
  { id: "gemini", label: "Gemini (API key)", keys: "aistudio.google.com" },
];

/** Builds the section. `onChange(settings)` runs with what is now saved. */
export function aiSection(invoke, onChange) {
  let saved = { provider: null, chatgpt: null };
  let waiting = false; // for the browser

  const select = el("select", "action");
  select.id = "ai-provider";
  for (const { id, label } of [{ id: "", label: "Nobody (off)" }, ...PROVIDERS]) {
    const option = el("option", "", label);
    option.value = id;
    select.append(option);
  }
  const label = el("label", "setting-label", "Who answers");
  label.htmlFor = select.id;
  const details = el("div", "");
  const status = el("p", "status small");

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status small ${kind}`;
  }

  async function run(work, done = "") {
    try {
      const warning = await work();
      await load();
      say(warning || done, warning ? "warn" : "");
    } catch (error) {
      await load();
      say(String(error).slice(0, 300), "error");
    }
  }

  function chatgptControls() {
    if (waiting) {
      return [
        el("div", "setting-row", null, el("span", "status", "Finish signing in in your browser…"), button("action", "Cancel", () => invoke("cancel_chatgpt_sign_in"))),
      ];
    }
    if (saved.chatgpt !== null) {
      return [
        el(
          "div",
          "setting-row",
          null,
          el("span", "setting-label", "Signed in"),
          el("span", "", saved.chatgpt || "ChatGPT account"),
          button("action", "Manage usage", () => run(() => invoke("open_chatgpt_usage"))),
          button("action", "Sign out", () => run(() => invoke("sign_out_chatgpt"), "Signed out")),
        ),
        el("p", "muted small", "Your questions use your ChatGPT plan or credits. You can limit this app in your ChatGPT settings."),
      ];
    }
    return [
      el(
        "div",
        "setting-row",
        null,
        button("action primary", "Continue with ChatGPT", async () => {
          waiting = true;
          say("");
          show();
          await run(async () => {
            try {
              await invoke("sign_in_chatgpt");
            } finally {
              waiting = false;
            }
          }, "You're using your ChatGPT plan");
        }),
      ),
      el("p", "muted small", "OpenAI's own page opens in your browser: this app never sees your password. Your questions then use your ChatGPT plan."),
    ];
  }

  function keyControls(provider) {
    const input = el("input", "text-input");
    const stored = saved[provider.id];
    Object.assign(input, {
      id: "ai-key",
      type: "password",
      autocomplete: "off",
      spellcheck: false,
      placeholder: stored ? "A key is saved. Paste another to replace it." : "Paste your API key",
    });
    const keyLabel = el("label", "setting-label", "API key");
    keyLabel.htmlFor = input.id;
    const save = button("action", "Save", () => {
      const key = input.value;
      input.value = "";
      if (key.trim()) run(() => invoke("set_ai_key", { provider: provider.id, key }), "Key saved");
    });
    const row = el("div", "setting-row", null, keyLabel, input, save);
    if (stored) row.append(button("action", "Forget", () => run(() => invoke("set_ai_key", { provider: provider.id, key: "" }), "Key forgotten")));
    return [
      row,
      el("p", "muted small", `Create the key on ${provider.keys}: the provider bills you for each question. The key is encrypted for your Windows account and only sent to this provider.${provider.note ?? ""}`),
    ];
  }

  function show() {
    select.value = saved.provider ?? "";
    const provider = PROVIDERS.find(({ id }) => id === saved.provider);
    if (!provider) details.replaceChildren();
    else details.replaceChildren(...(provider.id === "chatgpt" ? chatgptControls() : keyControls(provider)));
  }

  async function load() {
    try {
      saved = await invoke("get_ai_settings");
      if (saved.warning) say(saved.warning, "warn");
    } catch (error) {
      console.error("cannot read the AI settings", error);
    }
    show();
    onChange(saved);
  }

  select.addEventListener("change", () => run(() => invoke("set_ai_provider", { provider: select.value || null })));
  load();

  return el(
    "section",
    "panel",
    null,
    el("h2", "panel-title", "Ask AI (optional)"),
    el("p", "muted small", "Everything else in this app works without it. When you ask a question, your character's numbers, gear, skills and checked items go to the provider you choose; no account name or file name does."),
    el("div", "setting-row", null, label, select),
    details,
    el("p", "muted small", "Claude and Gemini subscriptions cannot be used by another app. With one of them, use “Copy for my AI app” in the Ask AI tab."),
    status,
  );
}
