use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ParseError;

/// A signal that stops a parse partway, such as at a deadline or when the client that asked
/// for the document goes away. Clones share one signal, so a caller keeps a clone, hands
/// another to [`crate::ParseOptions::stop`], and calls [`Stop::stop`] from any thread. The
/// parse returns [`ParseError::Stopped`] at its next check: between pages, between files of
/// an archive, and every few hundred rows, paragraphs or items.
///
/// Two values are equal when they are clones of one signal.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks every parse holding a clone of this signal to stop.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl PartialEq for Stop {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Stop {}

/// Fails with [`ParseError::Stopped`] once `stop` is set.
pub(crate) fn check(stop: Option<&Stop>) -> Result<(), ParseError> {
    match stop {
        Some(stop) if stop.is_stopped() => Err(ParseError::Stopped),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_one_signal() {
        let stop = Stop::new();
        let held = stop.clone();
        assert_eq!(check(Some(&held)), Ok(()));
        stop.stop();
        assert!(held.is_stopped());
        assert_eq!(check(Some(&held)), Err(ParseError::Stopped));
        assert_eq!(check(None), Ok(()));
        assert_eq!(stop, held);
        assert_ne!(stop, Stop::new());
    }
}
