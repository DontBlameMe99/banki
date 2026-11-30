//! Crate root and plugin entry point for the `banki-helper` binary.
//!
//! `noctalia-rs-build` generates `plugin()` into `OUT_DIR` and it is included
//! here, so this module holds the parts the generated code cannot supply: the
//! translation table, the event handler, and the decoding of Noctalia's ipc
//! payload. Everything else has a module of its own: `ranki` runs and parses
//! `ranki stats`, `state` keeps the last result, and `render` turns a result
//! into bar ops.
//!
//! The generated `plugin()` refers to `dispatch` by bare name, so the handler
//! has to stay at the crate root; moving it into a submodule needs a matching
//! crate-root `use` to keep the generated code compiling.

mod ranki;
mod render;
mod state;
mod sync;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use std::process::ExitCode;

use noctalia_rs::{Context, Op, Plugin, Result};
use serde_json::Value;

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

/// Every user-facing string the generated settings and the tooltip look up.
///
/// Keys are dotted translation paths: `test_support` rebuilds the nested tree
/// the host expects by splitting on `.`, so each key's last segment is the
/// leaf. Values are the text the user reads, so they stay verbatim.
const TRANSLATIONS: &[(&str, &str)] = &[
    // Settings. A refresh interval and an accent fallback are not obvious from
    // their labels, so those two carry a description.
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
    // Tooltip rows: three counts plus the two status messages.
    ("tooltip.reviews", "Reviews due now"),
    ("tooltip.learning", "Learning due now"),
    ("tooltip.new", "New due now"),
    ("tooltip.error", "Ranki stats failed"),
    ("tooltip.waiting", "Waiting for ranki data"),
];

fn main() -> ExitCode {
    noctalia_rs::run(&plugin_with_translations())
}

/// The generated plugin with its translations attached.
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
        "ipc" if ctx.payload_str("event").as_deref() == Some("sample") => {
            Ok(sampled(ctx))
        }
        _ => Ok(Vec::new()),
    }
}

/// Renders the last known result, used by every event that only needs a
/// repaint.
fn render_cached(ctx: &Context) -> Vec<Op> {
    let cached = state::cached();
    render::ops(ctx, state::view(cached.as_ref()))
}

/// Renders one sample payload. A good parse replaces the stats and clears the
/// error; a bad one records the error and keeps the last stats on screen.
fn sampled(ctx: &Context) -> Vec<Op> {
    let parsed = ctx.payload_str("error").map_or_else(
        || parse_sample(ctx),
        |message| Err(ranki::Error::new(message)),
    );
    let current = parsed.map_or_else(
        |error| state::record_error(error.to_string()),
        state::store,
    );
    render::ops(ctx, state::view(Some(&current)))
}

/// Decodes Noctalia's async-runner payload into a `ranki::Sample`. A field the
/// runner omits falls back to the sample defaults instead of failing.
fn parse_sample(ctx: &Context) -> ranki::Result<ranki::Stats> {
    let stdout = ctx.payload_bytes("stdout").unwrap_or_default();
    let stderr = ctx.payload_str("stderr").unwrap_or_default();
    let payload = Payload::new(&ctx.payload);
    // A timeout wins over truncation: a process we killed has no trustworthy
    // output either way.
    let status = if payload.bool_or("timed_out", false) {
        ranki::Status::TimedOut
    } else if payload.bool_or("stdout_truncated", false) {
        ranki::Status::Truncated
    } else {
        ranki::Status::Complete
    };
    ranki::parse_sample(ranki::Sample {
        stdout: &stdout,
        stderr: &stderr,
        // The runner reports -1 when it never collected an exit code.
        exit_code: payload.i64_or("exit_code", -1),
        status,
    })
}

/// Typed reads from an ipc payload, which is JSON the runner builds. The
/// wrapper is a single reference, so it is `Copy` and the read methods take it
/// by value.
#[derive(Clone, Copy)]
struct Payload<'a>(&'a Value);

impl<'a> Payload<'a> {
    const fn new(payload: &'a Value) -> Self {
        Self(payload)
    }

    fn bool_or(self, key: &str, default: bool) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    fn i64_or(self, key: &str, default: i64) -> i64 {
        self.0.get(key).and_then(Value::as_i64).unwrap_or(default)
    }
}
