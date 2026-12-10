//! Turns the cached view into bar ops. An error never hides the last known
//! count: it only adds a tooltip row, and solely a widget that has never
//! sampled successfully falls back to the placeholder.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use noctalia_rs::ui::UiNode;
use noctalia_rs::{Context, Op, Props, ui};
use serde_json::{Value, json};

use crate::lock;
use crate::ranki::Stats;

const ICON_SOURCE: &str = "assets/indicator.svg";
/// Fill baked into the bundled icon. With accent following off it is also
/// the label color, so icon and label match.
const ICON_FILL: &str = "#80C2EE";
const ACCENT_ROLE: &str = "primary";
const PLACEHOLDER: &str = "...";
const CHECK_GLYPH: &str = "check";
const CHECK_SIZE: i64 = 14;
const SUCCESS: &str = "#4CAF50";
const IMAGE_SIZE: i64 = 16;
const CONTAINER_GAP: i64 = 6;

/// The inputs one frame depends on, borrowed for the duration of one call.
/// Translations, the plugin directory, and the data directory never change
/// inside one serve process, so they stay out.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the fields mirror the render inputs read on each refresh"
)]
struct FrameKey<'a> {
    stats: Option<&'a Stats>,
    error: Option<&'a str>,
    hide_icon: bool,
    hide_text: bool,
    hide_on_complete: bool,
    follow_accent: bool,
    vertical: bool,
    accent: &'a str,
}

/// The owned copy of the last frame built, so a later call can compare
/// borrowed inputs against it and skip the rebuild.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the fields mirror the render inputs read on each refresh"
)]
struct Frame {
    stats: Option<Stats>,
    error: Option<String>,
    hide_icon: bool,
    hide_text: bool,
    hide_on_complete: bool,
    follow_accent: bool,
    vertical: bool,
    accent: String,
}

impl Frame {
    /// Whether `key` describes the same frame as this copy.
    fn matches(&self, key: &FrameKey<'_>) -> bool {
        self.stats.as_ref() == key.stats
            && self.error.as_deref() == key.error
            && self.hide_icon == key.hide_icon
            && self.hide_text == key.hide_text
            && self.hide_on_complete == key.hide_on_complete
            && self.follow_accent == key.follow_accent
            && self.vertical == key.vertical
            && self.accent == key.accent
    }

    /// Snapshots `key` into owned form.
    fn capture(key: &FrameKey<'_>) -> Self {
        Self {
            stats: key.stats.cloned(),
            error: key.error.map(str::to_owned),
            hide_icon: key.hide_icon,
            hide_text: key.hide_text,
            hide_on_complete: key.hide_on_complete,
            follow_accent: key.follow_accent,
            vertical: key.vertical,
            accent: key.accent.to_owned(),
        }
    }

    /// A hidden-on-complete frame with only its deciding setting set.
    fn hidden_complete(stats: Option<&Stats>) -> Self {
        Self {
            stats: stats.cloned(),
            error: None,
            hide_icon: false,
            hide_text: false,
            hide_on_complete: true,
            follow_accent: false,
            vertical: false,
            accent: String::new(),
        }
    }

    /// A both-parts-hidden frame with only its deciding settings set.
    fn hidden_both(stats: Option<&Stats>) -> Self {
        Self {
            stats: stats.cloned(),
            error: None,
            hide_icon: true,
            hide_text: true,
            hide_on_complete: false,
            follow_accent: false,
            vertical: false,
            accent: String::new(),
        }
    }
}

/// The last frame this process built.
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);

/// Empties the frame memo so the next call rebuilds.
#[cfg(test)]
pub fn clear_frame_cache() {
    *lock(&FRAME) = None;
}

/// The hidden widget for frames that draw nothing, or no ops when that
/// exact hidden frame is already on screen. Hidden on complete depends
/// only on the stats, the error, and one setting. Hiding both parts
/// leaves nothing to draw, whatever the error or colors are, so repeats
/// compare only the inputs that decide those cases.
#[expect(
    clippy::too_many_arguments,
    reason = "one call carries the frame the memo compares"
)]
fn hidden_case(
    ctx: &Context,
    stats: Option<&Stats>,
    error: Option<&str>,
    load: bool,
) -> Option<Vec<Op>> {
    if stats.is_some_and(|current| current.due() == 0)
        && error.is_none()
        && ctx.config_bool("hide_on_complete", false)
    {
        let mut frame = lock(&FRAME);
        if !load
            && frame.as_ref().is_some_and(|stored| {
                stored.stats.as_ref() == stats
                    && stored.error.is_none()
                    && stored.hide_on_complete
            })
        {
            return Some(Vec::new());
        }
        *frame = Some(Frame::hidden_complete(stats));
        drop(frame);
        return Some(hidden());
    }
    if stats.is_some_and(|current| current.due() != 0)
        && ctx.config_bool("hide_icon", false)
        && ctx.config_bool("hide_text", false)
    {
        let mut frame = lock(&FRAME);
        if !load
            && frame.as_ref().is_some_and(|stored| {
                stored.stats.as_ref() == stats
                    && stored.hide_icon
                    && stored.hide_text
            })
        {
            return Some(Vec::new());
        }
        *frame = Some(Frame::hidden_both(stats));
        drop(frame);
        return Some(hidden());
    }
    None
}

pub fn ops(
    ctx: &Context,
    stats: Option<&Stats>,
    error: Option<&str>,
) -> Vec<Op> {
    // A load event always rebuilds, in case the host recreated the widget
    // in-process and no longer shows the last frame.
    let load = ctx.event == "load"
        || (ctx.event == "render" && ctx.render_source() == "load");
    if let Some(result) = hidden_case(ctx, stats, error, load) {
        return result;
    }
    let follow_accent = ctx.config_bool("follow_accent", true);
    let hide_icon = ctx.config_bool("hide_icon", false);
    let hide_text = ctx.config_bool("hide_text", false);
    let hide_on_complete = ctx.config_bool("hide_on_complete", false);
    let accent = if follow_accent {
        ctx.color(ACCENT_ROLE)
            .and_then(Value::as_str)
            .unwrap_or(ICON_FILL)
    } else {
        ICON_FILL
    };
    let vertical = ctx.bar_vertical();
    let key = FrameKey {
        stats,
        error,
        hide_icon,
        hide_text,
        hide_on_complete,
        follow_accent,
        vertical,
        accent,
    };
    // An unchanged frame rebuilds nothing. The host keeps the last tree,
    // tooltip, and visibility when a dispatch returns no ops.
    if !load
        && lock(&FRAME)
            .as_ref()
            .is_some_and(|frame| frame.matches(&key))
    {
        return Vec::new();
    }
    let result = build(
        ctx,
        stats,
        error,
        hide_icon,
        hide_text,
        follow_accent,
        accent,
        vertical,
    );
    *lock(&FRAME) = Some(Frame::capture(&key));
    result
}

/// Builds the tree for a frame the memo missed.
#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "one call carries every input the memo already read"
)]
fn build(
    ctx: &Context,
    stats: Option<&Stats>,
    error: Option<&str>,
    hide_icon: bool,
    hide_text: bool,
    follow_accent: bool,
    accent: &str,
    vertical: bool,
) -> Vec<Op> {
    let color = if follow_accent {
        ACCENT_ROLE
    } else {
        ICON_FILL
    };
    let children = match stats {
        None => vec![
            image(&icon_for(ctx, follow_accent, accent)),
            ui::label(Props::new().text("text", PLACEHOLDER)),
        ],
        Some(current) if current.due() == 0 => {
            vec![ui::node(
                "glyph",
                Props::new()
                    .text("name", CHECK_GLYPH)
                    .int("size", CHECK_SIZE)
                    .text("color", SUCCESS),
                Vec::new(),
            )]
        }
        Some(current) => {
            let mut children = Vec::with_capacity(2);
            if !hide_icon {
                children.push(image(&icon_for(ctx, follow_accent, accent)));
            }
            if !hide_text {
                children.push(ui::label(
                    Props::new()
                        .text("text", current.due().to_string())
                        .text("color", color),
                ));
            }
            children
        }
    };
    frame(container(vertical, children), tooltip(ctx, stats, error))
}

/// The icon path for one frame: tinted with the accent, or the bundled
/// source untouched when accent following is off.
fn icon_for(ctx: &Context, follow_accent: bool, accent: &str) -> String {
    if follow_accent {
        tinted_icon(ctx, accent)
    } else {
        ICON_SOURCE.to_owned()
    }
}

fn tooltip(ctx: &Context, stats: Option<&Stats>, error: Option<&str>) -> Value {
    let mut rows = Vec::with_capacity(4);
    if let Some(counts) = stats {
        rows.push(("tooltip.reviews", counts.review.to_string()));
        rows.push(("tooltip.learning", counts.learning.to_string()));
        rows.push(("tooltip.new", counts.new.to_string()));
    }
    if let Some(message) = error {
        rows.push(("tooltip.error", message.to_owned()));
    }
    if rows.is_empty() {
        return json!(ctx.tr("tooltip.waiting", &[]));
    }
    Value::Array(
        rows.into_iter()
            .map(|(key, value)| json!({ "key": ctx.tr(key, &[]), "value": value }))
            .collect(),
    )
}

/// Memo for the tinted icon: only the last accent is kept, so a refresh
/// rewrites the file only when the palette changed.
static ICON_MEMO: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Path of the icon tinted with `accent`. The bundled source is returned
/// untouched for the bundled fill in any letter case, for an accent that
/// is not a `#` hex color, and whenever the tinted copy cannot be written,
/// so the bar always has an image to draw.
fn tinted_icon(ctx: &Context, accent: &str) -> String {
    if accent.eq_ignore_ascii_case(ICON_FILL) || !is_hex_color(accent) {
        return ICON_SOURCE.to_owned();
    }
    let mut memo = lock(&ICON_MEMO);
    if let Some((last, path)) = memo.as_ref()
        && last == accent
    {
        return path.clone();
    }
    // A failed tint is memoized like a successful one, so a refresh
    // retries only when the palette changes instead of failing a read
    // and a write on every render.
    let path = tinted(ctx, accent).unwrap_or_else(|| ICON_SOURCE.to_owned());
    *memo = Some((accent.to_owned(), path.clone()));
    path
}

/// Whether `accent` is a `#` hex color with 3, 4, 6, or 8 digits. The host
/// reports palette colors in that shape, and the tint substitutes the accent
/// verbatim into the SVG fill and filename, so anything else would write an
/// invalid fill or a filename that escapes the data dir.
fn is_hex_color(accent: &str) -> bool {
    let Some(digits) = accent.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 4 | 6 | 8)
        && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Writes `ICON_SOURCE` with every `ICON_FILL` occurrence replaced by
/// `accent`, named after the accent, into the widget data dir.
fn tinted(ctx: &Context, accent: &str) -> Option<String> {
    let dir = ctx.host("pluginDir").and_then(Value::as_str)?;
    let source = fs::read_to_string(Path::new(dir).join(ICON_SOURCE)).ok()?;
    let path = ctx
        .data_dir
        .join(format!("anki-{}.svg", accent.trim_start_matches('#')));
    fs::write(&path, source.replace(ICON_FILL, accent)).ok()?;
    Some(path.to_string_lossy().into_owned())
}

#[cfg(test)]
fn clear_icon_cache() {
    *lock(&ICON_MEMO) = None;
}

fn frame(tree: UiNode, tooltip: Value) -> Vec<Op> {
    vec![
        Op::BarVisible { visible: true },
        Op::BarRender { tree },
        Op::BarTooltip { value: tooltip },
    ]
}

fn hidden() -> Vec<Op> {
    vec![
        Op::BarVisible { visible: false },
        Op::BarTooltip { value: Value::Null },
    ]
}

fn container(vertical: bool, children: Vec<UiNode>) -> UiNode {
    let props = Props::new()
        .int("gap", CONTAINER_GAP)
        .text("align", "center")
        .text("justify", "center");
    if vertical {
        ui::column(props, children)
    } else {
        ui::row(props, children)
    }
}

fn image(path: &str) -> UiNode {
    ui::node(
        "image",
        Props::new()
            .text("path", path.to_owned())
            .int("width", IMAGE_SIZE)
            .int("height", IMAGE_SIZE)
            .text("fit", "contain"),
        Vec::new(),
    )
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process;
    use std::sync::{Mutex, MutexGuard};

    use super::*;
    use crate::test_support::{
        TEST_SERIAL, bar_context, context, render_tree, tooltip_text,
        tooltip_value,
    };

    fn stats(review: i64) -> Stats {
        Stats {
            new: 3,
            learning: 2,
            review,
        }
    }

    // Serializes tests that share the process-wide memos, and empties both
    // so each test starts from a miss.
    struct SerialGuard {
        _hold: MutexGuard<'static, ()>,
    }

    impl SerialGuard {
        fn new() -> Self {
            let guard = lock(&TEST_SERIAL);
            clear_frame_cache();
            clear_icon_cache();
            Self { _hold: guard }
        }
    }

    #[test]
    fn test_hidden_complete_render_clears_tooltip() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({ "hide_on_complete": true }));
        let ops = ops(&ctx, Some(&Stats::default()), None);
        assert!(matches!(ops[0], Op::BarVisible { visible: false }));
        assert!(matches!(ops[1], Op::BarTooltip { value: Value::Null }));
    }

    #[test]
    fn test_error_keeps_widget_visible_on_complete() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({ "hide_on_complete": true }));
        let ops = ops(
            &ctx,
            Some(&Stats::default()),
            Some("ranki is not installed or not on PATH"),
        );
        assert!(matches!(ops[0], Op::BarVisible { visible: true }));
        assert_eq!(render_tree(&ops)["children"][0]["kind"], "glyph");
        assert!(
            tooltip_text(&ops)
                .contains("ranki is not installed or not on PATH")
        );
    }

    #[test]
    fn test_complete_render_uses_check_glyph() {
        let _serial = SerialGuard::new();
        let ctx = context(
            json!({ "follow_accent": false }),
            json!({ "bar": { "vertical": true } }),
        );
        let ops = ops(&ctx, Some(&Stats::default()), None);
        let tree = render_tree(&ops);
        assert_eq!(tree["kind"], "column");
        assert_eq!(tree["children"][0]["kind"], "glyph");
        assert_eq!(tree["children"][0]["props"]["name"], "check");
        let text = tooltip_text(&ops);
        assert!(text.contains("Reviews due now"), "{text}");
        assert!(text.contains("Learning due now"), "{text}");
        assert!(!text.contains("Waiting for ranki data"), "{text}");
        let rows = tooltip_value(&ops);
        assert_eq!(rows.as_array().map(Vec::len), Some(3));
        assert_eq!(rows[2]["key"], "New due now");
        assert_eq!(rows[2]["value"], "0");
    }

    #[test]
    fn test_incomplete_render_hides_parts() {
        let _serial = SerialGuard::new();
        let ctx =
            bar_context(json!({ "hide_icon": true, "follow_accent": false }));
        let ops = ops(&ctx, Some(&stats(3)), None);
        let tree = render_tree(&ops);
        assert_eq!(tree["children"].as_array().map(Vec::len), Some(1));
        assert_eq!(tree["children"][0]["kind"], "label");
        assert_eq!(tree["children"][0]["props"]["text"], "8");
        assert_eq!(tooltip_value(&ops)[2]["value"], "3");
    }

    #[test]
    fn test_waiting_render_shows_placeholder() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({}));
        let ops = ops(&ctx, None, None);
        assert!(matches!(ops[0], Op::BarVisible { visible: true }));
        assert!(tooltip_text(&ops).contains("Waiting for ranki data"));
    }
    #[test]
    fn test_unchanged_render_returns_no_ops() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({}));
        let first = ops(&ctx, Some(&stats(3)), None);
        assert!(!first.is_empty());
        let second = ops(&ctx, Some(&stats(3)), None);
        assert!(second.is_empty());
        let changed = ops(&ctx, Some(&stats(4)), None);
        assert!(!changed.is_empty());
    }

    #[test]
    fn test_hidden_render_repeats_as_no_ops() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({ "hide_on_complete": true }));
        let hidden_stats = Stats::default();
        let first = ops(&ctx, Some(&hidden_stats), None);
        assert!(!first.is_empty());
        let second = ops(&ctx, Some(&hidden_stats), None);
        assert!(second.is_empty());
        let mut loaded = bar_context(json!({ "hide_on_complete": true }));
        loaded.payload = json!({ "source": "load" });
        let on_load = ops(&loaded, Some(&hidden_stats), None);
        assert!(!on_load.is_empty());
        let shown = ops(&ctx, Some(&stats(3)), None);
        assert!(!shown.is_empty());
    }

    #[test]
    fn test_both_hidden_render_repeats_as_no_ops() {
        let _serial = SerialGuard::new();
        let ctx = bar_context(json!({ "hide_icon": true, "hide_text": true }));
        let first = ops(&ctx, Some(&stats(3)), None);
        assert!(!first.is_empty());
        let second = ops(&ctx, Some(&stats(3)), None);
        assert!(second.is_empty());
    }

    #[test]
    fn test_accent_icon_and_label_follow_primary() {
        let _serial = SerialGuard::new();
        let _icon = IconGuard::new();
        clear_icon_cache();
        let accent = "#123456";
        let plugin_dir =
            env::temp_dir().join(format!("banki-icon-{}", process::id()));
        assert!(fs::create_dir_all(plugin_dir.join("assets")).is_ok());
        let source = format!("<svg fill=\"{ICON_FILL}\"/>");
        assert!(
            fs::write(plugin_dir.join(ICON_SOURCE), source.as_bytes()).is_ok()
        );
        let ctx = context(
            json!({}),
            json!({
                "pluginDir": plugin_dir.to_string_lossy(),
                "colors": { "primary": accent },
                "bar": { "vertical": false },
            }),
        );
        let ops = ops(&ctx, Some(&stats(3)), None);
        let tree = render_tree(&ops);
        let expected = ctx.data_dir.join("anki-123456.svg");
        assert_eq!(
            tree["children"][0]["props"]["path"].as_str(),
            Some(expected.to_string_lossy().as_ref())
        );
        let tinted = source.replace(ICON_FILL, accent);
        assert_eq!(
            fs::read_to_string(&expected).as_deref().ok(),
            Some(tinted.as_str())
        );
        assert_eq!(
            tree["children"][1]["props"]["color"].as_str(),
            Some(ACCENT_ROLE)
        );
        clear_icon_cache();
    }

    #[test]
    fn test_non_hex_accent_uses_the_bundled_icon() {
        let _serial = SerialGuard::new();
        let _icon = IconGuard::new();
        clear_icon_cache();
        let plugin_dir =
            env::temp_dir().join(format!("banki-accent-{}", process::id()));
        assert!(fs::create_dir_all(plugin_dir.join("assets")).is_ok());
        assert!(
            fs::write(
                plugin_dir.join(ICON_SOURCE),
                format!("<svg fill=\"{ICON_FILL}\"/>")
            )
            .is_ok()
        );
        for accent in ["primary", "", "../../evil", "#80c2ee", "##123456"] {
            let ctx = context(
                json!({}),
                json!({
                    "pluginDir": plugin_dir.to_string_lossy(),
                    "colors": { "primary": accent },
                    "bar": { "vertical": false },
                }),
            );
            let ops = ops(&ctx, Some(&stats(3)), None);
            let tree = render_tree(&ops);
            assert_eq!(
                tree["children"][0]["props"]["path"].as_str(),
                Some(ICON_SOURCE),
                "accent {accent:?}"
            );
            assert!(
                !ctx.data_dir
                    .join(format!(
                        "anki-{}.svg",
                        accent.trim_start_matches('#')
                    ))
                    .exists(),
                "accent {accent:?} wrote a tinted file"
            );
        }
    }

    /// Serializes the icon tests: the tint memo is process-wide, so two
    /// tests rendering accent icons at once would race on it.
    static ICON_SERIAL: Mutex<()> = Mutex::new(());

    /// Holds the icon test lock and empties the tint memo around a test,
    /// since the memo outlives one context.
    struct IconGuard {
        _serial: MutexGuard<'static, ()>,
    }

    impl IconGuard {
        fn new() -> Self {
            let serial = lock(&ICON_SERIAL);
            clear_icon_cache();
            Self { _serial: serial }
        }
    }

    impl Drop for IconGuard {
        fn drop(&mut self) {
            clear_icon_cache();
        }
    }

    /// The whole op list as one comparable string.
    fn op_shape(ops: &[Op]) -> String {
        serde_json::to_value(ops).expect("ops").to_string()
    }

    fn shape_for(stats: &Stats, config: Value) -> String {
        clear_frame_cache();
        let ctx = bar_context(config);
        op_shape(&ops(&ctx, Some(stats), None))
    }

    #[test]
    fn prop_legacy_include_new_never_changes_render() {
        let _serial = SerialGuard::new();
        for code in 0_usize..32 {
            check_legacy_case(code);
        }
    }

    fn check_legacy_case(code: usize) {
        let stats = legacy_stats(code.div_euclid(8));
        let config = |include_new| legacy_config(code, include_new);
        let baseline = shape_for(&stats, config(None));
        let off = shape_for(&stats, config(Some(false)));
        let on = shape_for(&stats, config(Some(true)));
        assert_eq!(off, baseline);
        assert_eq!(on, baseline);
        check_legacy_badge(&stats, code, &baseline);
    }

    fn legacy_stats(index: usize) -> Stats {
        [
            Stats {
                new: 0,
                learning: 0,
                review: 0,
            },
            Stats {
                new: 1,
                learning: 0,
                review: 10,
            },
            Stats {
                new: 3,
                learning: 2,
                review: 3,
            },
            Stats {
                new: i64::MAX,
                learning: 1,
                review: 1,
            },
        ][index]
            .clone()
    }

    /// One sweep case's hide switches, decoded from its low three bits:
    /// `hide_text`, `hide_icon`, `hide_on_complete`.
    fn legacy_config(code: usize, include_new: Option<bool>) -> Value {
        let mut config = json!({
            "hide_on_complete": code.div_euclid(4).rem_euclid(2) == 1,
            "hide_icon": code.div_euclid(2).rem_euclid(2) == 1,
            "hide_text": code.rem_euclid(2) == 1,
        });
        if let Some(value) = include_new {
            config["include_new"] = json!(value);
        }
        config
    }

    fn check_legacy_badge(stats: &Stats, code: usize, shape: &str) {
        let due = stats
            .new
            .saturating_add(stats.learning)
            .saturating_add(stats.review);
        let hide_complete = code.div_euclid(4).rem_euclid(2) == 1;
        let hide_icon = code.div_euclid(2).rem_euclid(2) == 1;
        let hide_text = code.rem_euclid(2) == 1;
        assert_eq!(
            shape.contains("\"name\":\"check\""),
            due == 0 && !hide_complete
        );
        assert_eq!(
            shape.contains(&format!("\"text\":\"{due}\"")),
            due > 0 && !hide_text
        );
        assert_eq!(
            shape.contains("\"op\":\"bar_visible\",\"visible\":false"),
            (due == 0 && hide_complete) || (due > 0 && hide_icon && hide_text)
        );
    }

    #[test]
    fn prop_icon_falls_back_to_bundled_source_when_it_cannot_tint() {
        let _serial = SerialGuard::new();
        let _icon = IconGuard::new();
        for code in 0_usize..2 {
            check_icon_fault(code);
        }
    }

    fn check_icon_fault(code: usize) {
        let accent = format!("#12345{code}");
        let dir = env::temp_dir()
            .join(format!("banki-icon-fault-{}-{code}", process::id()));
        assert!(fs::create_dir_all(&dir).is_ok());
        let _ = fs::remove_file(dir.join(ICON_SOURCE));
        let fault = match code {
            0 => icon_path(&fault_context(None, &accent)),
            _ => icon_path(&fault_context(Some(&dir), &accent)),
        };
        assert_eq!(fault, ICON_SOURCE);
        let source = format!("<svg fill=\"{ICON_FILL}\"/>");
        assert!(fs::create_dir_all(dir.join("assets")).is_ok());
        assert!(fs::write(dir.join(ICON_SOURCE), source.as_bytes()).is_ok());
        // A failed tint is memoized, so the same accent keeps the bundled
        // icon until the palette changes.
        assert_eq!(icon_path(&fault_context(Some(&dir), &accent)), ICON_SOURCE);
        let recovered = "#123452";
        let ctx = fault_context(Some(&dir), recovered);
        let expected = ctx.data_dir.join("anki-123452.svg");
        assert_eq!(icon_path(&ctx), expected.to_string_lossy().into_owned());
        assert_eq!(
            fs::read_to_string(&expected).as_deref().ok(),
            Some(source.replace(ICON_FILL, recovered).as_str())
        );
    }

    fn fault_context(dir: Option<&Path>, accent: &str) -> Context {
        let host = dir.map_or_else(
            || {
                json!({
                    "colors": { "primary": accent },
                    "bar": { "vertical": false },
                })
            },
            |found_dir| {
                json!({
                    "pluginDir": found_dir.to_string_lossy(),
                    "colors": { "primary": accent },
                    "bar": { "vertical": false },
                })
            },
        );
        context(json!({}), host)
    }

    fn icon_path(ctx: &Context) -> String {
        clear_frame_cache();
        let rendered = ops(ctx, Some(&stats(3)), None);
        render_tree(&rendered)["children"][0]["props"]["path"]
            .as_str()
            .expect("icon path")
            .to_owned()
    }
}
