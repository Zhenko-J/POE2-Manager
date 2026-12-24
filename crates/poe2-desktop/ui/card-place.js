// Where the card of the item under the mouse goes. Boxes are [left, top, right, bottom].

const GAP = 6;
/** Width and height of most panels of the game, and the room they need above an item, as shares of the window's height. */
const USUAL = { width: 0.42, height: 0.48, room: 0.36 };

const meets = ([left, top, right, bottom], other) => left < other[2] && other[0] < right && top < other[3] && other[1] < bottom;

/**
 * Where the game opens its panel, when it was not read: above the item, or beside it, toward the middle of the window, when
 * there is no room there.
 */
function likelyPanels([left, top, right], view) {
  const [middle, half] = [(left + right) / 2, (USUAL.width * view.height) / 2];
  const above = [middle - half, 0, middle + half, top];
  if (top >= USUAL.room * view.height) return [above];
  const bottom = USUAL.height * view.height;
  const beside = middle < view.width / 2 ? [right, 0, right + 2 * half, bottom] : [left - 2 * half, 0, left, bottom];
  return [above, beside];
}

/** Left and top of a card of this size: under the item, else where it hides neither the item nor its panel. */
export function placeCard({ width, height }, item, panel, view) {
  const [left, top, right, bottom] = item;
  const middle = (left + right) / 2;
  const taken = panel ? [panel] : likelyPanels(item, view);
  const under = bottom + GAP;
  const [first, last] = [Math.min(...taken.map((box) => box[0])), Math.max(...taken.map((box) => box[2]))];
  const beside = [last + GAP, first - GAP - width];
  const places = [
    [middle - width / 2, under],
    // Against the item, away from its panel.
    [right - width, under],
    [left, under],
    [middle - width / 2, Math.max(under, ...taken.map((box) => box[3] + GAP))],
    // The other side of the window is the one with room.
    ...(middle < view.width / 2 ? beside : beside.toReversed()).map((x) => [x, top]),
    [right + GAP, under],
    [left - GAP - width, under],
  ];
  const inside = (value, size, most) => Math.max(0, Math.min(value, most - size));
  const boxes = places.map(([x, y]) => {
    const [x0, y0] = [inside(x, width, view.width), inside(y, height, view.height)];
    return [x0, y0, x0 + width, y0 + height];
  });
  const isFree = (box) => ![item, ...taken].some((other) => meets(box, other));
  return (boxes.find(isFree) ?? boxes[0]).slice(0, 2);
}
