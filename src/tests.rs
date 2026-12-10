//! Tests for event routing and ipc payload decoding. The cache is
//! process-global, so every test runs under `Isolated`.

use std::sync::{Mutex, MutexGuard};

use noctalia_rs::{Context, Op};
use serde_json::{Value, json};

use super::{dispatch, lock, render_cached, reset_cache, sampled};
use crate::test_support::{bar_context, render_tree, tooltip_text};

static TEST_SERIAL: Mutex<()> = Mutex::new(());

struct Isolated {
    _serial: MutexGuard<'static, ()>,
}

impl Isolated {
    fn new() -> Self {
        let serial = lock(&TEST_SERIAL);
        reset_cache();
        Self { _serial: serial }
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        reset_cache();
    }
}

fn sample_context(payload: Value) -> Context {
    let mut ctx = bar_context(json!({}));
    ctx.event = "ipc".to_owned();
    ctx.payload = payload;
    ctx
}

fn sample_payload(payload: Value) -> Vec<Op> {
    sampled(&sample_context(payload))
}

fn sample(stdout: &str) -> Vec<Op> {
    sample_payload(json!({
        "event": "sample",
        "stdout": stdout,
        "stderr": "",
        "exit_code": 0,
        "timed_out": false,
        "stdout_truncated": false,
    }))
}

fn sample_error(message: &str) -> Vec<Op> {
    sample_payload(json!({ "event": "sample", "error": message }))
}

/// The badge text, which is the second child of the render tree.
fn number(ops: &[Op]) -> Option<String> {
    render_tree(ops)["children"][1]["props"]["text"]
        .as_str()
        .map(str::to_owned)
}

#[test]
fn test_failed_sample_keeps_last_count_and_reports_error() {
    let _isolated = Isolated::new();
    let first = sample("new=4 learning=2 review=3 total=99");
    assert_eq!(number(&first).as_deref(), Some("9"));
    let second = sample_error("ranki stats failed: bad output");
    assert_eq!(number(&second).as_deref(), Some("9"));
    assert!(tooltip_text(&second).contains("ranki stats failed: bad output"));
}

#[test]
fn test_missing_ranki_shows_error_before_first_count() {
    let _isolated = Isolated::new();
    let missing = sample_error("ranki is not installed or not on PATH");
    assert_eq!(number(&missing).as_deref(), Some("..."));
    assert!(
        tooltip_text(&missing)
            .contains("ranki is not installed or not on PATH")
    );
    let ctx = bar_context(json!({}));
    let cached = render_cached(&ctx);
    assert!(
        tooltip_text(&cached).contains("ranki is not installed or not on PATH")
    );
}

#[test]
fn test_successful_sample_clears_previous_error() {
    let _isolated = Isolated::new();
    sample_error("ranki stats failed");
    let good = sample("new=1 learning=2 review=3 total=9");
    assert!(!tooltip_text(&good).contains("Ranki stats failed"));
    assert_eq!(number(&good).as_deref(), Some("6"));
}

#[test]
fn test_cached_render_keeps_count_without_timer_write() {
    let _isolated = Isolated::new();
    sample("new=1 learning=2 review=3 total=9");
    let mut ctx = bar_context(json!({}));
    ctx.event = "render".to_owned();
    ctx.payload = json!({ "source": "load" });
    let ops = dispatch(&ctx).expect("dispatch");
    assert_eq!(number(&ops).as_deref(), Some("6"));
    assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));
}

#[test]
fn test_sample_payload_flags_and_bytes_are_honored() {
    let _isolated = Isolated::new();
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
        tooltip_text(&truncated).contains("ranki stats output was truncated")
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
}

#[test]
fn test_empty_error_payload_falls_back_to_a_message() {
    let _isolated = Isolated::new();
    for error in ["", "   "] {
        let ops = sample_payload(json!({ "event": "sample", "error": error }));
        assert!(
            tooltip_text(&ops).contains("ranki stats failed"),
            "error {error:?}"
        );
    }
}
