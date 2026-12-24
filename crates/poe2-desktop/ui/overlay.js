// The texts come from the game's clipboard and from the network: always textContent,
// never innerHTML.
import { startLanguage } from "./main/language.js";

const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const byId = (id) => document.getElementById(id);
const card = byId("card");

const VERDICTS = { upgrade: "Better", equivalent: "Equal", downgrade: "Worse" };
const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

/** Writes `text` into the element, or hides it when there is none. */
function put(id, text) {
  const node = byId(id);
  node.textContent = text ?? "";
  node.hidden = !text;
}

const signed = (value, text) => `${value > 0 ? "+" : ""}${text}`;

/** A share with its sign: "+12%"; an equal sign when nothing changes. */
function share(value) {
  if (Math.abs(value) < 0.05) return "=";
  return signed(value, `${value.toFixed(Math.abs(value) < 10 ? 1 : 0)}%`);
}

/** A change in percent, or as a number when there is nothing now to compare with. */
function showChange(id, value, percent) {
  const node = byId(id);
  const rounded = Math.round(value ?? 0);
  node.textContent = percent === null && rounded ? signed(rounded, number.format(rounded)) : share(percent ?? 0);
  node.className = node.textContent === "=" ? "" : rounded > 0 ? "up" : "down";
}

function candidate(one) {
  const row = document.createElement("li");
  const part = (className, ...parts) => {
    const node = document.createElement("span");
    node.className = className;
    node.append(...parts);
    row.append(node);
  };
  part("candidate-name", one.name);
  part("candidate-price", one.price ?? "");
  // Each number keeps its sign on its side in a language written from right to left.
  const effect = (percent) => {
    const node = document.createElement("bdi");
    node.textContent = share(percent ?? 0);
    node.className = Math.abs(percent ?? 0) < 0.05 ? "" : percent > 0 ? "up" : "down";
    return node;
  };
  if (one.verdict) part("candidate-effect", "Damage", " ", effect(one.verdict.damage_percent), " · ", "Survival", " ", effect(one.verdict.survival_percent));
  return row;
}

/** The window takes the height of the card; the app shows it only then. */
function fit() {
  const style = getComputedStyle(card);
  const height = card.getBoundingClientRect().height + parseFloat(style.marginTop) + parseFloat(style.marginBottom);
  invoke("fit_card", { height: Math.ceil(height) }).catch((error) => console.error("cannot show the card", error));
}

window.__TAURI__.event.listen("report", ({ payload: message }) => {
  card.className = message.kind;
  card.classList.toggle("waiting", message.waiting);
  put("title", message.title);
  byId("title").className = message.rarity;
  put("base", message.base);

  const { verdict, price } = message;
  byId("verdict").hidden = !verdict;
  if (verdict) {
    put("verdict-label", VERDICTS[message.kind]);
    put("verdict-slot", `replaces ${verdict.slot}`);
    showChange("damage", verdict.damage, verdict.damage_percent);
    showChange("survival", verdict.survival, verdict.survival_percent);
  }

  byId("notes").hidden = !message.notes.length;
  byId("notes").replaceChildren(
    ...message.notes.map(({ kind, text }) => {
      const row = document.createElement("li");
      row.className = kind;
      row.textContent = text;
      return row;
    }),
  );
  byId("candidates").hidden = !message.candidates.length;
  byId("candidates").replaceChildren(...message.candidates.map(candidate));

  // Nothing found, but a search to open: the hint says it all.
  const said = price && !(price.state === "unknown" && message.hint);
  byId("price").hidden = !said;
  byId("price").className = price?.state ?? "";
  put("price-headline", price?.headline);
  put("price-detail", price?.detail);
  put("hint", message.hint);
  put("saved", message.saved);
  // Once the words are in the language of the player.
  setTimeout(fit);
});

// A translation or a font that comes later changes the height.
new ResizeObserver(fit).observe(card);
startLanguage(invoke);
