// The language of the interface. The rest of the page writes English; this module replaces
// it as it appears: the words of the app come from `../languages/<code>.js`, the words of the
// game (mods, items, passives) from the game's own texts, asked to the app. A text neither
// knows stays in English. `translate="no"` on an element leaves it alone.

/** Code and own name of each language. Arabic is not a language of the game. */
export const LANGUAGES = [
  ["en", "English"],
  ["fr", "Français"],
  ["de", "Deutsch"],
  ["es", "Español"],
  ["pt-BR", "Português (Brasil)"],
  ["ru", "Русский"],
  ["tr", "Türkçe"],
  ["ja", "日本語"],
  ["ko", "한국어"],
  ["zh-Hant", "繁體中文"],
  ["zh-Hans", "简体中文"],
  ["th", "ไทย"],
  ["ar", "العربية"],
];
const RIGHT_TO_LEFT = new Set(["ar"]);
const ATTRIBUTES = ["title", "placeholder", "aria-label"];
const RIGHT_TO_LEFT_LETTER = /\p{Script=Arabic}/u;
const HAS_WORDS = /\p{L}{2}/u;
// Where it is not ": ".
const COLON = { fr: "\u00a0: ", ja: "：", "zh-Hant": "：", "zh-Hans": "：" };
const OF_VERSIONS = /\bversions? (?:\{|\(you \{)|passive tree \{/i;
/** Answers wait for each other this long, to ask the app once per screen. */
const GATHER_MS = 15;

/** The language of `LANGUAGES` closest to the ones the system prefers. */
export function closest(preferred) {
  for (const tag of preferred) {
    const lower = tag.toLowerCase();
    if (lower.startsWith("zh")) return /hant|tw|hk|mo/.test(lower) ? "zh-Hant" : "zh-Hans";
    const found = LANGUAGES.find(([code]) => code.toLowerCase().split("-")[0] === lower.split("-")[0]);
    if (found) return found[0];
  }
  return "en";
}

/** `"Level {0#}"` as a pattern, with the order of its places; `#`: a number only. */
function toPattern(english) {
  const places = [];
  const source = english
    .split(/(\{\d#?\})/)
    .map((part) => {
      const place = /^\{(\d)(#?)\}$/.exec(part);
      if (!place) return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      places.push(Number(place[1]));
      return place[2] ? "([\\d.,]+)" : "(.+?)";
    })
    .join("");
  return { regex: new RegExp(`^${source}$`, "su"), places, english, words: english.replace(/\{\d#?\}/g, "").length };
}

/**
 * Translator over a catalogue `{ English: translation }`. `gameText(text)` gives the game's
 * words for a text, null when it has none, undefined when they are not known yet. `number(text)`
 * writes the numbers of a text without words, and `frame(text)` puts marks around a value.
 */
export function createTranslator(catalogue, gameText, { number = (text) => text, frame = (text) => text, colon = ": " } = {}) {
  const exact = new Map(Object.entries(catalogue));
  // The wording with the most words of its own first: "{0} · {1}" must not win.
  const patterns = [...exact.keys()].filter((key) => key.includes("{0")).map(toPattern).sort((a, b) => b.words - a.words);

  function known(text) {
    if (exact.has(text)) return exact.get(text);
    return gameText(text) ?? null;
  }

  function byPattern(text) {
    for (const { regex, places, english } of patterns) {
      const match = regex.exec(text);
      if (!match) continue;
      const values = [];
      // "0.10" is not ten hundredths when it is a version.
      const say = OF_VERSIONS.test(english) ? (value) => value : translate;
      places.forEach((place, index) => { values[place] = frame(say(match[index + 1])); });
      return exact.get(english).replace(/\{(\d)\}/g, (_, place) => values[place]);
    }
    return null;
  }

  function withColon(text) {
    const said = translate(text);
    return said === text ? null : said + colon.trimEnd();
  }

  function byParts(text, separator, glue) {
    const parts = text.split(separator);
    if (parts.length < 2) return null;
    const said = parts.map(translate);
    if (said.every((part, index) => part === parts[index])) return null;
    return said.join(glue).replace(/(?<=[。！？]) /g, ""); // no space after a sentence in Chinese and Japanese
  }

  /** "what failed: why", where the reason can hold a colon of its own. */
  function byReason(text) {
    for (let at = text.indexOf(": "); at > 0; at = text.indexOf(": ", at + 2)) {
      const failed = known(text.slice(0, at)) ?? byPattern(text.slice(0, at));
      if (failed !== null) return failed + colon + translate(text.slice(at + 2));
    }
    return null;
  }

  /** The overlay shows some sentences without their final stop. */
  function withoutStop(text) {
    if (/[.!?…:]$/.test(text)) return null;
    const said = known(`${text}.`) ?? byPattern(`${text}.`);
    return said === null ? null : said.replace(/[.。]$/, "");
  }

  /** `text` in the language, or `text` itself. */
  function translate(text) {
    const core = text.trim();
    if (!HAS_WORDS.test(core)) return number(text);
    const said =
      known(core) ??
      (core.endsWith(":") ? withColon(core.slice(0, -1)) : null) ??
      (/^• .+$/.test(core) ? `• ${translate(core.slice(2))}` : null) ?? // one line of a list
      byParts(core, " · ", " · ") ??
      byParts(core, "\n", "\n") ??
      byParts(core, /(?<=[.!?…]) (?=[\p{Lu}\d"“+])/u, " ") ?? // before the patterns: one could swallow two sentences
      byPattern(core) ??
      withoutStop(core) ??
      byReason(core) ??
      byParts(core, ": ", colon) ??
      byParts(core, ", ", ", ");
    return said === null ? text : text.replace(core, () => said);
  }
  return translate;
}

/** Keeps "+106 to maximum Life" or "-3%" in its own order inside a right-to-left page. */
export function isolated(text) {
  return text
    .split("\n") // the marks do not reach over a line
    .map((line) => (RIGHT_TO_LEFT_LETTER.test(line) || !/[\p{L}\d]/u.test(line) || /^[\d.,]+$/.test(line) ? line : `\u2066${line}\u2069`))
    .join("\n");
}

/**
 * "1,408.5" as `code` writes it; a version such as "0.27.0" is left alone. For numbers on their
 * own: in a sentence, they can be a part of a name, of a path or of what a player wrote.
 */
export function localNumbers(code) {
  const formats = [0, 1, 2, 3].map((digits) => new Intl.NumberFormat(`${code}-u-nu-latn`, { minimumFractionDigits: digits, maximumFractionDigits: digits }));
  return (text) =>
    text.replace(/(?<![\d.,\p{L}])(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d{1,3}))?(?![.,]?\d|\p{L})/gu, (all, whole, decimals = "") =>
      whole.includes(",") || decimals ? formats[decimals.length].format(Number(all.replaceAll(",", ""))) : all,
    );
}

/** Follows the page under `root` and shows its texts through `translate`. */
function follow(root, translate, onRefresh) {
  const sources = new WeakMap(); // text node or element -> { English by name, shown by name }

  function show(node, name, read, write) {
    const seen = sources.get(node) ?? {};
    const now = read();
    if (!now) return;
    // Not what was written here last: the page has a new text.
    if (seen[name]?.shown !== now) seen[name] = { english: now };
    const shown = translate(seen[name].english);
    seen[name].shown = shown;
    sources.set(node, seen);
    if (shown !== now) write(shown);
  }

  const left = (element) => element?.closest('[translate="no"], textarea, script, style');

  function visit(node) {
    if (node.nodeType === Node.TEXT_NODE) {
      if (!left(node.parentElement)) show(node, "text", () => node.data, (text) => { node.data = text; });
    } else if (node.nodeType === Node.ELEMENT_NODE && !left(node.parentElement)) {
      if (node.getAttribute("translate") === "no") return;
      for (const name of ATTRIBUTES) show(node, name, () => node.getAttribute(name), (text) => node.setAttribute(name, text));
      for (const child of node.childNodes) visit(child);
    }
  }

  new MutationObserver((changes) => {
    for (const change of changes) {
      if (change.type === "childList") change.addedNodes.forEach(visit);
      else if (change.type === "attributes") {
        if (!left(change.target)) show(change.target, change.attributeName, () => change.target.getAttribute(change.attributeName), (text) => change.target.setAttribute(change.attributeName, text));
      } else visit(change.target);
    }
  }).observe(root, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRIBUTES });
  visit(root);
  onRefresh(() => visit(root));
}

/** Shows this window in the language chosen in Settings, or the one of Windows. */
export async function startLanguage(invoke) {
  window.__TAURI__.event.listen("language-changed", () => location.reload());
  let code = "en";
  try {
    code = (await invoke("get_language")) ?? closest(navigator.languages);
    if (code === "en") return;
    const { default: catalogue } = await import(`../languages/${code}.js`);

    const known = new Map(); // English text of the game -> translation, or null
    const asked = new Set();
    let timer = null;
    let refresh = () => {};
    async function ask() {
      timer = null;
      const texts = [...asked].slice(0, 2000);
      texts.forEach((text) => asked.delete(text));
      const said = await invoke("translate_game_texts", { language: code, texts }).catch(() => texts.map(() => null));
      texts.forEach((text, index) => known.set(text, said[index]));
      if (said.some((text) => text !== null)) refresh();
    }
    const rightToLeft = RIGHT_TO_LEFT.has(code);
    const translate = createTranslator(catalogue, (text) => {
      if (known.has(text) || text.length > 400) return known.get(text);
      asked.add(text);
      timer ??= setTimeout(ask, GATHER_MS);
      return undefined;
    }, { number: localNumbers(code), frame: rightToLeft ? isolated : undefined, colon: COLON[code] });
    document.documentElement.lang = code;
    if (rightToLeft) document.documentElement.dir = "rtl";
    follow(document.body, rightToLeft ? (text) => isolated(translate(text)) : translate, (again) => { refresh = again; });
  } catch (error) {
    console.error(`cannot show the language ${code}`, error); // English stays
  }
}
