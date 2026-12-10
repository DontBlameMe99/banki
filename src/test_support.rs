use std::env;
use std::fs;
use std::process;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use noctalia_rs::compat::Parts;
use noctalia_rs::{Context, Op};
use serde_json::{Value, json};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Serializes tests that share the process-wide state and frame memos.
pub static TEST_SERIAL: Mutex<()> = Mutex::new(());

pub fn render_tree(ops: &[Op]) -> Value {
    for op in ops {
        if let Op::BarRender { tree } = op {
            return serde_json::to_value(tree).expect("render tree");
        }
    }
    panic!("render op");
}

pub fn tooltip_value(ops: &[Op]) -> Value {
    for op in ops {
        if let Op::BarTooltip { value } = op {
            return value.clone();
        }
    }
    panic!("tooltip op");
}

pub fn tooltip_text(ops: &[Op]) -> String {
    tooltip_value(ops).to_string()
}

/// A render event with its own data dir and the plugin's real translations.
pub fn context(config: Value, host: Value) -> Context {
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir =
        env::temp_dir().join(format!("banki-test-{}-{unique}", process::id()));
    let _ = fs::create_dir_all(&dir);
    Context::new(
        Parts {
            entry: "banki".to_owned(),
            event: "render".to_owned(),
            payload: Value::Null,
            config,
            state: json!({}),
            host,
            data_dir: dir,
        },
        crate::plugin_with_translations().translations_value(),
    )
}

/// A horizontal-bar context, which is what most tests render against.
pub fn bar_context(config: Value) -> Context {
    context(config, json!({ "bar": { "vertical": false } }))
}
