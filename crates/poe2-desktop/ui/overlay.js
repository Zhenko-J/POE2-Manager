// The texts come from the game's clipboard and from the network: always textContent,
// never innerHTML.
import { startLanguage } from "./main/language.js";

const byId = (id) => document.getElementById(id);
const card = byId("card");

const VERDICTS = { upgrade: "Better for your build", equivalent: "Equal for your build", downgrade: "Worse for your build" };
const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

/** Writes `text` into the element, or hides it when there is none. */
function put(id, text) {
  const node = byId(id);
  node.textContent = text ?? "";
  node.hidden = !text;
}

/** A change with its sign, and its share of the current value: "+1,240 (+12%)". */
function showChange(id, value, share) {
  const node = byId(id);
  const rounded = Math.round(value ?? 0);
  const sign = (n) => (n > 0 ? "+" : "");
  const percent = share === null || rounded === 0 ? "" : ` (${sign(share)}${share.toFixed(Math.abs(share) < 10 ? 1 : 0)}%)`;
  node.textContent = rounded === 0 ? "no change" : `${sign(rounded)}${number.format(rounded)}${percent}`;
  node.className = rounded > 0 ? "up" : rounded < 0 ? "down" : "";
}

startLanguage((command, args) => window.__TAURI__.core.invoke(command, args));

window.__TAURI__.event.listen("report", (event) => {
  const message = event.payload;
  card.className = message.kind;
  put("title", message.title);
  byId("title").className = message.rarity;
  put("base", message.base);

  const verdict = message.verdict;
  byId("verdict").hidden = !verdict;
  if (verdict) {
    put("verdict-label", VERDICTS[message.kind]);
    put("verdict-slot", `replaces ${verdict.slot}${verdict.best_of_several ? " (best slot)" : ""}`);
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

  const share = (value) => (value === null || Math.abs(value) < 0.05 ? "–" : `${value > 0 ? "+" : ""}${value.toFixed(Math.abs(value) < 10 ? 1 : 0)}%`);
  byId("candidates").hidden = !message.candidates.length;
  byId("candidates").replaceChildren(
    ...message.candidates.map((one) => {
      const row = document.createElement("li");
      const part = (className, text) => {
        const node = document.createElement("span");
        node.className = className;
        node.append(...(Array.isArray(text) ? text : [text]));
        row.append(node);
      };
      part("candidate-name", one.name);
      part("candidate-price", one.price ?? "");
      part("candidate-effect", one.verdict ? ["Damage", ` ${share(one.verdict.damage_percent)} · `, "Survival", ` ${share(one.verdict.survival_percent)}`] : "Not compared with your build");
      return row;
    }),
  );

  const price = message.price;
  byId("price").hidden = !price;
  byId("price").className = price?.state ?? "";
  put("price-headline", price?.headline);
  put("price-detail", price?.detail);
  put("hint", message.hint);
  put("saved", message.saved);
});
