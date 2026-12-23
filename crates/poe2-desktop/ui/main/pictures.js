// Pictures of the items and of the passive tree. They belong to Grinding Gear Games: the app
// reads the tree's in the player's PoB2 folder and downloads the items' once (pictures.rs).
// Everything is drawn on canvases, so the page needs no image permission. A picture that is
// missing leaves its place empty: the text always says the same thing.

import { el } from "./dom.js";

let call = null; // runs a Tauri command

/** Gives the module the way to call the app. */
export function connectPictures(invoke) {
  call = invoke;
}

const items = new Map(); // names joined -> promise of an ImageBitmap or null

/** Draws a picture of `ask` when it comes; `key`: the same picture is asked once. */
function bitmap(key, ask) {
  if (!items.has(key)) {
    const found = ask()
      .then((bytes) => (bytes.byteLength ? createImageBitmap(new Blob([bytes], { type: "image/webp" })) : null))
      .catch((error) => {
        console.error("no picture for", key, error);
        items.delete(key); // perhaps offline: tried again at the next drawing
        return null;
      });
    items.set(key, found);
  }
  return items.get(key);
}

const itemBitmap = (names) => bitmap(names.join("|"), () => call("get_item_picture", { names }));

/** Forgets the pictures, after the setting changed. */
export function forgetItemPictures() {
  items.clear();
}

/** The picture of the first of `names` that has one, in an element of class `className`. */
export function picture(names, className) {
  const known = names.filter(Boolean);
  return drawn(className, known.length ? itemBitmap(known) : Promise.resolve(null));
}

/** The portrait of a troop of the army. */
export function troopPicture(troop) {
  return drawn("troop-picture", bitmap(`troop ${troop}`, () => call("get_troop_picture", { troop })));
}

function drawn(className, coming) {
  const canvas = el("canvas", `picture ${className}`);
  canvas.width = canvas.height = 1;
  canvas.setAttribute("aria-hidden", "true");
  coming.then((bitmap) => {
    if (!bitmap) return;
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    canvas.getContext("2d").drawImage(bitmap, 0, 0);
    canvas.classList.add("ready");
  });
  return canvas;
}

/** Names a worn item's picture may be listed under. */
export function itemNames(item) {
  // PoB2 writes a unique as "Name, Base".
  return item.rarity === "unique" ? [item.name.split(",")[0].trim(), item.base_name] : [item.base_name];
}

/** The small picture of a worn item, for lists. */
export function thumb(item) {
  return picture(item ? itemNames(item) : [], "thumb");
}

// ---------------------------------------------------------------------------- tree

const treeArt = new Map(); // `version name` -> ImageBitmap, or null when PoB2 has none
const HEADER = 8; // bytes per picture before the pixels: width and height

async function readTreePictures(version, wanted, maxSize) {
  const pictures = wanted.map(({ file, layer, width, height }) => ({ file, layer, width, height }));
  const bytes = await call("get_tree_pictures", { version, pictures, maxSize });
  const sizes = new DataView(bytes);
  let at = wanted.length * HEADER;
  await Promise.all(
    wanted.map(async ({ name }, index) => {
      const width = sizes.getUint32(index * HEADER, true);
      const height = sizes.getUint32(index * HEADER + 4, true);
      const length = width * height * 4;
      const pixels = length ? new ImageData(new Uint8ClampedArray(bytes, at, length), width, height) : null;
      at += length;
      treeArt.set(`${version} ${name}`, pixels ? await createImageBitmap(pixels) : null);
    }),
  );
}

/** Loads what `tree` draws and returns name -> ImageBitmap, without those PoB2 lacks. */
export async function treePictures(tree) {
  const behind = new Set(tree.backdrops.filter((b) => !b.faint).map((b) => b.picture));
  const patterns = new Set([...tree.backdrops.filter((b) => b.faint).map((b) => b.picture), ...tree.nodes.map((node) => node.art.glow)]);
  const sizeOf = ({ name }) => (behind.has(name) ? 1500 : patterns.has(name) ? 256 : 128);
  const groups = new Map();
  for (const entry of tree.pictures) {
    if (treeArt.has(`${entry.version} ${entry.name}`)) continue;
    const key = `${entry.version} ${sizeOf(entry)}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(entry);
  }
  await Promise.all([...groups.values()].map((wanted) => readTreePictures(wanted[0].version, wanted, sizeOf(wanted[0]))));
  const found = new Map();
  for (const { version, name } of tree.pictures) {
    const bitmap = treeArt.get(`${version} ${name}`);
    if (bitmap) found.set(name, bitmap);
  }
  return found;
}
