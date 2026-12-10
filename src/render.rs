//! Turns the cached view into the bar ops one refresh emits.
//!
//! Every render decision lives here: which node the bar shows, and what the
//! tooltip lists. One rule governs all of them — an error never hides the last
//! known count. A failed sample keeps the previous number on the bar and only
//! appends the error to the tooltip; solely a widget that has never sampled
//! successfully falls back to the placeholder.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use noctalia_rs::ui::UiNode;
use noctalia_rs::{Context, Op, ui};
use serde_json::{Value, json};

use crate::ranki::Stats;
use crate::sync::lock;

/// Bundled icon, drawn untouched whenever the widget cannot be tinted.
const ICON_SOURCE: &str = "assets/indicator.svg";
/// Fill baked into `ICON_SOURCE`. It doubles as the label color when the widget
/// does not follow the accent, so icon and label match in that mode.
const ICON_FILL: &str = "#80C2EE";
/// Palette role the label color and the icon tint follow with the accent on.
const ACCENT_ROLE: &str = "primary";

/// Label text while no sample has succeeded yet.
const PLACEHOLDER: &str = "...";
/// Glyph, size, and color of the all-clear state.
const CHECK_GLYPH: &str = "check";
const CHECK_SIZE: i32 = 14;
const SUCCESS: &str = "#4CAF50";

/// Icon box size and the gap between the bar children.
const IMAGE_SIZE: i32 = 16;
const CONTAINER_GAP: i32 = 6;

/// The cached sample one refresh renders: the last successful stats, if any,
/// and the latest error, if any.
#[derive(Clone, Copy)]
pub struct View<'a> {
    stats: Option<&'a Stats>,
    error: Option<&'a str>,
}

impl<'a> View<'a> {
    /// Both halves come from `state` and stay independent of one another, so a
    /// failed refresh can still show the count it already had.
    pub const fn new(stats: Option<&'a Stats>, error: Option<&'a str>) -> Self {
        Self { stats, error }
    }
}

/// Bar ops for one refresh.
pub fn ops(ctx: &Context, view: View<'_>) -> Vec<Op> {
    let settings = Settings::read(ctx);
    let colors = Colors::read(ctx, &settings);
    let render = Render {
        ctx,
        colors,
        settings,
    };
    render.ops(view)
}

/// Display settings, read once per refresh.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the fields mirror the plugin settings read on each refresh"
)]
struct Settings {
    hide_icon: bool,
    hide_text: bool,
    hide_on_complete: bool,
    follow_accent: bool,
}

impl Settings {
    /// A key the host does not report falls back to its declared default.
    fn read(ctx: &Context) -> Self {
        Self {
            hide_icon: ctx.config_bool("hide_icon", false),
            hide_text: ctx.config_bool("hide_text", false),
            hide_on_complete: ctx.config_bool("hide_on_complete", false),
            follow_accent: ctx.config_bool("follow_accent", true),
        }
    }
}

/// Palette values the bar children render with.
///
/// `label` is either a role name or a hex fill; a role name is resolved by the
/// host at draw time and a hex is drawn as written.
struct Colors {
    label: &'static str,
    icon: String,
}

impl Colors {
    /// Accent-tinted label and icon with the accent on, the bundled fill with
    /// it off.
    fn read(ctx: &Context, settings: &Settings) -> Self {
        if !settings.follow_accent {
            return Self {
                label: ICON_FILL,
                icon: ICON_SOURCE.to_owned(),
            };
        }
        let accent = ctx
            .color(ACCENT_ROLE)
            .and_then(Value::as_str)
            .unwrap_or(ICON_FILL);
        Self {
            label: ACCENT_ROLE,
            icon: ICONS.path(ctx, accent),
        }
    }
}

/// Memo for the tinted icon, shared by every refresh of this process.
static ICONS: IconCache = IconCache::new();

/// Single-entry memo of the SVG written for the last accent, so a refresh only
/// rewrites the file when the palette changed.
struct IconCache {
    last: Mutex<Option<(String, String)>>,
}

impl IconCache {
    const fn new() -> Self {
        Self {
            last: Mutex::new(None),
        }
    }

    /// Path of the icon tinted with `accent`.
    ///
    /// The bundled source is returned untouched for `ICON_FILL` in any
    /// letter case, for an accent that is not a `#` hex color, and whenever
    /// the host has no `pluginDir` or the tinted copy cannot be written, so
    /// the bar always has an image to draw. A failed tint is memoized like
    /// a successful one, so a refresh retries only when the palette
    /// changes instead of failing a read and a write on every render. The
    /// lock is held across the read and the write: two refreshes must not
    /// interleave on the same file.
    fn path(&self, ctx: &Context, accent: &str) -> String {
        if accent.eq_ignore_ascii_case(ICON_FILL) || !is_hex_color(accent) {
            return ICON_SOURCE.to_owned();
        }
        let mut memo = lock(&self.last);
        if let Some((last, path)) = memo.as_ref()
            && last == accent
        {
            return path.clone();
        }
        let path =
            Self::tinted(ctx, accent).unwrap_or_else(|| ICON_SOURCE.to_owned());
        *memo = Some((accent.to_owned(), path.clone()));
        path
    }

    /// Writes `ICON_SOURCE` with every `ICON_FILL` occurrence replaced by
    /// `accent`, named after the accent, into the widget data dir.
    fn tinted(ctx: &Context, accent: &str) -> Option<String> {
        let dir = ctx.host("pluginDir").and_then(Value::as_str)?;
        let source =
            fs::read_to_string(Path::new(dir).join(ICON_SOURCE)).ok()?;
        let name = format!("anki-{}.svg", accent.trim_start_matches('#'));
        let path = ctx.data_dir.join(name);
        fs::write(&path, source.replace(ICON_FILL, accent)).ok()?;
        Some(path.to_string_lossy().into_owned())
    }

    /// Forgets the memo so the next refresh writes the icon again.
    #[cfg(test)]
    fn clear(&self) {
        *lock(&self.last) = None;
    }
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

/// Render context for one refresh: what the ops are built from.
struct Render<'a> {
    ctx: &'a Context,
    colors: Colors,
    settings: Settings,
}

impl Render<'_> {
    /// The bar ops for `view`: placeholder while waiting, hidden or a check
    /// glyph when nothing is due, else the count. An error only adds a tooltip
    /// row, so it never hides a count already known.
    fn ops(&self, view: View<'_>) -> Vec<Op> {
        match view.stats {
            None => self.waiting(view.error),
            Some(stats)
                if stats.due() == 0
                    && self.settings.hide_on_complete
                    && view.error.is_none() =>
            {
                hidden()
            }
            Some(stats) if stats.due() == 0 => self.complete(stats, view.error),
            Some(stats) => self.counts(stats, view.error),
        }
    }

    /// Placeholder label before the first successful sample. An error still
    /// reaches the tooltip, so a failure before any count is not silent.
    fn waiting(&self, error: Option<&str>) -> Vec<Op> {
        let tree = container(
            self.ctx,
            vec![
                image(&self.colors.icon),
                ui::label(json!({ "text": PLACEHOLDER })),
            ],
        );
        frame(tree, self.tooltip(None, error))
    }

    /// The due count, with the icon and the label each hidden on request.
    /// Hiding both leaves nothing to draw, so the widget hides entirely
    /// instead of showing an empty container.
    fn counts(&self, stats: &Stats, error: Option<&str>) -> Vec<Op> {
        if self.settings.hide_icon && self.settings.hide_text {
            return hidden();
        }
        let mut children = Vec::with_capacity(2);
        if !self.settings.hide_icon {
            children.push(image(&self.colors.icon));
        }
        if !self.settings.hide_text {
            children.push(ui::label(json!({
                "text": stats.due().to_string(),
                "color": self.colors.label,
            })));
        }

        frame(
            container(self.ctx, children),
            self.tooltip(Some(stats), error),
        )
    }

    /// The all-clear glyph, shown while the bar is not hidden on completion.
    fn complete(&self, stats: &Stats, error: Option<&str>) -> Vec<Op> {
        let tree = container(
            self.ctx,
            vec![ui::node(
                "glyph",
                json!({
                    "name": CHECK_GLYPH,
                    "size": CHECK_SIZE,
                    "color": SUCCESS,
                }),
                Vec::new(),
            )],
        );
        frame(tree, self.tooltip(Some(stats), error))
    }

    /// Row list for the tooltip, or the single waiting line when there is
    /// nothing to report.
    fn tooltip(&self, stats: Option<&Stats>, error: Option<&str>) -> Value {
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
            return json!(self.ctx.tr("tooltip.waiting", &[]));
        }
        Value::Array(
            rows.into_iter()
                .map(|(key, value)| {
                    json!({ "key": self.ctx.tr(key, &[]), "value": value })
                })
                .collect(),
        )
    }
}

/// The ops every visible refresh emits: the bar shows `tree`, the tooltip
/// shows `tooltip`.
fn frame(tree: UiNode, tooltip: Value) -> Vec<Op> {
    vec![
        Op::BarVisible { visible: true },
        Op::BarRender { tree },
        Op::BarTooltip { value: tooltip },
    ]
}

/// No widget at all: invisible, with the tooltip cleared.
fn hidden() -> Vec<Op> {
    vec![
        Op::BarVisible { visible: false },
        Op::BarTooltip { value: Value::Null },
    ]
}

/// Centers `children` and lays them out along the bar's own axis.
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

/// The bar icon at the size the container expects.
fn image(path: &str) -> UiNode {
    ui::node(
        "image",
        json!({
            "path": path,
            "width": IMAGE_SIZE,
            "height": IMAGE_SIZE,
            "fit": "contain",
        }),
        Vec::new(),
    )
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process;

    use super::*;
    use crate::test_support::{context, render_tree, tooltip_text};

    /// Empties the icon memo around a test, since it outlives one context.
    struct IconGuard;

    impl IconGuard {
        fn new() -> Self {
            ICONS.clear();
            Self
        }
    }

    impl Drop for IconGuard {
        fn drop(&mut self) {
            ICONS.clear();
        }
    }

    fn render(ctx: &Context) -> Render<'_> {
        let settings = Settings::read(ctx);
        let colors = Colors::read(ctx, &settings);
        Render {
            ctx,
            colors,
            settings,
        }
    }

    fn stats(review: i64) -> Stats {
        Stats {
            new: 3,
            learning: 2,
            review,
        }
    }

    #[test]
    fn test_hidden_complete_render_clears_tooltip() {
        let ctx = context(
            json!({ "hide_on_complete": true }),
            json!({ "bar": { "vertical": false } }),
        );

        let ops = ops(&ctx, View::new(Some(&Stats::default()), None));

        assert!(matches!(ops[0], Op::BarVisible { visible: false }));
        assert!(matches!(ops[1], Op::BarTooltip { value: Value::Null }));
    }

    #[test]
    fn test_error_keeps_widget_visible_on_complete() {
        let ctx = context(
            json!({ "hide_on_complete": true }),
            json!({ "bar": { "vertical": false } }),
        );

        let ops = ops(
            &ctx,
            View::new(
                Some(&Stats::default()),
                Some("ranki is not installed or not on PATH"),
            ),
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

        let ops = ops(&ctx, View::new(Some(&Stats::default()), None));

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
        let ctx = context(
            json!({ "hide_icon": true, "follow_accent": false }),
            json!({ "bar": { "vertical": false } }),
        );

        let ops = ops(&ctx, View::new(Some(&stats(3)), None));

        let tree = render_tree(&ops);
        assert_eq!(tree["children"].as_array().map(Vec::len), Some(1));
        assert_eq!(tree["children"][0]["kind"], "label");
    }

    #[test]
    fn test_waiting_render_shows_placeholder() {
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));

        let ops = ops(&ctx, View::new(None, None));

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
        let ops = ops(&ctx, View::new(Some(&stats(3)), None));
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
    fn test_new_cards_are_counted_even_with_legacy_setting_off() {
        let ctx = context(
            json!({ "include_new": false }),
            json!({ "bar": { "vertical": false } }),
        );
        let current = Stats {
            new: 1,
            learning: 0,
            review: 10,
        };

        let ops = ops(&ctx, View::new(Some(&current), None));

        assert_eq!(render_tree(&ops)["children"][1]["props"]["text"], "11");
    }

    #[test]
    fn test_tooltip_lists_new() {
        let ctx = context(json!({}), Value::Null);
        let rows = render(&ctx).tooltip(Some(&stats(3)), None);

        assert_eq!(rows.as_array().map(Vec::len), Some(3));
        assert_eq!(rows[0]["key"], "Reviews due now");
        assert_eq!(rows[2]["key"], "New due now");
        assert_eq!(rows[2]["value"], "3");
        let text = rows.to_string();
        assert!(!text.contains("Completed today"));
        assert!(!text.contains("Total today"));
    }

    #[test]
    fn test_hiding_icon_and_text_hides_the_widget() {
        let ctx = context(
            json!({ "hide_icon": true, "hide_text": true }),
            json!({ "bar": { "vertical": false } }),
        );

        let ops = ops(&ctx, View::new(Some(&stats(3)), None));

        assert!(matches!(ops[0], Op::BarVisible { visible: false }));
        assert!(!ops.iter().any(|op| matches!(op, Op::BarRender { .. })));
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
            let ops = ops(&ctx, View::new(Some(&stats(3)), None));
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
}
