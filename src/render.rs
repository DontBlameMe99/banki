use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use noctalia_rs::ui::UiNode;
use noctalia_rs::{Context, Op, ui};
use serde_json::{Value, json};

use crate::lock;
use crate::ranki::Stats;

const ICON_SOURCE: &str = "assets/anki.svg";
const ICON_FILL: &str = "#80C2EE";
const SUCCESS: &str = "#4CAF50";
const ACCENT_ROLE: &str = "primary";
const PLACEHOLDER: &str = "...";
const CHECK_GLYPH: &str = "check";
const CHECK_SIZE: i32 = 14;
const IMAGE_SIZE: i32 = 16;
const CONTAINER_GAP: i32 = 6;
const MS_PER_SECOND: u64 = 1000;
const DEFAULT_REFRESH_SECONDS: i64 = 600;
const MIN_REFRESH_SECONDS: i64 = 5;
const MIN_INTERVAL_MS: u64 = 1000;

static LAST_ICON: Mutex<Option<(String, String)>> = Mutex::new(None);

#[derive(Clone, Copy)]
pub struct View<'a> {
    stats: Option<&'a Stats>,
    error: Option<&'a str>,
}

impl<'a> View<'a> {
    pub const fn new(stats: Option<&'a Stats>, error: Option<&'a str>) -> Self {
        Self { stats, error }
    }
}

/// Bar ops for one refresh. An error keeps the last known count visible until
/// the next successful sample.
pub fn ops(ctx: &Context, view: View<'_>, started: Instant) -> Vec<Op> {
    let settings = Settings::read(ctx);
    let colors = Colors::read(ctx, &settings);
    let render = Render::new(ctx, colors, settings);
    let mut ops = body_ops(&render, view);
    ops.push(Op::SetInterval {
        ms: delay_ms(ctx, started),
    });
    ops
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "the fields mirror the plugin settings read on each refresh"
)]
struct Settings {
    include_new: bool,
    hide_icon: bool,
    hide_text: bool,
    hide_on_complete: bool,
    follow_accent: bool,
}

impl Settings {
    fn read(ctx: &Context) -> Self {
        Self {
            include_new: ctx.config_bool("include_new", false),
            hide_icon: ctx.config_bool("hide_icon", false),
            hide_text: ctx.config_bool("hide_text", false),
            hide_on_complete: ctx.config_bool("hide_on_complete", false),
            follow_accent: ctx.config_bool("follow_accent", true),
        }
    }
}

struct Render<'a> {
    ctx: &'a Context,
    colors: Colors,
    settings: Settings,
}

impl<'a> Render<'a> {
    const fn new(ctx: &'a Context, colors: Colors, settings: Settings) -> Self {
        Self {
            ctx,
            colors,
            settings,
        }
    }

    fn waiting(&self, error: Option<&str>) -> Vec<Op> {
        vec![
            Op::BarVisible { visible: true },
            Op::BarRender {
                tree: container(
                    self.ctx,
                    vec![
                        image(&self.colors.icon),
                        ui::label(json!({ "text": PLACEHOLDER })),
                    ],
                ),
            },
            Op::BarTooltip {
                value: self.tooltip(None, error),
            },
        ]
    }

    fn counts(&self, current: Counts<'_>) -> Vec<Op> {
        let Counts { stats, error } = current;
        let mut children = Vec::with_capacity(2);
        if !self.settings.hide_icon {
            children.push(image(&self.colors.icon));
        }
        if !self.settings.hide_text {
            children.push(ui::label(json!({
                "text": stats.due(self.settings.include_new).to_string(),
                "color": self.colors.label,
            })));
        }

        vec![
            Op::BarVisible { visible: true },
            Op::BarRender {
                tree: container(self.ctx, children),
            },
            Op::BarTooltip {
                value: self.tooltip(Some(stats), error),
            },
        ]
    }

    fn complete(&self, stats: &Stats, error: Option<&str>) -> Vec<Op> {
        vec![
            Op::BarVisible { visible: true },
            Op::BarRender {
                tree: container(
                    self.ctx,
                    vec![ui::node(
                        "glyph",
                        json!({ "name": CHECK_GLYPH, "size": CHECK_SIZE, "color": SUCCESS }),
                        Vec::new(),
                    )],
                ),
            },
            Op::BarTooltip {
                value: self.tooltip(Some(stats), error),
            },
        ]
    }

    fn tooltip(
        &self,
        maybe_stats: Option<&Stats>,
        problem: Option<&str>,
    ) -> Value {
        let mut rows = Vec::new();
        if let Some(stats) = maybe_stats {
            rows.push(("tooltip.reviews", stats.review.to_string()));
            rows.push(("tooltip.learning", stats.learning.to_string()));
        }
        if let Some(stats) = maybe_stats.filter(|_| self.settings.include_new) {
            rows.push(("tooltip.new", stats.new.to_string()));
        }
        if let Some(error) = problem {
            rows.push(("tooltip.error", error.to_owned()));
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

#[derive(Clone, Copy)]
struct Counts<'a> {
    stats: &'a Stats,
    error: Option<&'a str>,
}

/// Label color as a role name and icon path, both from the palette when
/// `follow_accent` is on.
struct Colors {
    label: &'static str,
    icon: String,
}

impl Colors {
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
            icon: icon_path(ctx, accent),
        }
    }
}

fn body_ops(render: &Render<'_>, view: View<'_>) -> Vec<Op> {
    let settings = &render.settings;
    match view.stats {
        None => render.waiting(view.error),
        Some(current)
            if view.error.is_none()
                && current.due(settings.include_new) == 0
                && settings.hide_on_complete =>
        {
            hidden()
        }
        Some(current) if current.due(settings.include_new) == 0 => {
            render.complete(current, view.error)
        }
        Some(current) => render.counts(Counts {
            stats: current,
            error: view.error,
        }),
    }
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

/// Milliseconds until the next refresh, never below `MIN_INTERVAL_MS`.
fn delay_ms(ctx: &Context, started: Instant) -> u64 {
    let elapsed =
        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    refresh_period_ms(ctx)
        .saturating_sub(elapsed)
        .max(MIN_INTERVAL_MS)
}

fn refresh_period_ms(ctx: &Context) -> u64 {
    let seconds = ctx
        .config_str("refresh_seconds")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(DEFAULT_REFRESH_SECONDS)
        .max(MIN_REFRESH_SECONDS);
    u64::try_from(seconds)
        .unwrap_or_default()
        .saturating_mul(MS_PER_SECOND)
}

/// Path of an icon tinted with `accent`, written once per color.
fn icon_path(ctx: &Context, accent: &str) -> String {
    if accent == ICON_FILL {
        return ICON_SOURCE.to_owned();
    }
    let mut cache = lock(&LAST_ICON);
    if let Some((last, path)) = cache.as_ref()
        && last == accent
    {
        return path.clone();
    }
    let Some(path) = tinted_icon(ctx, accent) else {
        return ICON_SOURCE.to_owned();
    };
    *cache = Some((accent.to_owned(), path.clone()));
    path
}

fn tinted_icon(ctx: &Context, accent: &str) -> Option<String> {
    let dir = ctx.host("pluginDir").and_then(Value::as_str)?;
    let source = fs::read_to_string(Path::new(dir).join(ICON_SOURCE)).ok()?;
    let name = format!("anki-{}.svg", accent.trim_start_matches('#'));
    let path = ctx.data_dir.join(name);
    fs::write(&path, source.replace(ICON_FILL, accent)).ok()?;
    Some(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process;

    use super::*;
    use crate::test_support::{context, render_tree, tooltip_text};

    struct IconGuard;

    impl IconGuard {
        fn new() -> Self {
            *lock(&LAST_ICON) = None;
            Self
        }
    }

    impl Drop for IconGuard {
        fn drop(&mut self) {
            *lock(&LAST_ICON) = None;
        }
    }

    fn render(ctx: &Context) -> Render<'_> {
        let settings = Settings::read(ctx);
        let colors = Colors::read(ctx, &settings);
        Render::new(ctx, colors, settings)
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

        let ops = ops(
            &ctx,
            View::new(Some(&Stats::default()), None),
            Instant::now(),
        );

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
            Instant::now(),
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

        let ops = ops(
            &ctx,
            View::new(Some(&Stats::default()), None),
            Instant::now(),
        );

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

        let ops = ops(&ctx, View::new(Some(&stats(3)), None), Instant::now());

        let tree = render_tree(&ops);
        assert_eq!(tree["children"].as_array().map(Vec::len), Some(1));
        assert_eq!(tree["children"][0]["kind"], "label");
    }

    #[test]
    fn test_waiting_render_shows_placeholder() {
        let ctx = context(json!({}), json!({ "bar": { "vertical": false } }));

        let ops = ops(&ctx, View::new(None, None), Instant::now());

        assert!(matches!(ops[0], Op::BarVisible { visible: true }));
        assert_eq!(
            render_tree(&ops)["children"][1]["props"]["text"].as_str(),
            Some(PLACEHOLDER)
        );
        assert!(tooltip_text(&ops).contains("Waiting for ranki data"));
        assert!(matches!(ops.last(), Some(Op::SetInterval { .. })));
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
        let ops = ops(&ctx, View::new(Some(&stats(3)), None), Instant::now());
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
    fn test_tooltip_lists_new_only_when_included() {
        let included_ctx = context(json!({ "include_new": true }), Value::Null);
        let excluded_ctx = context(json!({}), Value::Null);
        let included = render(&included_ctx);
        let excluded = render(&excluded_ctx);

        let rows = included.tooltip(Some(&stats(3)), None);
        let fewer = excluded.tooltip(Some(&stats(3)), None);

        assert_eq!(rows.as_array().map(Vec::len), Some(3));
        assert_eq!(fewer.as_array().map(Vec::len), Some(2));
        assert_eq!(rows[0]["key"], "Reviews due now");
        assert_eq!(rows[2]["key"], "New (from ranki)");
        assert_eq!(rows[2]["value"], "3");
        let text = rows.to_string();
        assert!(!text.contains("Completed today"));
        assert!(!text.contains("Total today"));
    }

    #[test]
    fn test_refresh_period_clamps_short_values() {
        let short = context(json!({ "refresh_seconds": "1" }), Value::Null);
        let invalid = context(json!({ "refresh_seconds": "-10" }), Value::Null);
        let unset = context(json!({}), Value::Null);

        assert_eq!(refresh_period_ms(&short), 5_000);
        assert_eq!(refresh_period_ms(&invalid), 5_000);
        assert_eq!(refresh_period_ms(&unset), 600_000);
    }
}
