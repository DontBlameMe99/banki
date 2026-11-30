//! Shared locking helper for the module-level caches.
//!
//! The caches live in statics, so a poisoned lock carries recoverable data
//! rather than a bug worth propagating: the helpers rebuild what they need on
//! the next event.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks `mutex`, ignoring poisoning.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
