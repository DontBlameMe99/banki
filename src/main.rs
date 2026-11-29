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
    Ok(dispatch_with(ctx, &ranki::CommandRunner))
}

fn dispatch_with(ctx: &Context, runner: &impl ranki::Runner) -> Vec<Op> {
    match ctx.event.as_str() {
        "render" | "update" | "refresh" | "resume" => refresh(ctx, runner),
        "ipc" if ctx.payload_str("event").as_deref() == Some("refresh") => {
            refresh(ctx, runner)
        }
        "config_changed" => render_cached(ctx),
        _ => Vec::new(),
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
            render::ops(ctx, state::view(Some(&current)), started)
        }
        Err(error) => {
            let current = state::record_error(error.to_string());
            render::ops(ctx, state::view(Some(&current)), started)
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
    let state = state::cached();
    render::ops(ctx, state::view(state.as_ref()), Instant::now())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::test_support::{FakeRunner, context, render_tree, tooltip_text};

    static TEST_SERIAL: Mutex<()> = Mutex::new(());

    #[derive(Clone)]
    struct CountingRunner {
        inner: FakeRunner,
        calls: Rc<Cell<usize>>,
    }

    impl ranki::Runner for CountingRunner {
        fn stats(&self) -> ranki::Result<String> {
            self.calls.set(self.calls.get().saturating_add(1));
            ranki::Runner::stats(&self.inner)
        }
    }

    #[test]
    fn test_failed_refresh_keeps_last_count_and_reports_error() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let good = FakeRunner::output("new=4 learning=2 review=3 total=99");

        let first = refresh(&ctx, &good);

        assert_eq!(
            render_tree(&first)["children"][1]["props"]["text"].as_str(),
            Some("5")
        );

        let broken = FakeRunner::error("ranki stats failed: bad output");
        let second = refresh(&ctx, &broken);

        assert_eq!(
            render_tree(&second)["children"][1]["props"]["text"].as_str(),
            Some("5")
        );
        assert!(
            tooltip_text(&second).contains("ranki stats failed: bad output")
        );
        state::reset();
    }

    #[test]
    fn test_missing_ranki_shows_error_before_first_count() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let missing =
            FakeRunner::error("ranki is not installed or not on PATH");

        let ops = refresh(&ctx, &missing);

        assert_eq!(
            render_tree(&ops)["children"][1]["props"]["text"].as_str(),
            Some("...")
        );
        assert!(
            tooltip_text(&missing)
                .contains("ranki is not installed or not on PATH")
        );

        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let cached_ops = render_cached(&ctx);
        assert!(
            tooltip_text(&cached_ops)
                .contains("ranki is not installed or not on PATH")
        );
        state::reset();
    }

    #[test]
    fn test_successful_refresh_clears_previous_error() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let broken = FakeRunner::error("ranki stats failed");
        refresh(&ctx, &broken);
        let good = FakeRunner::output("new=1 learning=2 review=3 total=9");

        assert!(!tooltip_text(&good).contains("Ranki stats failed"));
        assert_eq!(rendered_number(&good).as_deref(), Some("5"));
        reset();
    }

    #[test]
    fn test_cached_render_keeps_count_without_timer_write() {
        let _serial = lock(&TEST_SERIAL);
        reset();
        sample("new=1 learning=2 review=3 total=9");
        let mut ctx =
            context(json!({}), json!({ "bar": { "vertical": false } }));
        ctx.event = "render".to_owned();
        ctx.payload = json!({ "source": "load" });

        let ops = dispatch(&ctx).expect("dispatch");

        assert!(!tooltip_text(&ops).contains("Ranki stats failed"));
        assert_eq!(
            render_tree(&ops)["children"][1]["props"]["text"].as_str(),
            Some("5")
        );
        state::reset();
    }

    #[test]
    fn test_dispatch_events_call_runner_only_for_refreshes() {
        let _serial = lock(&TEST_SERIAL);
        state::reset();

        let cases = [
            ("render", json!({}), 1),
            ("update", json!({}), 1),
            ("refresh", json!({}), 1),
            ("resume", json!({}), 1),
            ("ipc", json!({ "event": "refresh" }), 1),
            ("config_changed", json!({}), 0),
            ("ipc", json!({ "event": "other" }), 0),
            ("click", json!({}), 0),
        ];

        for (event, payload, expected) in cases {
            let calls = Rc::new(Cell::new(0));
            let runner = CountingRunner {
                inner: FakeRunner::output("new=1 learning=1 review=1 total=3"),
                calls: Rc::clone(&calls),
            };
            let mut ctx =
                context(json!({}), json!({ "bar": { "vertical": false } }));
            ctx.event = event.to_owned();
            ctx.payload = payload;

            let _ = dispatch_with(&ctx, &runner);

            assert_eq!(calls.get(), expected, "{event}");
        }

        state::reset();
    }
}
