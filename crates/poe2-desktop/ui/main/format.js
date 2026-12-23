// Number and date formatting for the sheet.

const MISSING = "—";
const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

/** Whole number with thousands separators (`1,408`). */
export function whole(value) {
  // A NaN or infinite stat reaches the page as null (JSON): show a dash, never a fake 0.
  if (!Number.isFinite(value)) return MISSING;
  return number.format(Math.round(value));
}

/** Percentage without decimals (`75%`). */
export function percent(value) {
  if (!Number.isFinite(value)) return MISSING;
  return `${Math.round(value)}%`;
}

/** Local date and time from Unix seconds. */
export function dateTime(unixSeconds) {
  return new Date(unixSeconds * 1000).toLocaleString("en-GB");
}

/** Whole number with an explicit sign (`+600`, `-15`, `0`). */
export function signed(value) {
  if (!Number.isFinite(value)) return MISSING;
  const rounded = Math.round(value);
  return rounded > 0 ? `+${number.format(rounded)}` : number.format(rounded);
}
