//! Real-host parity for the emitted plugin.
//!
//! This starts a private headless Umbriel compositor and the real Noctalia
//! shell, installs `banki/`, runs the widget against a stub `ranki`, and
//! captures the real bar. It is ignored by default because it needs the host
//! commands on `PATH` and a Linux Wayland host.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{self, Command};

const SUCCESS: &str =
    "#!/bin/sh\nprintf '%s\\n' 'new=1 learning=2 review=3 total=10'\n";
const CLEAR: &str =
    "#!/bin/sh\nprintf '%s\\n' 'new=0 learning=0 review=0 total=10'\n";
const ERROR: &str = "#!/bin/sh\nprintf '%s\\n' 'ranki exploded' >&2\nexit 1\n";
const GARBAGE: &str = "#!/bin/sh\nprintf '%s\\n' 'not a stats line'\n";
const EMPTY_ERROR: &str = "#!/bin/sh\nexit 1\n";
const TRUNCATED: &str = "#!/bin/sh\nhead -c 2000000 /dev/zero | tr '\\0' a\n";
const LIFECYCLE: &str = r#"#!/bin/sh
dir=$(dirname "$0")
n=$(cat "$dir/calls" 2>/dev/null || echo 0)
n=$((n+1))
echo "$n" > "$dir/calls"
case "$n" in
1) printf '%s\n' 'new=1 learning=2 review=3 total=10' ;;
2) printf '%s\n' 'ranki exploded' >&2; exit 1 ;;
*) printf '%s\n' 'new=4 learning=0 review=0 total=10' ;;
esac
"#;
const REFRESH: &str = r#"#!/bin/sh
dir=$(dirname "$0")
now=$(date +%s)
if [ ! -f "$dir/start" ]; then echo "$now" > "$dir/start"; fi
start=$(cat "$dir/start")
if [ $((now - start)) -ge 4 ]; then
  printf '%s\n' 'new=5 learning=0 review=0 total=10'
else
  printf '%s\n' 'new=0 learning=0 review=0 total=10'
fi
"#;

fn run(name: &str, stub: Option<&str>) {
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
    let path = if let Some(script) = stub {
        let binary = dir.join("ranki");
        let written = fs::write(&binary, script).is_ok();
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
    let ok = Command::new("noctalia-harness")
        .args(["parity", &scenario, "--out", &out, "--trace", &trace])
        .env("PATH", path)
        .status()
        .is_ok_and(|status| status.success());
    let _ = fs::remove_dir_all(&dir);
    assert!(ok, "{name} parity run failed");
}

#[test]
#[ignore = "needs umbriel, noctalia, grim, dbus-run-session, and noctalia-harness"]
fn real_host_parity() {
    run("banki", Some(SUCCESS));
    run("banki-clear", Some(CLEAR));
    run("banki-hidden", Some(CLEAR));
    run("banki-error", Some(ERROR));
    run("banki-waiting", None);
    run("banki-icon-hidden", Some(SUCCESS));
    run("banki-text-hidden", Some(SUCCESS));
    run("banki-both-hidden", Some(SUCCESS));
    run("banki-accent-off", Some(SUCCESS));
    run("banki-complete-shown", Some(SUCCESS));
    run("banki-error-hidden", Some(ERROR));
    run("banki-lifecycle", Some(LIFECYCLE));
    run("banki-refresh", Some(REFRESH));
    run("banki-invalid-stdout", Some(GARBAGE));
    run("banki-empty-stderr", Some(EMPTY_ERROR));
    run("banki-truncated", Some(TRUNCATED));
}
