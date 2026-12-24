//! Mod lines: a text with numbers in it, recognised whatever the numbers are.
//!
//! Both the game's templates (`{0}% increased Armour`) and the copied lines
//! (`17(15-26)% increased Armour`) are reduced to the same skeleton (`#%increasedarmour`).

/// Text without what varies from one writing to the other: case, spaces, full-width
/// punctuation, typographic quotes and apostrophes.
pub(crate) fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => {
                char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c) // full-width ASCII
            }
            '\u{2019}' | '\u{2018}' => '\'',
            '\u{2212}' => '-',
            other => other,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// A number of a copied line, as written: sign, value, and the range it was rolled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Number {
    sign: Option<char>,
    digits: String,
    range: String,
}

/// A number of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Slot {
    /// `{index}`, and the sign the template writes before it.
    Value {
        index: usize,
        sign: Option<char>,
        /// The source shows it with the other sign (`{index-}`).
        turned: bool,
        /// The source always writes its sign (`{index+}`).
        signed: bool,
    },
    /// A number that is part of the wording.
    Fixed(String),
}

/// One foreign wording and its English one.
#[derive(Debug, Clone)]
pub(crate) struct Template {
    slots: Vec<Slot>,
    english: String,
}

fn take_while(chars: &[char], from: usize, keep: impl Fn(char) -> bool) -> usize {
    chars[from..].iter().take_while(|c| keep(**c)).count() + from
}

/// `1,234.5` or `5,50` with the English separators.
fn english_digits(digits: &str) -> String {
    match digits.rsplit_once(',') {
        Some((whole, end)) if end.len() != 3 || digits.contains('.') && end.contains('.') => {
            if end.contains('.') {
                digits.to_owned()
            } else {
                format!("{whole}.{end}")
            }
        }
        _ => digits.to_owned(),
    }
}

fn digits_at(chars: &[char], from: usize) -> (String, usize) {
    let mut end = take_while(chars, from, |c| c.is_ascii_digit() || c == '.' || c == ',');
    while end > from && !chars[end - 1].is_ascii_digit() {
        end -= 1;
    }
    (
        english_digits(&chars[from..end].iter().collect::<String>()),
        end,
    )
}

/// `(28-56)` right after a number.
fn range_at(chars: &[char], from: usize) -> Option<(String, usize)> {
    if chars.get(from) != Some(&'(') {
        return None;
    }
    let mut at = from + 1;
    let mut bounds = Vec::new();
    for closing in [None, Some(')')] {
        let negative = chars.get(at) == Some(&'-');
        if negative || chars.get(at) == Some(&'+') {
            at += 1;
        }
        let (digits, end) = digits_at(chars, at);
        if digits.is_empty() {
            return None;
        }
        bounds.push(format!("{}{digits}", if negative { "-" } else { "" }));
        let next = *chars.get(end)?;
        let fits = match closing {
            Some(expected) => next == expected,
            None => matches!(next, '-' | '\u{2013}' | '\u{2014}' | '~'),
        };
        if !fits {
            return None;
        }
        at = end + 1;
    }
    Some((format!("({})", bounds.join("-")), at))
}

fn is_sign(c: Option<&char>) -> Option<char> {
    c.copied().filter(|c| matches!(c, '+' | '-'))
}

/// Skeleton of a folded line and its numbers.
pub(crate) fn read_line(text: &str) -> (String, Vec<Number>) {
    let chars: Vec<char> = fold(text).chars().collect();
    let (mut skeleton, mut numbers, mut at) = (String::new(), Vec::new(), 0);
    while at < chars.len() {
        let sign = is_sign(chars.get(at));
        let start = at + usize::from(sign.is_some());
        if chars.get(start).is_some_and(char::is_ascii_digit) {
            let (digits, end) = digits_at(&chars, start);
            let (range, end) = range_at(&chars, end).unwrap_or((String::new(), end));
            numbers.push(Number {
                sign,
                digits,
                range,
            });
            skeleton.push('#');
            at = end;
        } else {
            skeleton.push(chars[at]);
            at += 1;
        }
    }
    (finish(&skeleton), numbers)
}

fn finish(skeleton: &str) -> String {
    skeleton.trim_end_matches(['.', '\u{3002}']).to_owned()
}

/// Skeleton of a foreign template and what each of its numbers is.
fn read_template(text: &str) -> (String, Vec<Slot>) {
    let chars: Vec<char> = fold(text).chars().collect();
    let (mut skeleton, mut slots, mut at) = (String::new(), Vec::new(), 0);
    while at < chars.len() {
        let sign = is_sign(chars.get(at));
        let start = at + usize::from(sign.is_some());
        if chars.get(start) == Some(&'{')
            && let Some(length) = chars[start..].iter().position(|c| *c == '}')
        {
            let inside: String = chars[start + 1..start + length].iter().collect();
            if let Ok(index) = inside.trim_end_matches(['+', '-']).parse() {
                slots.push(Slot::Value {
                    index,
                    sign,
                    turned: inside.ends_with('-'),
                    signed: inside.ends_with('+'),
                });
                skeleton.push('#');
                at = start + length + 1;
                continue;
            }
        }
        if chars.get(start).is_some_and(char::is_ascii_digit) {
            let (digits, end) = digits_at(&chars, start);
            slots.push(Slot::Fixed(digits));
            skeleton.push('#');
            at = end;
        } else {
            skeleton.push(chars[at]);
            at += 1;
        }
    }
    (finish(&skeleton), slots)
}

impl Number {
    pub(crate) fn digits(&self) -> &str {
        &self.digits
    }

    fn negated(&self) -> String {
        let flip = |text: &str| match text.strip_prefix('-') {
            Some(rest) => rest.to_owned(),
            None => format!("-{text}"),
        };
        let range = self.range.trim_matches(['(', ')']);
        // "15-26" or "-20--10": the separator is the first dash after a digit.
        let range = range
            .char_indices()
            .find(|(at, c)| *c == '-' && *at > 0)
            .map(|(at, _)| format!("({}-{})", flip(&range[..at]), flip(&range[at + 1..])))
            .unwrap_or_default();
        let sign = if self.sign == Some('-') { "" } else { "-" };
        format!("{sign}{}{range}", self.digits)
    }

    fn written(&self, format: &str, sign: Option<char>, turned: bool) -> String {
        let format = if turned { "-" } else { format };
        let own = if sign.is_some() { None } else { self.sign };
        match (format, own) {
            ("-", _) => self.negated(),
            (_, Some('-')) => format!("-{}{}", self.digits, self.range),
            ("+", _) => format!("+{}{}", self.digits, self.range),
            _ => format!("{}{}", self.digits, self.range),
        }
    }
}

impl Template {
    /// The skeleton to file the pair under, and the pair.
    pub(crate) fn new(foreign: &str, english: &str) -> (String, Self) {
        let (skeleton, slots) = read_template(foreign);
        (
            skeleton,
            Self {
                slots,
                english: english.to_owned(),
            },
        )
    }

    /// Whether every number the game writes a sign before has one here: a sign that was not seen
    /// would turn a loss into a gain.
    pub(crate) fn has_its_signs(&self, numbers: &[Number]) -> bool {
        self.slots.len() == numbers.len()
            && !self.slots.iter().zip(numbers).any(|(slot, number)| {
                matches!(slot, Slot::Value { signed: true, .. }) && number.sign.is_none()
            })
    }

    /// The English line, if the numbers of the copied one fit this wording.
    pub(crate) fn apply(&self, numbers: &[Number]) -> Option<(usize, String)> {
        let mut values: Vec<(usize, &Number, Option<char>, bool)> = Vec::new();
        let mut fixed = 0;
        for (slot, number) in self.slots.iter().zip(numbers) {
            match slot {
                Slot::Fixed(digits) => {
                    if *digits != number.digits || !number.range.is_empty() {
                        return None;
                    }
                    fixed += 1;
                }
                Slot::Value {
                    index,
                    sign,
                    turned,
                    ..
                } => {
                    if sign.is_some() && *sign != number.sign {
                        return None;
                    }
                    values.push((*index, number, *sign, *turned));
                }
            }
        }
        let (mut line, mut rest) = (String::new(), self.english.as_str());
        while let Some(open) = rest.find('{') {
            let close = open + rest[open..].find('}')?;
            let inside = &rest[open + 1..close];
            let index: usize = inside.trim_end_matches(['+', '-']).parse().ok()?;
            let (_, number, sign, turned) = values.iter().find(|(i, ..)| *i == index)?;
            line.push_str(&rest[..open]);
            let format = &inside[inside.trim_end_matches(['+', '-']).len()..];
            line.push_str(&number.written(format, *sign, *turned));
            rest = &rest[close + 1..];
        }
        line.push_str(rest);
        Some((fixed, line))
    }
}

/// The English line for `text`; the wording that fits the most numbers of its own wins, then
/// the first of the dictionary.
pub(crate) fn translate(
    find: impl Fn(&str) -> Option<Vec<Template>>,
    text: &str,
) -> Option<String> {
    let (skeleton, numbers) = read_line(text);
    let mut best: Option<(usize, String)> = None;
    for template in find(&skeleton)? {
        if let Some(found) = template.apply(&numbers)
            && best.as_ref().is_none_or(|(fixed, _)| found.0 > *fixed)
        {
            best = Some(found);
        }
    }
    best.map(|(_, line)| line)
}

/// A property value with English separators and the percent sign after the number.
pub(crate) fn value(text: &str) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    let (mut out, mut at) = (String::new(), 0);
    while at < chars.len() {
        let percent = chars[at] == '%';
        let mut start = at + usize::from(percent);
        let sign = is_sign(chars.get(start)).filter(|_| percent);
        start += usize::from(sign.is_some());
        if chars.get(start).is_some_and(char::is_ascii_digit) {
            let (digits, end) = digits_at(&chars, start);
            out.extend(sign);
            out.push_str(&digits);
            if percent {
                out.push('%');
            }
            at = end;
        } else {
            out.push(chars[at]);
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(foreign: &str, english: &str, line: &str) -> Option<String> {
        let (skeleton, template) = Template::new(foreign, english);
        translate(|s| (s == skeleton).then(|| vec![template.clone()]), line)
    }

    #[test]
    fn numbers_ranges_and_signs_are_carried_over() {
        assert_eq!(
            say("Zırha {0+}", "{0+} to Armour", "Zırha +52(28-56)").as_deref(),
            Some("+52(28-56) to Armour")
        );
        assert_eq!(
            say(
                "Direncine %{0+}",
                "{0+}% to Resistance",
                "Direncine %-7(-10--6)"
            )
            .as_deref(),
            Some("-7(-10--6)% to Resistance")
        );
        assert_eq!(
            say(
                "%{0} zırh artışı",
                "{0}% increased Armour",
                "%17 zırh artışı"
            )
            .as_deref(),
            Some("17% increased Armour")
        );
    }

    #[test]
    fn a_sign_the_wording_itself_writes_is_not_doubled() {
        assert_eq!(
            say("+{0} de Vie", "+{0} to Life", "+12 de Vie").as_deref(),
            Some("+12 to Life")
        );
        assert_eq!(say("+{0} de Vie", "+{0} to Life", "-12 de Vie"), None);
    }

    #[test]
    fn a_number_shown_with_the_other_sign_is_turned_round() {
        assert_eq!(
            say(
                "{0}% de Réduction",
                "{0-}% increased",
                "5(3-7)% de réduction"
            )
            .as_deref(),
            Some("-5(-3--7)% increased")
        );
    }

    #[test]
    fn numbers_of_the_wording_must_be_the_same() {
        let pair = ("{0} tous les 80 de Force", "{0} per 80 Strength");
        assert_eq!(
            say(pair.0, pair.1, "5 tous les 80 de Force").as_deref(),
            Some("5 per 80 Strength")
        );
        assert_eq!(say(pair.0, pair.1, "5 tous les 90 de Force"), None);
    }

    #[test]
    fn decimal_commas_become_points_and_thousands_stay() {
        assert_eq!(value("%5,00"), "5.00%");
        assert_eq!(value("1,254 (augmented)"), "1,254 (augmented)");
        assert_eq!(value("1,29"), "1.29");
        assert_eq!(value("31-63"), "31-63");
    }
}
