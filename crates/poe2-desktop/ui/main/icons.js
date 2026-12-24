// The icons of the app, drawn by us on a 24 x 24 grid (no picture of the game: ADR-0007). A stroke
// takes the colour of the text around it. They never stand alone: a label or a tooltip says the same.

const PATHS = {
  home: "M4 11 12 4l8 7M6 9.5V20h12V9.5M10 20v-6h4v6",
  compare: "M12 3v18M12 6 5 8m7-2 7 2M2.5 14 5 8l2.5 6a2.6 2.6 0 0 1-5 0M16.5 14 19 8l2.5 6a2.6 2.6 0 0 1-5 0M8 21h8",
  upgrade: "M12 20V5M5.5 11.5 12 5l6.5 6.5M6 20h12",
  prices: "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M14.8 9.2c-.6-1-1.6-1.5-2.8-1.5-1.6 0-2.8.8-2.8 2.1 0 3 5.7 1.4 5.7 4.4 0 1.3-1.3 2.1-2.9 2.1-1.3 0-2.4-.5-3-1.6M12 6v1.7M12 16.3V18",
  stash: "M4 11c0-3.5 1.5-5.5 4-5.5h8c2.5 0 4 2 4 5.5V19H4zM4 11.5h6M14 11.5h6M10 9.5h4v4h-4z",
  more: "M5 5h5v5H5zM14 5h5v5h-5zM5 14h5v5H5zM14 14h5v5h-5z",
  settings: "M4 7.5h8M17 7.5h3M14.5 5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M4 16.5h3M12 16.5h8M9.5 14a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5",
  campaign: "M5 21V4M5 5c4-2.5 7 2.5 13 0v9c-6 2.5-9-2.5-13 0",
  loot: "M4 5h16l-6 7.5V19l-4 2v-8.5z",
  army: "M4 4l9.5 9.5M4 4v3l8 8M4 4h3l8 8M20 4l-9.5 9.5M20 4v3l-8 8M20 4h-3l-8 8M6 14l4 4M18 14l-4 4M8 16l-4 4M16 16l4 4",
  ask: "M4 5h16v11H11l-4.5 4V16H4zM8 9.5h8M8 12.5h5",
  damage: "M19.5 4.5 9 15M19.5 4.5v3.5L10.5 17M19.5 4.5H16L7 13.5M5.5 12.5l6 6M8.5 15.5 4 20",
  survival: "M12 3.5 19 6v5.5c0 4.3-2.9 7.4-7 9-4.1-1.6-7-4.7-7-9V6z",
  fire: "M12 3.5c1 3.5 5 5.5 5 10a5 5 0 0 1-10 0c0-2 1-3.2 2-4.3.4 1.5 1 2.2 1.8 2.6C10.3 9 10.6 6 12 3.5",
  cold: "M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9M9.5 4.5 12 7l2.5-2.5M9.5 19.5 12 17l2.5 2.5",
  lightning: "M13.5 3 6 13.5h5L10 21l8-11h-5.2z",
  chaos: "M12 4a7 7 0 0 0-7 7c0 2.6 1.2 4 2.8 5v3.5h8.4V16c1.6-1 2.8-2.4 2.8-5a7 7 0 0 0-7-7M9 10.5v1.6M15 10.5v1.6M10.5 19.5V17M13.5 19.5V17",
  life: "M12 20C5.5 15 4 12 4 9.2A4.2 4.2 0 0 1 12 7a4.2 4.2 0 0 1 8 2.2C20 12 18.5 15 12 20",
  spirit: "M12 3c3.5 4 5.5 6.8 5.5 10a5.5 5.5 0 0 1-11 0C6.5 9.8 8.5 7 12 3M12 11.5c1.2 1.5 1.9 2.4 1.9 3.5",
  check: "M5 12.5 10 17.5 19.5 7",
  warning: "M12 4 21 19.5H3zM12 10v4.5M12 17v.2",
  close: "M6 6l12 12M18 6 6 18",
  edit: "M4 20l1-4.5L16 4.5 19.5 8 8.5 19zM13.5 7 17 10.5",
  add: "M12 5v14M5 12h14",
  search: "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M15.5 15.5 20.5 20.5",
  open: "M13 5h6v6M19 5l-8.5 8.5M10 6H5v13h13v-5",
  refresh: "M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15",
  trash: "M5 7h14M9 7V4.5h6V7M7 7l1 13h8l1-13M10.5 10.5v6M13.5 10.5v6",
  undo: "M8.5 5 4 9.5 8.5 14M4 9.5h10a5 5 0 0 1 0 10H9",
  craft: "M4 8.5h9.5c0-2 2-3.5 6.5-3.5v3c-2 .5-4 2-4 4.5H9.5L8 12H6C4.5 12 4 10.5 4 8.5M10 12.5V16M15 12.5V16M7 19.5h11M10 16h5l1.5 3.5h-8z",
  next: "M9 5l7 7-7 7",
  key: "M4 7h16v10H4zM7.5 10.2v.1M11 10.2v.1M14.5 10.2v.1M8 14h8",
  character: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8M4.5 20.5c.8-4 3.7-6 7.5-6s6.7 2 7.5 6",
  target: "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 11.9v.2",
  tree: "M12 21v-6M12 15l-5-4M12 15l5-4M12 15V8M7 11V7M17 11V7M12 3.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4M7 3.5a1.7 1.7 0 1 0 0 3.5 1.7 1.7 0 0 0 0-3.5M17 3.5a1.7 1.7 0 1 0 0 3.5 1.7 1.7 0 0 0 0-3.5",
  gear: "M8 4 4 6.5 5.5 11 7.5 10.3V20h9v-9.7l2 .7L20 6.5 16 4c-.8 1.3-2.3 2-4 2s-3.2-.7-4-2",
  skill: "M12 3l7.5 6.5L12 21 4.5 9.5zM4.5 9.5h15M9 9.5 12 21l3-11.5L12 3z",
  bag: "M5 9h14l-1 11.5H6zM9 9V7a3 3 0 0 1 6 0v2",
};

const SVG = "http://www.w3.org/2000/svg";

/** The icon `name`, for the eyes only: what is around it says the same thing. */
export function icon(name, className = "") {
  const node = document.createElementNS(SVG, "svg");
  node.setAttribute("class", `icon icon-${name} ${className}`.trim());
  node.setAttribute("viewBox", "0 0 24 24");
  node.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", PATHS[name] ?? PATHS.more);
  node.append(path);
  return node;
}
