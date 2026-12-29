//! Every tool's results as a strict client checks them: against the tool's
//! output schema. Claude Code refuses a whole result that doesn't match (found
//! with clean agents, 2026-12-27). It shares the build tests' engine folder,
//! target/tmp/test-engine, so logix-core is downloaded once.

#![allow(clippy::result_large_err)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use logix_engine::packages::PackageManager;
use logix_engine::packages::{manifest, remote_config};
use logix_engine::progress::{NoProgress, Phases};
use logix_engine::state::{self, EngineState};
use logix_engine::tools::{self, Call};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

fn engine_folder() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-engine")
}

/// An engine state with logix-core downloaded (as tests/build.rs).
async fn engine() -> EngineState {
    static READY: OnceCell<()> = OnceCell::const_new();
    let folder = engine_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let folder = dunce::canonicalize(folder).unwrap();
    let mut packages = PackageManager::with_remote_config(
        &folder,
        remote_config::repo_file_source(),
        true,
        &state::platform(),
        manifest::GITHUB,
    );
    if let Some(dev_core) =
        std::env::var_os(logix_engine::packages::DEV_CORE_VAR).filter(|v| !v.is_empty())
    {
        let core_dir =
            logix_engine::packages::check_dev_core_folder(Path::new(&dev_core), &state::platform())
                .expect("valid LOGIX_DEV_ENGINE_CORE_FOLDER");
        packages = packages.with_dev_core(core_dir);
    }
    // Every test's package manager reads the remote config (core_dir needs
    // it), and the first one downloads logix-core for all of them.
    let missing = packages.needing_download(&["logix-core"]).await.unwrap();
    READY
        .get_or_init(|| async {
            let phases = Phases::new(Arc::new(NoProgress), missing.len());
            packages
                .ensure(&missing, true, &phases, &CancellationToken::new())
                .await
                .expect("download logix-core for the result tests");
        })
        .await;
    logix_engine::catalog::use_test_copy();
    EngineState {
        engine_folder: folder.display().to_string(),
        engine_folder_resolved: folder.clone(),
        auto_download: true,
        command_line: vec![],
        log_file: folder.join("logs/test.log"),
        packages,
    }
}

/// The tools this test doesn't call, each with the reason. A new tool is
/// called below, or named here.
const NOT_CALLED: [(&str, &str); 17] = [
    ("program_board", "needs a board"),
    ("open_debug", "needs a board"),
    ("read_debug", "needs a board"),
    ("write_debug", "needs a board"),
    ("set_debug_port", "needs a board"),
    ("close_debug", "needs a board"),
    ("open_debug_panel", "needs a board"),
    ("install_driver", "changes the computer"),
    ("uninstall_driver", "changes the computer"),
    ("open_waveform", "opens a window"),
    ("open_serial", "needs a serial port"),
    ("read_serial", "needs a serial port"),
    ("write_serial", "needs a serial port"),
    ("close_serial", "needs a serial port"),
    (
        "close_viewers",
        "closes the windows of the person at the computer",
    ),
    ("check_updates", "tests/packages.rs"),
    ("download_packages", "tests/packages.rs"),
];

fn call() -> Call {
    Call::new(Arc::new(NoProgress), CancellationToken::new())
}

/// Calls a tool as the server does, and checks its result.
async fn check(
    state: &EngineState,
    called: &mut BTreeSet<String>,
    name: &str,
    args: Value,
) -> Value {
    let Value::Object(map) = args.clone() else {
        panic!("{args} isn't an object")
    };
    let result = tools::call(state, name, Some(map), &call())
        .await
        .unwrap_or_else(|| panic!("no tool {name}"));
    assert_ne!(result.is_error, Some(true), "{name} {args}: {result:?}");
    let value = result.structured_content.expect("a structured result");
    let tool = tools::all_definitions()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap();
    let schema = Value::Object(tool.output_schema.unwrap().as_ref().clone());
    let errors: Vec<String> = jsonschema::validator_for(&schema)
        .expect("a valid schema")
        .iter_errors(&value)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .take(5)
        .collect();
    assert!(errors.is_empty(), "{name} {args}: {errors:#?}");
    called.insert(name.into());
    value
}

const MAIN: &str = "module main (input clk, output led);
  reg [7:0] count = 8'd0;
  always @(posedge clk) count <= count + 8'd1;
  assign led = count[7];
endmodule
";
const TESTBENCH: &str = "`timescale 1ns/1ns
module main_tb;
  reg clk = 1'b0;
  wire led;
  main dut (.clk(clk), .led(led));
  always #5 clk = ~clk;
  initial begin
    $dumpvars(0, main_tb);
    #100 $display(\"done\");
    $finish;
  end
endmodule
";
const DEBUG: &str = "clock = \"clk\"

[[watch]]
net = \"main.count\"
";

#[tokio::test]
async fn results_match_their_schemas() {
    let state = engine().await;
    let mut called = BTreeSet::new();
    let c = &mut called;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    std::fs::write(src.join("main.v"), MAIN).unwrap();
    std::fs::write(src.join("main_tb.v"), TESTBENCH).unwrap();

    // The tools that read the catalog and texts, on a board of each toolchain.
    check(&state, c, "get_engine_info", json!({})).await;
    // GitHub's Linux computers have no USB to list.
    match logix_engine::tools::list_devices::run(&state, Default::default()) {
        Err(e) if e.message.starts_with("Can't list the USB devices") => {
            c.insert("list_devices".into());
        }
        _ => {
            check(&state, c, "list_devices", json!({})).await;
        }
    }
    check(&state, c, "debug_state", json!({})).await;
    let all = json!({"fetch": true});
    let sections = json!({"boards": all, "fpgas": all, "families": all});
    check(&state, c, "get_catalog", sections).await;
    let brief = json!({"boards": {"brief": true}, "fpgas": {"brief": true}});
    check(&state, c, "get_catalog", brief).await;
    let boards = json!({"from_board": "icesugar-1-5", "to_board": "alhambra-ii"});
    check(&state, c, "compare_boards", boards).await;
    for board in [
        "icesugar-1-5",
        "icesugar-pro",
        "arty-a7-35t",
        "sipeed-tang-nano-9k",
    ] {
        let pins = check(&state, c, "get_board_pins", json!({"board": board})).await;
        assert!(!pins["groups"].as_array().unwrap().is_empty());
        let wizards = check(
            &state,
            c,
            "get_wizards",
            json!({"board": board, "brief": true}),
        )
        .await;
        // Short enough for an AI agent's client.
        assert!(
            wizards.to_string().len() < 15_000,
            "{}",
            wizards.to_string().len()
        );
        assert!(wizards["wizards"][0].get("parameters").is_none());
        let one = json!({"board": board, "ids": ["pll"]});
        let pll = check(&state, c, "get_wizards", one).await;
        assert_eq!(pll["wizards"].as_array().unwrap().len(), 1);
        assert!(
            !pll["wizards"][0]["parameters"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        check(&state, c, "get_wizards", json!({"board": board})).await;
        let edit = json!({"board": board, "text": "", "operations": []});
        check(&state, c, "edit_constraint_file", edit).await;
    }
    check(
        &state,
        c,
        "get_fpga_pins",
        json!({"fpga_id": "ice40up5k-sg48"}),
    )
    .await;
    // Wizards.
    let code = check(
        &state,
        c,
        "run_wizard",
        json!({"board": "icesugar-1-5", "wizard": "pll"}),
    )
    .await;
    let file = check(
        &state,
        c,
        "edit_wizards_file",
        json!({"text": "", "operation": "add", "block": code["text"]}),
    )
    .await;
    check(&state, c, "find_wizard_code", json!({"text": file["text"]})).await;
    let update = json!({"board": "icesugar-1-5", "text": file["text"]});
    check(&state, c, "update_wizard_code", update).await;

    // A project's tools.
    let base = json!({"board": "icesugar-1-5", "source_folder": src, "source_files": ["main.v"]});
    let with = |extra: Value| {
        let mut args = base.clone();
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        args
    };
    let build_folder = src.join("_build");
    let ports = check(&state, c, "list_ports", with(json!({"top_module": "main"}))).await;
    let file = json!({"board": "icesugar-1-5", "text": "", "ports": ports["ports"],
        "operations": [{"op": "set_pin", "port": "clk", "pin": "35"}, {"op": "set_pin", "port": "led", "pin": "40"}]});
    let pins = check(&state, c, "edit_constraint_file", file).await;
    std::fs::write(src.join("main.pcf"), pins["text"].as_str().unwrap()).unwrap();
    let top = json!({"top_module": "main", "constraint_file": "main.pcf"});
    let mut build = with(top.clone());
    build["build_folder"] = json!(build_folder);
    check(&state, c, "lint", with(json!({"top_module": "main"}))).await;
    let files = json!({"build_folder": build_folder, "testbench_files": ["main_tb.v"]});
    check(&state, c, "test", with(files)).await;
    let one = json!({"build_folder": build_folder, "testbench_file": "main_tb.v", "open": false});
    check(&state, c, "simulate", with(one)).await;
    check(&state, c, "build", build.clone()).await;
    check(&state, c, "build", build).await;
    let diagram = json!({"build_folder": build_folder, "top_module": "main", "open": false});
    check(&state, c, "diagram", with(diagram)).await;
    check(&state, c, "list_nets", with(top.clone())).await;
    check(
        &state,
        c,
        "get_artifacts",
        json!({"build_folder": build_folder}),
    )
    .await;
    let place = json!({"source_folder": src, "source_files": ["main.v"],
        "file": "main.v", "line": 2, "column": 13});
    check(&state, c, "find_name_uses", place.clone()).await;
    check(&state, c, "find_definition", place).await;
    let format = json!({"source_folder": src, "source_files": ["main.v"]});
    check(&state, c, "format", format).await;

    // The debug file, right and wrong.
    let mut debug = with(top);
    debug["text"] = json!(DEBUG);
    check(&state, c, "check_debug_file", debug).await;
    check(&state, c, "check_debug_file", json!({"text": "nonsense\n"})).await;
    let ops = json!([{"op": "set_clock", "clock": "clk"}]);
    check(
        &state,
        c,
        "edit_debug_file",
        json!({"text": "", "operations": ops}),
    )
    .await;
    check(
        &state,
        c,
        "edit_debug_file",
        json!({"text": DEBUG, "operations": []}),
    )
    .await;

    check(&state, c, "clean_build", json!({"folder": build_folder})).await;
    let logs = src.join("logs");
    std::fs::create_dir(&logs).unwrap();
    check(&state, c, "clean_logs", json!({"logs_folder": logs})).await;

    let skipped: BTreeSet<String> = NOT_CALLED.iter().map(|(n, _)| n.to_string()).collect();
    for tool in tools::all_definitions() {
        let name = tool.name.to_string();
        assert!(
            called.contains(&name) != skipped.contains(&name),
            "{name} is neither called nor in NOT_CALLED, or both"
        );
    }
}
