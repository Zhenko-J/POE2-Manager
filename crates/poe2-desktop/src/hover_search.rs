//! The price of a magic or rare item, searched by itself while the mouse rests on it in the stash mode
//! (ADR-0022, off by default). This module says when to ask and what the card says meanwhile; the
//! price thread makes the search, and has the last word on it.

use std::time::{Duration, Instant};

use poe2_advisor::is_unidentified;
use poe2_assistant::market::{PriceLine, PriceState};
use serde::Serialize;

use crate::{
    prices::PriceOptions,
    stash::{Source, StashItem},
};

/// How long the mouse rests on an item before its price is searched: crossing a tab sends nothing.
const REST: Duration = Duration::from_secs(1);
/// A price younger than this is shown and not searched again, in seconds. The site allows few searches and
/// what is asked for a rare item moves slowly: one search per evening of play. The key asks again.
pub const FRESH: u64 = 12 * 3600;

/// What a search on hover gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// The price, or why there is none.
    Line(PriceLine),
    /// The allowance is used up, or the site refused: seconds before asking again is possible.
    Later(u64),
    /// Nothing was asked: the mouse left, the mode stopped, or the option is off.
    Dropped,
}

/// What the card says of an item without a price.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Said {
    /// In a few words.
    pub text: String,
    /// What to know about it; can be empty.
    pub detail: String,
}

impl Said {
    fn searching() -> Self {
        Self {
            text: "Looking for its price…".to_owned(),
            detail: String::new(),
        }
    }

    fn later(seconds: u64) -> Self {
        let wait = if seconds < 60 {
            format!("{seconds} s")
        } else {
            format!("{} min", seconds.div_ceil(60))
        };
        Self {
            text: "Its price will come later".to_owned(),
            detail: format!("The trade site limits the searches: rest on it again in {wait}"),
        }
    }
}

/// The item the mouse rests on.
#[derive(Debug)]
struct Rested {
    /// When the mouse came on it: names this rest, one search at most.
    since: Instant,
    /// `None` once there is nothing more to say.
    said: Option<Said>,
    /// Its search was decided, whatever came of it.
    asked: bool,
}

/// When to search. One search at most each time the mouse comes to rest on an item.
#[derive(Debug, Default)]
pub struct HoverSearch {
    on: Option<Rested>,
    /// No search before: the allowance is used up.
    closed: Option<Instant>,
}

impl HoverSearch {
    /// At each look: the item whose mods were read, and when the mouse came on it (`None`: on nothing, or
    /// not read yet). `today` is in Unix seconds. While the last search `is_leaving`, this one waits.
    /// Answers whether its price is to be searched now.
    pub fn look(
        &mut self,
        options: &PriceOptions,
        item: Option<(&StashItem, Instant)>,
        is_leaving: bool,
        now: Instant,
        today: u64,
    ) -> bool {
        let wanted = item.filter(|(item, _)| options.on_hover() && is_wanted(item, today));
        let Some((_, since)) = wanted else {
            self.on = None;
            return false;
        };
        let rested = match &mut self.on {
            Some(rested) if rested.since == since => rested,
            on => on.insert(Rested {
                since,
                said: Some(Said::searching()),
                asked: false,
            }),
        };
        if rested.asked || is_leaving || now.saturating_duration_since(since) < REST {
            return false;
        }
        rested.asked = true;
        let left = self
            .closed
            .map_or(Duration::ZERO, |at| at.saturating_duration_since(now));
        if left > Duration::ZERO {
            rested.said = Some(Said::later(left.as_secs() + 1));
            return false;
        }
        true
    }

    /// What came of the search asked for the item the mouse was on `since`.
    pub fn hear(&mut self, since: Instant, found: &Found, now: Instant) {
        if let Found::Later(seconds) = found {
            self.closed = now.checked_add(Duration::from_secs(*seconds));
        }
        let Some(rested) = self.on.as_mut().filter(|rested| rested.since == since) else {
            return;
        };
        rested.said = match found {
            Found::Line(line) if line.state != PriceState::Known => Some(Said {
                text: line.headline.clone(),
                detail: line.detail.clone(),
            }),
            Found::Line(_) | Found::Dropped => None,
            Found::Later(seconds) => Some(Said::later(*seconds)),
        };
    }

    /// What the card says of the item under the mouse.
    pub fn said(&self) -> Option<Said> {
        self.on.as_ref()?.said.clone()
    }
}

/// Whether similar items can be searched for `item`, all of it being known, and its price is not.
fn is_wanted(item: &StashItem, today: u64) -> bool {
    let is_fresh = |checked: u64| today.saturating_sub(checked) < FRESH;
    matches!(item.rarity.as_str(), "magic" | "rare")
        && item.source > Source::Seen
        && item.unread == 0
        && !is_unidentified(&item.text)
        && !item
            .price
            .as_ref()
            .is_some_and(|price| is_fresh(price.checked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stash::SavedPrice;

    const TODAY: u64 = 1_000_000;

    fn options() -> PriceOptions {
        PriceOptions {
            league: None,
            trade_search: true,
            hover_search: true,
        }
    }

    fn rare(text: &str) -> StashItem {
        StashItem {
            text: text.to_owned(),
            rarity: "rare".to_owned(),
            source: Source::Hovered,
            ..StashItem::default()
        }
    }

    /// Rests on `item` for two seconds, ten looks a second; answers how many searches were asked.
    fn rest(
        search: &mut HoverSearch,
        options: &PriceOptions,
        item: &StashItem,
        from: Instant,
    ) -> usize {
        (0..20)
            .map(|look| from + Duration::from_millis(look * 100))
            .filter(|now| search.look(options, Some((item, from)), false, *now, TODAY))
            .count()
    }

    #[test]
    fn the_mouse_must_rest_on_the_item_and_one_rest_is_one_search() {
        let (mut search, start) = (HoverSearch::default(), Instant::now());
        // Crossing a tab: a quarter of a second on each item.
        for passed in 0..40 {
            let since = start + Duration::from_millis(passed * 250);
            for look in 0..2 {
                let now = since + Duration::from_millis(look * 120);
                let item = rare(&format!("ring {passed}"));
                assert!(!search.look(&options(), Some((&item, since)), false, now, TODAY));
            }
        }
        let later = start + Duration::from_mins(1);
        assert_eq!(rest(&mut search, &options(), &rare("a ring"), later), 1);
        assert_eq!(search.said(), Some(Said::searching()));
    }

    #[test]
    fn nothing_is_asked_without_the_consent_given_for_it() {
        let item = rare("a ring");
        let old = PriceOptions {
            hover_search: false,
            ..options()
        };
        let alone = PriceOptions {
            trade_search: false,
            ..options()
        };
        for options in [old, alone, PriceOptions::default()] {
            let mut search = HoverSearch::default();
            assert_eq!(rest(&mut search, &options, &item, Instant::now()), 0);
            assert_eq!(search.said(), None);
        }
    }

    #[test]
    fn only_a_rolled_item_read_surely_is_searched() {
        let count = |item: &StashItem| {
            rest(
                &mut HoverSearch::default(),
                &options(),
                item,
                Instant::now(),
            )
        };
        let ring = rare("a ring");
        assert_eq!(count(&ring), 1);
        assert_eq!(
            count(&StashItem {
                unread: 1,
                ..ring.clone()
            }),
            0
        );
        assert_eq!(
            count(&StashItem {
                source: Source::Seen,
                ..ring.clone()
            }),
            0
        );
        assert_eq!(
            count(&rare("Rarity: Rare\nRing\n--------\nUnidentified")),
            0
        );
        for rarity in ["unique", "other", "normal"] {
            let item = StashItem {
                rarity: rarity.to_owned(),
                ..ring.clone()
            };
            assert_eq!(count(&item), 0, "{rarity}");
        }
    }

    #[test]
    fn a_price_known_for_less_than_an_evening_is_not_searched_again() {
        let priced = |checked| StashItem {
            price: Some(SavedPrice {
                headline: "about 5 exalted".to_owned(),
                detail: String::new(),
                exalted: Some(5.0),
                divine: None,
                checked,
            }),
            ..rare("a ring")
        };
        let count = |item: &StashItem| {
            rest(
                &mut HoverSearch::default(),
                &options(),
                item,
                Instant::now(),
            )
        };
        assert_eq!(count(&priced(TODAY - FRESH + 1)), 0);
        assert_eq!(count(&priced(TODAY - FRESH)), 1);
    }

    #[test]
    fn once_the_allowance_is_used_up_nothing_is_asked_until_it_is_back() {
        let (mut search, start) = (HoverSearch::default(), Instant::now());
        assert_eq!(rest(&mut search, &options(), &rare("a ring"), start), 1);
        search.hear(start, &Found::Later(90), start + Duration::from_secs(2));
        let said = search.said().expect("a word");
        assert_eq!(said.text, "Its price will come later");
        assert!(said.detail.ends_with("again in 2 min"), "{}", said.detail);

        // Another item, then the first one again: the mouse has to come back to it.
        let soon = start + Duration::from_secs(10);
        assert_eq!(rest(&mut search, &options(), &rare("a belt"), soon), 0);
        assert!(
            search
                .said()
                .expect("a word")
                .detail
                .contains("again in 2 min")
        );
        let after = start + Duration::from_secs(93);
        assert!(!search.look(
            &options(),
            Some((&rare("a belt"), soon)),
            false,
            after,
            TODAY
        ));
        assert_eq!(rest(&mut search, &options(), &rare("a ring"), after), 1);
    }

    #[test]
    fn the_answer_for_an_item_the_mouse_left_says_nothing_of_the_next_one() {
        let (mut search, start) = (HoverSearch::default(), Instant::now());
        rest(&mut search, &options(), &rare("a ring"), start);
        let next = start + Duration::from_secs(5);
        search.look(&options(), Some((&rare("a belt"), next)), true, next, TODAY);
        let rested = next + Duration::from_secs(2);
        assert!(!search.look(
            &options(),
            Some((&rare("a belt"), next)),
            true,
            rested,
            TODAY
        ));
        let none = Found::Line(PriceLine::unknown("No similar item for sale", ""));
        search.hear(start, &none, next);
        assert_eq!(search.said(), Some(Said::searching()));
        search.hear(next, &none, next);
        assert_eq!(
            search.said().expect("a word").text,
            "No similar item for sale"
        );
    }
}
