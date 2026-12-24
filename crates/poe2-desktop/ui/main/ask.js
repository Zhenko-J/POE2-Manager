// Ask AI page: a question about the character, answered from the numbers PoB2 computed. Optional:
// without an AI connected, the question and the character are copied for the player's own AI app.

import { PROVIDERS, WHAT_IS_SENT } from "./ai-setting.js";
import { button, el, empty, failed, fold, help, iconButton, loading, swap, tip } from "./dom.js";
import { icon } from "./icons.js";

const IDEAS = ["What should I upgrade first?", "What is my weakest point?", "Which checked item should I wear?", "How do I reach my target?"];

/** A text of the player or of the AI: the language of the interface does not change it. */
function asWritten(className, text, tag = "div") {
  const node = el(tag, className, text);
  node.translate = false;
  node.dir = "auto";
  return node;
}

/** Whether the chosen provider has what it needs to answer. */
function ready(settings) {
  if (!settings.provider) return false;
  return settings.provider === "chatgpt" ? settings.chatgpt !== null : settings[settings.provider];
}

/**
 * Builds the page. `openSettings()` shows where an AI is connected.
 * Returns `{ node, setSettings(settings) }`.
 */
export function createAsk(invoke, openSettings) {
  let settings = null; // null until read
  let state = null; // what is under the last answer: loading, or what went wrong
  let busy = false;
  const exchanges = []; // { question, answer }

  const input = el("textarea", "text-input");
  Object.assign(input, { id: "ask-question", rows: 1, maxLength: 2000 });
  input.setAttribute("aria-label", "Question");
  const ideas = el(
    "div",
    "ask-ideas",
    ...IDEAS.map((idea) => {
      const chip = button("ask-idea", idea, () => {
        input.value = chip.textContent; // in the language of the player
        showQuestion();
        input.focus();
      });
      return chip;
    }),
  );
  const copied = el("p", "ask-copied status positive");
  copied.setAttribute("role", "status");

  // With an AI connected: a conversation.
  const thread = el("div", "ask-thread");
  thread.setAttribute("aria-live", "polite");
  const talk = el("div", "ask-talk");
  const send = button("action primary", "Ask", ask);
  const who = el("span");
  const clear = iconButton("add", "New conversation", () => {
    exchanges.length = 0;
    state = null;
    thread.replaceChildren();
    copied.textContent = "";
    show();
    input.focus();
  });
  const copyToo = button("action quiet", "Copy for my AI app", copyMessage);
  const box = el("div", "ask-field", send);
  const composer = el(
    "div",
    "ask-composer",
    box,
    el("div", "ask-foot", el("span", "ask-note muted small", el("span", "", "An AI can be wrong. Your character is sent with the question."), help(WHAT_IS_SENT)), who, copyToo, clear),
  );

  // Without one: two ways out.
  const copy = tip(button("action primary", "Copy for my AI app", copyMessage), "Copies the question with your character's numbers, to paste into Claude, ChatGPT or Gemini");
  const connect = button("action", "Connect an AI", openSettings);
  const start = el("section", "panel ask-start");
  const own = el("div", "stack");
  const question = el("span");
  const another = fold("Question:", own);
  another.firstChild.append(" ", question);

  /** The question that would be copied. */
  function showQuestion() {
    const typed = input.value.trim();
    question.translate = !typed;
    question.textContent = typed || IDEAS[0];
  }

  function show() {
    if (!settings) return;
    send.disabled = copy.disabled = copyToo.disabled = clear.disabled = busy;
    if (!ready(settings)) {
      if (!own.contains(input)) own.append(input, ideas); // moved only then: it can be typed in
      input.placeholder = IDEAS[0];
      showQuestion();
      swap(start, empty("ask", settings.provider ? "Add your key or sign in to get answers here." : "Optional: ask an AI about your character", copy, connect), ...(state ? [state] : []), copied, another);
      node.className = "ask-tab";
      swap(node, start);
      return;
    }
    if (!box.contains(input)) {
      box.prepend(input);
      composer.append(copied);
    }
    const usesPlan = settings.provider === "chatgpt";
    const change = button("action quiet", usesPlan ? "Using ChatGPT plan" : PROVIDERS.find(({ id }) => id === settings.provider).label, openSettings);
    change.prepend(icon("settings"));
    swap(who, change);
    input.placeholder = "Ask about your character, in your language";
    const fresh = !exchanges.length && !state;
    clear.hidden = fresh;
    node.className = `ask-tab${fresh ? " new" : ""}`;
    swap(talk, thread, ...(state ? [state] : []));
    swap(node, fresh ? ideas : talk, composer);
  }

  /** Runs one request at a time, with a counter: the first one measures every slot. */
  async function working(text, work, retry) {
    const used = document.activeElement;
    busy = true;
    copied.textContent = "";
    state = loading(text);
    const seconds = el("span", "small", "0 s");
    seconds.setAttribute("aria-hidden", "true");
    state.append(seconds);
    const begun = Date.now();
    const timer = setInterval(() => { seconds.textContent = `${Math.round((Date.now() - begun) / 1000)} s`; }, 1000);
    show();
    try {
      await work();
      state = null;
    } catch (error) {
      state = failed(String(error).slice(0, 400), button("action", "Try again", retry));
    } finally {
      clearInterval(timer);
      busy = false;
      show();
      // A button loses the keyboard while it is disabled.
      if (document.activeElement === document.body && used.isConnected) used.focus({ preventScroll: true });
    }
  }

  function ask() {
    const question = input.value.trim();
    if (!question || busy) return;
    const said = asWritten("ask-question", question);
    thread.append(said);
    working("Reading your character, then thinking…", async () => {
      try {
        const { text, model } = await invoke("ask_ai", { question, earlier: exchanges });
        exchanges.push({ question, answer: text });
        thread.append(el("div", "panel", asWritten("ask-answer", text), asWritten("muted small", model)));
        if (input.value.trim() === question) input.value = ""; // the next one may be on its way
      } catch (error) {
        said.remove(); // it stays in the field, to be sent again
        throw error;
      }
    }, ask).then(() => said.scrollIntoView({ block: "start" }));
    state.scrollIntoView({ block: "nearest" });
  }

  function copyMessage() {
    const question = input.value.trim() || ideas.firstChild.textContent;
    working("Reading your character…", async () => {
      const message = await invoke("get_ai_message", { question });
      await navigator.clipboard.writeText(message);
      copied.replaceChildren(icon("check"), el("span", "", "Copied. Paste it into Claude, ChatGPT or Gemini."));
    }, copyMessage);
  }

  input.addEventListener("input", showQuestion);
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing && ready(settings)) {
      event.preventDefault();
      ask();
    }
  });

  const node = el("div", "ask-tab");
  return {
    node,
    setSettings(now) {
      settings = now;
      if (!busy) state = null; // an error about the old settings
      show();
    },
  };
}
