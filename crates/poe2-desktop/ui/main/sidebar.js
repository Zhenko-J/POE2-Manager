// Left sidebar, always visible (PoB2's build sidebar): the player's character or the build they follow, the
// character, the stat list grouped as PoB2 groups it (offence, attributes, pools,
// effective hit pool, resistances) and compact notices. Only stats the sheet carries.

import { button, el } from "./dom.js";
import { dateTime, percent, whole } from "./format.js";

/** A build in one line: `Deadeye · Level 96 · Lightning Arrow`. */
export function buildName({ character }) {
  return [character.ascendancy ?? character.class_name, `Level ${character.level}`, character.main_skill].filter(Boolean).join(" · ");
}

// One stat row: label, value, and the CSS class naming the PoB2 colour of the label.
function statRow(label, value, labelClass, valueClass = "") {
  return el("div", "stat", null, el("span", `stat-label ${labelClass}`, label), el("span", `stat-value ${valueClass}`.trim(), value));
}

function group(title, ...rows) {
  return el("section", "stat-group", null, el("h3", "stat-group-title", title), ...rows);
}

function offenceGroup({ combined_dps: dps }) {
  const row = statRow("Combined DPS", whole(dps), "c-offence");
  row.title = "Main skill, computed by PoB2 (minions included)";
  return group("Offence", row);
}

function attributesGroup({ attributes: a }) {
  return group(
    "Attributes",
    statRow("Strength", whole(a.strength), "c-str"),
    statRow("Dexterity", whole(a.dexterity), "c-dex"),
    statRow("Intelligence", whole(a.intelligence), "c-int"),
  );
}

function defencesGroup({ defences: d }) {
  const rows = [
    statRow("Total Life", whole(d.life), "c-life"),
    statRow("Total Mana", whole(d.mana), "c-mana"),
    statRow("Energy Shield", whole(d.energy_shield), "c-es"),
    statRow("Total Spirit", whole(d.spirit), "c-spirit"),
  ];
  // PoB2 lists the unreserved amount only once something is reserved.
  if (d.spirit_unreserved < d.spirit) {
    rows.push(statRow("Unreserved Spirit", whole(d.spirit_unreserved), "c-spirit", d.spirit_unreserved < 0 ? "negative" : ""));
  }
  rows.push(statRow("Effective Hit Pool", whole(d.total_ehp), "c-defence"));
  return group("Defences", ...rows);
}

function resistancesGroup({ resistances: r }) {
  const row = (label, value, cls) => statRow(label, percent(value), cls, value < 0 ? "negative" : "");
  return group(
    "Resistances",
    row("Fire Resistance", r.fire, "c-fire"),
    row("Cold Resistance", r.cold, "c-cold"),
    row("Lightning Resistance", r.lightning, "c-lightning"),
    row("Chaos Resistance", r.chaos, "c-chaos"),
  );
}

/** A class name as a CSS class suffix (`Dark Witch` -> `dark-witch`). */
function slug(name) {
  return name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
}

function characterBlock(sheet, ctx) {
  const { character, build_file: file } = sheet;
  const klass = character.class_name;
  const lines = [
    el("div", `character-class cls-${slug(klass)}`, character.ascendancy ?? klass),
    el("div", "muted", `Level ${character.level} ${character.ascendancy ? klass : ""}`.trim()),
    el("div", "character-skill", character.main_skill ? `Main skill: ${character.main_skill}` : "No main skill"),
  ];
  if (file) {
    const name = el("span", "", file.name);
    name.translate = false; // a file can be called "Damage"
    name.dir = "auto";
    lines.push(el("div", "muted small", el("span", "", `Saved ${dateTime(file.modified_unix)}`), " · ", name));
  }
  const own = sheet === ctx.sheet;
  lines.push(button("link", own ? "Where it comes from" : "Follow another build", own ? ctx.openSource : ctx.openTarget));
  return el("section", own ? "character" : "character followed", null, ...lines);
}

/** A notice: one summary line, the detail unfolds on click. */
function notice(kind, summary, detail) {
  if (!detail) return el("div", `notice ${kind}`, summary);
  const node = el("details", `notice ${kind}`);
  node.append(el("summary", "", summary), el("div", "notice-detail", detail));
  return node;
}

function notices(ctx, shown) {
  const out = [];
  if (ctx.settingsWarning) out.push(notice("warn", "Settings problem", ctx.settingsWarning));
  if (ctx.sheet.stale_warning) {
    out.push(notice("warn", "Showing the previous build: the newest save could not be loaded", ctx.sheet.stale_warning));
  }
  const lines = shown.conversion_warnings ?? [];
  if (lines.length) {
    const detail = lines.map((line) => `• ${line}`).join("\n");
    out.push(notice("warn", `Game .build file: ${lines.length} note${lines.length === 1 ? "" : "s"}`, detail));
  }
  if (shown !== ctx.sheet) out.push(notice("info", "You are looking at the build you follow, not at your character"));
  if (shown.warnings.length) {
    const worst = shown.warnings.some((w) => w.severity === "critical") ? "critical" : "warning";
    const list = el("ul", "warning-list", null, ...shown.warnings.map((w) => el("li", w.severity, w.message)));
    const node = el("details", `notice ${worst}`, null, el("summary", "", `Warnings · ${shown.warnings.length}`), list);
    node.open = true;
    out.push(node);
  }
  return out;
}

function switcher(ctx) {
  const choice = (id, label) => {
    const missing = id === "target" && !ctx.target;
    const node = el("button", id === ctx.view ? "choice active" : "choice", label);
    node.type = "button";
    if (missing) node.title = "None yet: choose one";
    node.setAttribute("aria-pressed", String(id === ctx.view));
    node.addEventListener("click", () => (missing ? ctx.openTarget() : ctx.setView(id)));
    return node;
  };
  return el("div", "switcher", el("span", "sr-only", "Whose numbers to show"), choice("live", "My character"), choice("target", "Build I follow"));
}

/**
 * Renders the sidebar into `root`. `ctx`: `{ sheet, target, view, status, settingsWarning,
 * setView, openSource, openTarget }`. Before the first sheet only the title and the status show.
 */
export function renderSidebar(root, ctx) {
  const title = el("div", "app-title", "POE2 Manager");
  const status = el("div", `status ${ctx.status.kind}`.trim(), ctx.status.text);
  if (!ctx.sheet) {
    // Without a character the settings problem is still worth saying: it may be the cause.
    const problem = ctx.settingsWarning ? [el("div", "notices", null, notice("warn", "Settings problem", ctx.settingsWarning))] : [];
    root.replaceChildren(title, status, ...problem);
    return;
  }
  const shown = ctx.view === "target" && ctx.target ? ctx.target : ctx.sheet;
  root.replaceChildren(
    title,
    switcher(ctx),
    characterBlock(shown, ctx),
    offenceGroup(shown),
    attributesGroup(shown),
    defencesGroup(shown),
    resistancesGroup(shown),
    el("div", "notices", null, ...notices(ctx, shown)),
    status,
    el("div", "footer", "Not affiliated with or endorsed by Grinding Gear Games."),
  );
}
