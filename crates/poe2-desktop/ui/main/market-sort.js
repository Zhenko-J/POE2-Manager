// What Price check works out by itself from the listings already read: no page, no network.

/** Listings behind the price: the cheapest ones, as in the overlay. */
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

// Without an exchange rate the order of the site stays: it sorts by value too.
const byPrice = (a, b) => (worth(a) === worth(b) ? a.place - b.place : worth(a) - worth(b));

/**
 * Splits the listings between those that meet the `choice`, those that do but have no price, and
 * the others. `sort`: `price`, or `gain` for what they bring to the character (`effects`, by
 * listing id).
 */
export function sortOffers(offers, criteria, choice, sort, effects) {
  const ticked = choice.ticked.filter((one, index) => one.on && !criteria[index].total).length;
  const spare = choice.mayMiss && ticked > 1 ? 1 : 0;
  const fits = [];
  const unpriced = [];
  const others = [];
  offers.forEach((offer, place) => {
    const missing = missingIn(offer, criteria, choice.ticked);
    // A total is never the one that may miss: the site asks for it whatever happens.
    const met = missing.length <= spare && !missing.some((index) => criteria[index].total);
    (!met ? others : offer.price ? fits : unpriced).push({ offer, missing, place });
  });
  const gain = ({ offer }) => effects.get(offer.id)?.gain ?? -Infinity;
  const byGain = (a, b) => (gain(a) === gain(b) ? byPrice(a, b) : gain(b) - gain(a));
  fits.sort(sort === "gain" ? byGain : byPrice);
  others.sort((a, b) => a.missing.length - b.missing.length || byPrice(a, b));
  return { fits, unpriced, others };
}

/**
 * What the `fits` of `sortOffers` are asked for, from the cheapest price to the middle one of the
 * cheapest ones: `{ low, high, count }`, `count` being how many are within, or null without any.
 * A single number would hide that the first listings under it cost less.
 */
export function askedFor(fits) {
  if (!fits.length) return null;
  const sorted = [...fits].sort(byPrice);
  // As in the overlay, one without an exchange rate counts only when none has one.
  const rated = sorted.filter(({ offer }) => offer.price.worth !== null);
  const counted = rated.length ? rated : sorted;
  const middle = Math.floor(Math.min(counted.length, COUNTED) / 2);
  const isWithin = ({ offer }, index) => index <= middle || (rated.length > 0 && offer.price.worth === counted[middle].offer.price.worth);
  return { low: counted[0].offer.price, high: counted[middle].offer.price, count: counted.filter(isWithin).length };
}

/** Whether `choice` accepts items that the search `asked` left out. */
export function loosened(asked, choice) {
  if (choice.mayMiss && !asked.mayMiss) return true;
  return asked.ticked.some(({ on, min }, index) => on && (!choice.ticked[index].on || (min !== null && choice.ticked[index].min < min)));
}

