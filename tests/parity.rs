//! Real-host parity for the emitted plugin.
//!
//! This starts a private headless Umbriel compositor and the real Noctalia
//! shell, installs `banki/`, runs the widget against a stub `ranki`, and
//! captures the real bar. Every scenario declares its own bounds and checks
//! its own end goal against raw data, so this test only owns the suite budget
//! and the status of each run. It is ignored by default because it needs the
//! host commands on `PATH` and a Linux Wayland host.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::time::{Duration, Instant};

const SUITE_BUDGET: Duration = Duration::from_secs(300);
const SCENARIO_TIMEOUT_SECS: &str = "60";

/// Every stub records its arguments in the plugin data directory, so the
/// scenario can check what the widget actually asked ranki to do.
const LOG: &str = r#"d="${XDG_STATE_HOME:-$HOME/.local/state}/noctalia/plugins/data/dontblameme/banki"
mkdir -p "$d" 2>/dev/null
printf '%s\n' "$*" >> "$d/ranki.log" 2>/dev/null
"#;

const SUCCESS: &str = "printf '%s\\n' 'new=1 learning=2 review=3 total=10'\n";
const CLEAR: &str = "printf '%s\\n' 'new=0 learning=0 review=0 total=10'\n";
const ERROR: &str = "printf '%s\\n' 'ranki exploded' >&2\nexit 1\n";
const GARBAGE: &str = "printf '%s\\n' 'not a stats line'\n";
const EMPTY_ERROR: &str = "exit 1\n";
const TRUNCATED: &str = "head -c 2000000 /dev/zero | tr '\\0' a\n";
const LIFECYCLE: &str = r#"dir=$(dirname "$0")
n=$(cat "$dir/calls" 2>/dev/null || echo 0)
n=$((n+1))
echo "$n" > "$dir/calls"
case "$n" in
1) printf '%s\n' 'new=1 learning=2 review=3 total=10' ;;
2) printf '%s\n' 'ranki exploded' >&2; exit 1 ;;
*) printf '%s\n' 'new=4 learning=0 review=0 total=10' ;;
esac
"#;
const REFRESH: &str = r#"dir=$(dirname "$0")
now=$(date +%s)
if [ ! -f "$dir/start" ]; then echo "$now" > "$dir/start"; fi
start=$(cat "$dir/start")
if [ $((now - start)) -ge 4 ]; then
  printf '%s\n' 'new=5 learning=0 review=0 total=10'
else
  printf '%s\n' 'new=0 learning=0 review=0 total=10'
fi
"#;

fn run(name: &str, body: Option<&str>) {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bin");
    let fixture_text = fixture.to_string_lossy().into_owned();
    let base = env::var("PATH").unwrap_or_default();
    let path_base = base
        .split(':')
        .filter(|part| *part != fixture_text.as_str())
        .collect::<Vec<_>>()
        .join(":");
    let dir =
        env::temp_dir().join(format!("banki-parity-{}-{name}", process::id()));
    let _ = fs::remove_dir_all(&dir);
    let created = fs::create_dir_all(&dir).is_ok();
    assert!(created, "could not create the parity bin directory");
    let path = if let Some(body) = body {
        let binary = dir.join("ranki");
        let written =
            fs::write(&binary, format!("#!/bin/sh\n{LOG}{body}")).is_ok();
        assert!(written, "could not write the ranki stub");
        if let Ok(metadata) = fs::metadata(&binary) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o755);
            let _ = fs::set_permissions(&binary, permissions);
        }
        format!("{}:{path_base}", dir.display())
    } else {
        path_base
    };
    let scenario = format!("scenarios/{name}.json");
    let out = format!("target/parity/{name}");
    let trace = format!("target/parity/{name}.trace.json");
    let ok = Command::new("timeout")
        .args([
            SCENARIO_TIMEOUT_SECS,
            "noctalia-harness",
            "parity",
            &scenario,
            "--out",
            &out,
            "--trace",
            &trace,
        ])
        .env("PATH", path)
        .status()
        .is_ok_and(|status| status.success());
    let _ = fs::remove_dir_all(&dir);
    assert!(ok, "{name} parity run failed");
}

#[test]
#[ignore = "needs umbriel, noctalia, grim, dbus-run-session, and noctalia-harness"]
fn real_host_parity() {
    let cases: [(&str, Option<&str>); 16] = [
        ("banki", Some(SUCCESS)),
        ("banki-clear", Some(CLEAR)),
        ("banki-hidden", Some(CLEAR)),
        ("banki-error", Some(ERROR)),
        ("banki-waiting", None),
        ("banki-icon-hidden", Some(SUCCESS)),
        ("banki-text-hidden", Some(SUCCESS)),
        ("banki-both-hidden", Some(SUCCESS)),
        ("banki-accent-off", Some(SUCCESS)),
        ("banki-complete-shown", Some(SUCCESS)),
        ("banki-error-hidden", Some(ERROR)),
        ("banki-lifecycle", Some(LIFECYCLE)),
        ("banki-refresh", Some(REFRESH)),
        ("banki-invalid-stdout", Some(GARBAGE)),
        ("banki-empty-stderr", Some(EMPTY_ERROR)),
        ("banki-truncated", Some(TRUNCATED)),
    ];
    let start = Instant::now();
    for (name, stub) in cases {
        assert!(
            start.elapsed() < SUITE_BUDGET,
            "the parity suite exceeded its budget"
        );
        run(name, stub);
    }
}
