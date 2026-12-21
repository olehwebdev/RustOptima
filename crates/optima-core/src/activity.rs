//! One thing at a time: a benchmark, an auto-optimize run and a change to
//! the player's settings must never overlap. Two recordings would share one
//! PresentMon session, and a setting changed mid-recording spoils it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{Error, Result};

#[derive(Debug, Clone, Default)]
pub struct Activity(Arc<AtomicBool>);

/// Held while something runs; dropping it lets the next thing start.
#[derive(Debug)]
pub struct ActivityGuard(Arc<AtomicBool>);

impl Activity {
    /// Claims the app, or fails with [`Error::Busy`] when it is in use.
    pub fn begin(&self) -> Result<ActivityGuard> {
        if self.0.swap(true, Ordering::SeqCst) {
            return Err(Error::Busy);
        }
        Ok(ActivityGuard(self.0.clone()))
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_at_a_time() {
        let a = Activity::default();
        let first = a.begin().unwrap();
        assert!(matches!(a.clone().begin(), Err(Error::Busy)));
        drop(first);
        assert!(a.begin().is_ok());
    }
}
