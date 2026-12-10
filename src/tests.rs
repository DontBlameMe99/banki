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
fn test_failed_sample_keeps_last_count_and_reports_error() {
    let _isolated = Isolated::new();
    let first = sample("new=4 learning=2 review=3 total=99");
    assert_eq!(number(&first).as_deref(), Some("9"));
    let second = sample_error("ranki stats failed: bad output");
    assert_eq!(number(&second).as_deref(), Some("9"));
    assert!(tooltip_text(&second).contains("ranki stats failed: bad output"));
}

#[test]
fn test_successful_sample_clears_previous_error() {
    let _isolated = Isolated::new();
    let missing = sample_error("ranki is not installed or not on PATH");
    assert_eq!(number(&missing).as_deref(), Some("..."));
    assert!(
        tooltip_text(&missing)
            .contains("ranki is not installed or not on PATH")
    );
    render::clear_frame_cache();
    let cached = render_cached(&bar_context(json!({})));
    assert!(
        tooltip_text(&cached).contains("ranki is not installed or not on PATH")
    );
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

#[test]
fn test_empty_error_payload_falls_back_to_a_message() {
    let _isolated = Isolated::new();
    for error in ["", "   "] {
        render::clear_frame_cache();
        let ops = sample_payload(json!({ "event": "sample", "error": error }));
        assert!(
            tooltip_text(&ops).contains("ranki stats failed"),
            "error {error:?}"
        );
    }
}

/// One step of a sample sequence: a good sample carrying its due count,
/// or a failed sample carrying its error text.
#[derive(Clone, Copy)]
enum Step {
    Good(i64),
    Bad(&'static str),
}

fn step_at(code: usize) -> Step {
    match code.rem_euclid(4) {
        0 => Step::Good(6),
        1 => Step::Good(0),
        2 => Step::Bad("ranki stats failed: boom-X"),
        _ => Step::Bad("ranki stats failed: boom-Y"),
    }
}

fn apply_step(
    ops: &mut Vec<Op>,
    model: &mut (Option<i64>, Option<&'static str>),
    step: Step,
) {
    *ops = match step {
        Step::Good(due) => {
            sample(&format!("new={due} learning=0 review=0 total=9"))
        }
        Step::Bad(message) => sample_error(message),
    };
    *model = match step {
        Step::Good(due) => (Some(due), None),
        Step::Bad(message) => (model.0, Some(message)),
    };
}

#[test]
fn prop_sample_sequences_keep_the_last_good_count() {
    for code in 0_usize..256 {
        check_sequence(code);
    }
}

fn check_sequence(code: usize) {
    let _isolated = Isolated::new();
    let ctx = bar_context(json!({}));
    let mut model: (Option<i64>, Option<&'static str>) = (None, None);
    let mut ops = Vec::new();
    for place in [1_usize, 4, 16, 64] {
        apply_step(&mut ops, &mut model, step_at(code.div_euclid(place)));
        check_model(&ctx, &ops, &model);
    }
}

fn check_model(
    ctx: &Context,
    ops: &[Op],
    model: &(Option<i64>, Option<&'static str>),
) {
    assert_eq!(number(ops), expected_badge(model.0));
    // Two-sided: the error row appears exactly when the last step failed, so
    // a stale error surviving a good sample also fails here.
    assert_eq!(tooltip_text(ops).contains("boom-"), model.1.is_some());
    render::clear_frame_cache();
    let cached = render_cached(ctx);
    assert_eq!(number(&cached), expected_badge(model.0));
    assert_eq!(tooltip_text(&cached).contains("boom-"), model.1.is_some());
}

fn expected_badge(last_good: Option<i64>) -> Option<String> {
    match last_good {
        Some(due) if due > 0 => Some(due.to_string()),
        Some(_) => None,
        None => Some("...".to_owned()),
    }
}

#[test]
fn prop_only_ipc_samples_change_the_cached_state() {
    let _isolated = Isolated::new();
    for code in 0_usize..event_cases().len() {
        check_event_case(code);
    }
}

fn event_cases() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("render", json!({ "source": "load" }), false),
        ("config_changed", json!({}), false),
        ("update", json!({}), false),
        ("refresh", json!({}), false),
        ("resume", json!({}), false),
        ("click", json!({}), false),
        ("hover", json!({}), false),
        ("", json!({}), false),
        ("unknown_event", json!({}), false),
        ("ipc", json!({ "event": "refresh" }), false),
        ("ipc", json!({}), false),
        (
            "ipc",
            json!({ "event": "sample", "stdout": "new=9 learning=0 review=0 total=9", "stderr": "", "exit_code": 0 }),
            true,
        ),
        (
            "ipc",
            json!({ "event": "sample", "error": "ranki stats failed: boom-Z" }),
            true,
        ),
    ]
}

fn check_event_case(code: usize) {
    reset_cache();
    sample("new=1 learning=2 review=3 total=9");
    let (event, payload, is_sample) = event_cases()[code].clone();
    let ctx = event_context(event, payload);
    let before = fingerprint();
    render::clear_frame_cache();
    let ops = dispatch(&ctx).expect("dispatch");
    let after = fingerprint();
    assert_eq!(before == after, !is_sample, "case {code}: {event}");
    assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));
    assert_eq!(
        ops.is_empty(),
        !is_sample && event != "render" && event != "config_changed",
        "case {code}: {event}"
    );
}

fn fingerprint() -> (Option<String>, bool) {
    render::clear_frame_cache();
    let ops = render_cached(&bar_context(json!({})));
    (number(&ops), tooltip_text(&ops).contains("boom-Z"))
}

fn event_context(event: &str, payload: Value) -> Context {
    let mut ctx = bar_context(json!({}));
    ctx.event = event.to_owned();
    ctx.payload = payload;
    ctx
}

#[test]
fn prop_payload_flags_report_the_first_fault_in_order() {
    let _isolated = Isolated::new();
    for code in 0_usize..8 {
        check_flag_case(code);
    }
}

fn check_flag_case(code: usize) {
    reset_cache();
    let timed_out = code.rem_euclid(2) == 1;
    let truncated = code.div_euclid(2).rem_euclid(2) == 1;
    let missing = code.div_euclid(4).rem_euclid(2) == 1;
    let ops = sample_payload(json!({
        "event": "sample",
        "stdout": "new=1 learning=2 review=3 total=9",
        "stderr": "",
        "exit_code": if missing { 127 } else { 0 },
        "timed_out": timed_out,
        "stdout_truncated": truncated,
    }));
    let text = tooltip_text(&ops);
    let failed = timed_out || truncated || missing;
    assert_eq!(text.contains("ranki stats timed out"), timed_out);
    assert_eq!(
        text.contains("ranki stats output was truncated"),
        !timed_out && truncated
    );
    assert_eq!(
        text.contains("ranki is not installed or not on PATH"),
        !timed_out && !truncated && missing
    );
    assert_eq!(
        number(&ops).as_deref(),
        Some(if failed { "..." } else { "6" })
    );
}
