use std::sync::Mutex;

use crate::ranki::Stats;
use crate::render;
use crate::sync::lock;

static DATA: Mutex<Option<State>> = Mutex::new(None);

/// Last successful stats, if any, and the latest error.
#[derive(Clone)]
pub struct State {
    stats: Option<Stats>,
    error: Option<String>,
}

pub fn cached() -> Option<State> {
    lock(&DATA).clone()
}

pub fn store(stats: Stats) -> State {
    let entry = State {
        stats: Some(stats),
        error: None,
    };
    *lock(&DATA) = Some(entry.clone());
    entry
}

pub fn record_error(message: impl Into<String>) -> State {
    let text = message.into();
    let mut guard = lock(&DATA);
    let entry = guard.get_or_insert_with(|| State {
        stats: None,
        error: None,
    });
    entry.error = Some(text);
    entry.clone()
}

pub fn view(state: Option<&State>) -> render::View<'_> {
    render::View::new(
        state.and_then(|entry| entry.stats.as_ref()),
        state.and_then(|entry| entry.error.as_deref()),
    )
}

#[cfg(test)]
pub fn reset() {
    *lock(&DATA) = None;
}
