//! A value that is provided once, later, and that other threads can wait for.
//!
//! The main window's page may call a Tauri command before `setup` has built the shared
//! state; the command then waits on a [`Slot`] instead of failing. A condition variable
//! wakes waiters as soon as the value is set (no polling).

use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// A write-once cell shared between threads. Cloning shares the same cell.
pub struct Slot<T> {
    cell: Arc<(Mutex<Option<T>>, Condvar)>,
}

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self {
            cell: Arc::clone(&self.cell),
        }
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            cell: Arc::new((Mutex::new(None), Condvar::new())),
        }
    }
}

impl<T: Clone> Slot<T> {
    fn lock(&self) -> MutexGuard<'_, Option<T>> {
        // The guarded value is a plain Option: a panic elsewhere cannot leave it torn.
        self.cell.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores `value` and wakes every waiter. Returns `false` (and keeps the first
    /// value) if the slot was already set.
    pub fn set(&self, value: T) -> bool {
        let mut guard = self.lock();
        if guard.is_some() {
            return false;
        }
        *guard = Some(value);
        self.cell.1.notify_all();
        true
    }

    /// The value, if it is already set.
    #[must_use]
    pub fn get(&self) -> Option<T> {
        self.lock().clone()
    }

    /// The value, waiting up to `timeout` for it to be set; `None` on timeout.
    #[must_use]
    pub fn wait(&self, timeout: Duration) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.lock();
        loop {
            if let Some(value) = guard.as_ref() {
                return Some(value.clone());
            }
            let remaining = deadline.checked_duration_since(Instant::now())?;
            let (next, _) = self
                .cell
                .1
                .wait_timeout(guard, remaining)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn wait_returns_a_value_set_before_the_timeout() {
        let slot = Slot::default();
        let setter = slot.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            setter.set(7_u32)
        });

        let value = slot.wait(Duration::from_secs(5));

        assert_eq!(value, Some(7));
        assert!(handle.join().expect("setter thread"));
    }

    #[test]
    fn wait_returns_none_when_nothing_is_set_in_time() {
        let slot: Slot<u32> = Slot::default();

        let started = Instant::now();
        let value = slot.wait(Duration::from_millis(60));

        assert_eq!(value, None);
        assert!(started.elapsed() >= Duration::from_millis(50));
    }

    #[test]
    fn a_value_set_before_waiting_is_returned_immediately_and_the_first_set_wins() {
        let slot = Slot::default();

        assert!(slot.set("first"));
        assert!(!slot.set("second"));

        assert_eq!(slot.wait(Duration::ZERO), Some("first"));
        assert_eq!(slot.get(), Some("first"));
    }
}
