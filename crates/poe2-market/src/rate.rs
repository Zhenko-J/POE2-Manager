//! Rate guard of the trade site: decides whether a request may leave now.
//!
//! The site states its limits in the `X-Rate-Limit-*` headers of each answer. This guard
//! uses only half of each limit: the same limits count the pages the player opens in
//! their own browser. Time is passed in (seconds since the Unix epoch), so tests need no
//! clock and a pause can be remembered across restarts.

use std::collections::VecDeque;

/// Part of each limit this tool allows itself.
const BUDGET_DIVISOR: u32 = 2;
/// Pause after a 429 without a readable `Retry-After`.
const DEFAULT_RETRY_AFTER: u64 = 60;
/// Pause after a refusal (403, 503, or a page that is not trade data).
pub(crate) const REFUSAL_PAUSE: u64 = 300;
/// No pause is longer. One that seems to be was noted while the clock of the computer was wrong.
const LONGEST_PAUSE: u64 = 24 * 3600;

/// One limit: at most `hits` requests per `period` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    hits: u32,
    period: u64,
}

/// The site's own count for one period, as last reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reported {
    hits: u32,
    period: u64,
}

/// Guard of one policy (`search` or `fetch`), each having its own limits.
#[derive(Debug)]
pub(crate) struct RateGuard {
    rules: Vec<Rule>,
    sent: VecDeque<u64>,
    reported_at: u64,
    reported: Vec<Reported>,
    paused_until: u64,
}

impl RateGuard {
    /// A guard that applies `rules` (`hits:period:penalty,…`) until an answer states others.
    pub(crate) fn new(rules: &str) -> Self {
        Self {
            rules: triples(rules)
                .map(|(hits, period, _)| Rule { hits, period })
                .collect(),
            sent: VecDeque::new(),
            reported_at: 0,
            reported: Vec::new(),
            paused_until: 0,
        }
    }

    /// Seconds to wait before one more request; 0: it may leave now.
    pub(crate) fn wait(&self, now: u64) -> u64 {
        let mut wait = self.paused_until.saturating_sub(now);
        if wait > LONGEST_PAUSE {
            wait = 0;
        }
        // What is dated in the future comes from a clock set right since.
        let within = |at: u64, period: u64| at <= now && now - at < period;
        for rule in &self.rules {
            let allowed = (rule.hits / BUDGET_DIVISOR).max(1);
            let ours: Vec<u64> = self
                .sent
                .iter()
                .copied()
                .filter(|at| within(*at, rule.period))
                .collect();
            let ours_count = u32::try_from(ours.len()).unwrap_or(u32::MAX);
            // The site's count includes the player's own browsing: it holds as long as its
            // window can still contain those requests.
            let theirs = self
                .reported
                .iter()
                .filter(|r| r.period == rule.period && within(self.reported_at, r.period))
                .map(|r| r.hits)
                .max()
                .unwrap_or(0);
            if ours_count.max(theirs) < allowed {
                continue;
            }
            let free_at = if theirs >= allowed {
                self.reported_at + rule.period
            } else {
                // Enough of our oldest requests must leave the window.
                let index = ours.len() - usize::try_from(allowed).unwrap_or(ours.len());
                ours[index] + rule.period
            };
            wait = wait.max(free_at.saturating_sub(now));
        }
        wait
    }

    /// Counts a request that is about to leave.
    pub(crate) fn record_sent(&mut self, now: u64) {
        self.sent.push_back(now);
        let longest = self.rules.iter().map(|r| r.period).max().unwrap_or(0);
        while self
            .sent
            .front()
            .is_some_and(|at| now.saturating_sub(*at) >= longest)
        {
            self.sent.pop_front();
        }
    }

    /// Learns the limits, the site's count and any restriction from an answer.
    /// `header` gives a header's value by lower-case name.
    pub(crate) fn learn<'a>(
        &mut self,
        now: u64,
        status: u16,
        header: impl Fn(&str) -> Option<&'a str>,
    ) {
        let names: Vec<String> = header("x-rate-limit-rules")
            .unwrap_or("ip")
            .split(',')
            .map(|name| name.trim().to_ascii_lowercase())
            .collect();
        let read = |suffix: &str| -> Vec<(u32, u64, u64)> {
            names
                .iter()
                .filter_map(|name| header(&format!("x-rate-limit-{name}{suffix}")))
                .flat_map(triples)
                .collect()
        };
        let rules = read("");
        if !rules.is_empty() {
            self.rules = rules
                .iter()
                .map(|&(hits, period, _)| Rule { hits, period })
                .collect();
        }
        let state = read("-state");
        if !state.is_empty() {
            self.reported_at = now;
            self.reported = state
                .iter()
                .map(|&(hits, period, _)| Reported { hits, period })
                .collect();
            let restricted = state.iter().map(|&(_, _, left)| left).max().unwrap_or(0);
            self.pause(now.saturating_add(restricted.min(LONGEST_PAUSE)));
        }
        if status == 429 {
            let seconds = header("retry-after")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(DEFAULT_RETRY_AFTER);
            self.pause(now.saturating_add(seconds.min(LONGEST_PAUSE)));
        }
    }

    /// Sends nothing before `until`, at most a day away (never shortens a pause).
    pub(crate) fn pause(&mut self, until: u64) {
        self.paused_until = self.paused_until.max(until);
    }

    /// End of the current pause (0: none was ever set).
    pub(crate) fn paused_until(&self) -> u64 {
        self.paused_until
    }
}

/// Reads `a:b:c,a:b:c…`; malformed entries are skipped.
fn triples(text: &str) -> impl Iterator<Item = (u32, u64, u64)> {
    text.split(',').filter_map(|part| {
        let mut numbers = part.trim().split(':');
        let triple = (
            numbers.next()?.parse().ok()?,
            numbers.next()?.parse().ok()?,
            numbers.next()?.parse().ok()?,
        );
        numbers.next().is_none().then_some(triple)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    fn headers<'a>(list: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<&'a str> {
        move |name| list.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    #[test]
    fn what_a_wrong_clock_noted_does_not_block() {
        let mut guard = RateGuard::new("2:10:60");
        let year = 365 * 24 * 3600;
        guard.record_sent(NOW + year);
        guard.pause(NOW + year);
        assert!(guard.wait(NOW + year - 60) > 0);
        assert_eq!(guard.wait(NOW), 0);

        let mut guard = RateGuard::new("2:10:60");
        guard.learn(
            NOW,
            429,
            headers(&[("retry-after", "18446744073709551615")]),
        );
        assert_eq!(guard.wait(NOW), LONGEST_PAUSE);
    }

    #[test]
    fn only_half_of_a_limit_is_used_then_the_oldest_request_must_expire() {
        let mut guard = RateGuard::new("6:10:60");
        for second in 0..3 {
            assert_eq!(guard.wait(NOW + second), 0);
            guard.record_sent(NOW + second);
        }

        assert_eq!(guard.wait(NOW + 3), 7, "the first request leaves at +10");
        assert_eq!(guard.wait(NOW + 10), 0);
    }

    #[test]
    fn requests_made_elsewhere_count_too() {
        let mut guard = RateGuard::new("6:10:60");
        guard.learn(
            NOW,
            200,
            headers(&[
                ("x-rate-limit-rules", "Ip"),
                ("x-rate-limit-ip", "8:10:60,20:60:120"),
                ("x-rate-limit-ip-state", "1:10:0,12:60:0"),
            ]),
        );

        assert_eq!(guard.wait(NOW + 5), 55, "12 of 20 is over half");
        assert_eq!(guard.wait(NOW + 60), 0);
    }

    #[test]
    fn a_restriction_or_a_429_pauses_and_is_never_shortened() {
        let mut guard = RateGuard::new("6:10:60");
        guard.learn(NOW, 429, headers(&[("retry-after", "120")]));
        assert_eq!(guard.wait(NOW), 120);
        guard.learn(NOW, 429, headers(&[]));
        assert_eq!(
            guard.wait(NOW),
            120,
            "the default minute does not shorten it"
        );

        guard.learn(NOW, 200, headers(&[("x-rate-limit-ip-state", "7:10:1800")]));
        assert_eq!(guard.wait(NOW), 1800);
        assert_eq!(guard.paused_until(), NOW + 1800);
    }

    #[test]
    fn a_limit_of_one_still_lets_one_request_leave() {
        let mut guard = RateGuard::new("1:10:60,garbage,1:2");
        assert_eq!(guard.wait(NOW), 0);
        guard.record_sent(NOW);
        assert_eq!(guard.wait(NOW), 10);
    }
}
