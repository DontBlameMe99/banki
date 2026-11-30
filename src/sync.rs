//! Shared locking helper for the module-level caches.
//!
//! The caches hold snapshots that the next event rebuilds, so a poisoned lock
//! carries recoverable data rather than a bug worth propagating.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks `mutex`, ignoring poisoning.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
