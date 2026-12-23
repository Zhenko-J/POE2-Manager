// How an item looks on the ground: a sample of its label, and the fields that change it.
// A look is `{ font_size, text, border, background, sound, beam, icon }`; null: left to the game.

import { el } from "./dom.js";

const GAME_SOUNDS = 16;
const SIZES = ["Large", "Medium", "Small"];
/** Shown when the filter leaves a field to the game. */
const PLAIN = { size: 32, text: [200, 200, 200, 255], background: [0, 0, 0, 240] };
/** The game draws its labels larger than this page. */
const SCALE = 0.45;

const css = ([red, green, blue, opacity]) => `rgba(${red}, ${green}, ${blue}, ${opacity / 255})`;
const hex = (colour) => `#${colour.slice(0, 3).map((part) => part.toString(16).padStart(2, "0")).join("")}`;
const unhex = (text) => [1, 3, 5].map((at) => parseInt(text.slice(at, at + 2), 16));

export function option(value, label) {
  const node = el("option", "", label);
  node.value = value;
  return node;
}

/** The label of the item `name` with this look. */
export function sample(name, look, hidden = false) {
  const node = el("span", `loot-label${hidden ? " loot-hidden" : ""}`, name);
  node.style.fontSize = `${Math.max(9, (look.font_size ?? PLAIN.size) * SCALE)}px`;
  node.style.color = css(look.text ?? PLAIN.text);
  node.style.background = css(look.background ?? PLAIN.background);
  node.style.borderColor = look.border ? css(look.border) : "transparent";
  return node;
}

/** What a look adds to the label, in a few words. */
export function extras(look) {
  const node = el("span", "muted small loot-extras");
  const { sound, beam, icon } = look;
  if (sound?.game) node.append(el("span", "", `Sound ${sound.game.id}`));
  if (sound?.file) {
    const name = el("span", "", sound.file.name);
    name.translate = false;
    node.append(name);
  }
  if (beam) node.append(el("span", "", "Beam"));
  if (icon) node.append(el("span", "", "Map icon"));
  return node;
}

function range(min, max, value, label, onChange) {
  const node = el("input", "loot-range");
  node.type = "range";
  node.min = min;
  node.max = max;
  node.value = value;
  node.setAttribute("aria-label", label);
  node.addEventListener("input", () => onChange(Number(node.value)));
  return node;
}

function choice(values, value, label, onChange) {
  const node = el("select", "action");
  node.append(...values.map(([key, text]) => option(key, text)));
  node.value = value;
  node.setAttribute("aria-label", label);
  node.addEventListener("change", () => onChange(node.value));
  return node;
}

function tick(text, checked, onChange) {
  const box = el("input");
  box.type = "checkbox";
  box.checked = checked;
  box.addEventListener("change", () => onChange(box.checked));
  return el("label", "loot-tick", box, el("span", "", text));
}

/**
 * Fields for `look`. `lists` is `{ colours, shapes, sounds }`; `onChange(look)` gets the whole
 * new look each time.
 */
export function lookEditor(look, lists, onChange) {
  let current = structuredClone(look);
  const root = el("div", "loot-editor");
  const colours = lists.colours.map((name) => [name, name]);

  // `redraw`: the change adds or removes fields.
  function set(fields, redraw = false) {
    current = { ...current, ...fields };
    onChange(structuredClone(current));
    if (redraw) draw();
  }

  function row(label, ...nodes) {
    return el("div", "loot-field", el("span", "muted", label), el("div", "loot-values", ...nodes));
  }

  function colourRow(label, key, start) {
    const colour = current[key];
    const nodes = [tick("Own colour", Boolean(colour), (on) => set({ [key]: on ? start : null }, true))];
    if (colour) {
      const picker = el("input", "loot-colour");
      picker.type = "color";
      picker.value = hex(colour);
      picker.setAttribute("aria-label", label);
      picker.addEventListener("input", () => set({ [key]: [...unhex(picker.value), current[key][3]] }));
      const opacity = range(0, 255, colour[3], "Opacity", (value) => set({ [key]: [...current[key].slice(0, 3), value] }));
      nodes.push(picker, el("span", "muted small", "Opacity"), opacity);
    }
    return row(label, ...nodes);
  }

  function soundRow() {
    const { sound } = current;
    const known = lists.sounds.includes(sound?.file?.name) || !sound?.file ? lists.sounds : [sound.file.name, ...lists.sounds];
    const value = sound?.game ? `game:${sound.game.id}` : sound?.file ? `file:${sound.file.name}` : "";
    const volume = (sound?.game ?? sound?.file)?.volume ?? 200;
    const picker = choice(
      [["", "None"], ...Array.from({ length: GAME_SOUNDS }, (_, at) => [`game:${at + 1}`, `Sound ${at + 1}`]), ...known.map((name) => [`file:${name}`, name])],
      value,
      "Sound",
      (chosen) => {
        const [kind, ...rest] = chosen.split(":");
        const name = rest.join(":");
        const next = { game: () => ({ game: { id: Number(name), volume } }), file: () => ({ file: { name, volume } }) }[kind]?.() ?? null;
        set({ sound: next }, true);
      },
    );
    for (const one of picker.options) if (one.value.startsWith("file:")) one.translate = false;
    if (!sound) return row("Sound", picker);
    const louder = range(0, 300, volume, "Volume", (value) => {
      const [kind, fields] = Object.entries(current.sound)[0];
      set({ sound: { [kind]: { ...fields, volume: value } } });
    });
    return row("Sound", picker, el("span", "muted small", "Volume"), louder);
  }

  function beamRow() {
    const { beam } = current;
    const picker = choice([["", "None"], ...colours], beam?.colour ?? "", "Beam", (colour) => set({ beam: colour ? { colour, brief: beam?.brief ?? false } : null }, true));
    if (!beam) return row("Beam", picker);
    return row("Beam", picker, tick("Only while it falls", beam.brief, (brief) => set({ beam: { ...current.beam, brief } })));
  }

  function iconRow() {
    const { icon } = current;
    const shapes = lists.shapes.map((name) => [name, name === "UpsideDownHouse" ? "Upside-down house" : name]);
    const start = { size: 1, colour: "Yellow" };
    const picker = choice([["", "None"], ...shapes], icon?.shape ?? "", "Map icon", (shape) => set({ icon: shape ? { ...start, ...current.icon, shape } : null }, true));
    if (!icon) return row("Map icon", picker);
    const change = (fields) => set({ icon: { ...current.icon, ...fields } });
    return row(
      "Map icon",
      picker,
      choice(colours, icon.colour, "Colour of the icon", (colour) => change({ colour })),
      choice(SIZES.map((name, at) => [String(at), name]), String(icon.size), "Size of the icon", (size) => change({ size: Number(size) })),
    );
  }

  function draw() {
    root.replaceChildren(
      row("Size of the text", range(18, 45, current.font_size ?? PLAIN.size, "Size of the text", (font_size) => set({ font_size }))),
      colourRow("Text", "text", [255, 255, 255, 255]),
      colourRow("Frame", "border", [255, 255, 255, 255]),
      colourRow("Background", "background", [0, 0, 0, 240]),
      soundRow(),
      beamRow(),
      iconRow(),
    );
  }

  draw();
  return root;
}
