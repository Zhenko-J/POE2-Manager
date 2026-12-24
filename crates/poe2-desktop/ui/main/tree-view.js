// Passive tree drawing on a canvas, with the game's own pictures read from the player's PoB2
// folder (pictures.js); plain dots and lines until they arrive, or when PoB2 has none. Zoom
// with the mouse wheel, pan by dragging; + - and the arrows do the same. Hovering a node shows a
// card with its PoB2 stat lines; a click pins the card, a click beside it releases it.

import { el } from "./dom.js";
import { treePictures } from "./pictures.js";

// Half width of a node without pictures, in tree coordinates (the tree is ~48,000 wide).
const RADIUS = { normal: 40, notable: 60, keystone: 90, jewel_socket: 60, class_start: 60, ascendancy_start: 45, mastery: 45 };
const DEFAULT_RADIUS = 40;

export const KIND_LABELS = {
  normal: "Small passive",
  notable: "Notable",
  keystone: "Keystone",
  jewel_socket: "Jewel socket",
  class_start: "Class start",
  ascendancy_start: "Ascendancy start",
  mastery: "Mastery",
};
const STATE_LABELS = { allocate: "Add", refund: "Remove", none: "not taken" };
const CARD_OFFSET = 14; // px between the cursor and the card
const CLICK_SLOP = 4; // px a pointer may move and still count as a click
const HIT_SLOP = 6; // px around a node that still count as the node
const FOCUS_VIEW_WIDTH = 5000; // view width when a list entry centres a node

const STATES = ["none", "shared", "refund", "allocate"]; // draw order: bright on top
const ZOOM_STEP = 0.85;
const PAN_STEP = 0.1; // of the view, for one press of an arrow
const DASH = 1.8; // of the width of a line, for what is to remove: not told by its colour alone
const MIN_VIEW_WIDTH = 600;
const MAX_VIEW_WIDTH = 60000;
const FIT_MARGIN = 0.08;
// Smallest span the first view fits, so one changed node does not zoom in to nothing.
const MIN_FIT_SPAN = 4000;

// Links: colour, and width in tree coordinates with a minimum in pixels.
const LINKS = {
  none: { colour: "#4b4132", width: 9, least: 0.6 },
  shared: { colour: "#e3b75c", width: 16, least: 1.6 },
  refund: { colour: "#e5534b", width: 16, least: 1.8 },
  allocate: { colour: "#2cff9a", width: 16, least: 1.8 },
};
const DOTS = { none: "#6b5f4b", shared: "#f0cf83", refund: "#e5534b", allocate: "#2cff9a" };
const FAINT = 0.15; // opacity PoB2 gives the patterns nobody has lit
const DIMMED = 0.6; // icons not allocated

function stateOfEdge(a, b) {
  if (a === b) return a;
  const ok = (allowed) => allowed.includes(a) && allowed.includes(b);
  if (ok(["shared", "allocate"])) return "allocate";
  if (ok(["shared", "refund"])) return "refund";
  return "none";
}

function bounds(nodes) {
  let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const node of nodes) {
    minX = Math.min(minX, node.x);
    maxX = Math.max(maxX, node.x);
    minY = Math.min(minY, node.y);
    maxY = Math.max(maxY, node.y);
  }
  return { minX, minY, maxX, maxY };
}

/** Adds the link from `from` to `to` to `path`: the short way round `centre`, or straight. */
function addLink(path, from, to, centre) {
  path.moveTo(from.x, from.y);
  if (!centre) {
    path.lineTo(to.x, to.y);
    return;
  }
  const [x, y] = centre;
  const start = Math.atan2(from.y - y, from.x - x);
  const end = Math.atan2(to.y - y, to.x - x);
  const turn = (end - start + 4 * Math.PI) % (2 * Math.PI);
  path.arc(x, y, Math.hypot(from.x - x, from.y - y), start, end, turn > Math.PI);
}

/**
 * Builds the tree drawing for a `TreeComparison`. `shared`: what the nodes of `tree.shared` are called.
 * Returns `{ node, resetView, focusNode(id), release, pictures }`: `node` is a container with the
 * canvas, sized by CSS; `release` closes the pinned card; `pictures`: promise of name -> ImageBitmap.
 */
export function buildTreeView(tree, { shared }) {
  const byId = new Map(tree.nodes.map((node) => [node.id, node]));
  const stateById = new Map();
  for (const id of tree.shared) stateById.set(id, "shared");
  for (const id of tree.to_allocate) stateById.set(id, "allocate");
  for (const id of tree.to_refund) stateById.set(id, "refund");
  const stateOf = (id) => stateById.get(id) ?? "none";
  const radiusOf = (node) => node.art.frame_size || RADIUS[node.kind] || DEFAULT_RADIUS;
  const ordered = STATES.flatMap((state) => tree.nodes.filter((node) => stateOf(node.id) === state));

  // One path per state: thousands of links are drawn in four strokes.
  const links = Object.fromEntries(STATES.map((state) => [state, new Path2D()]));
  for (const { from, to, centre } of tree.edges) {
    const [a, b] = [byId.get(from), byId.get(to)];
    if (a && b) addLink(links[stateOfEdge(stateOf(from), stateOf(to))], a, b, centre);
  }

  const canvas = el("canvas", "tree-canvas");
  canvas.setAttribute("role", "application");
  canvas.setAttribute("aria-label", "Passive tree");
  canvas.tabIndex = 0;
  const context = canvas.getContext("2d");
  const container = el("div", "tree-wrap", null, canvas);
  // The hover card, in the container so it is positioned against the drawing.
  const infoCard = el("div", "tree-card");
  infoCard.hidden = true;
  container.append(infoCard);

  let pictures = new Map(); // name -> ImageBitmap
  // The view: left, top and width in tree coordinates; the height follows the element.
  const view = { x: 0, y: 0, w: 1000 };
  let shownId = null; // node the card describes
  let pinnedId = null; // node whose card stays until released
  let ringedId = null; // node a list entry points at
  let planned = false;

  const size = () => ({ width: canvas.clientWidth || 1, height: canvas.clientHeight || 1 });

  /** Draws at the next frame, once however many times it is asked. */
  function plan() {
    if (planned) return;
    planned = true;
    requestAnimationFrame(() => {
      planned = false;
      draw();
    });
  }

  function draw() {
    const { width, height } = size();
    const sharp = window.devicePixelRatio || 1;
    const [wide, high] = [Math.round(width * sharp), Math.round(height * sharp)];
    if (canvas.width !== wide || canvas.height !== high) {
      canvas.width = wide;
      canvas.height = high;
    }
    const scale = wide / view.w; // device pixels per tree unit
    const [right, bottom] = [view.x + view.w, view.y + high / scale];
    const seen = (x, y, halfWidth, halfHeight = halfWidth) => x + halfWidth > view.x && x - halfWidth < right && y + halfHeight > view.y && y - halfHeight < bottom;
    /** Draws a picture centred on (x, y); false when there is none. */
    const put = (name, x, y, halfWidth, halfHeight = halfWidth) => {
      const bitmap = name && pictures.get(name);
      if (!bitmap) return false;
      context.drawImage(bitmap, x - halfWidth, y - halfHeight, halfWidth * 2, halfHeight * 2);
      return true;
    };
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, wide, high);
    context.setTransform(scale, 0, 0, scale, -view.x * scale, -view.y * scale);
    context.imageSmoothingQuality = "medium";

    for (const { picture, x, y, width: w, height: h, angle, faint } of tree.backdrops) {
      const reach = angle ? Math.hypot(w, h) : Math.max(w, h);
      if (!seen(x, y, reach)) continue;
      context.globalAlpha = faint ? FAINT : 1;
      if (angle) {
        context.save();
        context.translate(x, y);
        context.rotate(angle);
        put(picture, 0, 0, w, h);
        context.restore();
      } else {
        put(picture, x, y, w, h);
      }
    }
    const visible = ordered.filter((node) => seen(node.x, node.y, Math.max(node.art.glow_size, radiusOf(node))));
    for (const node of visible) {
      if (!node.art.glow) continue;
      context.globalAlpha = stateOf(node.id) === "none" ? FAINT : 1;
      put(node.art.glow, node.x, node.y, node.art.glow_size);
    }
    context.globalAlpha = 1;

    context.lineCap = "round";
    for (const state of STATES) {
      const { colour, width: w, least } = LINKS[state];
      const line = Math.max(w, (least * sharp) / scale);
      context.setLineDash(state === "refund" ? [line * DASH, line * DASH * 1.4] : []);
      if (state !== "none") {
        // A soft halo under the lit links, as in the game.
        context.globalAlpha = 0.25;
        context.lineWidth = line * 2.6;
        context.strokeStyle = colour;
        context.stroke(links[state]);
        context.globalAlpha = 1;
      }
      context.lineWidth = line;
      context.strokeStyle = colour;
      context.stroke(links[state]);
    }
    context.setLineDash([]);

    for (const node of visible) {
      const state = stateOf(node.id);
      const lit = state !== "none";
      const { art, x, y } = node;
      const radius = radiusOf(node);
      if (node.kind === "class_start") continue; // the middle of the tree shows it
      if (radius * scale < 2.5 * sharp || !pictures.size) {
        // Too small for a picture: a dot that stays visible when it matters.
        circle(x, y, Math.max(radius * 0.8, ((lit ? 2.6 : 1) * sharp) / scale));
        context.fillStyle = DOTS[state];
        context.fill();
        continue;
      }
      context.globalAlpha = lit ? 1 : DIMMED;
      put(art.icon, x, y, art.icon_size);
      context.globalAlpha = 1;
      if (!put(lit ? art.frame_on : art.frame_off, x, y, radius) && !art.icon) {
        circle(x, y, radius * 0.8);
        context.fillStyle = DOTS[state];
        context.fill();
      }
      if (state === "allocate" || state === "refund") {
        const line = Math.max(10, (2 * sharp) / scale);
        if (state === "refund") context.setLineDash([line * DASH, line * DASH * 0.8]);
        ring(x, y, radius * 1.12, DOTS[state], line);
        context.setLineDash([]);
      }
    }
    const ringed = byId.get(ringedId);
    if (ringed) ring(ringed.x, ringed.y, radiusOf(ringed) * 1.35, "#ffffff", Math.max(8, (2 * sharp) / scale));
  }

  function circle(x, y, radius) {
    context.beginPath();
    context.arc(x, y, radius, 0, 2 * Math.PI);
  }

  function ring(x, y, radius, colour, width) {
    circle(x, y, radius);
    context.lineWidth = width;
    context.strokeStyle = colour;
    context.stroke();
  }

  /** The node under a viewport point, the closest one if several are. */
  function nodeAt(clientX, clientY) {
    const rect = canvas.getBoundingClientRect();
    const unit = view.w / (rect.width || 1);
    const x = view.x + (clientX - rect.left) * unit;
    const y = view.y + (clientY - rect.top) * unit;
    let best;
    let least = Infinity;
    for (const node of tree.nodes) {
      const distance = Math.hypot(node.x - x, node.y - y);
      if (distance < least && distance < Math.max(radiusOf(node), HIT_SLOP * unit)) {
        best = node;
        least = distance;
      }
    }
    return best;
  }

  function fillCard(node) {
    const kind = node.ascendancy ? `${KIND_LABELS[node.kind] ?? node.kind} · Ascendancy ${node.ascendancy}` : (KIND_LABELS[node.kind] ?? node.kind);
    const state = stateOf(node.id);
    infoCard.className = pinnedId === node.id ? "tree-card pinned" : "tree-card";
    infoCard.replaceChildren(
      el("div", "tree-card-name", node.name),
      el("div", "muted", kind),
      el("ul", "tree-card-stats", null, ...node.stats.map((line) => el("li", "tree-card-stat", line))),
      el("div", `tree-card-state state-${state}`, STATE_LABELS[state] ?? shared),
    );
  }

  /** Shows the card for `node` near the viewport point (x, y), kept inside the drawing. */
  function showCard(node, x, y) {
    fillCard(node);
    shownId = node.id;
    infoCard.hidden = false;
    const rect = container.getBoundingClientRect();
    let left = x - rect.left + CARD_OFFSET;
    let top = y - rect.top + CARD_OFFSET;
    if (left + infoCard.offsetWidth > rect.width) left = x - rect.left - infoCard.offsetWidth - CARD_OFFSET;
    if (top + infoCard.offsetHeight > rect.height) top = rect.height - infoCard.offsetHeight;
    infoCard.style.left = `${Math.max(0, left)}px`;
    infoCard.style.top = `${Math.max(0, top)}px`;
  }

  function hideCard() {
    infoCard.hidden = true;
    shownId = null;
  }

  function release() {
    pinnedId = null;
    ringedId = null;
    hideCard();
    plan();
  }

  function resetView() {
    // Fit what changed; when nothing did, what is allocated; when nothing is, everything.
    const changed = tree.nodes.filter((node) => ["allocate", "refund"].includes(stateOf(node.id)));
    const allocated = tree.nodes.filter((node) => stateOf(node.id) !== "none");
    const box = bounds(changed.length ? changed : allocated.length ? allocated : tree.nodes);
    const { width, height } = size();
    const spanX = Math.max(box.maxX - box.minX, MIN_FIT_SPAN);
    const spanY = Math.max(box.maxY - box.minY, MIN_FIT_SPAN);
    view.w = Math.max(spanX, (spanY * width) / height) * (1 + FIT_MARGIN * 2);
    view.x = (box.minX + box.maxX) / 2 - view.w / 2;
    view.y = (box.minY + box.maxY) / 2 - (view.w * height) / width / 2;
    plan();
  }

  /** Zooms in or out around a point of the element, given as fractions of its sides. */
  function zoom(closer, fx = 0.5, fy = 0.5) {
    const { width, height } = size();
    const factor = closer ? ZOOM_STEP : 1 / ZOOM_STEP;
    const nextW = Math.min(MAX_VIEW_WIDTH, Math.max(MIN_VIEW_WIDTH, view.w * factor));
    view.x += (view.w - nextW) * fx;
    view.y += (view.w - nextW) * (height / width) * fy;
    view.w = nextW;
    plan();
  }

  canvas.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      const rect = canvas.getBoundingClientRect();
      zoom(event.deltaY < 0, (event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height);
    },
    { passive: false },
  );

  const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  canvas.addEventListener("keydown", (event) => {
    const { key } = event;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (ARROWS[key]) {
      view.x += ARROWS[key][0] * view.w * PAN_STEP;
      view.y += ARROWS[key][1] * view.w * PAN_STEP;
      plan();
    } else if (["+", "=", "-"].includes(key)) zoom(key !== "-");
    else return;
    event.preventDefault();
  });

  let drag = null;
  canvas.addEventListener("pointerdown", (event) => {
    drag = { x: event.clientX, y: event.clientY, startX: event.clientX, startY: event.clientY, node: nodeAt(event.clientX, event.clientY) };
    canvas.setPointerCapture(event.pointerId);
    canvas.classList.add("dragging");
  });
  canvas.addEventListener("pointermove", (event) => {
    if (!drag) {
      // Hovering: a pinned card stays; otherwise the card follows the node under the cursor.
      if (pinnedId !== null) return;
      const node = nodeAt(event.clientX, event.clientY);
      if (node) showCard(node, event.clientX, event.clientY);
      else if (shownId !== null) hideCard();
      return;
    }
    const unit = view.w / size().width;
    view.x -= (event.clientX - drag.x) * unit;
    view.y -= (event.clientY - drag.y) * unit;
    drag = { ...drag, x: event.clientX, y: event.clientY };
    if (pinnedId === null && shownId !== null) hideCard();
    plan();
  });
  canvas.addEventListener("pointerleave", () => {
    if (pinnedId === null && !drag) hideCard();
  });
  const endDrag = (event) => {
    const click = event.type === "pointerup" && drag && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < CLICK_SLOP;
    if (click) {
      if (drag.node) {
        pinnedId = drag.node.id;
        showCard(drag.node, event.clientX, event.clientY);
      } else {
        release();
      }
    }
    drag = null;
    canvas.classList.remove("dragging");
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);

  /** Centres the view on a node, rings it and pins its card. */
  function focusNode(id) {
    const node = byId.get(id);
    if (!node) return;
    const { width, height } = size();
    view.w = Math.min(view.w, FOCUS_VIEW_WIDTH);
    view.x = node.x - view.w / 2;
    view.y = node.y - (view.w * height) / width / 2;
    ringedId = id;
    pinnedId = id;
    plan();
    const rect = container.getBoundingClientRect();
    showCard(node, rect.left + rect.width / 2, rect.top + rect.height / 2);
  }

  // The element has no size until it is in the page: fit once it is, and when it resizes.
  let fitted = false;
  new ResizeObserver(() => {
    if (!canvas.clientWidth) return;
    if (fitted) plan();
    else resetView();
    fitted = true;
  }).observe(canvas);

  const coming = treePictures(tree)
    .then((found) => {
      pictures = found;
      plan();
      return found;
    })
    .catch((error) => {
      console.error("no tree pictures", error);
      return pictures;
    });

  return { node: container, resetView, focusNode, release, pictures: coming };
}
