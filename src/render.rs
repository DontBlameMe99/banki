//! Turns the cached view into bar ops. An error never hides the last known
//! count: it only adds a tooltip row, and solely a widget that has never
//! sampled successfully falls back to the placeholder.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use noctalia_rs::ui::UiNode;
use noctalia_rs::{Context, Op, ui};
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
const CHECK_SIZE: i32 = 14;
const SUCCESS: &str = "#4CAF50";
const IMAGE_SIZE: i32 = 16;
const CONTAINER_GAP: i32 = 6;

pub fn ops(
    ctx: &Context,
    stats: Option<&Stats>,
    error: Option<&str>,
) -> Vec<Op> {
    let (label, icon) = if ctx.config_bool("follow_accent", true) {
        let accent = ctx
            .color(ACCENT_ROLE)
            .and_then(Value::as_str)
            .unwrap_or(ICON_FILL);
        (ACCENT_ROLE, tinted_icon(ctx, accent))
    } else {
        (ICON_FILL, ICON_SOURCE.to_owned())
    };
    let complete = stats.is_some_and(|current| current.due() == 0);
    if complete && error.is_none() && ctx.config_bool("hide_on_complete", false)
    {
        return hidden();
    }
    let children = match stats {
        None => vec![image(&icon), ui::label(json!({ "text": PLACEHOLDER }))],
        Some(current) if current.due() == 0 => {
            vec![ui::node(
                "glyph",
                json!({ "name": CHECK_GLYPH, "size": CHECK_SIZE, "color": SUCCESS }),
                Vec::new(),
            )]
        }
        Some(current) => {
            // Hiding both leaves nothing to draw, so hide the widget
            // instead of showing an empty container.
            if ctx.config_bool("hide_icon", false)
                && ctx.config_bool("hide_text", false)
            {
                return hidden();
            }
            let mut children = Vec::with_capacity(2);
            if !ctx.config_bool("hide_icon", false) {
                children.push(image(&icon));
            }
            if !ctx.config_bool("hide_text", false) {
                children.push(ui::label(json!({
                    "text": current.due().to_string(),
                    "color": label,
                })));
            }
            children
        }
    };
    frame(container(ctx, children), tooltip(ctx, stats, error))
}

fn tooltip(ctx: &Context, stats: Option<&Stats>, error: Option<&str>) -> Value {
    let mut rows = Vec::new();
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

fn container(ctx: &Context, children: Vec<UiNode>) -> UiNode {
    let vertical = ctx
        .host("bar.vertical")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let props =
        json!({ "gap": CONTAINER_GAP, "align": "center", "justify": "center" });
    if vertical {
        ui::column(props, children)
    } else {
        ui::row(props, children)
    }
}

fn image(path: &str) -> UiNode {
    ui::node(
        "image",
        json!({ "path": path, "width": IMAGE_SIZE, "height": IMAGE_SIZE, "fit": "contain" }),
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
        bar_context, context, render_tree, tooltip_text, tooltip_value,
    };

    fn stats(review: i64) -> Stats {
        Stats {
            new: 3,
            learning: 2,
            review,
        }
    }

    #[test]
    fn test_hidden_complete_render_clears_tooltip() {
        let ctx = bar_context(json!({ "hide_on_complete": true }));
        let ops = ops(&ctx, Some(&Stats::default()), None);
        assert!(matches!(ops[0], Op::BarVisible { visible: false }));
        assert!(matches!(ops[1], Op::BarTooltip { value: Value::Null }));
    }

    #[test]
    fn test_error_keeps_widget_visible_on_complete() {
        let ctx = bar_context(json!({ "hide_on_complete": true }));
        let ops = ops(
            &ctx,
            Some(&Stats::default()),
            Some("ranki is not installed or not on PATH"),
        );
        assert!(matches!(ops[0], Op::BarVisible { visible: true }));
        assert_eq!(render_tree(&ops)["children"][0]["kind"], "glyph");
        let text = tooltip_text(&ops);
        assert!(text.contains("Reviews due now"), "{text}");
        assert!(text.contains("Learning due now"), "{text}");
        assert!(
            text.contains("ranki is not installed or not on PATH"),
            "{text}"
        );
    }

    #[test]
    fn test_complete_render_uses_check_glyph() {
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
    }

    #[test]
    fn test_incomplete_render_hides_parts() {
        let ctx =
            bar_context(json!({ "hide_icon": true, "follow_accent": false }));
        let ops = ops(&ctx, Some(&stats(3)), None);
        let tree = render_tree(&ops);
        assert_eq!(tree["children"].as_array().map(Vec::len), Some(1));
        assert_eq!(tree["children"][0]["kind"], "label");
        assert_eq!(tree["children"][0]["props"]["text"], "8");
    }

    #[test]
    fn test_waiting_render_shows_placeholder() {
        let ctx = bar_context(json!({}));
        let ops = ops(&ctx, None, None);
        assert!(matches!(ops[0], Op::BarVisible { visible: true }));
        assert_eq!(
            render_tree(&ops)["children"][1]["props"]["text"].as_str(),
            Some(PLACEHOLDER)
        );
        assert!(tooltip_text(&ops).contains("Waiting for ranki data"));
        assert!(!ops.iter().any(|op| matches!(op, Op::SetInterval { .. })));
    }

    #[test]
    fn test_accent_icon_and_label_follow_primary() {
        let _icon = IconGuard::new();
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
    }

    #[test]
    fn test_tooltip_lists_new() {
        let ctx = context(json!({}), Value::Null);
        let ops = ops(&ctx, Some(&stats(3)), None);
        let rows = tooltip_value(&ops);
        assert_eq!(rows.as_array().map(Vec::len), Some(3));
        assert_eq!(rows[0]["key"], "Reviews due now");
        assert_eq!(rows[2]["key"], "New due now");
        assert_eq!(rows[2]["value"], "3");
        let text = rows.to_string();
        assert!(!text.contains("Completed today"));
        assert!(!text.contains("Total today"));
    }

    #[test]
    fn test_non_hex_accent_uses_the_bundled_icon() {
        let _icon = IconGuard::new();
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
        let ctx = bar_context(config);
        op_shape(&ops(&ctx, Some(stats), None))
    }

    #[test]
    fn prop_legacy_include_new_never_changes_render() {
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
        let rendered = ops(ctx, Some(&stats(3)), None);
        render_tree(&rendered)["children"][0]["props"]["path"]
            .as_str()
            .expect("icon path")
            .to_owned()
    }
}
