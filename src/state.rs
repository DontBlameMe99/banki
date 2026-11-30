//! The process-wide cache of ranki's latest answer.
//!
//! Every render reads this cache instead of calling ranki, so a refresh draws
//! the last successful counts and, next to them, the error from the most
//! recent failed sample. `store` moves the counts and clears the error,
//! `record_error` replaces the error and keeps the counts, and `view` hands
//! both halves to the renderer independently.
//!
//! Poisoning is ignored (`sync::lock`): the snapshot is a value that the next
//! event rebuilds wholesale, so there is no half-written state to protect and
//! nothing a poisoned lock could corrupt.

use std::sync::Mutex;

use crate::ranki::Stats;
use crate::render;
use crate::sync::lock;

static DATA: Mutex<Option<State>> = Mutex::new(None);

/// Last successful stats, if any, and the latest error.
#[derive(Clone, Default)]
pub struct State {
    stats: Option<Stats>,
    error: Option<String>,
}

/// A snapshot of the cache, so callers hold no lock while rendering.
pub fn cached() -> Option<State> {
    lock(&DATA).clone()
}

/// Records a successful sample: the counts move and any error is cleared.
pub fn store(stats: Stats) -> State {
    let entry = State {
        stats: Some(stats),
        error: None,
    };
    *lock(&DATA) = Some(entry.clone());
    entry
}

/// Records a failed sample: the new error is shown and the last successful
/// counts stay on the bar.
pub fn record_error(message: impl Into<String>) -> State {
    let text = message.into();
    let mut guard = lock(&DATA);
    let entry = guard.get_or_insert_default();
    entry.error = Some(text);
    entry.clone()
}

/// Stats and error reach the renderer as independent halves, so a failed
/// refresh can still show the previous count.
pub fn view(state: Option<&State>) -> render::View<'_> {
    let Some(State { stats, error }) = state else {
        return render::View::new(None, None);
    };
    render::View::new(stats.as_ref(), error.as_deref())
}

/// Empties the cache so a test starts from the never-sampled state.
#[cfg(test)]
pub fn reset() {
    *lock(&DATA) = None;
}
