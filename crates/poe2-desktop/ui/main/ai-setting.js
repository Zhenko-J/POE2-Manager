// "Ask AI" in the advanced settings: who answers (ADR-0008), then only what that choice needs. A
// saved key never comes back to this page: it only knows whether there is one.

import { button, el, help, option, swap } from "./dom.js";

export const PROVIDERS = [
  { id: "chatgpt", label: "ChatGPT plan (sign in)" },
  { id: "claude", label: "Claude (API key)", keys: "platform.claude.com", plan: "Claude", note: "Anthropic keeps requests for 30 days." },
  { id: "openai", label: "OpenAI (API key)", keys: "platform.openai.com" },
  { id: "gemini", label: "Gemini (API key)", keys: "aistudio.google.com", plan: "Gemini" },
];
/** What leaves this computer, and when. */
export const WHAT_IS_SENT =
  "Sent when you press Ask, never before: your question, your character, your target and the items you checked. No account name, no file name.";

/** Builds it. `onChange(settings)` runs with what is now saved. */
export function aiSection(invoke, onChange) {
  let saved = { provider: null, chatgpt: null };
  let waiting = false; // for the browser

  const select = el("select", "action");
  select.id = "ai-provider";
  for (const { id, label } of [{ id: "", label: "Nobody (off)" }, ...PROVIDERS]) {
    const node = el("option", "", label);
    node.value = id;
    select.append(node);
  }
  const details = el("div", "option-more");
  const status = el("p", "status small");
  status.setAttribute("role", "status");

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

  async function signIn() {
    waiting = true;
    say("");
    show();
    details.querySelector("button")?.focus();
    await run(async () => {
      try {
        await invoke("sign_in_chatgpt");
      } finally {
        waiting = false;
      }
    }, "You're using your ChatGPT plan");
  }

  function chatgptControls() {
    if (waiting) return [el("div", "row", el("span", "muted", "Finish signing in in your browser…"), button("action", "Cancel", () => invoke("cancel_chatgpt_sign_in")))];
    if (saved.chatgpt === null) {
      return [el("div", "row", button("action primary", "Continue with ChatGPT", signIn), help("OpenAI's own page opens in your browser: this app never sees your password. Your questions then use your ChatGPT plan."))];
    }
    return [
      el(
        "div",
        "row",
        el("span", "muted", "Signed in"),
        el("span", "ai-account", saved.chatgpt || "ChatGPT account"),
        help("Your questions use your ChatGPT plan or credits. You can limit this app in your ChatGPT settings."),
        button("action", "Manage usage", () => run(() => invoke("open_chatgpt_usage"))),
        button("action", "Sign out", () => run(() => invoke("sign_out_chatgpt"), "Signed out")),
      ),
    ];
  }

  function keyControls({ id, keys, plan, note }) {
    const stored = saved[id];
    const input = el("input", "text-input");
    Object.assign(input, {
      id: "ai-key",
      type: "password",
      autocomplete: "off",
      spellcheck: false,
      placeholder: stored ? "A key is saved. Paste another to replace it." : "Paste your API key",
    });
    const save = button("action", "Save", () => {
      const key = input.value;
      input.value = "";
      if (key.trim()) run(() => invoke("set_ai_key", { provider: id, key }), "Key saved");
    });
    input.addEventListener("keydown", (event) => event.key === "Enter" && save.click());
    const forget = button("action", "Forget", () => run(() => invoke("set_ai_key", { provider: id, key: "" }), "Key forgotten"));
    return [
      option("API key", input, "The key is encrypted for your Windows account and only sent to this provider.", save, ...(stored ? [forget] : [])),
      ...(stored ? [] : [el("p", "muted small", `Create the key on ${keys}: the provider bills you for each question.`)]),
      ...(note ? [el("p", "muted small", note)] : []),
      ...(plan && !stored ? [el("p", "muted small", `With a ${plan} subscription, use “Copy for my AI app” instead.`)] : []),
    ];
  }

  function show() {
    select.value = saved.provider ?? "";
    const provider = PROVIDERS.find(({ id }) => id === saved.provider);
    if (!provider) swap(details);
    else swap(details, el("p", "muted small", WHAT_IS_SENT), ...(provider.id === "chatgpt" ? chatgptControls() : keyControls(provider)));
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

  return el("section", "", option("Ask AI", select, "Optional: ask an AI about your character"), details, status);
}
