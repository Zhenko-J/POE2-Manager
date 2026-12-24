//! One key press = one copy = one clipboard read.
//!
//! GGG rule (ADR-0003): the overlay sends **one** key to the game per manual press and
//! reads the clipboard **only once**. To know whether the game really copied without wiping
//! the user's clipboard, Windows' count of the copies is looked at until it changes, for a
//! short while (ADR-0020): that count says nothing of what the clipboard holds.
//!
//! Everything that touches the system goes through [`Platform`], to test the rule without a game.

use std::time::Duration;

/// Pause between two looks at the count of the copies.
const LOOK: Duration = Duration::from_millis(25);
/// Looks before giving up: the game answers once per picture it draws, and may draw slowly.
const LOOKS: u32 = 20;

/// System access: key, clipboard, wait.
pub trait Platform {
    /// Clipboard sequence number (changes on every write).
    fn clipboard_sequence(&self) -> u32;
    /// Sends a Ctrl+C to the game (Ctrl is already held by the hotkey).
    ///
    /// # Errors
    ///
    /// System failure message.
    fn send_copy(&self) -> Result<(), String>;
    /// Reads the clipboard text (only once per press).
    ///
    /// # Errors
    ///
    /// System failure message.
    fn read_text(&self) -> Result<Option<String>, String>;
    /// Waits `duration`.
    fn wait(&self, duration: Duration);
}

/// Failure of a capture.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    /// The game copied nothing (game without focus, cursor off an item, Ctrl+C ignored).
    #[error("No item under the cursor")]
    NothingCopied,
    /// The clipboard does not contain text.
    #[error("The game copied no text: press again")]
    NotText,
    /// System failure.
    #[error("{0}")]
    System(String),
}

/// Copies the hovered item: one Ctrl+C, one wait, one read.
///
/// # Errors
///
/// [`CaptureError::NothingCopied`] if the sequence number did not move (no
/// read is then made), [`CaptureError::NotText`] or a system error.
pub fn capture<P: Platform>(platform: &P) -> Result<String, CaptureError> {
    let before = platform.clipboard_sequence();
    platform.send_copy().map_err(CaptureError::System)?;
    wait_for_copy(platform, before)?;
    platform
        .read_text()
        .map_err(CaptureError::System)?
        .ok_or(CaptureError::NotText)
}

/// Waits until the copy is made and whole: emptying the clipboard then filling it counts twice.
fn wait_for_copy<P: Platform>(platform: &P, before: u32) -> Result<(), CaptureError> {
    let mut last = before;
    for _ in 0..LOOKS {
        platform.wait(LOOK);
        let now = platform.clipboard_sequence();
        if now != before && now == last {
            return Ok(());
        }
        last = now;
    }
    if last == before {
        Err(CaptureError::NothingCopied)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct Fake {
        /// Waits after which the count of the copies moves: a copy can move it twice.
        copies: &'static [usize],
        sequence: Cell<u32>,
        sends: Cell<u32>,
        reads: Cell<u32>,
        waits: Cell<Vec<Duration>>,
        text: Option<&'static str>,
        send_fails: bool,
    }

    impl Fake {
        fn new(copies: &'static [usize], text: Option<&'static str>) -> Self {
            Self {
                copies,
                sequence: Cell::new(7),
                sends: Cell::new(0),
                reads: Cell::new(0),
                waits: Cell::new(Vec::new()),
                text,
                send_fails: false,
            }
        }
    }

    impl Platform for Fake {
        fn clipboard_sequence(&self) -> u32 {
            self.sequence.get()
        }
        fn send_copy(&self) -> Result<(), String> {
            self.sends.set(self.sends.get() + 1);
            if self.send_fails {
                return Err("SendInput refused".to_owned());
            }
            Ok(())
        }
        fn read_text(&self) -> Result<Option<String>, String> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.text.map(str::to_owned))
        }
        fn wait(&self, duration: Duration) {
            let mut waits = self.waits.take();
            waits.push(duration);
            if self.sends.get() > 0 && self.copies.contains(&waits.len()) {
                self.sequence.set(self.sequence.get() + 1);
            }
            self.waits.set(waits);
        }
    }

    #[test]
    fn one_press_sends_one_key_and_reads_once() {
        let fake = Fake::new(&[1], Some("Rarity: Rare"));

        let text = capture(&fake).expect("copied");

        assert_eq!(text, "Rarity: Rare");
        assert_eq!(fake.sends.get(), 1);
        assert_eq!(fake.reads.get(), 1);
        assert_eq!(fake.waits.take(), vec![LOOK; 2]);
    }

    #[test]
    fn a_slow_game_is_waited_for_and_read_once_its_copy_is_whole() {
        // Emptied at the eighth look, filled at the ninth.
        let fake = Fake::new(&[8, 9], Some("Rarity: Rare"));

        assert_eq!(capture(&fake).as_deref(), Ok("Rarity: Rare"));

        assert_eq!(fake.waits.take().len(), 10);
        assert_eq!((fake.sends.get(), fake.reads.get()), (1, 1));
    }

    #[test]
    fn without_a_copy_from_the_game_the_clipboard_is_never_read() {
        let fake = Fake::new(&[], Some("earlier content of the user"));

        let result = capture(&fake);

        assert_eq!(result, Err(CaptureError::NothingCopied));
        assert_eq!(fake.reads.get(), 0, "the user's content is not read");
        assert_eq!(fake.sends.get(), 1, "no second attempt");
        let waited: Duration = fake.waits.take().iter().sum();
        assert_eq!(waited, Duration::from_millis(500));
    }

    #[test]
    fn a_clipboard_without_text_is_reported() {
        let fake = Fake::new(&[1], None);

        assert_eq!(capture(&fake), Err(CaptureError::NotText));
        assert_eq!(fake.reads.get(), 1);
    }

    #[test]
    fn a_failed_send_neither_waits_nor_reads() {
        let mut fake = Fake::new(&[1], Some("x"));
        fake.send_fails = true;

        let result = capture(&fake);

        assert_eq!(
            result,
            Err(CaptureError::System("SendInput refused".to_owned()))
        );
        assert_eq!((fake.reads.get(), fake.waits.take().len()), (0, 0));
    }
}
