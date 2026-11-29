mod ranki;
mod render;
#[cfg(test)]
mod test_support;

use std::env;
use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use noctalia_rs::{Context, Op, Plugin, Result};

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

/// Last successful stats, if any, and the latest error.
static DATA: Mutex<Option<State>> = Mutex::new(None);

#[derive(Clone)]
struct State {
    stats: Option<ranki::Stats>,
    error: Option<String>,
}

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
    let runner = ranki::CommandRunner;
    match ctx.event.as_str() {
        "render" | "update" | "refresh" | "resume" => Ok(refresh(ctx, &runner)),
        "ipc" if ctx.payload_str("event").as_deref() == Some("refresh") => {
            Ok(refresh(ctx, &runner))
        }
        "config_changed" => Ok(render_cached(ctx)),
        _ => Ok(Vec::new()),
    }
}

fn refresh(ctx: &Context, runner: &impl ranki::Runner) -> Vec<Op> {
    let started = Instant::now();
    match ranki::sample(runner) {
        Ok(stats) => {
            store(State {
                stats: Some(stats.clone()),
                error: None,
            });
            render::ops(ctx, render::View::new(Some(&stats), None), started)
        }
        Err(error) => {
            let message = error.to_string();
            let mut guard = lock(&DATA);
            let entry = guard.get_or_insert_with(|| State {
                stats: None,
                error: None,
            });
            entry.error = Some(message.clone());
            render::ops(
                ctx,
                render::View::new(entry.stats.as_ref(), Some(&message)),
                started,
            )
        }
    }
}

fn render_cached(ctx: &Context) -> Vec<Op> {
    let state = cached();
    render::ops(
        ctx,
        render::View::new(
            state.as_ref().and_then(|entry| entry.stats.as_ref()),
            state.as_ref().and_then(|entry| entry.error.as_deref()),
        ),
        Instant::now(),
    )
}

fn cached() -> Option<State> {
    lock(&DATA).clone()
}

fn store(state: State) {
    *lock(&DATA) = Some(state);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::test_support::context;

    static TEST_SERIAL: Mutex<()> = Mutex::new(());

    #[derive(Clone)]
    struct FakeRunner {
        stdout: ranki::Result<String>,
    }

    impl ranki::Runner for FakeRunner {
        fn stats(&self) -> ranki::Result<String> {
            self.stdout.clone()
        }
    }

    fn reset() {
        *lock(&DATA) = None;
    }

    fn rendered_number(ops: &[Op]) -> Option<String> {
        let render =
            ops.iter().find(|op| matches!(op, Op::BarRender { .. }))?;
        let Op::BarRender { tree } = render else {
            return None;
        };
        let value = serde_json::to_value(tree).ok()?;
        let label = value["children"]
            .as_array()?
            .iter()
            .find(|child| child["kind"] == "label")?;
        label["props"]["text"].as_str().map(str::to_owned)
    }

    fn tooltip_text(ops: &[Op]) -> String {
        let tooltip = ops
            .iter()
            .find(|op| matches!(op, Op::BarTooltip { .. }))
            .expect("tooltip op");
        let Op::BarTooltip { value } = tooltip else {
            panic!("tooltip op");
        };
        value.to_string()
    }

    #[test]
    fn test_failed_refresh_keeps_last_count_and_reports_error() {
        let _serial = lock(&TEST_SERIAL);
        reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let good = FakeRunner {
            stdout: Ok("new=4 learning=2 review=3 total=99".to_owned()),
        };

        let first = refresh(&ctx, &good);

        assert_eq!(rendered_number(&first).as_deref(), Some("5"));

        let broken = FakeRunner {
            stdout: Err(ranki::Error::new("ranki stats failed: bad output")),
        };
        let second = refresh(&ctx, &broken);

        assert_eq!(rendered_number(&second).as_deref(), Some("5"));
        assert!(
            tooltip_text(&second).contains("ranki stats failed: bad output")
        );
        reset();
    }

    #[test]
    fn test_missing_ranki_shows_error_before_first_count() {
        let _serial = lock(&TEST_SERIAL);
        reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let missing = FakeRunner {
            stdout: Err(ranki::Error::new(
                "ranki is not installed or not on PATH",
            )),
        };

        let ops = refresh(&ctx, &missing);

        assert_eq!(rendered_number(&ops).as_deref(), Some("..."));
        assert!(
            tooltip_text(&ops)
                .contains("ranki is not installed or not on PATH")
        );

        let cached_ops = render_cached(&ctx);
        assert!(
            tooltip_text(&cached_ops)
                .contains("ranki is not installed or not on PATH")
        );
        reset();
    }

    #[test]
    fn test_successful_refresh_clears_previous_error() {
        let _serial = lock(&TEST_SERIAL);
        reset();
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));
        let broken = FakeRunner {
            stdout: Err(ranki::Error::new("ranki stats failed")),
        };
        refresh(&ctx, &broken);
        let good = FakeRunner {
            stdout: Ok("new=1 learning=2 review=3 total=9".to_owned()),
        };

        let ops = refresh(&ctx, &good);

        assert!(!tooltip_text(&ops).contains("Ranki stats failed"));
        assert_eq!(rendered_number(&ops).as_deref(), Some("5"));
        reset();
    }
}
