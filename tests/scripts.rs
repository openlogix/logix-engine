//! The Python samples in docs/scripts (docs/scripting.md): the client starts
//! the engine, calls a tool and turns a tool's error into EngineError. No
//! board or FPGA tools needed. Python must be there: the test fails without it.

use std::path::Path;
use std::process::Command;

const ENGINE: &str = env!("CARGO_BIN_EXE_logix-engine");

/// `python3`, or `python` where there's no `python3` (Windows).
fn python() -> &'static str {
    ["python3", "python"]
        .into_iter()
        .find(|p| {
            Command::new(p)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
        })
        .expect("Python 3 must be installed to test docs/scripts")
}

const CHECK: &str = r#"
import sys
from logix_engine import Engine, EngineError

engine_path, engine_folder = sys.argv[1], sys.argv[2]
with Engine(engine_path, engine_folder, args=["--no-auto-download"]) as engine:
    info = engine.call("get_engine_info")
    print("Logix Engine", info["engine_version"])
    try:
        engine.call("read_debug", session="no-such-session")
    except EngineError as error:
        print("error", error.category)
    else:
        sys.exit("read_debug of an unknown session didn't fail")
"#;

#[test]
fn sample_client_calls_tools_and_raises_tool_errors() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/scripts");
    let tmp = tempfile::tempdir().unwrap();
    let out = Command::new(python())
        .arg("-c")
        .arg(CHECK)
        .arg(ENGINE)
        .arg(tmp.path().join("engine-data"))
        .env("PYTHONPATH", &scripts)
        .env("PYTHONIOENCODING", "utf-8")
        .output()
        .expect("run Python");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    let mut lines = stdout.lines();
    assert!(
        lines
            .next()
            .is_some_and(|l| l.starts_with("Logix Engine 20")),
        "{stdout}"
    );
    assert_eq!(lines.next(), Some("error request"), "{stdout}");
}
