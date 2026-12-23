// Ask AI page: a question about the character, answered from the numbers PoB2 computed.
// Optional: with no provider chosen, the message can still be copied to the player's own app.

import { button, el } from "./dom.js";
import { PROVIDERS } from "./ai-setting.js";

const IDEAS = [
  "What should I upgrade first?",
  "Which item of my stash list should I wear?",
  "What is the weakest point of my defences?",
  "How do I get closer to my target build?",
];

/** A text of the player or of the AI: the language of the interface does not change it. */
function asWritten(className, text, tag = "div") {
  const node = el(tag, className, text);
  node.translate = false;
  node.dir = "auto";
  return node;
}

/** Whether the chosen provider has what it needs to answer. */
function ready(settings) {
  if (!settings?.provider) return false;
  return settings.provider === "chatgpt" ? settings.chatgpt !== null : settings[settings.provider];
}

/**
 * Builds the tab. `openSettings()` shows the Settings tab.
 * Returns `{ node, setSettings(settings) }`.
 */
export function createAsk(invoke, openSettings) {
  let settings = null;
  let busy = false;
  const exchanges = []; // { question, answer }

  const who = el("div", "setting-row");
  const thread = el("div", "ask-thread");
  thread.setAttribute("aria-live", "polite");
  const input = el("textarea", "text-input");
  Object.assign(input, { id: "ask-question", rows: 3, maxLength: 2000, placeholder: "Ask about your character, in your language" });
  input.setAttribute("aria-label", "Question");
  const send = button("action primary", "Ask", ask);
  const copy = button("action", "Copy for my AI app", copyMessage);
  copy.title = "Copies the question with your character's numbers, to paste into Claude, ChatGPT or Gemini";
  const clear = button("action", "New conversation", () => {
    exchanges.length = 0;
    thread.replaceChildren();
    say("");
    show();
  });
  const status = el("p", "status small");
  const ideas = el(
    "div",
    "ask-ideas",
    null,
    ...IDEAS.map((idea) =>
      button("action", idea, () => {
        input.value = idea;
        input.focus();
      }),
    ),
  );

  function say(text, kind = "") {
    status.textContent = text;
    status.className = `status small ${kind}`;
  }

  function show() {
    const provider = PROVIDERS.find(({ id }) => id === settings?.provider);
    const usesPlan = provider?.id === "chatgpt";
    who.replaceChildren();
    if (ready(settings)) {
      who.append(el("span", "muted", usesPlan ? "Using ChatGPT plan" : `Answered by ${provider.label}`));
      if (usesPlan) who.append(button("action", "Manage usage", () => invoke("open_chatgpt_usage").catch((error) => say(String(error), "error"))));
    } else {
      who.append(el("span", "muted", provider ? "Add your key or sign in to get answers here." : "Optional: no AI is connected to the app. Connect yours to get the answers here, or copy the message to your own AI app."));
      who.append(button("action", "Connect an AI", openSettings));
    }
    send.disabled = busy || !ready(settings);
    copy.disabled = busy;
    clear.hidden = exchanges.length === 0;
    clear.disabled = busy;
    ideas.hidden = exchanges.length > 0;
  }

  /** Runs one request at a time, with a counter: the first one measures every slot. */
  async function working(text, work) {
    busy = true;
    show();
    const start = Date.now();
    const tick = () => say(`${text} ${Math.round((Date.now() - start) / 1000)} s`);
    tick();
    const timer = setInterval(tick, 1000);
    try {
      await work();
    } catch (error) {
      say(String(error).slice(0, 400), "error");
    } finally {
      clearInterval(timer);
      busy = false;
      show();
    }
  }

  function ask() {
    const question = input.value.trim();
    if (!question || send.disabled) return;
    working("Reading your character, then thinking…", async () => {
      const { text, model } = await invoke("ask_ai", { question, earlier: exchanges });
      exchanges.push({ question, answer: text });
      const answer = asWritten("ask-answer", text);
      thread.append(asWritten("ask-question", question), answer, el("div", "muted small", asWritten("", model, "span"), " · ", el("span", "", "An AI can be wrong: check with the pages of Get stronger before you spend")));
      if (input.value.trim() === question) input.value = ""; // the next one may be on its way
      say("");
      answer.scrollIntoView({ block: "nearest" });
    });
  }

  function copyMessage() {
    const question = input.value.trim() || IDEAS[0];
    working("Reading your character…", async () => {
      const message = await invoke("get_ai_message", { question });
      await navigator.clipboard.writeText(message);
      say("Copied. Paste it into Claude, ChatGPT or Gemini.");
    });
  }

  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      ask();
    }
  });

  show();
  const node = el(
    "div",
    "ask-tab",
    null,
    el("p", "muted", "Answers use the numbers Path of Building 2 computed for your character. When you press Ask, and only then, your question is sent with your character's numbers, gear, skills and checked items; no account name or file name is."),
    who,
    thread,
    ideas,
    input,
    el("div", "setting-row", null, send, copy, clear),
    status,
  );
  return {
    node,
    setSettings(fresh) {
      settings = fresh;
      show();
    },
  };
}
