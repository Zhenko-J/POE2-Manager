//! The lines of `Client.txt` the guide needs. All the others, the chat first, give `None`.

/// A line that was kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<'a> {
    /// "2026/04/26 09:43:11", as the game wrote it.
    pub at: &'a str,
    pub event: Event<'a>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event<'a> {
    /// The game makes an area: the character enters it.
    Area(&'a str),
    /// A connection to the login server: the next area may be another character's.
    Login,
    /// A message of the game itself, never of a player. Only looked at for a bonus.
    System(&'a str),
}

/// Length of the date and time that start every line.
const TIME: usize = 19;

/// Reads `2026/04/26 09:43:11 1786135093 2caa22d2 [DEBUG Client 443804] …`.
#[must_use]
pub fn read_line(line: &str) -> Option<Entry<'_>> {
    let at = line.get(..TIME)?;
    let (head, message) = line.get(TIME..)?.split_once("] ")?;
    let (_, source) = head.split_once('[')?;
    let (_, client) = source.split_once(" Client ")?;
    if !at.starts_with("20") || !client.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // What a player says starts with their name or a channel sign, never with ": ".
    let event = if let Some(said) = message.strip_prefix(": ") {
        Event::System(said.trim_end())
    } else if let Some(made) = message.strip_prefix("Generating level ") {
        let (_, id) = made.split_once(" area \"")?;
        Event::Area(id.split_once('"')?.0)
    } else if message.starts_with("Async connecting to ") && message.contains(".login.") {
        Event::Login
    } else {
        return None;
    };
    Some(Entry { at, event })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(message: &str) -> Option<Event<'_>> {
        read_line(message).map(|entry| entry.event)
    }

    #[test]
    fn the_three_kinds_of_lines_are_read() {
        let line = r#"2026/01/02 09:43:11 1786135093 2caa22d2 [DEBUG Client 4438] Generating level 1 area "G1_1" with seed 25"#;
        let entry = read_line(line).expect("read");
        assert_eq!(entry.at, "2026/01/02 09:43:11");
        assert_eq!(entry.event, Event::Area("G1_1"));
        assert_eq!(
            event(
                "2026/01/02 09:28:56 1 4f3e4d2a [INFO Client 4] Async connecting to x.login.example.com:21262"
            ),
            Some(Event::Login)
        );
        assert_eq!(
            event(
                "2026/01/02 09:28:56 1 f0c29dd3 [INFO Client 4] : You have received 2 Passive Skill Points.\r"
            ),
            Some(Event::System("You have received 2 Passive Skill Points."))
        );
    }

    #[test]
    fn a_player_cannot_write_a_line_of_the_game() {
        for said in [
            r#"2026/01/02 09:00:00 1 3e [INFO Client 4] #Someone: Generating level 1 area "G1_1" with seed 1"#,
            r#"2026/01/02 09:00:00 1 3e [INFO Client 4] @From Someone: [DEBUG Client 4] Generating level 1 area "G1_1" with seed 1"#,
            "2026/01/02 09:00:00 1 3e [INFO Client 4] Someone: : Someone has received +30 to Spirit.",
            "Generating level 1 area \"G1_1\" with seed 1",
            "2026/01/02 09:00:00 é",
            "",
        ] {
            assert_eq!(read_line(said), None, "{said}");
        }
    }
}
