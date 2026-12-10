use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ParseError;

const LEASE_CELLS: usize = 1 << 12;
const LEASE_TEXT: usize = 1 << 16;

/// What remains of the workbook's cell and text allowance.
pub(in crate::formats) struct Budget {
    cells: usize,
    text: usize,
    /// Where this budget leases more when it runs out, and returns what it holds when dropped.
    pool: Option<Arc<Pool>>,
}

/// The allowance that budgets on several threads lease from, so together they never lay out
/// more than one budget would. Budgets lease a few thousand cells or tens of kilobytes at a
/// time, so threads seldom meet on the counters; what other threads hold unused can run the pool
/// dry a few leases per thread short of the limit.
pub(super) struct Pool {
    cells: AtomicUsize,
    text: AtomicUsize,
}

impl Budget {
    pub(in crate::formats) fn new(cells: usize, text: usize) -> Self {
        Self {
            cells,
            text,
            pool: None,
        }
    }

    /// A pool holding what remains of this budget.
    pub(super) fn pool(&self) -> Arc<Pool> {
        Arc::new(Pool {
            cells: AtomicUsize::new(self.cells),
            text: AtomicUsize::new(self.text),
        })
    }

    /// An empty budget that leases from `pool` as it goes.
    pub(super) fn leasing(pool: &Arc<Pool>) -> Self {
        Self {
            cells: 0,
            text: 0,
            pool: Some(Arc::clone(pool)),
        }
    }

    pub(in crate::formats) fn cells(&mut self, count: usize) -> Result<(), ParseError> {
        if count > self.cells {
            let pool = self.pool.as_ref().map(|pool| &pool.cells);
            self.cells += lease(pool, count - self.cells, LEASE_CELLS)?;
        }
        self.cells -= count;
        Ok(())
    }

    pub(in crate::formats) fn text(&mut self, bytes: usize) -> Result<(), ParseError> {
        if bytes > self.text {
            let pool = self.pool.as_ref().map(|pool| &pool.text);
            self.text += lease(pool, bytes - self.text, LEASE_TEXT)?;
        }
        self.text -= bytes;
        Ok(())
    }
}

/// Takes at least `needed` from `pool`, and a whole `lease` while the pool holds that much.
fn lease(pool: Option<&AtomicUsize>, needed: usize, lease: usize) -> Result<usize, ParseError> {
    let pool = pool.ok_or(ParseError::TooLarge)?;
    let taken = |left: usize| needed.max(lease).min(left);
    let left = pool
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
            (left >= needed).then(|| left - taken(left))
        })
        .map_err(|_| ParseError::TooLarge)?;
    Ok(taken(left))
}

impl Drop for Budget {
    fn drop(&mut self) {
        if let Some(pool) = &self.pool {
            pool.cells.fetch_add(self.cells, Ordering::Relaxed);
            pool.text.fetch_add(self.text, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_sharing_a_pool_never_take_more_than_it_holds() {
        let pool = Budget::new(LEASE_CELLS + 10, 0).pool();
        let mut first = Budget::leasing(&pool);
        let mut second = Budget::leasing(&pool);
        assert_eq!(first.cells(LEASE_CELLS - 1), Ok(()));
        assert_eq!(second.cells(10), Ok(()));
        assert_eq!(second.cells(1), Err(ParseError::TooLarge));
        assert_eq!(first.cells(1), Ok(()));
        assert_eq!(first.cells(1), Err(ParseError::TooLarge));
        assert_eq!(second.text(1), Err(ParseError::TooLarge));
    }

    #[test]
    fn a_dropped_budget_returns_what_it_did_not_use() {
        let pool = Budget::new(LEASE_CELLS * 2, LEASE_TEXT * 2).pool();
        let mut first = Budget::leasing(&pool);
        assert_eq!(first.cells(1), Ok(()));
        assert_eq!(first.text(1), Ok(()));
        drop(first);
        let mut second = Budget::leasing(&pool);
        assert_eq!(second.cells(LEASE_CELLS * 2 - 1), Ok(()));
        assert_eq!(second.text(LEASE_TEXT * 2 - 1), Ok(()));
        assert_eq!(second.cells(1), Err(ParseError::TooLarge));
        assert_eq!(second.text(1), Err(ParseError::TooLarge));
    }
}
