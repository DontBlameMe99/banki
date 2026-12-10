//! Tests for event routing and ipc payload decoding. The cache is
//! process-global, so every test runs under `Isolated`.

use std::sync::MutexGuard;

use noctalia_rs::{Context, Op};
use serde_json::{Value, json};

use super::{dispatch, lock, render_cached, reset_cache, sampled};
use crate::render;
use crate::test_support::{
    TEST_SERIAL, bar_context, render_tree, tooltip_text,
};

struct Isolated {
    _serial: MutexGuard<'static, ()>,
}

impl Isolated {
    fn new() -> Self {
        let serial = lock(&TEST_SERIAL);
        reset_cache();
        render::clear_frame_cache();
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
    render::clear_frame_cache();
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
fn test_sample_error_keeps_last_count_and_success_clears_it() {
    let _isolated = Isolated::new();
    let missing = sample_error("ranki is not installed or not on PATH");
    assert_eq!(number(&missing).as_deref(), Some("..."));
    assert!(
        tooltip_text(&missing)
            .contains("ranki is not installed or not on PATH")
    );
    let good = sample("new=1 learning=2 review=3 total=9");
    assert_eq!(number(&good).as_deref(), Some("6"));
    assert!(!tooltip_text(&good).contains("Ranki stats failed"));
    let bad = sample_error("ranki stats failed: bad output");
    assert_eq!(number(&bad).as_deref(), Some("6"));
    assert!(tooltip_text(&bad).contains("ranki stats failed: bad output"));
    // A repaint from the cache keeps the count and the error.
    render::clear_frame_cache();
    let cached = render_cached(&bar_context(json!({})));
    assert_eq!(number(&cached).as_deref(), Some("6"));
    assert!(tooltip_text(&cached).contains("ranki stats failed: bad output"));
    // An empty error payload falls back to a generic message.
    let empty = sample_payload(json!({ "event": "sample", "error": "   " }));
    assert_eq!(number(&empty).as_deref(), Some("6"));
    assert!(tooltip_text(&empty).contains("ranki stats failed"));
    assert!(!tooltip_text(&empty).contains("bad output"));
    // A good zero sample clears the error and shows the check glyph.
    let done = sample("new=0 learning=0 review=0 total=9");
    assert_eq!(render_tree(&done)["children"][0]["kind"], "glyph");
    assert!(!tooltip_text(&done).contains("Ranki stats failed"));
}

#[test]
fn test_cached_render_reuses_sampled_stats() {
    let _isolated = Isolated::new();
    sample("new=1 learning=2 review=3 total=9");
    let mut ctx = bar_context(json!({}));
    ctx.event = "render".to_owned();
    ctx.payload = json!({ "source": "load" });
    let ops = dispatch(&ctx).expect("dispatch");
    assert_eq!(number(&ops).as_deref(), Some("6"));
    assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));
    render::clear_frame_cache();
    let mut ctx = bar_context(json!({}));
    ctx.event = "config_changed".to_owned();
    let ops = dispatch(&ctx).expect("dispatch");
    assert_eq!(number(&ops).as_deref(), Some("6"));
    assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));
    // Only ipc sample events change the cached state.
    for (event, payload) in [
        ("refresh", json!({})),
        ("ipc", json!({ "event": "refresh" })),
    ] {
        let mut ctx = bar_context(json!({}));
        ctx.event = event.to_owned();
        ctx.payload = payload;
        let ops = dispatch(&ctx).expect("dispatch");
        assert!(ops.is_empty(), "{event}");
    }
    render::clear_frame_cache();
    let cached = render_cached(&bar_context(json!({})));
    assert_eq!(number(&cached).as_deref(), Some("6"));
}

#[test]
fn test_sample_payload_bytes_and_flags_are_honored() {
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
    let failed = sample_payload(json!({
        "event": "sample",
        "stdout": "",
        "stderr": "bad credentials",
        "exit_code": 1,
        "timed_out": false,
        "stdout_truncated": false,
    }));
    assert!(
        tooltip_text(&failed).contains("ranki stats failed: bad credentials")
    );
}
