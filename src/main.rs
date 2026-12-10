//! Crate root and plugin entry for `banki-helper`. The generated
//! `plugin()` refers to `dispatch` by bare name, so it stays here.

mod ranki;
mod render;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard, PoisonError};

use noctalia_rs::{Context, Op, Plugin, Result};
use serde_json::Value;

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

/// Every user-facing string the generated settings and tooltip look up.
const TRANSLATIONS: &[(&str, &str)] = &[
    ("settings.refresh_seconds.label", "Refresh interval"),
    (
        "settings.refresh_seconds.description",
        "Seconds between ranki checks, 600 by default. Cards due later appear at the next refresh.",
    ),
    ("settings.hide_icon.label", "Hide icon"),
    ("settings.hide_text.label", "Hide number"),
    ("settings.hide_on_complete.label", "Hide on complete"),
    ("settings.follow_accent.label", "Follow accent colors"),
    (
        "settings.follow_accent.description",
        "Tints the icon and number from the palette. Off uses the bundled icon color.",
    ),
    ("tooltip.reviews", "Reviews due now"),
    ("tooltip.learning", "Learning due now"),
    ("tooltip.new", "New due now"),
    ("tooltip.error", "Ranki stats failed"),
    ("tooltip.waiting", "Waiting for ranki data"),
];

/// Locks a module cache, ignoring poisoning: every entry is rebuilt
/// wholesale by the next event, so there is no half-written state to protect.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn main() -> ExitCode {
    noctalia_rs::run(&plugin_with_translations())
}

fn plugin_with_translations() -> Plugin {
    let mut plugin = plugin();
    for (key, value) in TRANSLATIONS {
        plugin = plugin.tr(*key, *value);
    }
    plugin
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the generated handler type returns Result"
)]
fn dispatch(ctx: &Context) -> Result<Vec<Op>> {
    match ctx.event.as_str() {
        "render" | "config_changed" => Ok(render_cached(ctx)),
        "ipc"
            if ctx.payload.get("event").and_then(Value::as_str)
                == Some("sample") =>
        {
            Ok(sampled(ctx))
        }
        _ => Ok(Vec::new()),
    }
}

/// Last successful stats and the latest error, kept in one process-wide
/// cache so a repaint never needs to call ranki again.
#[derive(Clone, Default)]
struct Cached {
    stats: Option<ranki::Stats>,
    error: Option<String>,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn cached() -> Option<Cached> {
    lock(&CACHE).clone()
}

fn store(stats: ranki::Stats) -> Cached {
    let entry = Cached {
        stats: Some(stats),
        error: None,
    };
    *lock(&CACHE) = Some(entry.clone());
    entry
}

fn record_error(message: String) -> Cached {
    let mut guard = lock(&CACHE);
    let entry = guard.get_or_insert_default();
    entry.error = Some(message);
    entry.clone()
}

#[cfg(test)]
fn reset_cache() {
    *lock(&CACHE) = None;
}

fn render_cached(ctx: &Context) -> Vec<Op> {
    let cached = cached();
    let stats = cached.as_ref().and_then(|entry| entry.stats.as_ref());
    let error = cached.as_ref().and_then(|entry| entry.error.as_deref());
    render::ops(ctx, stats, error)
}

/// A good sample replaces the stats and clears the error. A bad one records
/// the error and keeps the last stats on screen.
fn sampled(ctx: &Context) -> Vec<Op> {
    let current = ctx.payload_str("error").map_or_else(
        || match parse_sample(ctx) {
            Ok(stats) => store(stats),
            Err(error) => record_error(error),
        },
        |message| {
            record_error(if message.trim().is_empty() {
                "ranki stats failed".to_owned()
            } else {
                message
            })
        },
    );
    render::ops(ctx, current.stats.as_ref(), current.error.as_deref())
}

/// Decodes one async-runner payload. A field the runner omits falls back to
/// the sample defaults instead of failing. A timeout wins over truncation:
/// a killed process has no trustworthy output either way.
fn parse_sample(ctx: &Context) -> ranki::Result<ranki::Stats> {
    let owned;
    let stdout: &[u8] =
        if let Some(Value::String(text)) = ctx.payload.get("stdout") {
            text.as_bytes()
        } else {
            owned = ctx.payload_bytes("stdout").unwrap_or_default();
            owned.as_bytes()
        };
    // The runner reports -1 when it never collected an exit code.
    let exit_code = ctx
        .payload
        .get("exit_code")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    // Stderr only reaches the error message on failure, so a good sample
    // never reads it.
    let stderr = if exit_code != 0 {
        ctx.payload_str("stderr").unwrap_or_default()
    } else {
        String::new()
    };
    ranki::parse_sample(ranki::Sample {
        stdout,
        stderr: &stderr,
        exit_code,
        timed_out: ctx
            .payload
            .get("timed_out")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        truncated: ctx
            .payload
            .get("stdout_truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}
