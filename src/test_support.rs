use std::env;
use std::fs;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ranki::{Error, Result, Runner};
use noctalia_rs::{Context, Op, Parts};
use serde_json::{Map, Value, json};

static NEXT: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
pub struct FakeRunner {
    stdout: Result<String>,
}

impl FakeRunner {
    pub fn output(text: impl Into<String>) -> Self {
        Self {
            stdout: Ok(text.into()),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            stdout: Err(Error::new(message)),
        }
    }
}

impl Runner for FakeRunner {
    fn stats(&self) -> Result<String> {
        self.stdout.clone()
    }
}

pub fn render_tree(ops: &[Op]) -> Value {
    for op in ops {
        if let Op::BarRender { tree } = op {
            return serde_json::to_value(tree).expect("render tree");
        }
    }
    panic!("render op");
}

pub fn tooltip_text(ops: &[Op]) -> String {
    for op in ops {
        if let Op::BarTooltip { value } = op {
            return value.to_string();
        }
    }
    panic!("tooltip op");
}

fn translations() -> Value {
    let mut root = Map::new();
    for (key, value) in crate::TRANSLATIONS {
        let mut node = &mut root;
        let mut parts = key.split('.');
        let leaf = parts.next_back().expect("translation key");
        for part in parts {
            let entry = node
                .entry(part)
                .or_insert_with(|| Value::Object(Map::new()));
            node = entry.as_object_mut().expect("translation object");
        }
        node.insert(leaf.to_owned(), Value::from(*value));
    }
    Value::Object(root)
}

/// A render event with an empty state and its own data dir.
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
        translations(),
    )
}
