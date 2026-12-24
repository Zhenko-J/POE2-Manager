//! What a mode that looks at the game without a pause needs: where the mouse is, a part of the
//! window, and work done beside its loop.

#![allow(
    clippy::cast_possible_truncation,
    reason = "pixels of a screen: far below 2^24"
)]

use std::{
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use poe2_screen::{Area, Picture};
use tauri::AppHandle;

use crate::win::{self, Frame};

/// Width and height of the game's window.
pub fn size_of(frame: Frame) -> (usize, usize) {
    let side = |from: i32, to: i32| usize::try_from(to - from).unwrap_or(0);
    (side(frame.left, frame.right), side(frame.top, frame.bottom))
}

/// Where the mouse is in the game's window. `None`: elsewhere.
pub fn cursor_in(app: &AppHandle, frame: Frame) -> Option<(f32, f32)> {
    let cursor = app.cursor_position().ok()?;
    let inside = |at: f64, from: i32, to: i32| {
        ((f64::from(from)..f64::from(to)).contains(&at)).then(|| (at - f64::from(from)) as f32)
    };
    Some((
        inside(cursor.x, frame.left, frame.right)?,
        inside(cursor.y, frame.top, frame.bottom)?,
    ))
}

/// One picture of a part of the game's window.
///
/// # Errors
///
/// Those of [`win::picture_of`].
pub fn part_of(frame: Frame, part: Area) -> Result<Picture, String> {
    let pixels = |at: usize| i32::try_from(at).unwrap_or(0);
    win::picture_of(Frame {
        left: frame.left + pixels(part.left),
        top: frame.top + pixels(part.top),
        right: frame.left + pixels(part.left + part.width),
        bottom: frame.top + pixels(part.top + part.height),
    })
}

/// Work done beside a loop, one at a time.
pub struct Beside<T>(Option<Receiver<T>>);

impl<T> Default for Beside<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Beside<T> {
    /// Whether something is being done.
    pub fn is_busy(&self) -> bool {
        self.0.is_some()
    }

    /// Starts `work`, unless the last one is not over.
    pub fn start(&mut self, work: impl FnOnce() -> T + Send + 'static) {
        if self.is_busy() {
            return;
        }
        let (done, answer) = channel();
        thread::spawn(move || {
            // Nobody waits for it any more: the mode stopped.
            let _ = done.send(work());
        });
        self.0 = Some(answer);
    }

    /// What it found, once.
    pub fn answer(&mut self) -> Option<T> {
        match self.0.as_ref()?.try_recv() {
            Ok(answer) => {
                self.0 = None;
                Some(answer)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.0 = None; // it failed: the next one can start
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn work_is_done_one_at_a_time_and_a_failure_does_not_stop_the_next() {
        let mut beside = Beside::default();
        let wait = |beside: &mut Beside<u8>| {
            for _ in 0..500 {
                if let Some(answer) = beside.answer() {
                    return Some(answer);
                }
                if !beside.is_busy() {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
            None
        };
        beside.start(|| 1);
        beside.start(|| 2);
        assert_eq!(wait(&mut beside), Some(1));
        beside.start(|| panic!("on purpose"));
        assert_eq!(wait(&mut beside), None);
        assert!(!beside.is_busy());
        beside.start(|| 3);
        assert_eq!(wait(&mut beside), Some(3));
    }
}
