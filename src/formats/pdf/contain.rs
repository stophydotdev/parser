use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::thread;

use crate::ParseError;

thread_local! {
    static UNSOUND: Cell<bool> = const { Cell::new(false) };
}

/// Runs pdf_oxide, which panics on some damaged files, so that such a file is refused as
/// unreadable instead of unwinding into the caller.
///
/// A panic leaves the objects pdf_oxide was loading marked as in use on that thread for good,
/// and later files lose the objects with the same numbers. So a thread that caught a panic
/// hands its next files to threads of their own.
pub(super) fn contained<T: Send>(
    work: impl FnOnce() -> Result<T, ParseError> + Send,
) -> Result<T, ParseError> {
    let result = if UNSOUND.get() {
        thread::scope(|scope| {
            let worker = thread::Builder::new().spawn_scoped(scope, || caught(work));
            worker.ok()?.join().ok().flatten()
        })
    } else {
        let result = caught(work);
        UNSOUND.set(result.is_none());
        result
    };
    result.unwrap_or(Err(ParseError::InvalidPdf))
}

/// What the work returns, or nothing when it panics.
pub(super) fn caught<T>(work: impl FnOnce() -> T) -> Option<T> {
    panic::catch_unwind(AssertUnwindSafe(work)).ok()
}
