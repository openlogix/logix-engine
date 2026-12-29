//! Simulations of the code Wizards make (tests/wizards/README.md): each
//! folder of tests/wizards/ is a Wizard's, with its testbench,
//! `<wizard>_tb.sv`, and `cases.json`, the values to make its module with.
//! Its other files, such as a ROM's words, go next to the module.
//! Nothing here knows a particular Wizard. As in tests/build.rs, the tools
//! are downloaded once, to target/tmp/test-engine.
//!
//! The Wizards are those of the logix-catalog release this repo's remote
//! config names, what users of its channel get, or of a local catalog in
//! LOGIX_DEV_CATALOG_FOLDER, never the repo's catalog/ copy: that one
//! changes only by hand, so a Wizard broken since would go unnoticed.

#![allow(clippy::result_large_err)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use logix_engine::catalog;
use logix_engine::packages::{PackageManager, manifest, remote_config};
use logix_engine::progress::NoProgress;
use logix_engine::state::{self, EngineState};
use logix_engine::tools::{Call, run_wizard, test};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// The board a case without one is made for.
const BOARD: &str = "icesugar-1-5";

/// A Wizard's cases.json.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cases {
    cases: Vec<Case>,
}

/// One module to make and simulate.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    /// What it covers. Also its folder's name in target/tmp/wizards/<wizard>/.
    name: String,
    /// The board, when it matters.
    board: Option<String>,
    /// The Wizard's parameters; those left out take their defaults.
    #[serde(default)]
    parameters: BTreeMap<String, Value>,
    /// Macros for the testbench, such as the sizes it must expect.
    #[serde(default)]
    defines: BTreeMap<String, String>,
    /// The warnings run_wizard must give, exactly; none when left out.
    #[serde(default)]
    warnings: Vec<String>,
}

fn call() -> Call {
    Call::new(Arc::new(NoProgress), CancellationToken::new())
}

/// An engine state with the tools and the catalog to test.
async fn engine() -> EngineState {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let folder = tmp.join("test-engine");
    std::fs::create_dir_all(&folder).unwrap();
    let folder = dunce::canonicalize(folder).unwrap();
    let state = EngineState {
        engine_folder: folder.display().to_string(),
        engine_folder_resolved: folder.clone(),
        auto_download: true,
        command_line: vec![],
        log_file: folder.join("logs/test.log"),
        packages: PackageManager::with_remote_config(
            &folder,
            remote_config::repo_file_source(),
            true,
            &state::platform(),
            manifest::GITHUB,
        ),
    };
    // A local catalog stays loaded: ensure_packages leaves it.
    if let Some(local) = std::env::var_os(catalog::DEV_CATALOG_VAR).filter(|v| !v.is_empty()) {
        catalog::load(Path::new(&local), "local", None, true)
            .unwrap_or_else(|e| panic!("{}: {e}", catalog::DEV_CATALOG_VAR));
    }
    state
        .ensure_packages(&call())
        .await
        .expect("download the tools and the catalog");
    state
}

/// Makes the case's module and runs the testbench on it, in `folder`, which
/// stays afterwards to look into a failure. Gives what went wrong.
async fn run_case(
    state: &EngineState,
    wizard: &str,
    testbench: &Path,
    case: &Case,
    folder: &Path,
) -> Result<(), String> {
    let board = case.board.as_deref().unwrap_or(BOARD);
    let input = json!({"wizard": wizard, "board": board, "parameters": case.parameters});
    let made = run_wizard::run(state, serde_json::from_value(input).unwrap(), &call())
        .await
        .map_err(|e| format!("run_wizard failed: {}", e.message))?;
    if made.warnings != case.warnings {
        return Err(format!(
            "run_wizard's warnings: got {:?}, expected {:?}",
            made.warnings, case.warnings
        ));
    }
    let file = made.file.ok_or("the Wizard makes no file")?;

    if folder.exists() {
        std::fs::remove_dir_all(folder).unwrap();
    }
    std::fs::create_dir_all(folder).unwrap();
    let folder = dunce::canonicalize(folder).unwrap();
    let tb = testbench.file_name().unwrap().to_str().unwrap();
    std::fs::write(folder.join(&file), &made.text).unwrap();
    // The testbench, and the data files the module or the testbench reads.
    for entry in std::fs::read_dir(testbench.parent().unwrap()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap();
        if name != "cases.json" {
            std::fs::copy(&path, folder.join(name)).unwrap();
        }
    }

    let input = json!({
        "board": board,
        "source_folder": folder,
        "source_files": [file],
        "testbench_files": [tb],
        "build_folder": folder.join("_build"),
        "defines": case.defines,
    });
    let out = test::run(state, serde_json::from_value(input).unwrap(), &call())
        .await
        .map_err(|e| format!("the simulation didn't run: {}", e.message))?;
    let result = &out.testbenches[0];
    // Warnings count too: a Wizard's code gives none.
    if out.passed && result.diagnostics.is_empty() {
        return Ok(());
    }
    let problems: Vec<String> = result
        .diagnostics
        .iter()
        .map(|d| format!("{:?} at {:?} ns: {}", d.severity, d.time_ns, d.text))
        .collect();
    Err(format!(
        "{} (ending: {:?})\n{}\n    files: {}",
        problems.join("\n    "),
        result.ending,
        result.output,
        folder.display()
    ))
}

/// Every case of every Wizard in tests/wizards/. All of them run, and the
/// failures are reported together.
#[tokio::test]
async fn the_wizards_modules_work_in_simulation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/wizards");
    let mut wizards: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    wizards.sort();
    assert!(!wizards.is_empty(), "no Wizards in {}", root.display());

    let state = engine().await;
    let mut failures = Vec::new();
    for dir in wizards {
        let wizard = dir.file_name().unwrap().to_str().unwrap();
        let text = std::fs::read_to_string(dir.join("cases.json")).unwrap();
        let cases: Cases =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{wizard}/cases.json: {e}"));
        assert!(!cases.cases.is_empty(), "{wizard}/cases.json has no cases");
        let testbench = dir.join(format!("{wizard}_tb.sv"));
        let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("wizards")
            .join(wizard);
        for case in &cases.cases {
            let started = std::time::Instant::now();
            let result = run_case(&state, wizard, &testbench, case, &out.join(&case.name)).await;
            let seconds = started.elapsed().as_secs_f32();
            let word = if result.is_ok() { "pass" } else { "FAIL" };
            println!("{word} {wizard} {} ({seconds:.1} s)", case.name);
            if let Err(e) = result {
                failures.push(format!("{wizard}, {}: {e}", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}
