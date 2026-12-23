// What the Market tab works out by itself from the listings already read: no page, no network.

/** Listings behind the typical price: the cheapest ones, as in the overlay. */
const COUNTED = 10;

/** Places of the ticked criteria that `offer` does not meet. */
function missingIn(offer, criteria, ticked) {
  return ticked.flatMap(({ on, min }, index) => {
    if (!on) return [];
    const value = offer.values[index];
    const met = value !== null && (criteria[index].min === null || value >= min);
    return met ? [] : [index];
  });
}

const worth = ({ offer }) => offer.price?.worth ?? Infinity;

/**
 * Splits the listings between those that meet the `choice` and the others. `sort`: `price`, or
 * `gain` for what they bring to the character (`effects`, by listing id).
 */
export function sortOffers(offers, criteria, choice, sort, effects) {
  const ticked = choice.ticked.filter((one, index) => one.on && !criteria[index].total).length;
  const spare = choice.mayMiss && ticked > 1 ? 1 : 0;
  const fits = [];
  const others = [];
  offers.forEach((offer, place) => {
    const missing = missingIn(offer, criteria, choice.ticked);
    // A total is never the one that may miss: the site asks for it whatever happens.
    const met = missing.length <= spare && !missing.some((index) => criteria[index].total);
    (met ? fits : others).push({ offer, missing, place });
  });
  // Without an exchange rate the order of the site stays: it sorts by value too.
  const byPrice = (a, b) => (worth(a) === worth(b) ? a.place - b.place : worth(a) - worth(b));
  const gain = ({ offer }) => effects.get(offer.id)?.gain ?? -Infinity;
  const byGain = (a, b) => (gain(a) === gain(b) ? byPrice(a, b) : gain(b) - gain(a));
  fits.sort(sort === "gain" ? byGain : byPrice);
  others.sort((a, b) => a.missing.length - b.missing.length || byPrice(a, b));
  return { fits, others };
}

/** The middle price of the cheapest ones: the very cheapest is often a mistake. */
export function median(prices) {
  const sorted = prices
    .map((price, place) => ({ price, place }))
    .sort((a, b) => (a.price.worth === null || b.price.worth === null ? a.place - b.place : a.price.worth - b.price.worth))
    .slice(0, COUNTED);
  return sorted[Math.floor(sorted.length / 2)]?.price ?? null;
}

/** Whether `choice` accepts items that the search `asked` left out. */
export function loosened(asked, choice) {
  if (choice.mayMiss && !asked.mayMiss) return true;
  return asked.ticked.some(({ on, min }, index) => on && (!choice.ticked[index].on || (min !== null && choice.ticked[index].min < min)));
}

/** How long ago an ISO date was, in words; null when it cannot be read. */
export function ageOf(listed, now) {
  const minutes = Math.floor((now - Date.parse(listed)) / 60000);
  if (!Number.isFinite(minutes)) return null;
  if (minutes < 60) return `${Math.max(minutes, 1)} min ago`;
  if (minutes < 48 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} days ago`;
}
