mod ranki;
mod render;
mod state;
#[cfg(test)]
mod test_support;

use std::env;
use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard, PoisonError};

use noctalia_rs::{Context, Op, Plugin, Result};
use serde_json::Value;

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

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
    ("settings.include_new.label", "Include new cards"),
    (
        "settings.include_new.description",
        "Adds the new count reported by ranki to the badge.",
    ),
    ("tooltip.reviews", "Reviews due now"),
    ("tooltip.learning", "Learning due now"),
    ("tooltip.new", "New (from ranki)"),
    ("tooltip.error", "Ranki stats failed"),
    ("tooltip.waiting", "Waiting for ranki data"),
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn main() -> ExitCode {
    noctalia_rs::run(&plugin_with_translations())
}

fn plugin_with_translations() -> Plugin {
    TRANSLATIONS
        .iter()
        .fold(plugin(), |plugin, (key, value)| plugin.tr(*key, *value))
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

fn sampled(ctx: &Context) -> Vec<Op> {
    let result = ctx.payload_str("error").map_or_else(
        || parse_sample(ctx),
        |message| Err(ranki::Error::new(message)),
    );
    match result {
        Ok(stats) => {
            let current = state::store(stats);
            render::ops(ctx, state::view(Some(&current)))
        }
        Err(error) => {
            let current = state::record_error(error.to_string());
            render::ops(ctx, state::view(Some(&current)))
        }
    }
}

fn parse_sample(ctx: &Context) -> ranki::Result<ranki::Stats> {
    let stdout = ctx.payload_bytes("stdout").unwrap_or_default();
    let stderr = ctx.payload_str("stderr").unwrap_or_default();
    let timed_out = ctx
        .payload
        .get("timed_out")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stdout_truncated = ctx
        .payload
        .get("stdout_truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    ranki::parse_sample(ranki::Sample {
        stdout: &stdout,
        stderr: &stderr,
        exit_code: ctx
            .payload
            .get("exit_code")
            .and_then(Value::as_i64)
            .unwrap_or(-1),
        status: if timed_out {
            ranki::Status::TimedOut
        } else if stdout_truncated {
            ranki::Status::Truncated
        } else {
            ranki::Status::Complete
        },
    })
}

fn render_cached(ctx: &Context) -> Vec<Op> {
    let cached = state::cached();
    render::ops(ctx, state::view(cached.as_ref()))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};

    use super::*;
    use crate::test_support::{context, render_tree, tooltip_text};

    static TEST_SERIAL: Mutex<()> = Mutex::new(());

    fn sample_context(payload: Value) -> Context {
        let mut ctx =
            context(json!({}), json!({ "bar": { "vertical": false } }));
        ctx.event = "ipc".to_owned();
        ctx.payload = payload;
        ctx
    }

    fn sample(stdout: &str) -> Vec<Op> {
        sampled(&sample_context(json!({
            "event": "sample",
            "stdout": stdout,
            "stderr": "",
            "exit_code": 0,
            "timed_out": false,
            "stdout_truncated": false,
        })))
    }

    fn sample_payload(payload: Value) -> Vec<Op> {
        sampled(&sample_context(payload))
    }

    fn sample_error(message: &str) -> Vec<Op> {
        sample_payload(json!({ "event": "sample", "error": message }))
    }

    fn number(ops: &[Op]) -> Option<String> {
        render_tree(ops)["children"][1]["props"]["text"]
            .as_str()
            .map(str::to_owned)
    }

    #[test]
    fn test_failed_sample_keeps_last_count_and_reports_error() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        let first = sample("new=4 learning=2 review=3 total=99");
        assert_eq!(number(&first).as_deref(), Some("5"));

        let second = sample_error("ranki stats failed: bad output");
        assert_eq!(number(&second).as_deref(), Some("5"));
        assert!(
            tooltip_text(&second).contains("ranki stats failed: bad output")
        );

        state::reset();
    }

    #[test]
    fn test_missing_ranki_shows_error_before_first_count() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        let missing = sample_error("ranki is not installed or not on PATH");
        assert_eq!(number(&missing).as_deref(), Some("..."));
        assert!(
            tooltip_text(&missing)
                .contains("ranki is not installed or not on PATH")
        );

        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let cached = render_cached(&ctx);
        assert!(
            tooltip_text(&cached)
                .contains("ranki is not installed or not on PATH")
        );

        state::reset();
    }

    #[test]
    fn test_successful_sample_clears_previous_error() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        sample_error("ranki stats failed");
        let good = sample("new=1 learning=2 review=3 total=9");

        assert!(!tooltip_text(&good).contains("Ranki stats failed"));
        assert_eq!(number(&good).as_deref(), Some("5"));

        state::reset();
    }

    #[test]
    fn test_cached_render_keeps_count_without_timer_write() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        sample("new=1 learning=2 review=3 total=9");
        let mut ctx =
            context(json!({}), json!({ "bar": { "vertical": false } }));
        ctx.event = "render".to_owned();
        ctx.payload = json!({ "source": "load" });

        let ops = dispatch(&ctx).expect("dispatch");

        assert_eq!(number(&ops).as_deref(), Some("5"));
        assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));

        state::reset();
    }

    #[test]
    fn test_sample_payload_flags_and_bytes_are_honored() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        let marker = sample_payload(json!({
            "event": "sample",
            "stdout": { "__noctalia_rs_bytes": "ff" },
            "stderr": "",
            "exit_code": 0,
            "timed_out": false,
            "stdout_truncated": false,
        }));
        assert_eq!(number(&marker).as_deref(), Some("..."));
        assert!(
            tooltip_text(&marker).contains("ranki stats printed invalid UTF-8")
        );

        let timeout = sample_payload(json!({
            "event": "sample",
            "stdout": "",
            "stderr": "",
            "exit_code": -1,
            "timed_out": true,
            "stdout_truncated": false,
        }));
        assert!(tooltip_text(&timeout).contains("ranki stats timed out"));

        let truncated = sample_payload(json!({
            "event": "sample",
            "stdout": "new=1",
            "stderr": "",
            "exit_code": 0,
            "timed_out": false,
            "stdout_truncated": true,
        }));
        assert!(
            tooltip_text(&truncated)
                .contains("ranki stats output was truncated")
        );

        let missing = sample_payload(json!({
            "event": "sample",
            "stdout": "",
            "stderr": "",
            "exit_code": 127,
            "timed_out": false,
            "stdout_truncated": false,
        }));
        assert!(
            tooltip_text(&missing)
                .contains("ranki is not installed or not on PATH")
        );

        state::reset();
    }
}
