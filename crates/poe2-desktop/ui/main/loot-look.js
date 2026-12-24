// How an item looks on the ground: a sample of its label, and the fields that change it.
// A look is `{ font_size, text, border, background, sound, beam, icon }`; null: left to the game.

import { el, swap } from "./dom.js";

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

/** `swap` that also gives the keyboard back to the control with the same `data-key`. */
export function redraw(parent, ...nodes) {
  const key = parent.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  swap(parent, ...nodes);
  if (!key || parent.contains(document.activeElement)) return;
  [...parent.querySelectorAll("[data-key]")].find((node) => node.dataset.key === key)?.focus({ preventScroll: true });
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

// --- What a look adds to the label, in pictures of ours ---

/** The colours the game names, close to what it shows. */
const COLOURS = {
  Red: "#e8453c",
  Green: "#5fd35f",
  Blue: "#5a86f0",
  Brown: "#a9713f",
  White: "#f2f2f2",
  Yellow: "#f3dc4b",
  Cyan: "#5fe3e6",
  Grey: "#a0a0a0",
  Orange: "#f39a35",
  Pink: "#f07ac0",
  Purple: "#a96be8",
};
/** The shapes of the icons on the map, on a 24 x 24 grid. */
const SHAPES = {
  Circle: "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16",
  Diamond: "M12 3l7 9-7 9-7-9z",
  Hexagon: "M12 3l8 4.5v9L12 21l-8-4.5v-9z",
  Square: "M5 5h14v14H5z",
  Star: "M12 3l2.7 6 6.3.6-4.8 4.3 1.4 6.4L12 17l-5.6 3.3 1.4-6.4L3 9.6l6.3-.6z",
  Triangle: "M12 4l9 16H3z",
  Cross: "M9 3h6v6h6v6h-6v6H9v-6H3V9h6z",
  Moon: "M15 3a9 9 0 1 0 5 13A8 8 0 0 1 15 3",
  Raindrop: "M12 3c4 5 6 7.5 6 11a6 6 0 0 1-12 0c0-3.5 2-6 6-11",
  Kite: "M12 3l6 6-6 12L6 9z",
  Pentagon: "M12 3l9 6.8L17.5 20h-11L3 9.8z",
  UpsideDownHouse: "M4 4h16v8l-8 8-8-8z",
};
const SOUND = "M4 9.5h3.5L12 5.5v13l-4.5-4H4zM15.5 9a4.5 4.5 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11";
const SVG = "http://www.w3.org/2000/svg";

function drawing(path, colour) {
  const node = document.createElementNS(SVG, "svg");
  node.setAttribute("class", colour ? "loot-shape" : "icon");
  node.setAttribute("viewBox", "0 0 24 24");
  node.setAttribute("aria-hidden", "true");
  if (colour) node.style.fill = colour;
  const line = document.createElementNS(SVG, "path");
  line.setAttribute("d", path);
  node.append(line);
  return node;
}

function extra(label, ...shown) {
  const node = el("span", "loot-extra", ...shown, el("span", "sr-only", label));
  node.title = label;
  return node;
}

/** The icon on the map, the beam and the sound of a look. */
export function extras(look) {
  const node = el("span", "loot-extras");
  const { sound, beam, icon } = look;
  if (icon) node.append(extra("Map icon", drawing(SHAPES[icon.shape] ?? SHAPES.Circle, COLOURS[icon.colour] ?? COLOURS.White)));
  if (beam) {
    const light = el("span", "loot-beam");
    light.style.color = COLOURS[beam.colour] ?? COLOURS.White;
    node.append(extra("Beam", light));
  }
  if (sound?.game) node.append(extra(`Sound ${sound.game.id}`, drawing(SOUND), el("span", "small", String(sound.game.id))));
  if (sound?.file) {
    const one = extra(sound.file.name, drawing(SOUND));
    one.translate = false;
    node.append(one);
  }
  return node;
}

// --- The fields ---

function keyed(node, key) {
  node.dataset.key = key;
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
  const node = keyed(el("select", "action"), label);
  node.append(...values.map(([key, text]) => option(key, text)));
  node.value = value;
  node.setAttribute("aria-label", label);
  node.addEventListener("change", () => onChange(node.value));
  return node;
}

function tick(text, key, checked, onChange) {
  const box = keyed(el("input"), key);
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

  // `again`: the change adds or removes fields.
  function set(fields, again = false) {
    current = { ...current, ...fields };
    onChange(structuredClone(current));
    if (again) draw();
  }

  function row(label, ...nodes) {
    return el("div", "loot-field", el("span", "muted", label), el("div", "loot-values", ...nodes));
  }

  function colourRow(label, key, start) {
    const colour = current[key];
    const nodes = [tick("Own colour", key, Boolean(colour), (on) => set({ [key]: on ? start : null }, true))];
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
    return row("Beam", picker, tick("Only while it falls", "brief", beam.brief, (brief) => set({ beam: { ...current.beam, brief } })));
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
    redraw(
      root,
      el(
        "div",
        "",
        row("Size of the text", range(18, 45, current.font_size ?? PLAIN.size, "Size of the text", (font_size) => set({ font_size }))),
        colourRow("Text", "text", [255, 255, 255, 255]),
        colourRow("Frame", "border", [255, 255, 255, 255]),
        colourRow("Background", "background", [0, 0, 0, 240]),
      ),
      el("div", "", soundRow(), beamRow(), iconRow()),
    );
  }

  draw();
  return root;
}
