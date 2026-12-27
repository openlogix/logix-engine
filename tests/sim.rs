//! lint, test and simulate with the real toolchain. They use the same engine
//! folder as tests/build.rs, target/tmp/test-engine, so oss-cad-suite is
//! downloaded once and reused.

#![allow(clippy::result_large_err)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use logix_engine::errors::{Category, Severity};
use logix_engine::packages::PackageManager;
use logix_engine::packages::{manifest, remote_config};
use logix_engine::progress::{NoProgress, OutputSink, Phases, ToolLine};
use logix_engine::sim::testbench::Ending;
use logix_engine::state::{self, EngineState};
use logix_engine::tools::{Call, lint, open_waveform, simulate, test};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

fn engine_folder() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-engine")
}

/// An engine state with the toolchain downloaded.
async fn engine() -> EngineState {
    static READY: OnceCell<()> = OnceCell::const_new();
    let folder = engine_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let folder = dunce::canonicalize(folder).unwrap();
    let packages = PackageManager::with_remote_config(
        &folder,
        remote_config::repo_file_source(),
        true,
        &state::platform(),
        manifest::GITHUB,
    );
    READY
        .get_or_init(|| async {
            let missing = packages.needing_download(&["logix-core"]).await.unwrap();
            let phases = Phases::new(Arc::new(NoProgress), missing.len());
            packages
                .ensure(&missing, true, &phases, &CancellationToken::new())
                .await
                .expect("download logix-core for the simulation tests");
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

fn call() -> Call {
    Call::new(Arc::new(NoProgress), CancellationToken::new())
}

/// Live output, kept as (kind, tool, text).
#[derive(Default)]
struct Output(Mutex<Vec<(String, String, String)>>);

impl OutputSink for Output {
    fn line(&self, line: &ToolLine) {
        let (tool, text) = (line.tool, line.text);
        let line = ("output".into(), tool.into(), text.into());
        self.0.lock().unwrap().push(line);
    }
    fn command(&self, tool: &str, text: &str) {
        let line = ("command".into(), tool.into(), text.into());
        self.0.lock().unwrap().push(line);
    }
}

/// A counter that uses an iCE40 primitive (SB_LUT4) and an include from a
/// subfolder, which only the engine's -I arguments find.
const COUNTER: &str = r#"`include "width.vh"
module counter(input clk, output [`WIDTH-1:0] q);
  reg [`WIDTH-1:0] cnt = 0;
  always @(posedge clk) cnt <= cnt + 1'b1;
  assign q = cnt;
endmodule
"#;

const MAIN: &str = r#"module main(input CLK, output LED0);
  wire [3:0] q;
  counter c(.clk(CLK), .q(q));
  SB_LUT4 #(.LUT_INIT(16'h8000)) all_ones (.O(LED0), .I0(q[0]), .I1(q[1]), .I2(q[2]), .I3(q[3]));
endmodule
"#;

const MAIN_TB: &str = r#"`timescale 1ns/1ps
module main_tb;
  reg clk = 0;
  wire [3:0] q;
  counter dut(.clk(clk), .q(q));
  always #5 clk = ~clk;
  initial begin
    $dumpvars(0, main_tb);
    #95;
    if (q !== 4'd9) $fatal(1, "q is %d, expected 9", q);
    $display("main_tb passed");
    $finish;
  end
endmodule
"#;

/// A project with a counter design and a passing testbench.
fn project() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap().join("proj");
    std::fs::create_dir_all(src.join("rtl")).unwrap();
    std::fs::write(src.join("main.v"), MAIN).unwrap();
    std::fs::write(src.join("rtl/counter.v"), COUNTER).unwrap();
    std::fs::write(src.join("rtl/width.vh"), "`define WIDTH 4\n").unwrap();
    std::fs::write(src.join("main_tb.v"), MAIN_TB).unwrap();
    (tmp, src)
}

fn with(mut v: Value, extra: Value) -> Value {
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    v
}

fn lint_input(src: &Path, extra: Value) -> lint::LintInput {
    let v = json!({
        "board": "alhambra-ii",
        "top_module": "main",
        "source_folder": src,
        "source_files": ["main.v", "rtl/counter.v"],
        "testbench_files": ["main_tb.v"],
    });
    serde_json::from_value(with(v, extra)).expect("a valid lint input")
}

#[tokio::test]
async fn lint_passes_a_clean_design_with_fpga_primitives_and_includes() {
    let state = engine().await;
    let (_tmp, src) = project();
    let output = Arc::new(Output::default());
    let mut c = call();
    c.output = output.clone();
    let out = lint::run(&state, lint_input(&src, json!({})), &c)
        .await
        .unwrap();
    assert!(out.passed, "{:#?}", out.diagnostics);
    assert!(out.diagnostics.is_empty());
    let lines = output.0.lock().unwrap();
    assert_eq!(lines[0].0, "command");
    assert!(
        lines[0].2.starts_with("verilator_bin --lint-only"),
        "{lines:?}"
    );
}

#[tokio::test]
async fn lint_without_a_top_module_ignores_warnings_in_the_fpga_models() {
    // Without a top module, Verilator checks every unused primitive in the
    // models too, which has warnings that aren't the user's.
    let state = engine().await;
    let (_tmp, src) = project();
    for synthesize in [true, false] {
        let input = lint_input(&src, json!({"top_module": null, "synthesize": synthesize}));
        let out = lint::run(&state, input, &call()).await.unwrap();
        assert!(out.passed, "{:#?}", out.diagnostics);
    }
    // The user's own warnings still count.
    std::fs::write(src.join("main.v"), MAIN.replace(".I3(q[3])", ".I3(q)")).unwrap();
    let input = lint_input(&src, json!({"top_module": null}));
    let out = lint::run(&state, input, &call()).await.unwrap();
    assert!(!out.passed);
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.file.as_deref() == Some("main.v")),
        "{:#?}",
        out.diagnostics
    );
}

#[tokio::test]
async fn lint_reports_warnings_and_errors_as_its_result() {
    let state = engine().await;
    let (_tmp, src) = project();

    // A width mismatch: a warning, which fails the lint.
    std::fs::write(src.join("main.v"), MAIN.replace(".I3(q[3])", ".I3(q)")).unwrap();
    let out = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed);
    let d = &out.diagnostics[0];
    assert_eq!(d.severity, Severity::Warning, "{d:?}");
    assert_eq!(d.file.as_deref(), Some("main.v"));
    assert_eq!(d.line, Some(4));
    assert!(d.text.ends_with("(WIDTHTRUNC)"), "{d:?}");

    // A syntax error in a testbench, which is linted too.
    std::fs::write(src.join("main.v"), MAIN).unwrap();
    std::fs::write(
        src.join("main_tb.v"),
        "module main_tb;\n  wire x\nendmodule\n",
    )
    .unwrap();
    let out = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed);
    let errors: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errors[0].file.as_deref(), Some("main_tb.v"), "{errors:?}");
    assert_eq!(errors[0].line, Some(3));
    assert_eq!(errors[0].tool.as_deref(), Some("verilator"));

    // Without the testbench, the design alone passes.
    let out = lint::run(
        &state,
        lint_input(&src, json!({"testbench_files": []})),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:#?}", out.diagnostics);
}

#[tokio::test]
async fn lint_defines_reach_the_sources() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        format!("`ifdef BREAK_IT\n  syntax error here\n`endif\n`ifndef SYNTHESIZE\n  also broken\n`endif\n{MAIN}"),
    )
    .unwrap();
    let out = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(out.passed, "SYNTHESIZE is defined: {:#?}", out.diagnostics);
    let out = lint::run(
        &state,
        lint_input(&src, json!({"defines": {"BREAK_IT": ""}})),
        &call(),
    )
    .await
    .unwrap();
    assert!(!out.passed);
    assert_eq!(out.diagnostics[0].line, Some(2), "{:#?}", out.diagnostics);
    // synthesize false lints the simulation side.
    let out = lint::run(
        &state,
        lint_input(&src, json!({"synthesize": false})),
        &call(),
    )
    .await
    .unwrap();
    assert!(!out.passed);
    // Verilator reports the broken line 5 at the next token, on line 7.
    assert_eq!(out.diagnostics[0].line, Some(7), "{:#?}", out.diagnostics);
}

#[tokio::test]
async fn lint_request_errors() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.parent().unwrap().join("outside.vh"), "").unwrap();
    std::fs::write(
        src.join("main.v"),
        format!("`include \"../outside.vh\"\n{MAIN}"),
    )
    .unwrap();
    let err = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    assert!(
        err.message.contains("outside the source folder"),
        "{}",
        err.message
    );
}

fn test_input(src: &Path, extra: Value) -> test::TestInput {
    let v = json!({
        "board": "alhambra-ii",
        "source_folder": src,
        "source_files": ["main.v", "rtl/counter.v"],
        "testbench_files": ["main_tb.v"],
        "build_folder": src.join("_build"),
    });
    serde_json::from_value(with(v, extra)).expect("a valid test input")
}

/// The request's defines, used by the testbench itself: one with a value and
/// one without.
#[tokio::test]
async fn defines_reach_the_testbench() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main_tb.v"),
        "module main_tb;
  integer i = 0;
  initial begin
    $dumpvars(0, main_tb);
    repeat (`TIMES) i = i + 1;
    $display(\"counted %0d\", i);
`ifdef VERBOSE
    $display(\"verbose\");
`endif
    $finish;
  end
endmodule
",
    )
    .unwrap();
    let run = async |defines: Value| {
        let input = test_input(&src, json!({"defines": defines}));
        let out = test::run(&state, input, &call()).await.unwrap();
        (out.passed, out.testbenches[0].output.clone())
    };
    let (passed, output) = run(json!({"TIMES": "3", "VERBOSE": ""})).await;
    assert!(passed, "{output}");
    assert!(output.contains("counted 3\nverbose"), "{output}");
    // Another value, and the one without a value left out.
    let (passed, output) = run(json!({"TIMES": "5"})).await;
    assert!(passed, "{output}");
    assert!(output.contains("counted 5"), "{output}");
    assert!(!output.contains("verbose"), "{output}");
}

/// A testbench in a subfolder that reads a data file relative to the source
/// folder, checks LOGIX_SIM, and fails with $fatal when `fail` is set.
fn sub_tb(fail: bool) -> String {
    let expected = if fail { "8'h99" } else { "8'h5a" };
    format!(
        r#"module sub_tb;
  reg [7:0] mem [0:0];
  initial begin
    $readmemh("data/mem.hex", mem);
`ifndef LOGIX_SIM
    $fatal(1, "LOGIX_SIM isn't defined");
`endif
    if (`LOGIX_SIM != 0) $fatal(1, "LOGIX_SIM isn't 0");
    $display("mem is %h", mem[0]);
    if (mem[0] !== {expected}) $fatal(1, "mem is %h", mem[0]);
    $finish;
  end
endmodule
"#
    )
}

#[tokio::test]
async fn test_runs_a_passing_testbench_and_writes_its_waveform() {
    let state = engine().await;
    let (_tmp, src) = project();
    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(out.passed, "{out:#?}");
    let tb = &out.testbenches[0];
    assert_eq!(tb.file, "main_tb.v");
    assert!(tb.passed);
    assert!(tb.output.contains("main_tb passed"), "{}", tb.output);
    assert!(!tb.output.contains("VCD info"), "{}", tb.output);
    assert_eq!(tb.waveform_file.as_deref(), Some("main_tb.vcd"));
    let build = src.join("_build");
    assert!(build.join("main_tb.vcd").is_file());
    assert!(build.join("main_tb.out").is_file());
    assert!(build.join(".logix-build").is_file());
}

#[tokio::test]
async fn test_runs_every_testbench_and_reports_failures_as_results() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::create_dir_all(src.join("tb")).unwrap();
    std::fs::create_dir_all(src.join("data")).unwrap();
    std::fs::write(src.join("data/mem.hex"), "5a\n").unwrap();
    std::fs::write(src.join("tb/sub_tb.v"), sub_tb(true)).unwrap();
    std::fs::write(
        src.join("tb/ok_tb.v"),
        sub_tb(false).replace("sub_tb", "ok_tb"),
    )
    .unwrap();
    let input = test_input(
        &src,
        json!({"testbench_files": ["tb/sub_tb.v", "main_tb.v", "tb/ok_tb.v"]}),
    );
    let out = test::run(&state, input, &call()).await.unwrap();
    assert!(!out.passed);
    let passed: Vec<_> = out.testbenches.iter().map(|t| t.passed).collect();
    assert_eq!(passed, [false, true, true], "{out:#?}");
    let failed = &out.testbenches[0];
    assert!(failed.output.contains("mem is 5a"), "{}", failed.output);
    let d = &failed.diagnostics[0];
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.file.as_deref(), Some("tb/sub_tb.v"));
    assert_eq!(d.line, Some(10));
    assert_eq!(d.text, "mem is 5a");
    // No $dumpvars, so no waveform.
    assert_eq!(failed.waveform_file, None);
    assert!(src.join("_build/tb/sub_tb.out").is_file());
}

/// Each result names the files it read and checked (the listed files,
/// then their includes), and so does a design error, so a host replaces
/// those files' old problems.
#[tokio::test]
async fn results_name_the_files_they_checked() {
    let state = engine().await;
    let (_tmp, src) = project();
    let all = ["main.v", "rtl/counter.v", "main_tb.v", "rtl/width.vh"];
    let out = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.checked_files, all);
    let out = lint::run(
        &state,
        lint_input(&src, json!({"testbench_files": []})),
        &call(),
    )
    .await
    .unwrap();
    assert_eq!(
        out.checked_files,
        ["main.v", "rtl/counter.v", "rtl/width.vh"]
    );
    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.checked_files, all);
    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.checked_files, all);
    // A design error.
    std::fs::write(
        src.join("rtl/counter.v"),
        COUNTER.replace("cnt + 1'b1;", "cnt +;"),
    )
    .unwrap();
    let err = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert_eq!(err.data.unwrap()["checked_files"], json!(all));
    let err = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.data.unwrap()["checked_files"], json!(all));
}

#[tokio::test]
async fn test_compile_errors_are_design_errors() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("rtl/counter.v"),
        COUNTER.replace("cnt + 1'b1;", "cnt +;"),
    )
    .unwrap();
    let err = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design, "{err:#?}");
    assert_eq!(err.diagnostics[0].file.as_deref(), Some("rtl/counter.v"));
    assert_eq!(err.diagnostics[0].line, Some(4));
    assert_eq!(err.diagnostics[0].tool.as_deref(), Some("iverilog"));
}

#[tokio::test]
async fn test_refuses_dumpfile_and_bad_requests() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace(
            "$dumpvars(0, main_tb);",
            "$dumpfile(\"x.vcd\");\n    $dumpvars(0, main_tb);",
        ),
    )
    .unwrap();
    let err = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert_eq!(err.diagnostics[0].line, Some(8));

    for (extra, needle) in [
        (json!({"testbench_files": []}), "testbench_files is empty"),
        (json!({"build_folder": src.join("out")}), "build_folder"),
    ] {
        let err = test::run(&state, test_input(&src, extra.clone()), &call())
            .await
            .unwrap_err();
        assert_eq!(err.category, Category::Request, "{extra}");
        assert!(err.message.contains(needle), "{extra}: {}", err.message);
    }
}

#[tokio::test]
async fn test_can_be_cancelled() {
    let state = engine().await;
    let (_tmp, src) = project();
    // A testbench that never calls $finish.
    std::fs::write(src.join("main_tb.v"), MAIN_TB.replace("$finish;", "")).unwrap();
    let c = call();
    let cancel = c.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        cancel.cancel();
    });
    let start = std::time::Instant::now();
    let err = test::run(&state, test_input(&src, json!({})), &c)
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Cancelled);
    assert!(
        err.message.contains("test was cancelled"),
        "{}",
        err.message
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}

fn simulate_input(src: &Path, extra: Value) -> simulate::SimulateInput {
    let v = json!({
        "board": "alhambra-ii",
        "source_folder": src,
        "source_files": ["main.v", "rtl/counter.v"],
        "testbench_file": "main_tb.v",
        "build_folder": src.join("_build"),
        "open": false,
    });
    serde_json::from_value(with(v, extra)).expect("a valid simulate input")
}

#[tokio::test]
async fn simulate_writes_the_waveform_and_the_viewer_page_and_no_gtkwave_layout() {
    let state = engine().await;
    let (_tmp, src) = project();
    // LOGIX_SIM is 1 when simulating for a viewer.
    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace(
            "$finish;",
            "if (`LOGIX_SIM != 1) $fatal(1, \"LOGIX_SIM\");\n    $finish;",
        ),
    )
    .unwrap();
    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(out.passed, "{out:#?}");
    assert_eq!(out.waveform_file, "main_tb.vcd");
    assert!(src.join("_build/main_tb.vcd").is_file());
    assert_eq!(out.page_file, "main_tb.html");
    assert!(src.join("_build/main_tb.html").is_file());
    assert!(!out.opened);
    // GTKWave is gone (R32): no layout anywhere, and its options are refused.
    assert!(!src.join("main_tb.gtkw").exists());
    assert!(!src.join("_build/main_tb.gtkw").exists());
    for gone in [
        json!({"layout_file": "main_tb.gtkw"}),
        json!({"viewer": "gtkwave"}),
    ] {
        let v = with(
            json!({
                "board": "alhambra-ii",
                "source_folder": src,
                "source_files": ["main.v", "rtl/counter.v"],
                "testbench_file": "main_tb.v",
                "build_folder": src.join("_build"),
            }),
            gone.clone(),
        );
        assert!(
            serde_json::from_value::<simulate::SimulateInput>(v).is_err(),
            "{gone}"
        );
    }
}

#[tokio::test]
async fn simulate_shows_a_failing_testbench_but_needs_a_waveform() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main_tb.v"), MAIN_TB.replace("4'd9", "4'd3")).unwrap();
    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed);
    // The comparison changed, not the message.
    assert_eq!(out.diagnostics[0].text, "q is  9, expected 9");
    assert_eq!(out.diagnostics[0].line, Some(10));
    assert!(src.join("_build/main_tb.vcd").is_file());

    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace("$dumpvars(0, main_tb);", ""),
    )
    .unwrap();
    let err = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert!(err.message.contains("$dumpvars"), "{}", err.message);
}

#[tokio::test]
async fn simulate_request_errors() {
    let state = engine().await;
    let (_tmp, src) = project();
    for (extra, needle) in [
        (json!({"testbench_file": "nope_tb.v"}), "testbench_file"),
        (json!({"testbench_file": "main.v"}), "listed more than once"),
    ] {
        let err = simulate::run(&state, simulate_input(&src, extra.clone()), &call())
            .await
            .unwrap_err();
        assert_eq!(err.category, Category::Request, "{extra}");
        assert!(err.message.contains(needle), "{extra}: {}", err.message);
    }
}

/// A testbench with a common assertion macro: it prints the failure, and calls
/// $fatal only when LOGIX_SIM is 0, so simulate keeps going.
const ASSERT_MACRO_TB: &str = r#"`define EXPECT(signal, value) \
    if (signal !== (value)) begin \
        $display("*** ASSERTION FAILED in %m (clk_num=%0d): expected (signal == value), actual: 'h%h", 0, (signal)); \
        if (!`LOGIX_SIM) $fatal; \
    end
`timescale 1ns/1ps
module main_tb;
  reg clk = 0;
  wire [3:0] q;
  counter dut(.clk(clk), .q(q));
  always #5 clk = ~clk;
  initial begin
    $dumpvars(0, main_tb);
    #95;
    `EXPECT(q, 4'd3)
    $display("End of simulation");
    $finish;
  end
endmodule
"#;

#[tokio::test]
async fn assertion_macros_fail_both_test_and_simulate() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main_tb.v"), ASSERT_MACRO_TB).unwrap();

    // simulate: the macro skips $fatal, so the run ends cleanly, but the
    // printed failure still fails it.
    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed, "{out:#?}");
    assert!(out.output.contains("End of simulation"));
    assert!(
        out.diagnostics[0]
            .text
            .starts_with("Assertion failed in main_tb (clk_num=0): expected (q == 4'd3)"),
        "{:#?}",
        out.diagnostics
    );

    // test: the macro calls $fatal, so the run stops at the failure.
    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed);
    let tb = &out.testbenches[0];
    assert!(!tb.output.contains("End of simulation"), "{}", tb.output);
    assert!(
        tb.diagnostics
            .iter()
            .any(|d| d.text.starts_with("Assertion failed"))
    );
}

/// A testbench that fails at 10 ns, then keeps busy for a few seconds and
/// fails again: the guidelines' style, with $error and no mode checks.
const SLOW_FAILING_TB: &str = r#"`timescale 1ns/1ps
module main_tb;
  integer i;
  reg [31:0] x = 0;
  initial begin
    $dumpvars(0, main_tb);
    #10 $error("first failure");
    for (i = 0; i < 10000000; i = i + 1) x = x + i;
    $display("still running");
    #5 $error("second failure");
    $finish;
  end
endmodule
"#;

#[tokio::test]
async fn test_stops_at_the_first_failure_unless_asked_not_to() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main_tb.v"), SLOW_FAILING_TB).unwrap();

    let start = std::time::Instant::now();
    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    let fast = start.elapsed();
    let tb = &out.testbenches[0];
    assert!(!tb.passed);
    assert_eq!(tb.ending, Ending::FirstFailure);
    assert_eq!(tb.ending_text, None, "a failure says it already");
    assert!(!tb.output.contains("still running"), "{}", tb.output);
    assert_eq!(tb.diagnostics.len(), 1, "{:#?}", tb.diagnostics);
    assert_eq!(tb.diagnostics[0].text, "first failure");
    assert_eq!(tb.diagnostics[0].line, Some(7));
    assert_eq!(tb.diagnostics[0].time_ns, Some(10.0), "{}", tb.output);

    let input = test_input(&src, json!({"stop_at_first_failure": false}));
    let start = std::time::Instant::now();
    let out = test::run(&state, input, &call()).await.unwrap();
    let full = start.elapsed();
    let tb = &out.testbenches[0];
    assert!(!tb.passed);
    assert_eq!(tb.ending, Ending::Finished);
    assert_eq!(tb.ending_text, None);
    assert!(tb.output.contains("still running"), "{}", tb.output);
    let times: Vec<_> = tb.diagnostics.iter().map(|d| d.time_ns).collect();
    assert_eq!(times, [Some(10.0), Some(15.0)]);
    assert!(
        fast < full,
        "stopping early is faster: {fast:?} vs {full:?}"
    );
}

#[tokio::test]
async fn simulate_runs_to_the_end_and_marks_the_first_failure() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace("$fatal(1,", "$error("),
    )
    .unwrap();
    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace(
            "if (q !== 4'd9) $fatal(1, \"q is %d, expected 9\", q);",
            "if (q !== 4'd3) $error(\"q is %0d, expected 3\", q);",
        ),
    )
    .unwrap();
    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(!out.passed);
    assert!(
        out.output.contains("main_tb passed"),
        "ran to the end: {}",
        out.output
    );
    assert_eq!(out.diagnostics[0].text, "q is 9, expected 3");
    assert_eq!(out.diagnostics[0].time_ns, Some(95.0));
}

/// The waveform viewer's data, read back from its page.
fn page_data(page: &Path) -> Value {
    let html = std::fs::read_to_string(page).unwrap();
    // The data's line starts a line: the page's code names it too.
    let start = html.find("\nconst DATA = ").unwrap() + "\nconst DATA = ".len();
    let end = start + html[start..].find(";\n").unwrap();
    serde_json::from_str(&html[start..end].replace("<\\/", "</")).unwrap()
}

#[tokio::test]
async fn simulate_writes_the_waveform_viewer_with_the_failures_and_the_saved_view() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main_tb.v"),
        MAIN_TB.replace(
            "if (q !== 4'd9) $fatal(1, \"q is %d, expected 9\", q);",
            "if (q !== 4'd3) $error(\"q is %0d, expected 3\", q);",
        ),
    )
    .unwrap();
    let input = |extra: Value| simulate_input(&src, extra);
    let out = simulate::run(&state, input(json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.page_file, "main_tb.html");
    assert!(!out.opened);
    let data = page_data(&src.join("_build/main_tb.html"));
    // The testbench's own signals, in the order it declares them, and where.
    assert_eq!(data["order"], json!(["main_tb.clk", "main_tb.q"]));
    assert_eq!(data["declarations"]["main_tb.q"]["file"], "main_tb.v");
    assert_eq!(data["failures"][0]["message"], "q is 9, expected 3");
    assert_eq!(data["failures"][0]["time_ns"], 95.0);
    assert_eq!(data["failures"][0]["line"], 10);
    assert!(data["vcd"].as_str().unwrap().contains("$enddefinitions"));
    assert_eq!(data["view"], Value::Null);
    assert_eq!(data["view_file"], "main_tb.view");

    // A saved view goes into the page, and is never changed.
    let view = r#"{"version": 1, "rows": [{"signal": "main_tb.q", "show_as": "dec", "color": 2}]}"#;
    std::fs::write(src.join("main_tb.view"), view).unwrap();
    simulate::run(&state, input(json!({"view_file": "main_tb.view"})), &call())
        .await
        .unwrap();
    let data = page_data(&src.join("_build/main_tb.html"));
    assert_eq!(data["view"]["rows"][0]["show_as"], "dec");
    assert_eq!(
        std::fs::read_to_string(src.join("main_tb.view")).unwrap(),
        view
    );

    let err = simulate::run(&state, input(json!({"view_file": "main_tb.gtkw"})), &call())
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    assert!(err.message.contains("view_file"), "{}", err.message);
}

#[tokio::test]
async fn open_waveform_shows_any_waveform_at_a_place_a_client_chooses() {
    let state = engine().await;
    let (_tmp, src) = project();
    simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    let vcd = src.join("_build/main_tb.vcd");
    let input = |extra: Value| -> open_waveform::OpenWaveformInput {
        let v = json!({
            "waveform_file": vcd,
            "build_folder": src.join("_view_build"),
            "open": false,
        });
        serde_json::from_value(with(v, extra)).unwrap()
    };
    let out = open_waveform::run(
        &state,
        input(json!({"signals": ["main_tb.q", "main_tb.nope"], "from_ns": 10, "to_ns": 50, "cursor_ns": 20})),
    )
    .unwrap();
    assert_eq!(out.unknown_signals, ["main_tb.nope"]);
    assert!(out.signal_count >= 2, "{out:?}");
    assert!(out.end_ns >= 95.0, "{out:?}");
    assert!(!out.opened);
    let data = page_data(Path::new(&out.page_file));
    assert_eq!(
        data["focus"]["signals"],
        json!(["main_tb.q", "main_tb.nope"])
    );
    assert_eq!(data["focus"]["from_ns"], 10.0);
    assert_eq!(data["failures"], json!([]));
    // The waveform file is only read.
    assert!(vcd.is_file());
    // Simulate's note next to the waveform names its testbench: shown
    // again, its own signals come first and know their places (the user's
    // macOS test, 2026-11-23: every double-click said the place wasn't known).
    assert_eq!(data["order"], json!(["main_tb.clk", "main_tb.q"]));
    assert_eq!(data["declarations"]["main_tb.q"]["file"], "main_tb.v");
    assert_eq!(data["testbench"], "main_tb.v");

    // Without the note, nothing is known, unless the request names the
    // testbench.
    std::fs::remove_file(src.join("_build/main_tb.vcd.testbench.json")).unwrap();
    let data = page_data(Path::new(
        &open_waveform::run(&state, input(json!({})))
            .unwrap()
            .page_file,
    ));
    assert_eq!(data["declarations"], json!({}));
    assert_eq!(data["testbench"], "main_tb.vcd");
    let data = page_data(Path::new(
        &open_waveform::run(
            &state,
            input(json!({"source_folder": src, "testbench_file": "main_tb.v"})),
        )
        .unwrap()
        .page_file,
    ));
    assert_eq!(data["declarations"]["main_tb.clk"]["file"], "main_tb.v");

    for (extra, needle) in [
        (json!({"waveform_file": "main_tb.vcd"}), "absolute"),
        (
            json!({"waveform_file": src.join("main_tb.v")}),
            "must end with .vcd",
        ),
        (json!({"from_ns": 50, "to_ns": 10}), "before to_ns"),
        (json!({"cursor_ns": -1}), "cursor_ns"),
        (json!({"build_folder": src.join("pages")}), "build_folder"),
        (json!({"testbench_file": "main_tb.v"}), "go together"),
        (
            json!({"source_folder": src, "testbench_file": "other_tb.v"}),
            "testbench_file",
        ),
        (
            json!({"source_folder": "here", "testbench_file": "main_tb.v"}),
            "absolute",
        ),
    ] {
        let err = open_waveform::run(&state, input(extra)).unwrap_err();
        assert_eq!(err.category, Category::Request);
        assert!(err.message.contains(needle), "{}", err.message);
    }
}

#[tokio::test]
async fn repeated_failures_are_each_kept_up_to_a_limit_and_counted() {
    let state = engine().await;
    let (_tmp, src) = project();
    // The same check fails 150 times, 1 ns apart.
    std::fs::write(
        src.join("main_tb.v"),
        r#"`timescale 1ns/1ps
module main_tb;
  integer i;
  initial begin
    $dumpvars(0, main_tb);
    for (i = 0; i < 150; i = i + 1) #1 $error("same failure");
    $finish;
  end
endmodule
"#,
    )
    .unwrap();
    let input = test_input(&src, json!({"stop_at_first_failure": false}));
    let out = test::run(&state, input, &call()).await.unwrap();
    let tb = &out.testbenches[0];
    assert_eq!(tb.failure_count, 150);
    assert_eq!(tb.diagnostics.len(), 100, "the first 100 are listed");
    assert_eq!(tb.diagnostics[0].time_ns, Some(1.0));
    assert_eq!(tb.diagnostics[99].time_ns, Some(100.0));

    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.testbenches[0].failure_count, 1);

    let out = simulate::run(&state, simulate_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert_eq!(out.failure_count, 150);
    assert_eq!(out.diagnostics.len(), 100);
}

#[tokio::test]
async fn runs_that_dont_end_are_stopped_by_the_limits() {
    let state = engine().await;
    let (_tmp, src) = project();
    // A clock forever, with no `timescale and no $finish.
    let forever = "module main_tb;\n  reg clk = 0;\n  initial $dumpvars(0, main_tb);\n  always #5 clk = ~clk;\nendmodule\n";
    std::fs::write(src.join("main_tb.v"), forever).unwrap();

    // Simulated time limit.
    let input = test_input(&src, json!({"max_sim_time_ns": 250}));
    let out = test::run(&state, input, &call()).await.unwrap();
    let tb = &out.testbenches[0];
    assert_eq!(tb.ending, Ending::SimTimeLimit, "{tb:#?}");
    assert_eq!(
        tb.ending_text.as_deref(),
        Some("main_tb.v was stopped at its simulation time limit. Does it end with $finish?")
    );
    assert!(!tb.passed);
    assert!(
        tb.diagnostics.is_empty(),
        "no timescale warning: {:#?}",
        tb.diagnostics
    );
    assert!(src.join("_build/main_tb.vcd").is_file());

    // Real time limit.
    let start = std::time::Instant::now();
    let input = test_input(&src, json!({"timeout_seconds": 1}));
    let out = test::run(&state, input, &call()).await.unwrap();
    assert_eq!(out.testbenches[0].ending, Ending::Timeout);
    assert_eq!(
        out.testbenches[0].ending_text.as_deref(),
        Some("main_tb.v was stopped because it ran too long. Does it end with $finish?")
    );
    assert!(!out.passed);
    assert!(start.elapsed() < std::time::Duration::from_secs(8));

    let input = simulate_input(&src, json!({"max_sim_time_ns": 100}));
    let out = simulate::run(&state, input, &call()).await.unwrap();
    assert_eq!(out.ending, Ending::SimTimeLimit);
    let input = simulate_input(&src, json!({"timeout_seconds": 1}));
    let out = simulate::run(&state, input, &call()).await.unwrap();
    assert_eq!(out.ending, Ending::Timeout);
    assert!(
        out.ending_text
            .as_deref()
            .is_some_and(|t| t.starts_with("main_tb.v was stopped because it ran too long."))
    );

    for (extra, needle) in [
        (json!({"max_sim_time_ns": 0}), "max_sim_time_ns"),
        (json!({"timeout_seconds": 0}), "timeout_seconds"),
    ] {
        let err = simulate::run(&state, simulate_input(&src, extra), &call())
            .await
            .unwrap_err();
        assert!(err.message.contains(needle), "{}", err.message);
    }
}

#[tokio::test]
async fn a_testbench_without_finish_fails_and_long_output_is_shortened() {
    let state = engine().await;
    let (_tmp, src) = project();
    // Prints 1000 lines, then runs out of events without $finish.
    std::fs::write(
        src.join("main_tb.v"),
        "module main_tb;\n  integer i;\n  initial for (i = 0; i < 1000; i = i + 1) $display(\"line %0d\", i);\nendmodule\n",
    )
    .unwrap();
    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    let tb = &out.testbenches[0];
    assert_eq!(tb.ending, Ending::NoFinish);
    assert_eq!(
        tb.ending_text.as_deref(),
        Some(
            "main_tb.v ended without calling $finish, which usually means it stopped early by mistake."
        )
    );
    assert!(!tb.passed);
    assert!(tb.output.starts_with("line 0\n"));
    assert!(
        tb.output.contains("\n[... 600 lines left out ...]\n"),
        "{}",
        &tb.output[..100]
    );
    assert!(tb.output.ends_with("line 999"));
    assert_eq!(tb.output.lines().count(), 401);
    // The file has all of it.
    let all = std::fs::read_to_string(src.join("_build/main_tb.output.txt")).unwrap();
    assert_eq!(all.lines().count(), 1000);
}

#[tokio::test]
async fn results_list_commands_that_run_again_without_the_engine() {
    let state = engine().await;
    let (_tmp, src) = project();
    let out = lint::run(&state, lint_input(&src, json!({})), &call())
        .await
        .unwrap();
    assert!(out.passed);
    assert_eq!(out.commands.len(), 1);
    let cmd = &out.commands[0];
    assert_eq!(cmd.tool, "verilator_bin");
    assert!(cmd.package.as_deref().unwrap().ends_with("(oss-cad-suite)"));
    // The shell line reproduces the result: clean, then a warning.
    // A shell line on macOS and Linux, a cmd line on Windows.
    let rerun = |shell: &str| {
        #[cfg(unix)]
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(shell)
            .output();
        #[cfg(windows)]
        let out = {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("cmd")
                .raw_arg(format!("/S /C \"{shell}\""))
                .output()
        };
        out.unwrap()
    };
    assert!(rerun(&cmd.shell).status.success());
    std::fs::write(src.join("main.v"), MAIN.replace(".I3(q[3])", ".I3(q)")).unwrap();
    let again = rerun(&cmd.shell);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("WIDTHTRUNC"));

    let out = test::run(&state, test_input(&src, json!({})), &call())
        .await
        .unwrap();
    let tools: Vec<_> = out.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["iverilog", "vvp"]);
}

#[tokio::test]
async fn failed_calls_carry_their_commands_in_the_error() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("rtl/counter.v"),
        COUNTER.replace("cnt + 1'b1;", "cnt +;"),
    )
    .unwrap();
    let args = serde_json::to_value(json!({
        "board": "alhambra-ii",
        "source_folder": src,
        "source_files": ["main.v", "rtl/counter.v"],
        "testbench_files": ["main_tb.v"],
        "build_folder": src.join("_build"),
    }))
    .unwrap();
    let result = logix_engine::tools::call(&state, "test", args.as_object().cloned(), &call())
        .await
        .unwrap();
    assert_eq!(result.is_error, Some(true));
    let err = result.structured_content.unwrap();
    assert_eq!(err["category"], "design");
    let commands = err["data"]["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 1, "{err:#}");
    assert_eq!(commands[0]["tool"], "iverilog");
    assert!(commands[0]["shell"].as_str().unwrap().contains("iverilog"));
}

/// An ECP5 design with a primitive that has a simulation model (a LUT) and
/// one that only has a black box for lint (the PLL).
const ECP5_MAIN: &str = r#"module main(input CLK, output LED0, output LED1);
  wire [3:0] q;
  counter c(.clk(CLK), .q(q));
  LUT4 #(.INIT(16'h8000)) all_ones (.A(q[0]), .B(q[1]), .C(q[2]), .D(q[3]), .Z(LED0));
`ifdef SYNTHESIZE
  /* verilator lint_off PINMISSING */
  EHXPLLL #(.CLKI_DIV(1), .CLKFB_DIV(4), .CLKOP_DIV(6)) pll (.CLKI(CLK), .CLKFB(LED1), .CLKOP(LED1));
`else
  assign LED1 = CLK;
`endif
endmodule
"#;

#[tokio::test]
async fn ice40_inputs_left_unconnected_have_their_defaults() {
    // As on the FPGA: a LUT's inputs are 0, and a RAM's clock enables 1.
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        r#"
module main (input clk, output lut, output [15:0] data);
  SB_LUT4 #(.LUT_INIT(16'h0001)) lut4 (.O(lut), .I0(1'b0));
  SB_RAM40_4K #(.WRITE_MODE(0), .READ_MODE(0)) ram (
    .RDATA(data), .RADDR(11'd3), .RCLK(clk), .RE(1'b1),
    .WADDR(11'd3), .WCLK(clk), .WE(1'b1), .WDATA(16'hBEEF), .MASK(16'h0000)
  );
endmodule
"#,
    )
    .unwrap();
    std::fs::write(
        src.join("main_tb.v"),
        r#"
module main_tb;
  reg clk = 0;
  wire lut;
  wire [15:0] data;
  main dut(.clk(clk), .lut(lut), .data(data));
  always #5 clk = ~clk;
  initial begin
    #100;
    if (lut !== 1'b1) $fatal(1, "lut is %b", lut);
    if (data !== 16'hBEEF) $fatal(1, "data is %h", data);
    $finish;
  end
endmodule
"#,
    )
    .unwrap();
    let files = json!({"source_files": ["main.v"]});
    let out = lint::run(&state, lint_input(&src, files.clone()), &call())
        .await
        .unwrap();
    assert!(out.passed, "{:#?}", out.diagnostics);
    let out = test::run(&state, test_input(&src, files), &call())
        .await
        .unwrap();
    assert!(out.passed, "{out:#?}");
}

#[tokio::test]
async fn ecp5_lint_test_and_simulate_use_the_ecp5_models() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main.v"), ECP5_MAIN).unwrap();

    let c = call();
    let out = lint::run(
        &state,
        lint_input(&src, json!({"board": "icesugar-pro"})),
        &c,
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);
    let args = &out.commands[0].args;
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/ecp5/cells_bb.v")),
        "{args:?}"
    );
    // Without a top module, warnings in the models are still off.
    let out = lint::run(
        &state,
        lint_input(&src, json!({"board": "icesugar-pro", "top_module": null})),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);

    let out = test::run(
        &state,
        test_input(&src, json!({"board": "icesugar-pro"})),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.testbenches);
    let args = &out.commands[0].args;
    assert!(args.contains(&"-DNO_INCLUDES".to_string()), "{args:?}");
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/ecp5/cells_sim.v")),
        "{args:?}"
    );
}

/// A Gowin design with a primitive that has a simulation model (a LUT) and
/// one that only has a black box for lint (IODELAY, from the GW1N file).
const GOWIN_MAIN: &str = r#"module main(input CLK, output LED0, output LED1);
  wire [3:0] q;
  counter c(.clk(CLK), .q(q));
  LUT4 #(.INIT(16'h8000)) all_ones (.I0(q[0]), .I1(q[1]), .I2(q[2]), .I3(q[3]), .F(LED0));
`ifdef SYNTHESIZE
  IODELAY #(.C_STATIC_DLY(0)) delay (.DI(CLK), .SDTAP(1'b0), .SETN(1'b0), .VALUE(1'b0), .DF(), .DO(LED1));
`else
  assign LED1 = CLK;
`endif
endmodule
"#;

#[tokio::test]
async fn gowin_lint_test_and_simulate_use_the_gowin_models() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main.v"), GOWIN_MAIN).unwrap();
    let board = json!({"board": "sipeed-tang-nano-9k"});

    let out = lint::run(&state, lint_input(&src, board.clone()), &call())
        .await
        .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);
    let args = &out.commands[0].args;
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/gowin/cells_xtra_gw1n.v")),
        "{args:?}"
    );
    // Without a top module, warnings in the models are still off.
    let out = lint::run(
        &state,
        lint_input(
            &src,
            json!({"board": "sipeed-tang-nano-9k", "top_module": null}),
        ),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);
    // A GW2A board gets the GW2A black boxes.
    let out = lint::run(
        &state,
        lint_input(&src, json!({"board": "sipeed-tang-nano-20k"})),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);
    assert!(out.commands[0].args.iter().any(|a| {
        a.replace('\\', "/")
            .ends_with("share/yosys/gowin/cells_xtra_gw2a.v")
    }));

    let out = test::run(&state, test_input(&src, board), &call())
        .await
        .unwrap();
    assert!(out.passed, "{:?}", out.testbenches);
    let args = &out.commands[0].args;
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/gowin/cells_sim.v")),
        "{args:?}"
    );
}

/// A Xilinx design with a primitive that has a simulation model (a LUT) and
/// one that only has a black box for lint (the PLL).
const XILINX_MAIN: &str = r#"module main(input CLK, output LED0, output LED1);
  wire [3:0] q;
  counter c(.clk(CLK), .q(q));
  LUT4 #(.INIT(16'h8000)) all_ones (.I0(q[0]), .I1(q[1]), .I2(q[2]), .I3(q[3]), .O(LED0));
`ifdef SYNTHESIZE
  wire fb;
  /* verilator lint_off PINCONNECTEMPTY */
  PLLE2_BASE #(.CLKFBOUT_MULT(8), .CLKIN1_PERIOD(10.0)) pll (
    .CLKIN1(CLK), .CLKFBIN(fb), .CLKFBOUT(fb), .CLKOUT0(LED1), .RST(1'b0), .PWRDWN(1'b0),
    .CLKOUT1(), .CLKOUT2(), .CLKOUT3(), .CLKOUT4(), .CLKOUT5(), .LOCKED()
  );
`else
  assign LED1 = CLK;
`endif
endmodule
"#;

#[tokio::test]
async fn xilinx_lint_test_and_simulate_use_the_xilinx_models() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main.v"), XILINX_MAIN).unwrap();
    let board = json!({"board": "arty-a7-35t"});

    let out = lint::run(&state, lint_input(&src, board.clone()), &call())
        .await
        .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);
    let args = &out.commands[0].args;
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/xilinx/cells_xtra.v")),
        "{args:?}"
    );
    // Without a top module, warnings in the models are still off.
    let out = lint::run(
        &state,
        lint_input(&src, json!({"board": "arty-a7-35t", "top_module": null})),
        &call(),
    )
    .await
    .unwrap();
    assert!(out.passed, "{:?}", out.diagnostics);

    let out = test::run(&state, test_input(&src, board), &call())
        .await
        .unwrap();
    assert!(out.passed, "{:?}", out.testbenches);
    let args = &out.commands[0].args;
    assert!(
        args.iter().any(|a| a
            .replace('\\', "/")
            .ends_with("share/yosys/xilinx/cells_sim.v")),
        "{args:?}"
    );
}

// ----- Pages for the browser tests (tests/pages/, the user's request,
// 2026-11-22): waveform viewer pages of tests/designs/pages, the Morse
// beacon, plain and with saved views that no longer match the run (a
// testbench changed since). The browser tests open them from
// target/tmp/pages.

/// Where the browser tests find the pages.
fn pages_folder() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("pages")
}

#[tokio::test]
async fn writes_the_waveform_pages_the_browser_tests_use() {
    let state = engine().await;
    let out_dir = pages_folder();
    std::fs::create_dir_all(&out_dir).unwrap();
    // Each case: its page's name, and the saved view (None: no view).
    let cases: Vec<(&str, Option<Value>)> = vec![
        ("plain", None),
        // Signals renamed or deleted since, between ones still there.
        (
            "stale-gone",
            Some(json!({"version": 1, "rows": [
                {"signal": "morse_tb.clk", "show_as": "bin", "color": 1},
                {"signal": "morse_tb.renamed_signal", "show_as": "hex", "color": 2},
                {"group": "Design"},
                {"signal": "morse_tb.dut.gone", "show_as": "dec", "color": 3},
                {"signal": "morse_tb.led_on", "show_as": "bin", "color": 4}
            ]})),
        ),
        // A bus that was wider: bits past its width, and a 1-bit signal
        // saved as expanded and analog.
        (
            "stale-width",
            Some(json!({"version": 1, "rows": [
                {"signal": "morse_tb.dut.pattern", "show_as": "bin", "color": 2, "expanded": true},
                {"signal": "morse_tb.dut.pattern[9]", "show_as": "bin", "color": 2},
                {"signal": "morse_tb.dut.pattern[5]", "show_as": "bin", "color": 2},
                {"signal": "morse_tb.led_on", "show_as": "bin", "color": 4, "expanded": true, "analog": true}
            ]})),
        ),
        // The clock it counted cycles of is gone.
        (
            "stale-clock",
            Some(json!({"version": 1, "rows": [
                {"signal": "morse_tb.clk", "show_as": "bin", "color": 1}
            ], "clock": "morse_tb.old_clock", "time_base": "cycles"})),
        ),
        // A shorter run: zoom, cursor and marker past its end.
        (
            "stale-range",
            Some(json!({"version": 1, "rows": [
                {"signal": "morse_tb.led_on", "show_as": "bin", "color": 4}
            ], "view": {"from": 900000000, "to": 990000000},
               "cursor": 950000000, "marker": 960000000})),
        ),
        // Nothing left of the saved rows.
        (
            "stale-empty",
            Some(json!({"version": 1, "rows": [
                {"signal": "morse_tb.old_a", "show_as": "bin", "color": 1},
                {"signal": "morse_tb.old_b", "show_as": "hex", "color": 2}
            ]})),
        ),
        // Rows the viewer never wrote.
        (
            "stale-garbage",
            Some(json!({"version": 1, "rows": [
                {"signal": 5}, {}, null, "text", {"group": 7},
                {"signal": "morse_tb.led_on", "show_as": "nonsense", "color": 99}
            ]})),
        ),
    ];
    for (name, view) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let src = dunce::canonicalize(tmp.path()).unwrap();
        let design = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/pages");
        for f in ["morse.v", "morse_tb.v"] {
            std::fs::copy(design.join(f), src.join(f)).unwrap();
        }
        let mut input = json!({
            "board": "icesugar-1-5",
            "source_folder": src,
            "source_files": ["morse.v"],
            "testbench_file": "morse_tb.v",
            "build_folder": src.join("_build"),
            "open": false,
        });
        if let Some(v) = view {
            std::fs::write(src.join("morse_tb.view"), v.to_string()).unwrap();
            input["view_file"] = json!("morse_tb.view");
        }
        let out = simulate::run(&state, serde_json::from_value(input).unwrap(), &call())
            .await
            .unwrap();
        assert!(out.passed, "{name}: {out:#?}");
        std::fs::copy(
            src.join("_build").join(&out.page_file),
            out_dir.join(format!("{name}.html")),
        )
        .unwrap();
        // The same waveform opened without its testbench: no signal knows
        // its place.
        if name == "plain" {
            let vcd = src.join("_build/morse_tb.vcd");
            std::fs::remove_file(src.join("_build/morse_tb.vcd.testbench.json")).unwrap();
            let input = json!({"waveform_file": vcd, "build_folder": src.join("_view_build"), "open": false});
            let page = open_waveform::run(&state, serde_json::from_value(input).unwrap())
                .unwrap()
                .page_file;
            std::fs::copy(page, out_dir.join("no-testbench.html")).unwrap();
        }
    }
}

/// A design file without a `timescale gets 1 ns / 1 ps, whatever the
/// FPGA's models set before it (iCE40's cells_sim.v sets 1 ps).
#[tokio::test]
async fn design_files_without_a_timescale_get_nanoseconds() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("late.v"),
        "module late (output reg q = 1'b0);\n  initial #10 q = 1'b1;\nendmodule\n",
    )
    .unwrap();
    std::fs::write(
        src.join("late_tb.v"),
        r#"`timescale 1ns / 1ps
module late_tb;
  wire q;
  late dut(.q(q));
  initial begin
    #9;
    if (q !== 1'b0) $error("q is 1 at 9 ns");
    #2;
    if (q !== 1'b1) $error("q is 0 at 11 ns");
    $finish;
  end
endmodule
"#,
    )
    .unwrap();
    let input = test_input(
        &src,
        json!({"source_files": ["late.v"], "testbench_files": ["late_tb.v"]}),
    );
    let out = test::run(&state, input, &call()).await.unwrap();
    assert!(out.passed, "{out:#?}");
    let output = &out.testbenches[0].output;
    assert!(!output.contains("timescale"), "{output}");
}
