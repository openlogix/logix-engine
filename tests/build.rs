//! Build and clean_build tests with the real toolchain. They share one engine
//! folder, target/tmp/test-engine, so oss-cad-suite (about 526 MB) and
//! openxc7 (about 124 MB) are downloaded once and reused by later runs. CI
//! caches them.

#![allow(clippy::result_large_err)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use logix_engine::artifacts::{OperationStatus, OperationTool};
use logix_engine::errors::Category;
use logix_engine::packages::PackageManager;
use logix_engine::packages::{manifest, remote_config};
use logix_engine::progress::{NoProgress, Phases, ProgressSink};
use logix_engine::state::{self, EngineState};
use logix_engine::tools::{Call, build, clean_build, get_artifacts};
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
    READY
        .get_or_init(|| async {
            let missing = packages.needing_download(&["logix-core"]).await.unwrap();
            let phases = Phases::new(Arc::new(NoProgress), missing.len());
            packages
                .ensure(&missing, true, &phases, &CancellationToken::new())
                .await
                .expect("download logix-core for the build tests");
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

/// The plain names of a build's clocks, each with its net and a speed.
fn clock_names(out: &build::BuildOutput) -> Vec<String> {
    for c in &out.clocks_summary {
        assert!(!c.net.is_empty() && c.max_mhz > 0.0, "{c:?}");
    }
    out.clocks_summary.iter().map(|c| c.name.clone()).collect()
}

/// A build's resource by its toolchain name.
fn res<'a>(out: &'a build::BuildOutput, name: &str) -> &'a logix_engine::build::summary::Resource {
    out.resources
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no {name}: {:?}", out.resources))
}

fn call() -> Call {
    Call::new(Arc::new(NoProgress), CancellationToken::new())
}

const BLINK: &str = r#"`include "defs.vh"
module main(input CLK, output LED0, output LED1);
  reg [23:0] cnt = 0;
  always @(posedge CLK) cnt <= cnt + 1;
  assign LED0 = cnt[23];
`ifdef SYNTHESIZE
  assign LED1 = `LED1_VALUE;
`endif
endmodule
"#;

const PCF: &str = "set_io LED0 45\nset_io LED1 44\nset_io CLK 49\n";

/// A project folder with a blink design for the Alhambra II.
fn project() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap().join("proj");
    std::fs::create_dir_all(src.join("inc")).unwrap();
    std::fs::write(src.join("main.v"), BLINK).unwrap();
    std::fs::write(src.join("defs.vh"), "`define LED1_VALUE 1'b1\n").unwrap();
    std::fs::write(src.join("pinout.pcf"), PCF).unwrap();
    (tmp, src)
}

fn request(src: &Path, extra: Value) -> build::BuildInput {
    let mut v = json!({
        "board": "alhambra-ii",
        "top_module": "main",
        "source_folder": src,
        "source_files": ["main.v"],
        "constraint_file": "pinout.pcf",
        "build_folder": src.join("_build"),
    });
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    serde_json::from_value(v).expect("a valid build input")
}

async fn build_it(
    state: &EngineState,
    src: &Path,
    extra: Value,
) -> Result<build::BuildOutput, logix_engine::errors::ToolError> {
    build::run(state, request(src, extra), &call()).await
}

/// Writes custom boards to `dir/name` and returns the file's absolute path,
/// for custom_boards_folder.
/// Writes `boards` (ID to board) as a custom boards folder `dir/name`, a
/// file per board, and gives its path.
fn boards_file(dir: &Path, name: &str, boards: &Value) -> String {
    let path = dir.join(name);
    std::fs::create_dir_all(&path).unwrap();
    for (id, b) in boards.as_object().unwrap() {
        std::fs::write(
            path.join(format!("{id}.json")),
            serde_json::to_string_pretty(b).unwrap(),
        )
        .unwrap();
    }
    path.to_string_lossy().into_owned()
}

/// The clock check: known speeds from the board's clock and a PLL, targets
/// and margins, the names the design gives its clocks, and the failures.
#[tokio::test]
async fn checks_the_clocks_speeds() {
    use logix_engine::build::clocks::{ClockResult, ClockSource};
    use logix_engine::build::summary::ClockCheck;
    let state = engine().await;
    let (_tmp, src) = project();
    // The top module's wire `fast` only connects two modules' ports, so
    // synthesis drops its name.
    std::fs::write(
        src.join("main.v"),
        r#"module main(input CLK, output LED0, output LED1);
  wire fast;
  pll pll_i(.clk_in(CLK), .clk_out(fast));
  blink fast_i(.clk(fast), .led(LED0));
  blink slow_i(.clk(CLK), .led(LED1));
endmodule
module blink(input clk, output led);
  reg [23:0] cnt = 0;
  always @(posedge clk) cnt <= cnt + 1;
  assign led = cnt[23];
endmodule
module pll(input clk_in, output clk_out);
  SB_PLL40_CORE #(.FEEDBACK_PATH("SIMPLE"), .DIVR(4'd0), .DIVF(7'd63), .DIVQ(3'd4),
    .FILTER_RANGE(3'd1)) p (.REFERENCECLK(clk_in), .PLLOUTCORE(clk_out),
    .RESETB(1'b1), .BYPASS(1'b0));
endmodule
"#,
    )
    .unwrap();
    // Not asked for: the known speeds and default margins, no results.
    let out = build_it(&state, &src, json!({})).await.unwrap();
    assert_eq!(out.clock_check, ClockCheck::Off);
    let clock = |out: &build::BuildOutput, name: &str| {
        out.clocks_summary
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no {name}: {:?}", out.clocks_summary))
            .clone()
    };
    let (slow, fast) = (clock(&out, "CLK"), clock(&out, "fast"));
    assert_eq!(
        (slow.known_mhz, slow.known_from),
        (Some(12.0), Some(ClockSource::Board))
    );
    assert_eq!(
        (fast.known_mhz, fast.known_from),
        (Some(48.0), Some(ClockSource::Pll))
    );
    assert_eq!((fast.margin_percent, fast.required_mhz), (20.0, Some(57.6)));
    assert_eq!(fast.result, None);

    // Asked for: checked on the same build, without building again.
    let on = build_it(&state, &src, json!({"check_clocks": true}))
        .await
        .unwrap();
    assert!(on.up_to_date);
    assert_eq!(on.clock_check, ClockCheck::Passed);
    assert_eq!(clock(&on, "fast").result, Some(ClockResult::Ok));

    // Too slow, and a clock that isn't there: an error with the result.
    let bad = json!({"check_clocks": true,
        "clocks": {"fast": {"mhz": 2000, "margin_percent": 0}, "old": {"mhz": 1}}});
    let err = build_it(&state, &src, bad).await.unwrap_err();
    assert_eq!(err.category, logix_engine::errors::Category::Design);
    assert_eq!(err.message, "2 clocks didn't pass the clock check.");
    assert_eq!(
        err.action.as_ref().unwrap().code,
        logix_engine::errors::ActionCode::FixClocks
    );
    assert!(err.details.contains("target 2000 MHz. Too slow."));
    let result: build::BuildOutput =
        serde_json::from_value(err.data.unwrap()["build"].clone()).unwrap();
    assert_eq!(result.clock_check, ClockCheck::Failed);
    assert_eq!(result.unused_clocks, ["old"]);
    assert_eq!(clock(&result, "fast").result, Some(ClockResult::TooSlow));
    // Its bitstream can't be programmed, until a build passes again.
    let folder = src.join("_build");
    let failed = |f: &Path| logix_engine::build::read_record(f).unwrap().checks_failed;
    assert!(failed(&folder));
    build_it(&state, &src, json!({"check_clocks": true}))
        .await
        .unwrap();
    assert!(!failed(&folder));

    for (clocks, text) in [
        (json!({"fast": {"mhz": 0}}), "above 0"),
        (json!({"fast": {"mhz": -5}}), "above 0"),
        (json!({"fast": {"margin_percent": -1}}), "0 or more"),
    ] {
        let err = build_it(&state, &src, json!({"clocks": clocks}))
            .await
            .unwrap_err();
        assert_eq!(err.category, logix_engine::errors::Category::Request);
        assert!(err.message.contains(text), "{}", err.message);
    }
}

/// warnings_as_errors: lint's warnings and the build's, alone and with a
/// failed clock check.
#[tokio::test]
async fn warnings_fail_the_build_when_asked() {
    use logix_engine::errors::{ActionCode, Category, Severity};
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    let failed = || {
        logix_engine::build::read_record(&folder)
            .unwrap()
            .checks_failed
    };
    // No warnings: nothing to fail on.
    let strict = json!({"warnings_as_errors": true, "lint": true});
    let clean = build_it(&state, &src, strict.clone()).await.unwrap();
    assert!(clean.diagnostics.is_empty(), "{:#?}", clean.diagnostics);

    // A width mismatch, which only lint reports.
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);
  reg [3:0] n = 0;
  wire [7:0] wide = 8'd1;
  always @(posedge CLK) n <= n + wide;
  assign LED0 = n[3];
  assign LED1 = 0;
endmodule
",
    )
    .unwrap();
    let relaxed = build_it(&state, &src, json!({"lint": true})).await.unwrap();
    let count = relaxed.diagnostics.len();
    assert!(count > 0);
    assert!(!failed());
    let err = build_it(&state, &src, strict).await.unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert!(
        err.message.ends_with("treated as an error.")
            || err.message == format!("{count} warnings are treated as errors."),
        "{}",
        err.message
    );
    assert_eq!(err.action.as_ref().unwrap().code, ActionCode::FixWarnings);
    // Still warnings, once each, with the whole result.
    assert_eq!(err.diagnostics.len(), count);
    assert!(
        err.diagnostics
            .iter()
            .all(|d| d.severity == Severity::Warning)
    );
    let result: build::BuildOutput =
        serde_json::from_value(err.data.unwrap()["build"].clone()).unwrap();
    assert!(result.up_to_date);
    assert!(failed());

    // Without lint, there's no warning to fail on, and it can be programmed.
    build_it(&state, &src, json!({"warnings_as_errors": true}))
        .await
        .unwrap();
    assert!(!failed());

    // A warning of the build itself: again on a build that's up to date.
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);
  wire nothing;
  assign LED0 = nothing;
  assign LED1 = CLK;
endmodule
",
    )
    .unwrap();
    for up_to_date in [false, true] {
        let err = build_it(&state, &src, json!({"warnings_as_errors": true}))
            .await
            .unwrap_err();
        assert_eq!(err.action.as_ref().unwrap().code, ActionCode::FixWarnings);
        assert_eq!(err.data.unwrap()["build"]["up_to_date"], up_to_date);
    }
    // Both checks: one message, and the clocks' action.
    let both = json!({"warnings_as_errors": true, "check_clocks": true,
        "clocks": {"old": {"mhz": 1}}});
    let err = build_it(&state, &src, both).await.unwrap_err();
    assert!(
        err.message.contains("clock check. ") && err.message.contains("treated as"),
        "{}",
        err.message
    );
    assert_eq!(err.action.unwrap().code, ActionCode::FixClocks);
}

/// verbose_synthesis and verbose_pnr: each its own tool's output, on a build
/// that ran before too, with the same result.
#[tokio::test]
async fn one_tool_can_be_verbose() {
    use logix_engine::progress::{OutputSink, ToolLine};
    /// The tool of each line.
    #[derive(Default)]
    struct Tools(std::sync::Mutex<Vec<String>>);
    impl OutputSink for Tools {
        fn line(&self, line: &ToolLine) {
            self.0.lock().unwrap().push(line.tool.to_string());
        }
    }
    let state = engine().await;
    let (_tmp, src) = project();
    let run = async |extra: Value| {
        let tools = Arc::new(Tools::default());
        let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
        c.output = tools.clone();
        let out = build::run(&state, request(&src, extra), &c).await.unwrap();
        let tools = tools.0.lock().unwrap();
        let count = |tool: &str| tools.iter().filter(|t| t.starts_with(tool)).count();
        (count("yosys"), count("nextpnr"), out)
    };
    let quiet = run(json!({})).await;
    let synthesis = run(json!({"verbose_synthesis": true})).await;
    let pnr = run(json!({"verbose_pnr": true})).await;
    assert!(synthesis.0 > quiet.0 + 50, "{} {}", synthesis.0, quiet.0);
    assert_eq!(synthesis.1, quiet.1);
    assert!(pnr.1 > quiet.1 + 10, "{} {}", pnr.1, quiet.1);
    assert_eq!(pnr.0, quiet.0);
    for (_, _, out) in [&synthesis, &pnr] {
        assert!(!out.up_to_date);
        assert_eq!(out.warnings, quiet.2.warnings);
        assert_eq!(out.report, quiet.2.report);
    }
    // Quiet again: nothing to build.
    assert!(run(json!({})).await.2.up_to_date);
}

/// use_dsp: the FPGA's default, on, off, and too many for the FPGA.
#[tokio::test]
async fn multiplies_with_dsp_blocks_or_logic() {
    let state = engine().await;
    let (_tmp, src) = project();
    let design = |n: usize| {
        format!(
            "module main(input CLK, output reg LED0, output LED1);
  reg [{top}:0] s = 1;
  reg [15:0] r [0:{last}];
  reg [15:0] x;
  integer i;
  always @(posedge CLK) begin
    s <= {{s[{top}-1:0], ~s[{top}]}};
    x = 0;
    for (i = 0; i < {n}; i = i + 1) begin
      r[i] <= s[i*8+:8] * s[i*8+8+:8];
      x = x ^ r[i];
    end
    LED0 <= ^x;
  end
  assign LED1 = 0;
endmodule
",
            top = n * 8 + 7,
            last = n - 1
        )
    };
    std::fs::write(src.join("main.v"), design(2)).unwrap();
    std::fs::write(
        src.join("pins.pcf"),
        "set_io LED0 39\nset_io LED1 40\nset_io CLK 35\n",
    )
    .unwrap();
    let ask = |extra: Value| {
        let mut v = json!({"board": "icesugar-1-5", "constraint_file": "pins.pcf"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    // Off by default on an iCE40 UltraPlus.
    for (extra, used) in [
        (json!({}), 0),
        (json!({"use_dsp": true}), 2),
        (json!({"use_dsp": false}), 0),
    ] {
        let out = build_it(&state, &src, ask(extra.clone())).await.unwrap();
        assert_eq!(res(&out, "ICESTORM_DSP").used, used, "{extra}");
    }
    // The UP5K has 8.
    std::fs::write(src.join("main.v"), design(9)).unwrap();
    let err = build_it(&state, &src, ask(json!({"use_dsp": true})))
        .await
        .unwrap_err();
    assert!(
        err.message
            .starts_with("The design needs more DSP blocks than the FPGA has."),
        "{}",
        err.message
    );
    // An FPGA without them: ignored.
    std::fs::write(src.join("main.v"), design(2)).unwrap();
    build_it(&state, &src, json!({"use_dsp": true}))
        .await
        .unwrap();
}

/// A Gowin FPGA's multipliers are in the report whatever their size: an 8x8
/// multiplication takes a 9x9 one, a 32x32 one a 36x36.
#[tokio::test]
async fn the_report_has_every_size_of_gowin_multiplier() {
    let state = engine().await;
    for (width, cell, line) in [
        (8, "MULT9X9", "The design uses 1 of 20 multipliers (5%)."),
        (16, "MULT18X18", "The design uses 1 of 20 multipliers (5%)."),
        (
            32,
            "MULT36X36",
            "The design uses 4 of 20 multipliers (20%).",
        ),
    ] {
        let (_tmp, src) = project();
        let top = 2 * width - 1;
        std::fs::write(
            src.join("main.v"),
            format!(
                "module main(input clk, output led);
  reg [{top}:0] s = 0;
  reg [{top}:0] r = 0;
  always @(posedge clk) begin
    s <= {{s[{top}-1:0], ~s[{top}]}};
    r <= s[{width}-1:0] * s[{top}:{width}];
  end
  assign led = ^r;
endmodule
"
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("pins.cst"),
            "IO_LOC \"clk\" 52;\nIO_LOC \"led\" 10;\n",
        )
        .unwrap();
        let out = build_it(
            &state,
            &src,
            json!({"board": "sipeed-tang-nano-9k", "constraint_file": "pins.cst"}),
        )
        .await
        .unwrap();
        assert_eq!(res(&out, cell).used, 1, "{width}");
        assert!(out.report.contains(line), "{width}: {}", out.report);
    }
}

/// The iCE40 UltraPlus's large single-port RAMs are in the report for people
/// (a user's report, 2026-12-30: only the full list of resources had them).
#[tokio::test]
async fn the_report_has_the_ultraplus_spram() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);
  reg [13:0] addr = 14'd0;
  wire [15:0] q;
  always @(posedge CLK) addr <= addr + 14'd1;
  SB_SPRAM256KA ram (
    .ADDRESS(addr), .DATAIN({2'b00, addr}), .MASKWREN(4'b1111),
    .WREN(addr[0]), .CHIPSELECT(1'b1), .CLOCK(CLK), .STANDBY(1'b0),
    .SLEEP(1'b0), .POWEROFF(1'b1), .DATAOUT(q)
  );
  assign LED0 = ^q;
  assign LED1 = 1'b0;
endmodule
",
    )
    .unwrap();
    std::fs::write(
        src.join("pins.pcf"),
        "set_io LED0 39\nset_io LED1 40\nset_io CLK 35\n",
    )
    .unwrap();
    let out = build_it(
        &state,
        &src,
        json!({"board": "icesugar-1-5", "constraint_file": "pins.pcf"}),
    )
    .await
    .unwrap();
    let spram = res(&out, "ICESTORM_SPRAM");
    assert_eq!((spram.used, spram.available), (1, 4));
    assert!(
        out.report
            .contains("The design uses 1 of 4 SPRAM blocks (25%)."),
        "{}",
        out.report
    );
}

#[tokio::test]
async fn builds_then_is_up_to_date_until_an_input_changes() {
    let state = engine().await;
    let (_tmp, src) = project();
    let out_dir = src.join("_build");

    let out = build_it(&state, &src, json!({})).await.unwrap();
    assert!(!out.up_to_date);
    // The variant the build is for, in full, though the request named none.
    assert_eq!(
        out.board_variant,
        logix_engine::catalog::Selector::new("usb", "flash")
    );
    let tools: Vec<_> = out.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["yosys", "nextpnr-ice40", "icepack"]);
    assert!(
        out.commands[0]
            .package
            .as_deref()
            .unwrap()
            .ends_with("(oss-cad-suite)")
    );
    assert_eq!(out.commands[0].cwd, src.to_string_lossy());
    assert_eq!(out.bitstream, "hardware.bin");
    // The plain-language summary: logic cells first, as the build used them.
    let main = &out.resources_summary[0];
    assert_eq!(
        (main.kind.as_str(), main.label.as_str()),
        ("logic_cells", "logic cells")
    );
    assert_eq!(main.used, res(&out, "ICESTORM_LC").used);
    assert!(out.resources_summary.iter().any(|r| r.kind == "io_pins"));
    // Each resource described, with its share; the report's text for people.
    assert_eq!(
        res(&out, "ICESTORM_LC").percent,
        out.resources_summary[0].percent
    );
    assert!(res(&out, "SB_IO").description.is_some());
    assert!(out.report.starts_with("The design uses "), "{}", out.report);
    assert!(out.report.contains("Clock CLK: max "), "{}", out.report);
    assert!(
        out.report_summary.starts_with("Uses "),
        "{}",
        out.report_summary
    );
    let bin = std::fs::read(out_dir.join("hardware.bin")).unwrap();
    assert!(bin.len() > 100_000, "an hx8k bitstream is about 135 KB");
    let lc = &res(&out, "ICESTORM_LC");
    assert!(lc.used > 0 && lc.available == 7680, "{lc:?}");
    assert_eq!(res(&out, "SB_IO").used, 3);
    assert_eq!(out.clocks_summary.len(), 1);
    assert_eq!(clock_names(&out), ["CLK"], "{:?}", out.clocks_summary);
    assert!(
        out.clocks_summary.iter().all(|c| c.max_mhz > 50.0),
        "{:?}",
        out.clocks_summary
    );
    for f in [
        ".logix-build",
        "build-record.json",
        "synth.log",
        "pnr.log",
        "hardware.json",
    ] {
        assert!(out_dir.join(f).exists(), "{f}");
    }

    // Same inputs: up to date, same result.
    let again = build_it(&state, &src, json!({})).await.unwrap();
    assert!(again.up_to_date);
    assert!(
        again.commands.is_empty(),
        "an up-to-date build runs nothing"
    );
    assert_eq!(again.resources, out.resources);

    // An included file changes: rebuilds.
    std::fs::write(src.join("defs.vh"), "`define LED1_VALUE 1'b0\n").unwrap();
    assert!(!build_it(&state, &src, json!({})).await.unwrap().up_to_date);
    // A define changes: rebuilds.
    assert!(
        !build_it(&state, &src, json!({"defines": {"X": "1"}}))
            .await
            .unwrap()
            .up_to_date
    );
    assert!(
        build_it(&state, &src, json!({"defines": {"X": "1"}}))
            .await
            .unwrap()
            .up_to_date
    );
}

/// An ECP5 build with the standard commands, for the iCESugar-Pro.
#[tokio::test]
async fn builds_an_ecp5_design() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-ecp5");
    for f in ["main.v", "main.lpf"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let out = build_it(
        &state,
        &src,
        json!({"board": "icesugar-pro", "constraint_file": "main.lpf"}),
    )
    .await
    .unwrap();
    let tools: Vec<_> = out.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["yosys", "nextpnr-ecp5", "ecppack"]);
    assert!(
        out.commands[0]
            .args
            .iter()
            .any(|a| a.contains("; synth_ecp5 -top main"))
    );
    // nextpnr gets the top module first.
    assert_eq!(out.commands[1].args[1..3], ["--top", "main"]);
    let pnr = &out.commands[1].args[3..];
    assert_eq!(
        &pnr[..6],
        ["--25k", "--package", "CABGA256", "--speed", "6", "--json"]
    );
    assert!(pnr.contains(&"--timing-allow-fail".to_string()));
    assert_eq!(out.bitstream, "hardware.bit");
    let bit = std::fs::read(src.join("_build/hardware.bit")).unwrap();
    assert!(bit.len() > 10_000, "{}", bit.len());
    assert!(res(&out, "TRELLIS_COMB").used > 0, "{:?}", out.resources);
    assert_eq!(out.clocks_summary.len(), 1, "{:?}", out.clocks_summary);
    assert_eq!(clock_names(&out), ["CLK"], "{:?}", out.clocks_summary);

    // Another variant changes only how the board is programmed, not the
    // bitstream: up to date, and the build record keeps the new variant for
    // program_board.
    let ram = json!({"board": "icesugar-pro", "constraint_file": "main.lpf",
                     "board_variant": {"connection": "usb", "memory": "ram"}});
    assert!(
        build_it(&state, &src, ram.clone())
            .await
            .unwrap()
            .up_to_date
    );
    let record: Value =
        serde_json::from_slice(&std::fs::read(src.join("_build/build-record.json")).unwrap())
            .unwrap();
    assert_eq!(
        record["board"]["variant"]["selector"],
        json!({"connection": "usb", "memory": "ram"})
    );
    assert_eq!(record["board"]["name"], "Icesugar Pro (RAM)");
    assert!(build_it(&state, &src, ram).await.unwrap().up_to_date);
    let err = build_it(
        &state,
        &src,
        json!({"board": "icesugar-pro", "constraint_file": "main.lpf",
               "board_variant": {"connection": "usb", "memory": "eeprom"}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.category, logix_engine::errors::Category::Request);
    assert!(
        err.message.contains(
            "no variant with connection usb, memory eeprom. Its variants: (connection usb, memory flash), (connection usb, memory ram)"
        ),
        "{}",
        err.message
    );

    // A pin that doesn't exist is a design error.
    std::fs::write(
        src.join("main.lpf"),
        "LOCATE COMP \"CLK\" SITE \"P6\";\nLOCATE COMP \"LED0\" SITE \"ZZ99\";\n",
    )
    .unwrap();
    let err = build_it(
        &state,
        &src,
        json!({"board": "icesugar-pro", "constraint_file": "main.lpf"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.category,
        logix_engine::errors::Category::Design,
        "{err:?}"
    );
    assert!(!src.join("_build/hardware.bit").exists());
}

/// A Gowin build with the standard commands, for the Tang Nano 9K.
#[tokio::test]
async fn builds_a_gowin_design() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-gowin");
    for f in ["main.v", "main.cst"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let input = json!({"board": "sipeed-tang-nano-9k", "constraint_file": "main.cst"});
    // gowin_pack's warnings about missing Python speedups are hidden (an
    // output rule), and nothing else of it.
    #[derive(Default)]
    struct Lines(std::sync::Mutex<Vec<String>>);
    impl logix_engine::progress::OutputSink for Lines {
        fn line(&self, line: &logix_engine::progress::ToolLine) {
            self.0
                .lock()
                .unwrap()
                .push(format!("{}: {}", line.tool, line.text));
        }
    }
    let lines = Arc::new(Lines::default());
    let mut c = call();
    c.output = lines.clone();
    let out = build::run(&state, request(&src, input.clone()), &c)
        .await
        .unwrap();
    let shown = lines.0.lock().unwrap().clone();
    assert!(
        !shown.iter().any(|l| l.contains("is not available")),
        "{shown:?}"
    );
    let tools: Vec<_> = out.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["yosys", "nextpnr-himbaechel", "gowin_pack"]);
    assert!(
        out.commands[0]
            .args
            .iter()
            .any(|a| a.contains("; synth_gowin -top main; write_json "))
    );
    // nextpnr gets the top module first.
    assert_eq!(out.commands[1].args[1..3], ["--top", "main"]);
    let pnr = &out.commands[1].args[3..];
    assert_eq!(
        &pnr[..10],
        [
            "--device",
            "GW1NR-LV9QN88PC6/I5",
            "--json",
            "hardware.json",
            "--write",
            "hardware.pnr.json",
            "--report",
            "hardware.pnr",
            "--vopt",
            "family=GW1N-9C"
        ]
    );
    assert_eq!(pnr[10], "--vopt");
    assert!(pnr[11].starts_with("cst=") && pnr[11].ends_with("main.cst"));
    assert_eq!(
        out.commands[2].args[1..],
        ["-d", "GW1N-9C", "-o", "hardware.fs", "hardware.pnr.json"]
    );
    assert_eq!(out.bitstream, "hardware.fs");
    let fs = std::fs::read(src.join("_build/hardware.fs")).unwrap();
    assert!(fs.len() > 10_000, "{}", fs.len());
    assert!(
        res(&out, "LUT4").used > 0 && res(&out, "DFF").used > 0,
        "{:?}",
        out.resources
    );
    assert_eq!(out.clocks_summary.len(), 1, "{:?}", out.clocks_summary);
    assert_eq!(clock_names(&out), ["CLK"], "{:?}", out.clocks_summary);

    // A pin that doesn't exist is a design error.
    std::fs::write(
        src.join("main.cst"),
        "IO_LOC \"CLK\" 52;\nIO_LOC \"LED0\" 999;\n",
    )
    .unwrap();
    let err = build_it(&state, &src, input).await.unwrap_err();
    assert_eq!(
        err.category,
        logix_engine::errors::Category::Design,
        "{err:?}"
    );
    assert!(!src.join("_build/hardware.fs").exists());
}

/// A Xilinx build whose tristate buffers are in a submodule, as an I2C
/// controller's open-drain lines are: synthesis flattens the design, so they
/// merge into the pins' I/O buffers (without it nextpnr-xilinx had "no BELs
/// remaining to implement cell type '$_TBUF_'").
#[tokio::test]
async fn builds_a_xilinx_tristate_in_a_submodule() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/tristate-xilinx");
    for f in ["main.v", "main.xdc"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let input = json!({"board": "arty-a7-35t", "constraint_file": "main.xdc"});
    let out = build_it(&state, &src, input).await;
    assert!(out.is_ok(), "{out:?}");
    assert!(src.join("_build/hardware.bit").exists());
}

/// A Xilinx build with the standard commands, for the Arty A7-35T: yosys from
/// oss-cad-suite, the rest from openxc7.
#[tokio::test]
async fn builds_a_xilinx_design() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-xilinx");
    for f in ["main.v", "main.xdc"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let input = json!({"board": "arty-a7-35t", "constraint_file": "main.xdc"});
    // Whole, and the live output says so.
    #[derive(Default)]
    struct Said(std::sync::Mutex<Vec<String>>);
    impl logix_engine::progress::OutputSink for Said {
        fn line(&self, _: &logix_engine::progress::ToolLine) {}
        fn message(&self, text: &str) {
            self.0.lock().unwrap().push(text.to_string());
        }
    }
    let said = Arc::new(Said::default());
    let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
    c.output = said.clone();
    let mut whole_input = input.clone();
    whole_input["disable_compression"] = json!(true);
    let out = build::run(&state, request(&src, whole_input), &c)
        .await
        .unwrap();
    {
        let said = said.0.lock().unwrap();
        let [size] = &said[..] else {
            panic!("{said:?}")
        };
        assert!(size.starts_with("Bitstream: hardware.bit, 2,192,"));
        assert!(size.ends_with(" bytes, not compressed."), "{size}");
    }
    assert!(!out.commands[3].args.iter().any(|a| a.contains("compress")));
    let whole = 2_192_000..2_193_000;
    let bit = std::fs::read(src.join("_build/hardware.bit")).unwrap();
    assert!(whole.contains(&bit.len()), "{}", bit.len());

    // Built again without the option: it's part of what a build depends on.
    let out = build_it(&state, &src, input.clone()).await.unwrap();
    assert!(!out.up_to_date);
    let tools: Vec<_> = out.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(
        tools,
        ["yosys", "nextpnr-xilinx", "fasm2frames", "xc7frames2bit"]
    );
    let packages: Vec<_> = out
        .commands
        .iter()
        .map(|c| c.package.clone().unwrap_or_default())
        .collect();
    assert!(packages[0].ends_with("(oss-cad-suite)"), "{packages:?}");
    assert!(
        packages[1..].iter().all(|p| p.ends_with("(openxc7)")),
        "{packages:?}"
    );
    assert!(
        out.commands[0]
            .args
            .iter()
            .any(|a| a.contains("; synth_xilinx -flatten -arch xc7 -top main; write_json "))
    );
    // nextpnr gets the top module first.
    assert_eq!(out.commands[1].args[1..3], ["--top", "main"]);
    let pnr = &out.commands[1].args[3..];
    assert_eq!(&pnr[..3], ["--device", "xc7a35tcsg324-1", "-o"]);
    assert!(pnr[3].starts_with("xdc=") && pnr[3].ends_with("main.xdc"));
    assert_eq!(
        &pnr[4..10],
        [
            "-o",
            "fasm=hardware.fasm",
            "--json",
            "hardware.json",
            "--report",
            "hardware.pnr"
        ]
    );
    let frames = &out.commands[2].args[1..];
    assert!(
        frames[3]
            .replace('\\', "/")
            .ends_with("share/nextpnr/external/prjxray-db/artix7")
    );
    assert_eq!(&frames[4..], ["hardware.fasm", "hardware.frames"]);
    assert!(
        out.commands[3].args[2]
            .replace('\\', "/")
            .ends_with("prjxray-db/artix7/xc7a35tcsg324-1/part.yaml")
    );
    assert_eq!(out.bitstream, "hardware.bit");
    let bit = std::fs::read(src.join("_build/hardware.bit")).unwrap();
    // Compressed: a small design's is about 0.3 MB, not the FPGA's 2.2 MB.
    // Tools from before 2026-12-25 (the prod channel's, until its next
    // promotion) can't, and write the whole one.
    assert!(
        out.commands[3]
            .args
            .ends_with(&["--compress".into(), "--undefok=compress".into()])
    );
    assert!(
        (100_000..500_000).contains(&bit.len()) || whole.contains(&bit.len()),
        "{}",
        bit.len()
    );
    assert!(!out.resources.is_empty(), "{:?}", out.resources);
    assert_eq!(out.clocks_summary.len(), 1, "{:?}", out.clocks_summary);
    // The design's clock signal, as for the other families (openXC7
    // 2026-11-09 and later name the clock net after it).
    assert_eq!(clock_names(&out), ["CLK"], "{:?}", out.clocks_summary);

    // A pin that doesn't exist is a design error.
    std::fs::write(
        src.join("main.xdc"),
        "set_property PACKAGE_PIN E3 [get_ports CLK]\nset_property PACKAGE_PIN ZZ99 [get_ports LED0]\n",
    )
    .unwrap();
    let err = build_it(&state, &src, input).await.unwrap_err();
    assert_eq!(
        err.category,
        logix_engine::errors::Category::Design,
        "{err:?}"
    );
    assert!(!src.join("_build/hardware.bit").exists());
}

/// An empty module other than the top, such as a primitive's stub written for
/// a simulator, stays a black box: synthesis keeps the primitive.
#[tokio::test]
async fn an_empty_primitive_stub_keeps_the_primitive() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    std::fs::write(
        src.join("main.v"),
        "module SB_HFOSC (input CLKHFPU, input CLKHFEN, output CLKHF);\nendmodule\n\n\
         module main (output led);\n  wire clk;\n  SB_HFOSC osc (.CLKHFPU(1'b1), .CLKHFEN(1'b1), .CLKHF(clk));\n\
         \x20 reg [3:0] n = 0;\n  always @(posedge clk) n <= n + 1;\n  assign led = n[3];\nendmodule\n",
    )
    .unwrap();
    std::fs::write(src.join("pinout.pcf"), "set_io led 11\n").unwrap();
    let input = json!({"board": "icebreaker", "constraint_file": "pinout.pcf"});
    let out = build_it(&state, &src, input).await;
    assert!(out.is_ok(), "{:?}", out.err());
    let netlist = std::fs::read_to_string(src.join("_build/hardware.json")).unwrap();
    assert!(
        netlist.contains("\"type\": \"SB_HFOSC\""),
        "the oscillator is gone"
    );
}

/// Designs without logic build on every family: one with no ports and a pin
/// file without pins, and one whose only port is the clock input. yosys
/// makes such an empty module a black box, unless the synthesis script
/// unmarks the top module: nextpnr couldn't find it, and on Xilinx the input
/// got no I/O buffer ("IO port 'sys_clk' is missing an IO buffer").
#[tokio::test]
async fn designs_without_logic_build() {
    let state = engine().await;
    for (board, file, clock) in [
        ("alhambra-ii", "pinout.pcf", "set_io sys_clk 49\n"),
        (
            "icesugar-pro",
            "pinout.lpf",
            "LOCATE COMP \"sys_clk\" SITE \"P6\";\n",
        ),
        (
            "sipeed-tang-primer-20k-lite",
            "pinout.cst",
            "IO_LOC \"sys_clk\" H11;\n",
        ),
        (
            "arty-a7-35t",
            "pinout.xdc",
            "set_property -dict { PACKAGE_PIN E3 IOSTANDARD LVCMOS33 } [get_ports {sys_clk}]\n",
        ),
    ] {
        for (main, pins) in [
            ("module main;\nendmodule\n", "# No pins yet.\n"),
            ("module main (input sys_clk);\nendmodule\n", clock),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let src = dunce::canonicalize(tmp.path()).unwrap();
            std::fs::write(src.join("main.v"), main).unwrap();
            let pins = if file.ends_with(".cst") {
                pins.replace('#', "//")
            } else {
                pins.to_string()
            };
            std::fs::write(src.join(file), pins).unwrap();
            let input = json!({"board": board, "constraint_file": file});
            let out = build_it(&state, &src, input).await;
            assert!(out.is_ok(), "{board}, {main:?}: {:?}", out.err());
        }
    }
}

#[tokio::test]
async fn a_syntax_error_is_a_design_error_and_removes_the_old_bitstream() {
    let state = engine().await;
    let (_tmp, src) = project();
    let out_dir = src.join("_build");
    build_it(&state, &src, json!({})).await.unwrap();
    std::fs::write(out_dir.join("my-notes.txt"), "keep").unwrap();

    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);\n  reg x\n  assign LED0 = 1;\nendmodule\n",
    )
    .unwrap();
    let err = build_it(&state, &src, json!({})).await.unwrap_err();
    assert_eq!(err.category, Category::Design, "{err:?}");
    assert_eq!(err.diagnostics[0].file.as_deref(), Some("main.v"));
    assert_eq!(err.diagnostics[0].line, Some(3));
    assert!(err.message.contains("main.v:3"), "{}", err.message);
    assert!(!out_dir.join("hardware.bin").exists(), "no stale bitstream");
    assert!(
        !out_dir.join("build-record.json").exists(),
        "no stale record"
    );
    assert!(
        out_dir.join("my-notes.txt").exists(),
        "other files are kept"
    );
}

#[tokio::test]
async fn design_errors_from_each_tool() {
    let state = engine().await;

    // Unknown top module: no location.
    let (_t1, src) = project();
    let err = build_it(&state, &src, json!({"top_module": "nosuch"}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert!(err.message.contains("nosuch"), "{}", err.message);

    // A pin the package doesn't have: in the constraint file.
    let (_t2, src) = project();
    std::fs::write(
        src.join("pinout.pcf"),
        "set_io LED0 45\nset_io LED1 999\nset_io CLK 49\n",
    )
    .unwrap();
    let err = build_it(&state, &src, json!({})).await.unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert_eq!(err.diagnostics[0].file.as_deref(), Some("pinout.pcf"));
    assert_eq!(err.diagnostics[0].line, Some(2));
    assert_eq!(err.diagnostics[0].tool.as_deref(), Some("nextpnr"));

    // An unconstrained port.
    let (_t3, src) = project();
    std::fs::write(src.join("pinout.pcf"), "set_io LED0 45\nset_io CLK 49\n").unwrap();
    let err = build_it(&state, &src, json!({})).await.unwrap_err();
    assert_eq!(err.category, Category::Design);
    assert!(err.message.contains("LED1"), "{}", err.message);
}

#[tokio::test]
async fn warnings_are_reported() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);\n  assign LED0 = undeclared;\n  assign LED1 = 0;\nendmodule\n",
    )
    .unwrap();
    let out = build_it(&state, &src, json!({})).await.unwrap();
    let w = out
        .warnings
        .iter()
        .find(|w| w.text.contains("undeclared"))
        .expect("the implicit declaration warning");
    assert_eq!(w.file.as_deref(), Some("main.v"));
    assert_eq!(w.line, Some(2));
}

/// Verify as an editor does it: lint, then build, in one call. Lint's
/// problems come first, the build's follow without the lines lint flagged,
/// and lint never stops the build.
#[tokio::test]
async fn lint_first_joins_its_problems_without_repeats() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);
  reg [7:0] count = 0;
  assign LED0 = count[7];
  reg [3:0] nibble = 0;
  always @(posedge CLK) begin count <= count + 1; nibble <= count; end
  assign LED1 = nibble[0];
endmodule
",
    )
    .unwrap();
    #[derive(Default)]
    struct Progress(std::sync::Mutex<Vec<(f64, f64, Option<String>)>>);
    impl ProgressSink for Progress {
        fn report(&self, p: f64, t: f64, m: Option<String>) {
            self.0.lock().unwrap().push((p, t, m));
        }
    }
    let rec = Arc::new(Progress::default());
    let c = Call::new(rec.clone(), CancellationToken::new());
    let out = build::run(&state, request(&src, json!({"lint": true})), &c)
        .await
        .unwrap();
    // Lint's width warning, with its tool.
    let trunc = out
        .diagnostics
        .iter()
        .find(|d| d.text.contains("WIDTH"))
        .unwrap_or_else(|| panic!("no width warning in {:?}", out.diagnostics));
    assert_eq!(trunc.tool.as_deref(), Some("verilator"));
    assert_eq!(trunc.line, Some(5));
    assert!(
        out.warnings
            .iter()
            .all(|w| w.tool.as_deref() != Some("verilator"))
    );
    // No line twice with the same severity from two tools.
    for (i, a) in out.diagnostics.iter().enumerate() {
        for b in &out.diagnostics[i + 1..] {
            assert!(
                !(a.tool != b.tool
                    && a.file == b.file
                    && a.line == b.line
                    && a.severity == b.severity),
                "{a:?} and {b:?}"
            );
        }
    }
    // Lint ran first, in the same commands list.
    assert_eq!(out.commands[0].tool, "verilator_bin");
    assert!(out.commands.iter().any(|c| c.tool == "yosys"));
    // Its phases, then the build's, on one increasing scale.
    let got = rec.0.lock().unwrap().clone();
    let messages: Vec<&str> = got.iter().filter_map(|(_, _, m)| m.as_deref()).collect();
    assert_eq!(
        messages,
        [
            "Linting",
            "Synthesizing",
            "Placing and routing",
            "Packing bitstream"
        ]
    );
    for w in got.windows(2) {
        assert!(w[1].0 > w[0].0, "{got:?}");
    }
    let (last, total, _) = got.last().unwrap();
    assert!(last < total);

    // Without lint: diagnostics are the build's warnings. The files it
    // checked: the sources, their includes and the pin file.
    let out = build_it(&state, &src, json!({})).await.unwrap();
    assert_eq!(out.diagnostics, out.warnings);
    assert_eq!(out.checked_files, ["main.v", "pinout.pcf"]);
    let (_tmp2, with_include) = project();
    let out = build_it(&state, &with_include, json!({})).await.unwrap();
    assert_eq!(out.checked_files, ["main.v", "defs.vh", "pinout.pcf"]);

    // A syntax error: a design error whose diagnostics have lint's first,
    // and the build's for the same line left out.
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);\n  reg x\n  assign LED0 = 1;\nendmodule\n",
    )
    .unwrap();
    let err = build_it(&state, &src, json!({"lint": true}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Design, "{err:?}");
    assert_eq!(
        err.data.as_ref().unwrap()["checked_files"],
        json!(["main.v", "pinout.pcf"])
    );
    assert_eq!(
        err.diagnostics[0].tool.as_deref(),
        Some("verilator"),
        "{:?}",
        err.diagnostics
    );
    let lint_lines: Vec<_> = err
        .diagnostics
        .iter()
        .filter(|d| d.tool.as_deref() == Some("verilator"))
        .map(|d| (d.file.clone(), d.line, d.severity))
        .collect();
    assert!(
        err.diagnostics
            .iter()
            .filter(|d| d.tool.as_deref() != Some("verilator"))
            .all(|d| !lint_lines.contains(&(d.file.clone(), d.line, d.severity))),
        "{:?}",
        err.diagnostics
    );
}

#[tokio::test]
async fn request_errors() {
    let state = engine().await;
    let (tmp, src) = project();
    let cases = [
        json!({"build_folder": src.join("out")}),
        json!({"build_folder": src}),
        json!({"source_files": ["../proj/main.v"]}),
        json!({"source_files": ["missing.v"]}),
        json!({"source_files": []}),
        json!({"constraint_file": "/abs.pcf"}),
        json!({"board": "no-such-board"}),
        json!({"defines": {"1BAD": "x"}}),
        json!({"top_module": "two words"}),
        json!({"source_folder": "relative/path"}),
    ];
    for extra in cases {
        let err = build_it(&state, &src, extra.clone()).await.unwrap_err();
        assert_eq!(err.category, Category::Request, "{extra}: {err:?}");
    }
    // A PCF file named .lpf, for an iCE40 board: nextpnr would read it as PCF
    // anyway, but the name is the wrong family's format.
    std::fs::copy(src.join("pinout.pcf"), src.join("pinout.lpf")).unwrap();
    let err = build_it(&state, &src, json!({"constraint_file": "pinout.lpf"}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request, "{err:?}");
    assert!(err.message.contains("is the wrong kind"), "{}", err.message);
    assert!(err.action.is_none(), "{err:?}");
    std::fs::remove_file(src.join("pinout.lpf")).unwrap();
    // An include from outside the source folder.
    std::fs::write(tmp.path().join("outside.vh"), "").unwrap();
    std::fs::write(
        src.join("main.v"),
        format!("`include \"../outside.vh\"\n{BLINK}"),
    )
    .unwrap();
    let err = build_it(&state, &src, json!({})).await.unwrap_err();
    assert_eq!(err.category, Category::Request);
    assert!(
        !src.join("_build").exists(),
        "nothing written on a request error"
    );
}

#[tokio::test]
async fn a_custom_board_works() {
    let state = engine().await;
    let (_tmp, src) = project();
    let mine = json!({
        "name": "My Alhambra II copy",
        "fpga_id": "ice40hx4k-tq144-8k",
        "variants": [{
            "selector": {"connection": "usb", "memory": "flash"},
            "programmer": "iceprog", "args": "-d d:${BUS}/${DEV} ${BITSTREAM}",
            "usb": {"vid": "0403", "pid": "6010"}, "tested": false
        }]
    });
    let out = build_it(
        &state,
        &src,
        json!({"board": "my-alhambra",
               "custom_boards_folder": boards_file(&src, "boards", &json!({"my-alhambra": mine}))}),
    )
    .await
    .unwrap();
    assert!(src.join("_build").join(out.bitstream).exists());
    // Without the file, the ID means nothing.
    let err = build_it(&state, &src, json!({"board": "my-alhambra"}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    // A file with a problem: a diagnostic at its line and column, named
    // from the source folder, as for a source file; nothing is built.
    std::fs::write(
        src.join("boards").join("my-alhambra.json"),
        "{\n  \"name\": \"x\",\n  \"fpga_id\": \"x\",\n}\n",
    )
    .unwrap();
    let file = src.join("boards").to_string_lossy().into_owned();
    let err = build_it(
        &state,
        &src,
        json!({"board": "my-alhambra", "custom_boards_folder": file}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.category, Category::Request);
    // As the request gave it, even inside the source folder.
    let d = &err.diagnostics[0];
    assert_eq!(
        (d.file.as_deref(), d.line, d.column),
        (
            Some(format!("{file}{}my-alhambra.json", std::path::MAIN_SEPARATOR).as_str()),
            Some(4),
            Some(1)
        ),
        "{d:?}"
    );
}

#[tokio::test]
async fn progress_and_cancel() {
    #[derive(Default)]
    struct Messages(std::sync::Mutex<Vec<String>>);
    impl ProgressSink for Messages {
        fn report(&self, _p: f64, _t: f64, m: Option<String>) {
            if let Some(m) = m {
                self.0.lock().unwrap().push(m);
            }
        }
    }
    let state = engine().await;
    let (_tmp, src) = project();
    let rec = Arc::new(Messages::default());
    let c = Call::new(rec.clone(), CancellationToken::new());
    build::run(&state, request(&src, json!({})), &c)
        .await
        .unwrap();
    assert_eq!(
        *rec.0.lock().unwrap(),
        vec!["Synthesizing", "Placing and routing", "Packing bitstream"]
    );

    let (_tmp2, src) = project();
    let c = Call::new(Arc::new(NoProgress), CancellationToken::new());
    c.cancel.cancel();
    let err = build::run(&state, request(&src, json!({})), &c)
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Cancelled);
}

/// Build folders are disposable: deleting one loses nothing, and the next
/// build creates it again with the same result.
#[tokio::test]
async fn a_deleted_build_folder_is_built_again_with_the_same_result() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    build_it(&state, &src, json!({})).await.unwrap();
    let bin = std::fs::read(folder.join("hardware.bin")).unwrap();
    let record = std::fs::read(folder.join("build-record.json")).unwrap();

    std::fs::remove_dir_all(&folder).unwrap();
    let out = build_it(&state, &src, json!({})).await.unwrap();
    assert!(!out.up_to_date, "a deleted folder is built again");
    assert!(folder.join(".logix-build").is_file());
    assert_eq!(std::fs::read(folder.join("hardware.bin")).unwrap(), bin);
    assert_eq!(
        std::fs::read(folder.join("build-record.json")).unwrap(),
        record
    );
}

/// What get_artifacts gives for a build folder: each operation, with its
/// files' names.
fn artifacts(state: &EngineState, folder: &Path) -> Vec<(get_artifacts::Operation, Vec<String>)> {
    let out = get_artifacts::run(
        state,
        serde_json::from_value(json!({"build_folder": folder})).unwrap(),
    )
    .unwrap();
    out.operations
        .into_iter()
        .map(|op| {
            let names = op.files.iter().map(|f| {
                let path = Path::new(&f.path);
                assert!(path.is_file() && f.size_bytes > 0, "{f:?}");
                assert!(!f.description.is_empty() && !f.format.is_empty() && !f.made_by.is_empty());
                assert!(f.modified_at.as_ref().unwrap().ends_with('Z'));
                let name = path.strip_prefix(folder).unwrap();
                name.to_string_lossy().replace('\\', "/")
            });
            let names = names.collect();
            (op, names)
        })
        .collect()
}

/// The only operation of a build folder.
fn artifact(state: &EngineState, folder: &Path) -> (get_artifacts::Operation, Vec<String>) {
    let mut all = artifacts(state, folder);
    assert_eq!(all.len(), 1);
    all.remove(0)
}

const HARDWARE: [&str; 7] = [
    "synth.log",
    "pnr.log",
    "hardware.pnr",
    "hardware.names.json",
    "hardware.json",
    "hardware.asc",
    "hardware.bin",
];

#[tokio::test]
async fn get_artifacts_lists_the_last_builds_files() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");

    // Nothing ran yet: with no folder, then with files that aren't the
    // engine's.
    let none = |folder: &Path| {
        get_artifacts::run(
            &state,
            serde_json::from_value(json!({"build_folder": folder})).unwrap(),
        )
        .unwrap_err()
    };
    assert_eq!(none(&folder).category, Category::Request);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("main_tb.vcd"), "x").unwrap();
    assert!(
        none(&folder)
            .message
            .starts_with("No artifacts are recorded in ")
    );

    build_it(&state, &src, json!({"defines": {"A": "1"}}))
        .await
        .unwrap();
    let (op, names) = artifact(&state, &folder);
    assert_eq!(names, HARDWARE);
    assert_eq!(
        (op.tool, op.status),
        (OperationTool::Build, OperationStatus::Succeeded)
    );
    assert!(op.message.is_none() && op.finished_at.is_some() && op.engine_version.is_some());
    let i = &op.inputs;
    assert_eq!(i.board.as_deref(), Some("alhambra-ii"));
    assert!(i.board_variant.is_some() && i.fpga_part_number.is_some());
    assert_eq!(i.top_module.as_deref(), Some("main"));
    assert_eq!(i.source_folder, src.to_string_lossy());
    assert_eq!(i.source_files, ["main.v"]);
    assert_eq!(i.constraint_file.as_deref(), Some("pinout.pcf"));
    assert_eq!(i.defines["A"], "1");
    let tools = |op: &get_artifacts::Operation| -> Vec<String> {
        op.commands.iter().map(|c| c.tool.clone()).collect()
    };
    assert_eq!(tools(&op), ["yosys", "nextpnr-ice40", "icepack"]);
    assert!(op.commands[0].package.is_some());
    // The logs are full, though nothing asked for verbose tools.
    let log = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert!(log("synth.log").contains("SB_DFF"));
    assert!(log("pnr.log").contains("Critical path report"));

    // Up to date: the build that made the files, with its commands.
    let same = json!({"defines": {"A": "1"}});
    assert!(build_it(&state, &src, same).await.unwrap().up_to_date);
    let (again, names) = artifact(&state, &folder);
    assert_eq!(names, HARDWARE);
    assert_eq!(
        (&again.started_at, &again.finished_at, &again.commands),
        (&op.started_at, &op.finished_at, &op.commands)
    );

    // A check that fails, up to date too: still a whole build.
    let strict =
        json!({"defines": {"A": "1"}, "check_clocks": true, "clocks": {"CLK": {"mhz": 5000}}});
    let err = build_it(&state, &src, strict).await.unwrap_err();
    assert!(err.data.unwrap()["hint"].is_string());
    let (op, names) = artifact(&state, &folder);
    assert_eq!(names, HARDWARE);
    assert_eq!(op.status, OperationStatus::Failed);
    assert_eq!(op.message.as_ref(), Some(&err.message));
    assert_eq!(tools(&op).len(), 3);

    // A request that's wrong changes nothing.
    build_it(&state, &src, json!({"top_module": "a b"}))
        .await
        .unwrap_err();
    assert_eq!(artifact(&state, &folder).0.message, op.message);

    // Place and route fails: no bitstream, and nothing of the last build's.
    let pins = std::fs::read_to_string(src.join("pinout.pcf")).unwrap();
    std::fs::write(
        src.join("pinout.pcf"),
        "set_io LED0 45\nset_io LED1 999\nset_io CLK 49\n",
    )
    .unwrap();
    let err = build_it(&state, &src, json!({})).await.unwrap_err();
    assert!(err.data.unwrap()["hint"].is_string());
    let (op, names) = artifact(&state, &folder);
    assert_eq!(op.status, OperationStatus::Failed);
    assert_eq!(tools(&op), ["yosys", "nextpnr-ice40"]);
    assert_eq!(
        names,
        [
            "synth.log",
            "pnr.log",
            "hardware.names.json",
            "hardware.json"
        ]
    );

    // Synthesis fails: only its log.
    std::fs::write(src.join("pinout.pcf"), pins).unwrap();
    std::fs::write(src.join("main.v"), "module main(input CLK;\nendmodule\n").unwrap();
    build_it(&state, &src, json!({})).await.unwrap_err();
    let (op, names) = artifact(&state, &folder);
    assert_eq!(names, ["synth.log"]);
    assert_eq!(op.status, OperationStatus::Failed);

    // Cancelled.
    let cancelled = call();
    cancelled.cancel.cancel();
    build::run(&state, request(&src, json!({})), &cancelled)
        .await
        .unwrap_err();
    assert_eq!(
        artifact(&state, &folder).0.status,
        OperationStatus::Cancelled
    );

    // The engine's own path rules.
    assert_eq!(none(&src).category, Category::Request);
}

#[tokio::test]
async fn get_artifacts_of_a_debug_build() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    let main = std::fs::read_to_string(src.join("main.v")).unwrap();
    std::fs::write(
        src.join("debug.toml"),
        "clock = \"CLK\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n\n[[watch]]\nnet = \"main.cnt\"\n",
    )
    .unwrap();
    let debug = json!({"debug_file": "debug.toml"});

    build_it(&state, &src, debug.clone()).await.unwrap();
    let (first, names) = artifact(&state, &folder);
    let mut expected = HARDWARE.to_vec();
    expected.extend(["debug_map.json", "debug_src/prepass.log"]);
    assert_eq!(names, expected);
    assert_eq!(first.status, OperationStatus::Succeeded);
    // The user's design, not the generated files.
    assert_eq!(first.inputs.top_module.as_deref(), Some("main"));
    assert_eq!(first.inputs.source_folder, src.to_string_lossy());
    assert_eq!(first.inputs.debug_file.as_deref(), Some("debug.toml"));

    // Up to date: the first build's commands.
    assert!(
        build_it(&state, &src, debug.clone())
            .await
            .unwrap()
            .up_to_date
    );
    let (again, _) = artifact(&state, &folder);
    assert_eq!(
        (&again.started_at, &again.commands),
        (&first.started_at, &first.commands)
    );
    assert!(!again.commands.is_empty());

    // A build without the debugger leaves the debugger's files in the
    // folder, but they aren't its own.
    build_it(&state, &src, json!({})).await.unwrap();
    assert!(folder.join("debug_map.json").exists());
    assert_eq!(artifact(&state, &folder).1, HARDWARE);

    // A debug build that fails before synthesis: only that step's log, and
    // no bitstream of the last build.
    std::fs::write(src.join("main.v"), "module main(input CLK;\nendmodule\n").unwrap();
    build_it(&state, &src, debug.clone()).await.unwrap_err();
    let (op, names) = artifact(&state, &folder);
    assert_eq!(names, ["debug_src/prepass.log"]);
    assert_eq!(op.status, OperationStatus::Failed);
    assert!(!folder.join("hardware.bin").exists());

    // And it builds again.
    std::fs::write(src.join("main.v"), main).unwrap();
    build_it(&state, &src, debug).await.unwrap();
    assert_eq!(artifact(&state, &folder).1, expected);
}

#[tokio::test]
async fn get_artifacts_of_simulations_tests_and_diagrams() {
    use logix_engine::tools::{diagram, simulate, test};
    let state = engine().await;
    // The layouts run in the engine's program, not in this test's.
    logix_engine::diagram::layout::set_worker_program(env!("CARGO_BIN_EXE_logix-engine").into());
    let (_tmp, src) = project();
    let folder = src.join("_build");
    std::fs::create_dir_all(src.join("tb")).unwrap();
    let bench = |end: &str| {
        let text = format!(
            "module main_tb;\n  reg CLK = 0;\n  wire LED0, LED1;\n  main m(.CLK(CLK), .LED0(LED0), .LED1(LED1));\n  always #5 CLK = ~CLK;\n  initial begin\n    $dumpvars(0, main_tb);\n    #100 {end}\n    $finish;\n  end\nendmodule\n"
        );
        std::fs::write(src.join("tb/main_tb.v"), text).unwrap();
    };
    let common = json!({
        "board": "alhambra-ii", "source_folder": src, "source_files": ["main.v"],
        "build_folder": folder,
    });
    let with = |extra: Value| {
        let mut v = common.clone();
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    };
    let run_simulate = async || {
        let v =
            with(json!({"testbench_file": "tb/main_tb.v", "open": false, "max_sim_time_ns": 9999}));
        simulate::run(&state, serde_json::from_value(v).unwrap(), &call()).await
    };
    let run_test = async || {
        let v = with(json!({"testbench_files": ["tb/main_tb.v"]}));
        test::run(&state, serde_json::from_value(v).unwrap(), &call()).await
    };
    let run_diagram = async |top: &str| {
        let v = with(json!({"top_module": top, "open": false}));
        diagram::run(&state, serde_json::from_value(v).unwrap(), &call()).await
    };

    bench("");
    run_simulate().await.unwrap();
    let (op, names) = artifact(&state, &folder);
    assert_eq!(
        (op.tool, op.status),
        (OperationTool::Simulate, OperationStatus::Succeeded)
    );
    assert_eq!(op.inputs.testbench_file.as_deref(), Some("tb/main_tb.v"));
    let simulated = [
        "tb/main_tb.vcd",
        "tb/main_tb.html",
        "tb/main_tb.output.txt",
        "tb/main_tb.out",
        "tb/main_tb.timescale.v",
        "tb/main_tb.limit.v",
    ];
    assert_eq!(names, simulated);
    let tools: Vec<_> = op.commands.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["iverilog", "vvp"]);

    // A test of the same testbench replaces its files, but not the page,
    // which shows the simulation's waveform.
    std::thread::sleep(std::time::Duration::from_millis(50));
    bench("$error(\"bad\");");
    assert!(!run_test().await.unwrap().passed);
    let (op, names) = artifact(&state, &folder);
    assert_eq!(
        (op.tool, op.status),
        (OperationTool::Test, OperationStatus::Failed)
    );
    assert_eq!(
        op.message.as_deref(),
        Some("tb/main_tb.v reported 1 failure.")
    );
    assert_eq!(
        names,
        [
            "tb/main_tb.vcd",
            "tb/main_tb.output.txt",
            "tb/main_tb.out",
            "tb/main_tb.timescale.v"
        ]
    );

    // A testbench that doesn't compile: no waveform.
    std::fs::write(src.join("tb/main_tb.v"), "module main_tb(\nendmodule\n").unwrap();
    let err = run_simulate().await.unwrap_err();
    let (op, names) = artifact(&state, &folder);
    assert_eq!(op.status, OperationStatus::Failed);
    assert_eq!(op.message, Some(err.message));
    assert_eq!(names, ["tb/main_tb.timescale.v", "tb/main_tb.limit.v"]);

    // Diagrams of two modules: each keeps its page, and the newest has the
    // diagram folder. The newest operation comes first.
    std::fs::write(
        src.join("main.v"),
        "module sub(input a, output b);\n  assign b = ~a;\nendmodule\nmodule main(input CLK, output LED0, output LED1);\n  sub s(.a(CLK), .b(LED0));\n  assign LED1 = 0;\nendmodule\n",
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    run_diagram("main").await.unwrap();
    run_diagram("sub").await.unwrap();
    let all = artifacts(&state, &folder);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].0.inputs.top_module.as_deref(), Some("sub"));
    assert_eq!(
        all[0].1,
        [
            "diagram-sub.html",
            "diagram/diagram.json",
            "diagram/netlist.json",
            "diagram/sub.svg"
        ]
    );
    assert_eq!(all[1].1, ["diagram-main.html"]);
    assert_eq!(all[2].0.tool, OperationTool::Simulate);

    // And clean_build deletes it all, the records too.
    clean_build::run(
        &state,
        serde_json::from_value(json!({"folder": folder})).unwrap(),
    )
    .unwrap();
    assert!(!folder.exists());
}

#[tokio::test]
async fn clean_build_removes_a_folder_of_build_folders() {
    let state = engine().await;
    let (_tmp, src) = project();
    let root = src.join("_build");
    build_it(
        &state,
        &src,
        json!({"build_folder": root.join("alhambra-ii")}),
    )
    .await
    .unwrap();
    build_it(&state, &src, json!({"build_folder": root.join("icezum")}))
        .await
        .unwrap();

    let out = clean_build::run(
        &state,
        serde_json::from_value(json!({"folder": root})).unwrap(),
    )
    .unwrap();
    assert_eq!(
        out.deleted,
        vec![
            root.join("alhambra-ii").display().to_string(),
            root.join("icezum").display().to_string(),
            root.display().to_string(),
        ]
    );
    assert!(!root.exists());
    assert!(src.join("main.v").exists());

    // The project folder itself fails the path rules.
    let err = clean_build::run(
        &state,
        serde_json::from_value(json!({"folder": src})).unwrap(),
    )
    .unwrap_err();
    assert_eq!(err.category, Category::Request);
}

// ----- list_devices and program_board, with fake device lists. Programming
// real boards is checked by hand on hardware.

use logix_engine::devices::{Device, MatchLevel};
use logix_engine::errors::ActionCode;
use logix_engine::tools::{list_devices, program_board};

fn usb(product: &str, serial: Option<&str>, dev: u8) -> Device {
    Device::usb(
        "0403".into(),
        "6010".into(),
        None,
        Some(product.into()),
        serial.map(Into::into),
        250,
        dev,
        format!("250-{dev}"),
        true,
    )
}

fn program_input(build_folder: &Path, extra: Value) -> program_board::ProgramBoardInput {
    let mut v = json!({ "build_folder": build_folder });
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    serde_json::from_value(v).unwrap()
}

#[test]
fn list_devices_names_the_boards_each_device_may_be() {
    // The catalog, even when this test runs alone.
    logix_engine::catalog::use_test_copy();
    let devices = vec![
        usb("Alhambra II", Some("A1"), 3),
        usb("Dual RS232-HS", None, 4),
    ];
    let out = list_devices::run_with(Default::default(), || Ok(devices.clone())).unwrap();
    let best = &out.devices[0].boards[0];
    assert_eq!(
        (best.board.as_str(), best.variants[0].level),
        ("alhambra-ii", MatchLevel::Strong)
    );
    assert!(
        out.devices[1]
            .boards
            .iter()
            .all(|m| m.board != "alhambra-ii"),
        "another product name"
    );
    assert_eq!(out.devices[0].id, devices[0].id);
}

#[tokio::test]
async fn list_devices_for_a_build_lists_only_the_devices_that_fit() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    let input = |folder: &Path| -> list_devices::ListDevicesInput {
        serde_json::from_value(json!({"build_folder": folder})).unwrap()
    };
    // No build yet: a request error.
    let err = list_devices::run_with(input(&folder), || Ok(vec![])).unwrap_err();
    assert_eq!(err.category, Category::Request);

    build_it(&state, &src, json!({})).await.unwrap();
    let mut locked = usb("", None, 7);
    locked.product = None;
    locked.reachable = false;
    let devices = vec![
        usb("Dual RS232-HS", None, 4),
        usb("Alhambra II v1.0A", Some("A1"), 3),
        locked,
    ];
    let out = list_devices::run_with(input(&folder), || Ok(devices)).unwrap();
    let fit: Vec<_> = out
        .devices
        .iter()
        .map(|d| (d.product.as_deref().unwrap(), d.build_match))
        .collect();
    assert_eq!(fit, [("Alhambra II v1.0A", Some(MatchLevel::Strong))]);
    assert!(!out.devices[0].boards.is_empty(), "still all its boards");
    assert_eq!(out.unreachable.len(), 1);
    assert_eq!(out.unreachable[0].build_match, Some(MatchLevel::Weak));
    // The build's board, connected: named in the status, and the device
    // that can't be opened has a note that it may be it.
    let status = out.status.as_ref().unwrap();
    assert_eq!(status.code, list_devices::StatusCode::Connected);
    assert_eq!(status.message, "The Alhambra II is connected.");
    assert!(
        out.unreachable[0]
            .note
            .starts_with("This may be your Alhambra II"),
        "{}",
        out.unreachable[0].note
    );
    // None fits: not connected, with what is connected.
    let out =
        list_devices::run_with(input(&folder), || Ok(vec![usb("Dual RS232-HS", None, 4)])).unwrap();
    let status = out.status.unwrap();
    assert_eq!(status.code, list_devices::StatusCode::NotConnected);
    assert_eq!(
        status.message,
        "The Alhambra II isn't detected. Connect it by USB, then try again."
    );
    assert_eq!(status.hints[1], "  • Dual RS232-HS (0403:6010)");
    assert_eq!(status.action.unwrap().code, ActionCode::ConnectBoard);
}

#[tokio::test]
async fn program_board_needs_a_successful_build() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    let input = program_input(&folder, json!({"device": "usb:250-3:0403:6010:"}));
    let err = program_board::run_with(&state, input, &call(), || Ok(vec![]))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    assert!(err.message.contains("Run build first"), "{}", err.message);
}

#[tokio::test]
async fn program_board_checks_the_chosen_device() {
    let state = engine().await;
    let (_tmp, src) = project();
    let folder = src.join("_build");
    build_it(&state, &src, json!({})).await.unwrap();
    let alhambra = || usb("Alhambra II v2.0", Some("A1"), 3);
    let second = || usb("Alhambra II", Some("B2"), 5);
    let other = || usb("Dual RS232-HS", None, 4);

    let run = |devices: Vec<Device>, extra: Value| {
        let state = state.clone();
        let input = program_input(&folder, extra);
        async move { program_board::run_with(&state, input, &call(), move || Ok(devices)).await }
    };

    // Not connected anymore.
    let err = run(vec![other()], json!({"device": alhambra().id}))
        .await
        .unwrap_err();
    assert_eq!(err.action.unwrap().code, ActionCode::ConnectBoard);

    // Not an ID, and a device that isn't the board.
    let err = run(vec![alhambra()], json!({"device": "alhambra"}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    let err = run(vec![alhambra(), other()], json!({"device": other().id}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
    assert!(err.message.contains("Dual RS232-HS"), "{}", err.message);

    // A command that doesn't name the device runs only when no other device
    // has its USB IDs.
    let err = run(
        vec![alhambra(), other()],
        json!({"device": alhambra().id, "programmer_command": "openFPGALoader ${BITSTREAM}"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.action.unwrap().code, ActionCode::DisconnectDevices);

    // The real openFPGALoader, pointed at a device that isn't there: a
    // setup error with connect_board and the programmer's output.
    let err = run(vec![alhambra(), second()], json!({"device": second().id}))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Setup, "{err:?}");
    assert_eq!(err.action.as_ref().unwrap().code, ActionCode::ConnectBoard);
    assert!(err.details.contains("device not found"), "{err:?}");

    // A device that can't be opened: refused, and on Windows and Linux with
    // its driver (or udev rule) and the question to ask, to offer the fix.
    let mut locked = usb("", None, 7);
    locked.product = None;
    locked.reachable = false;
    let id = locked.id.clone();
    let err = run(vec![locked], json!({"device": id})).await.unwrap_err();
    let code = err.action.as_ref().unwrap().code;
    assert!(
        matches!(
            code,
            ActionCode::InstallDrivers | ActionCode::FixDevicePermissions
        ),
        "{err:?}"
    );
    let driver = err.data.as_ref().and_then(|d| d.get("driver"));
    if cfg!(target_os = "linux") {
        let driver = driver.expect("a driver in data");
        assert_eq!(driver["needed"], "udev-rule");
        assert_eq!(driver["can_add"], true);
        assert_eq!(driver["add"]["confirm"], "Add udev Rule");
        assert!(err.data.as_ref().unwrap()["who"].is_string());
    } else if cfg!(target_os = "macos") {
        assert!(driver.is_none(), "{err:?}");
    }
}

#[tokio::test]
async fn program_board_runs_the_command_with_the_device_and_bitstream() {
    #[derive(Default)]
    struct Messages(std::sync::Mutex<Vec<String>>);
    impl ProgressSink for Messages {
        fn report(&self, _p: f64, _t: f64, m: Option<String>) {
            if let Some(m) = m {
                self.0.lock().unwrap().push(m);
            }
        }
    }
    let state = engine().await;
    let (tmp, src) = project();
    let folder = src.join("_build");
    build_it(&state, &src, json!({})).await.unwrap();

    // A fake programmer that records its arguments.
    let log = tmp.path().join("args.txt");
    let script = fake_program(
        tmp.path(),
        "fake-prog",
        &format!("echo \"$@\" > {}\necho 'Writing: 50.00%'\n", log.display()),
        &format!(
            "@>\"{}\" echo %*\r\n@echo Writing: 50.00%%\r\n",
            log.display()
        ),
    );
    let cmd = format!(
        "{} --busdev ${{BUS}}:${{DEV}} ${{BITSTREAM}}",
        script.display()
    );
    let rec = Arc::new(Messages::default());
    let c = Call::new(rec.clone(), CancellationToken::new());
    let out = program_board::run_with(
        &state,
        program_input(
            &folder,
            json!({"programmer_command": cmd, "device": usb("Alhambra II", None, 9).id}),
        ),
        &c,
        || Ok(vec![usb("Alhambra II", None, 9)]),
    )
    .await
    .unwrap();
    assert_eq!(out.programmer, "custom");
    assert_eq!(out.device.device, 9);
    assert_eq!(out.commands.len(), 1);
    assert_eq!(out.commands[0].args[0], script.to_string_lossy());
    assert_eq!(out.commands[0].package, None, "a custom programmer");
    let args = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        args.trim(),
        format!("--busdev 250:9 {}", folder.join("hardware.bin").display())
    );
    assert_eq!(
        *rec.0.lock().unwrap(),
        vec!["Finding device", "Programming"]
    );

    // A failing programmer is an error with its output.
    fake_program(
        tmp.path(),
        "fake-prog",
        "echo 'segfault here' >&2\nexit 3\n",
        "@echo segfault here 1>&2\r\n@exit /b 3\r\n",
    );
    let err = program_board::run_with(
        &state,
        program_input(
            &folder,
            json!({"programmer_command": cmd, "device": usb("Alhambra II", None, 9).id}),
        ),
        &call(),
        || Ok(vec![usb("Alhambra II", None, 9)]),
    )
    .await
    .unwrap_err();
    assert_eq!(err.category, Category::Tool);
    assert!(err.details.contains("segfault here"));
}

#[tokio::test]
async fn verbose_prints_more_but_gives_the_same_result() {
    use logix_engine::progress::{OutputSink, ToolLine};
    #[derive(Default)]
    struct Lines(std::sync::Mutex<Vec<String>>);
    impl OutputSink for Lines {
        fn line(&self, line: &ToolLine) {
            self.0.lock().unwrap().push(line.text.to_string());
        }
    }
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0, output LED1);\n  assign LED0 = undeclared;\n  assign LED1 = 0;\nendmodule\n",
    )
    .unwrap();
    let mut results = Vec::new();
    let mut counts = Vec::new();
    for (folder, verbose) in [("_build/quiet", false), ("_build/verbose", true)] {
        let lines = Arc::new(Lines::default());
        let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
        c.output = lines.clone();
        let input = request(
            &src,
            json!({"build_folder": src.join(folder), "verbose": verbose}),
        );
        results.push(build::run(&state, input, &c).await.unwrap());
        counts.push(lines.0.lock().unwrap().len());
    }
    assert!(
        counts[1] > counts[0] * 5 + 50,
        "verbose printed more: {counts:?}"
    );
    assert_eq!(
        results[0].warnings, results[1].warnings,
        "same warnings, no duplicates"
    );
    assert_eq!(results[0].resources, results[1].resources);
}

/// A programmer's progress redrawn with carriage returns, as iceprog prints
/// it: the live output marks each redraw, and leaves out the blank erasers.
// Unix only: cmd can't print a bare carriage return. The runner's own
// tests cover redraws on Windows.
#[cfg(unix)]
#[tokio::test]
async fn live_output_marks_progress_redraws() {
    use logix_engine::progress::{OutputSink, ToolLine};
    #[derive(Default)]
    struct Lines(std::sync::Mutex<Vec<(String, bool)>>);
    impl OutputSink for Lines {
        fn line(&self, line: &ToolLine) {
            self.0
                .lock()
                .unwrap()
                .push((line.text.to_string(), line.redraw));
        }
    }
    let state = engine().await;
    let (tmp, src) = project();
    let folder = src.join("_build");
    build_it(&state, &src, json!({})).await.unwrap();
    let script = tmp.path().join("fake-iceprog.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nprintf 'programming..\\n                      \\raddr 0x000000   0%%\\r                      \\raddr 0x000100  50%%\\r                      \\rdone.\\n' >&2\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let lines = Arc::new(Lines::default());
    let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
    c.output = lines.clone();
    program_board::run_with(
        &state,
        program_input(
            &folder,
            json!({"programmer_command": format!("{} ${{BITSTREAM}}", script.display()), "device": usb("Alhambra II", None, 9).id}),
        ),
        &c,
        || Ok(vec![usb("Alhambra II", None, 9)]),
    )
    .await
    .unwrap();
    assert_eq!(
        *lines.0.lock().unwrap(),
        vec![
            ("programming..".to_string(), false),
            ("addr 0x000000   0%".to_string(), true),
            ("addr 0x000100  50%".to_string(), true),
            ("done.".to_string(), false),
        ]
    );
}

/// Before programming over JTAG, program_board reads the connected FPGA's ID
/// code with openFPGALoader --detect, and refuses another FPGA before
/// anything is written. Uses a fake openFPGALoader.
#[tokio::test]
async fn program_board_refuses_a_board_with_another_fpga() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap().join("proj");
    std::fs::create_dir(&src).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-xilinx");
    for f in ["main.v", "main.xdc"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let ram = json!({"board": "arty-a7-35t", "board_variant": {"connection": "usb", "memory": "ram"}, "constraint_file": "main.xdc"});
    build_it(&state, &src, ram).await.unwrap();
    let folder = src.join("_build");

    // The fake prints detect.txt for --detect, and logs every run.
    let bin = tmp.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let log = tmp.path().join("runs.txt");
    let detect = tmp.path().join("detect.txt");
    fake_program(
        &bin,
        "openFPGALoader",
        &format!(
            "echo \"$@\" >> {log}\ncase \"$*\" in *--detect*) cat {detect};; esac\n",
            log = log.display(),
            detect = detect.display()
        ),
        &format!(
            // findstr's "no match" would be the script's exit code.
            "@>>\"{log}\" echo %*\r\n@echo %* | findstr /C:\"--detect\" >nul && type \"{detect}\"\r\n@exit /b 0\r\n",
            log = log.display(),
            detect = detect.display()
        ),
    );
    let arty = usb("Digilent USB Device", Some("210319AFEF8F"), 4);
    let program = |fpga: &str| {
        std::fs::write(&detect, fpga).unwrap();
        let _ = std::fs::remove_file(&log);
        let state = &state;
        let input = program_input(&folder, json!({"device": arty.id}));
        let devices = vec![arty.clone()];
        let bin = bin.clone();
        async move {
            program_board::run_with_programmers(
                state,
                input,
                &call(),
                move || Ok(devices),
                Some(&bin),
            )
            .await
        }
    };
    let a35 = "index 0:\n\tidcode 0x362d093\n\tmanufacturer xilinx\n\tfamily artix a7 35t\n\tmodel  xc7a35\n\tirlength 6\n";

    // The right FPGA: detect, then program.
    let out = program(a35).await.unwrap();
    let runs = std::fs::read_to_string(&log).unwrap();
    let runs: Vec<&str> = runs.lines().collect();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert_eq!(
        runs[0],
        "--force-terminal-mode --board arty_a7_35t --busdev-num 250:4 --detect"
    );
    assert!(runs[1].ends_with("hardware.bit"), "{}", runs[1]);
    assert_eq!(out.commands.len(), 2, "both runs are in commands");

    // An Arty A7-100T: refused after detect, nothing written.
    let a100 = a35
        .replace("0x362d093", "0x3631093")
        .replace("xc7a35", "xc7a100");
    let err = program(&a100).await.unwrap_err();
    assert_eq!(err.category, Category::Setup);
    assert!(
        err.message.contains("has XC7A100 (ID code 0x03631093)"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("Arty A7-100T"),
        "suggests the matching board: {}",
        err.message
    );
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(runs.lines().count(), 1, "only detect ran: {runs}");

    // Custom boards: the upload uses the board the build was made with,
    // never another definition with its ID.
    // The catalog's entry, as is: a custom board under any ID.
    let my_arty =
        serde_json::to_value(&logix_engine::catalog::get().boards["arty-a7-35t"]).unwrap();
    let boards_dir = tmp.path().join("boards");
    std::fs::create_dir(&boards_dir).unwrap();
    let uploads = std::sync::atomic::AtomicUsize::new(0);
    // custom: the custom boards file's boards, or None for no file.
    let upload = |folder: PathBuf, custom: Option<Value>| {
        let _ = std::fs::remove_file(&log);
        let state = &state;
        let mut args = json!({"device": arty.id});
        if let Some(boards) = custom {
            let n = uploads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            args["custom_boards_folder"] =
                json!(boards_file(&boards_dir, &format!("boards-{n}"), &boards));
        }
        let input = program_input(&folder, args);
        let devices = vec![arty.clone()];
        let bin = bin.clone();
        async move {
            program_board::run_with_programmers(
                state,
                input,
                &call(),
                move || Ok(devices),
                Some(&bin),
            )
            .await
        }
    };
    std::fs::write(&detect, a35).unwrap();
    let mine = src.join("_build_mine");
    let custom_build = json!({"board": "my-arty", "board_variant": {"connection": "usb", "memory": "ram"},
        "custom_boards_folder": boards_file(&boards_dir, "build-mine", &json!({"my-arty": my_arty.clone()})),
        "constraint_file": "main.xdc", "build_folder": mine});
    build_it(&state, &src, custom_build).await.unwrap();
    upload(mine.clone(), Some(json!({"my-arty": my_arty.clone()})))
        .await
        .unwrap();
    // What doesn't change the bitstream may change after the build: the
    // upload uses the board as the request has it now, such as new
    // programmer arguments.
    let mut renamed = my_arty.clone();
    renamed["name"] = json!("Renamed");
    renamed["variants"][1]["user_notes"] = json!("A new note.");
    renamed["variants"][1]["args"] = json!(format!(
        "{} --skip-reset",
        my_arty["variants"][1]["args"].as_str().unwrap()
    ));
    assert_eq!(
        renamed["variants"][1]["selector"],
        json!({"connection": "usb", "memory": "ram"})
    );
    let noted = renamed.clone();
    upload(mine.clone(), Some(json!({"my-arty": renamed})))
        .await
        .unwrap();
    let runs = std::fs::read_to_string(&log).unwrap();
    assert!(
        runs.lines().last().unwrap().contains("--skip-reset"),
        "{runs}"
    );
    // Its note is said only when the upload fails, last: not on a good
    // upload, nor for a bad request.
    #[derive(Default)]
    struct Said(std::sync::Mutex<Vec<String>>);
    impl logix_engine::progress::OutputSink for Said {
        fn line(&self, _: &logix_engine::progress::ToolLine) {}
        fn message(&self, text: &str) {
            self.0.lock().unwrap().push(text.to_string());
        }
    }
    let noted = boards_file(&boards_dir, "noted", &json!({"my-arty": noted}));
    for (fpga, device, fails, says_note) in [
        (a35, arty.id.as_str(), false, false),
        (a100.as_str(), arty.id.as_str(), true, true),
        (a35, "not an ID", true, false),
    ] {
        std::fs::write(&detect, fpga).unwrap();
        let said = Arc::new(Said::default());
        let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
        c.output = said.clone();
        let args = json!({"device": device, "custom_boards_folder": noted});
        let devices = vec![arty.clone()];
        let result = program_board::run_with_programmers(
            &state,
            program_input(&mine, args),
            &c,
            move || Ok(devices),
            Some(&bin),
        )
        .await;
        assert_eq!(result.is_err(), fails, "{device}: {result:?}");
        let said = said.0.lock().unwrap();
        let notes = said.iter().filter(|m| m.starts_with("Note: ")).count();
        assert_eq!(notes, usize::from(says_note), "{device}: {said:?}");
        if says_note {
            assert_eq!(said.last().unwrap(), "Note: A new note.");
        }
    }
    std::fs::write(&detect, a35).unwrap();
    let _ = std::fs::remove_file(&log);
    // The list left out, or the board's FPGA changed since the build:
    // refused, nothing run.
    for custom in [None, {
        let mut changed = my_arty.clone();
        changed["fpga_id"] = json!("xc7a100tcsg324-1");
        Some(json!({"my-arty": changed}))
    }] {
        let err = upload(mine.clone(), custom).await.unwrap_err();
        assert_eq!(err.category, Category::Request);
        assert!(err.message.contains("run build again"), "{}", err.message);
        assert!(!log.exists());
    }
    // Built with an exact copy of the catalog board under its ID, then
    // uploaded without the list: the same board, so it goes ahead.
    let same = my_arty.clone();
    let same_folder = src.join("_build_same");
    let same_build = json!({"board": "arty-a7-35t", "board_variant": {"connection": "usb", "memory": "ram"},
        "custom_boards_folder": boards_file(&boards_dir, "build-same", &json!({"arty-a7-35t": same})),
        "constraint_file": "main.xdc", "build_folder": same_folder});
    build_it(&state, &src, same_build).await.unwrap();
    upload(same_folder, None).await.unwrap();
    // A catalog build, with a custom board of another FPGA now replacing
    // its ID: refused.
    let mut over = my_arty.clone();
    over["fpga_id"] = json!("xc7a100tcsg324-1");
    let err = upload(folder.clone(), Some(json!({"arty-a7-35t": over})))
        .await
        .unwrap_err();
    assert_eq!(err.category, Category::Request);
}

/// The wrong-FPGA error suggests only the boards the device most likely is,
/// as list_devices rates them: for a Digilent device with an XC7A35T, the
/// boards whose filters name Digilent's chip, not the Cmod A7, whose
/// filter matches any FTDI chip with those USB IDs.
#[test]
fn the_wrong_fpga_error_suggests_the_most_likely_boards() {
    let digilent = usb("Digilent USB Device", Some("210319AFEF8F"), 4);
    let boards = program_board::boards_with_fpga(0x0362d093, &digilent);
    assert!(
        boards.iter().any(|b| b.starts_with("Arty A7-35T")),
        "{boards:?}"
    );
    assert!(
        !boards.iter().any(|b| b.starts_with("Cmod A7")),
        "{boards:?}"
    );
    // A plain FTDI chip: the boards whose filters have only the USB IDs,
    // not the Alchitry Au, which needs its own name.
    let plain = usb("Dual RS232-HS", None, 4);
    let boards = program_board::boards_with_fpga(0x0362d093, &plain);
    assert!(
        boards.iter().any(|b| b.starts_with("Cmod A7")),
        "{boards:?}"
    );
    assert!(
        !boards.iter().any(|b| b.starts_with("Alchitry Au")),
        "{boards:?}"
    );
}

/// The configuration this engine release pins: every FPGA in its
/// logix-catalog is one its logix-core's tools can build, by the list the
/// core generates from their databases (logix-core.json `fpgas`).
#[tokio::test]
async fn the_pinned_catalog_fits_the_pinned_core() {
    use logix_engine::catalog;
    use logix_engine::packages::CATALOG;
    use logix_engine::tools::get_engine_info::PackageStatus;
    let state = engine().await;
    state.packages.load_if_empty().await.unwrap();
    let spec = state.packages.spec(CATALOG).unwrap().clone();
    if state.packages.status(&spec) != PackageStatus::Ready {
        let phases = Phases::new(Arc::new(NoProgress), 1);
        state
            .packages
            .ensure(
                std::slice::from_ref(&spec),
                true,
                &phases,
                &CancellationToken::new(),
            )
            .await
            .expect("download logix-catalog");
    }
    let pinned = catalog::read_folder(&state.packages.package_dir(&spec)).unwrap();
    let core = state
        .packages
        .core_fpgas()
        .expect("the core's logix-core.json");
    for toolchain in ["ice40", "ecp5", "gowin", "openxc7"] {
        assert!(
            core.get(toolchain).is_some_and(|l| !l.is_empty()),
            "{toolchain}"
        );
    }
    assert_eq!(catalog::not_in_core(&pinned, &core), Vec::<String>::new());
    // The repo's catalog/ copy, the tests' data, too.
    let copy = catalog::read_folder(&catalog::test_copy_folder()).unwrap();
    assert_eq!(catalog::not_in_core(&copy, &core), Vec::<String>::new());
}

/// A fake program in `dir` named `name`, which runs `sh` (a /bin/sh script)
/// on Unix and `cmd` (a .cmd script, which the engine runs through cmd.exe)
/// on Windows. Writing it again replaces it.
fn fake_program(dir: &std::path::Path, name: &str, sh: &str, cmd: &str) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        let _ = cmd;
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{sh}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
    #[cfg(windows)]
    {
        let _ = sh;
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, cmd).unwrap();
        path
    }
}

/// `n` items spread evenly over `items`, first and last included.
fn spread<T: Clone>(items: &[T], n: usize) -> Vec<T> {
    if items.len() <= n {
        return items.to_vec();
    }
    (0..n)
        .map(|i| items[i * (items.len() - 1) / (n - 1)].clone())
        .collect()
}

/// What Logix IDE's net picker does, without a board: list_nets on a
/// large design (tests/designs/nested-mix, about 80% of the Alhambra II's
/// logic cells, with generate blocks nested three deep, parameterized
/// submodules, memories and an array split into words), nets it offers
/// to watch and drive written into a debug file, then a debug build with
/// it. Catches a net the picker offers that the debug build refuses (such
/// as a word of an array, main.reg_array6[13], 2026-11-28).
#[tokio::test]
async fn a_debug_build_takes_the_nets_list_nets_offers() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/nested-mix");
    for f in ["main.v", "parts.v", "pinout.pcf"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    let files = ["main.v", "parts.v"];
    let input: logix_engine::tools::list_nets::ListNetsInput = serde_json::from_value(json!({
        "board": "alhambra-ii",
        "top_module": "main",
        "source_folder": src,
        "source_files": files,
    }))
    .unwrap();
    let nets = logix_engine::tools::list_nets::run(&state, input, &call())
        .await
        .unwrap()
        .nets;

    // Words of the split arrays are listed, but offered for neither.
    let words: Vec<_> = nets
        .iter()
        .filter(|n| n.path.rsplit('.').next().unwrap().contains('['))
        .collect();
    assert!(
        !words.is_empty(),
        "nested-mix has an array split into words"
    );
    for n in &words {
        assert!(!n.can_watch && !n.can_drive, "{} is offered", n.path);
    }

    // A spread of what the picker offers, in 256 bits (a driven bit takes
    // two: its value and its enable), which fits next to the design.
    let watch: Vec<_> = nets.iter().filter(|n| n.can_watch).collect();
    let drive: Vec<_> = nets
        .iter()
        .filter(|n| n.can_drive && n.width <= 32)
        .collect();
    let mut watch = spread(&watch, 16);
    let drive = spread(&drive, 4);
    let mut bits: usize = drive.iter().map(|n| 2 * n.width).sum();
    watch.retain(|n| {
        bits += n.width;
        bits <= 256
    });
    assert!(watch.len() >= 4 && drive.len() >= 2, "too few nets offered");
    let mut toml = String::from(
        "clock = \"sys_clk\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n",
    );
    for n in &watch {
        toml += &format!("\n[[watch]]\nnet = \"{}\"\n", n.path);
    }
    for n in &drive {
        toml += &format!("\n[[drive]]\nnet = \"{}\"\n", n.path);
    }
    std::fs::write(src.join("debug.toml"), &toml).unwrap();

    use logix_engine::progress::OutputSink;
    #[derive(Default)]
    struct Messages(std::sync::Mutex<Vec<String>>);
    impl OutputSink for Messages {
        fn line(&self, _line: &logix_engine::progress::ToolLine) {}
        fn message(&self, text: &str) {
            self.0.lock().unwrap().push(text.to_string());
        }
    }
    let messages = Arc::new(Messages::default());
    let mut c = Call::new(Arc::new(NoProgress), CancellationToken::new());
    c.output = messages.clone();
    let input = request(
        &src,
        json!({
            "source_files": files,
            "debug_file": "debug.toml",
            "build_folder": src.join("_build_debug"),
        }),
    );
    let out = build::run(&state, input, &c)
        .await
        .unwrap_or_else(|e| panic!("the debug build failed with\n{toml}\n{e:?}"));
    let debug = out.debug.expect("a debug build says what it inserted");
    // Its share is a line of the build's live output too (R10).
    assert!(
        messages.0.lock().unwrap().contains(&debug.debugger.report),
        "the build log says the debugger's share"
    );
    let watched: Vec<_> = debug.watch.iter().map(|w| w.net.as_str()).collect();
    let driven: Vec<_> = debug.drive.iter().map(|d| d.net.as_str()).collect();
    for n in &watch {
        assert!(
            watched.contains(&n.path.as_str()),
            "{} isn't watched",
            n.path
        );
    }
    for n in &drive {
        assert!(driven.contains(&n.path.as_str()), "{} isn't driven", n.path);
    }
    assert!(src.join("_build_debug/debug_map.json").exists());
}

/// A debug build that doesn't fit says so in plain words: the Alhambra II
/// area test (tests/designs/area-test) fills every RAM block, and the
/// debugger needs one for its buffer.
/// The blinky of tests/designs/blinky-*, with an internal net to drive.
const DEBUG_BLINKY: &str = r#"module main(input CLK, output LED0);
  reg [23:0] count = 0;
  always @(posedge CLK) count <= count + 1;
  wire blink = count[23];
  assign LED0 = blink;
endmodule
"#;

/// R13: the debugger builds on every toolchain, with no per-family code:
/// a debug build of each family's blinky (tests/designs/blinky-*) on its
/// board, watching the counter and driving an internal net, through the board's own
/// UART bridge. Build only: hardware tests are separate.
#[tokio::test]
async fn a_debug_build_works_on_every_family() {
    let state = engine().await;
    for (design, board, constraints) in [
        ("blinky-ecp5", "icesugar-pro", "main.lpf"),
        ("blinky-gowin", "sipeed-tang-nano-9k", "main.cst"),
        ("blinky-xilinx", "arty-a7-35t", "main.xdc"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let src = dunce::canonicalize(tmp.path()).unwrap();
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/designs")
            .join(design);
        std::fs::copy(from.join(constraints), src.join(constraints)).unwrap();
        std::fs::write(src.join("main.v"), DEBUG_BLINKY).unwrap();
        std::fs::write(
            src.join("debug.toml"),
            "clock = \"CLK\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n\n[[watch]]\nnet = \"main.count\"\n\n[[drive]]\nnet = \"main.blink\"\n",
        )
        .unwrap();
        let out = build_it(
            &state,
            &src,
            json!({
                "board": board,
                "constraint_file": constraints,
                "debug_file": "debug.toml",
                "build_folder": src.join("_build_debug"),
            }),
        )
        .await
        .unwrap_or_else(|e| panic!("{board}: the debug build failed: {e:?}"));
        let debug = out.debug.expect("a debug build says what it inserted");
        assert_eq!(debug.watch.len(), 1, "{board}");
        assert_eq!(debug.drive.len(), 1, "{board}");
        assert!(
            debug.debugger.luts > 0,
            "{board}: {}",
            debug.debugger.report
        );
        assert!(src.join("_build_debug/debug_map.json").exists(), "{board}");
    }
}

/// Registers that read driven nets set by plain connections and by always @*
/// blocks: a constant, one with an if, a wider constant, another net's
/// alias, a constant inside a submodule, and combinational logic.
const DEBUG_REGISTERS: &str = r#"module sub(input CLK, input [3:0] d, output reg [3:0] q = 0, output reg [1:0] kq = 0);
  wire [1:0] k = 2'd2;
  always @(posedge CLK) begin
    q <= d;
    kq <= k;
  end
endmodule

module main(input CLK, output LED0);
  reg [7:0] count = 0;
  always @(posedge CLK) count <= count + 1;
  wire go = 1'b0;
  wire [3:0] level = 4'd5;
  wire copy = count[7];
  reg comb;
  always @* comb = count[6] & count[5];
  reg go_q = 0, go_if_q = 0, copy_q = 0, comb_q = 0;
  reg [3:0] level_q = 0;
  always @(posedge CLK) begin
    go_q <= go;
    if (count[0]) go_if_q <= go;
    level_q <= level;
    copy_q <= copy;
    comb_q <= comb;
  end
  wire [3:0] sq;
  wire [1:0] skq;
  sub s(.CLK(CLK), .d(level), .q(sq), .kq(skq));
  assign LED0 = ^{go_q, go_if_q, level_q, copy_q, comb_q, sq, skq};
endmodule
"#;

/// Every load of a driven net sees the debugger's value, the registers that
/// read it directly included: in the design after the cut, each register's
/// inputs lead back to the net's debugger side, `<net>.i`.
#[tokio::test]
async fn registers_see_a_driven_nets_value() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-xilinx");
    std::fs::copy(from.join("main.xdc"), src.join("main.xdc")).unwrap();
    std::fs::write(src.join("main.v"), DEBUG_REGISTERS).unwrap();
    let expected = [
        ("go", vec!["go_q", "go_if_q"]),
        ("level", vec!["level_q", "s.q"]),
        ("copy", vec!["copy_q"]),
        ("comb", vec!["comb_q"]),
        ("s.k", vec!["s.kq"]),
    ];

    // list_nets offers them all to drive.
    let input: logix_engine::tools::list_nets::ListNetsInput = serde_json::from_value(json!({
        "board": "arty-a7-35t",
        "top_module": "main",
        "source_folder": src,
        "source_files": ["main.v"],
    }))
    .unwrap();
    let nets = logix_engine::tools::list_nets::run(&state, input, &call())
        .await
        .unwrap()
        .nets;
    let mut toml =
        String::from("clock = \"CLK\"\nuplink = { kind = \"uart\", resource = \"uart\" }\n");
    for (net, _) in &expected {
        let path = format!("main.{net}");
        let listed = nets.iter().find(|n| n.path == path);
        assert!(listed.is_some_and(|n| n.can_drive), "{path} isn't offered");
        toml += &format!("\n[[drive]]\nnet = \"{path}\"\n");
    }
    std::fs::write(src.join("debug.toml"), toml).unwrap();
    build_it(
        &state,
        &src,
        json!({
            "board": "arty-a7-35t",
            "constraint_file": "main.xdc",
            "debug_file": "debug.toml",
            "build_folder": src.join("_build_debug"),
        }),
    )
    .await
    .unwrap_or_else(|e| panic!("the debug build failed: {e:?}"));

    let post = std::fs::read(src.join("_build_debug/debug_src/post.json")).unwrap();
    let post: serde_json::Value = serde_json::from_slice(&post).unwrap();
    let module = &post["modules"]["main"];
    let bits = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    // Everything a register's bits come from, back to other registers.
    let sources = |register: &str| {
        let mut todo = bits(&module["netnames"][register]["bits"]);
        assert!(!todo.is_empty(), "no {register}");
        let mut first = true;
        let mut seen = Vec::new();
        while !todo.is_empty() {
            let mut next = Vec::new();
            for c in module["cells"].as_object().unwrap().values() {
                let is_register = c["type"].as_str().unwrap().contains("dff");
                if is_register != first {
                    continue;
                }
                let ports = c["connections"].as_object().unwrap();
                let side = |dir: &str| {
                    ports
                        .iter()
                        .filter(|(p, _)| c["port_directions"][p.as_str()] == dir)
                        .flat_map(|(_, b)| bits(b))
                        .collect::<Vec<_>>()
                };
                if side("output").iter().any(|b| todo.contains(b)) {
                    next.extend(side("input"));
                }
            }
            first = false;
            next.retain(|b| !seen.contains(b));
            seen.extend(next.clone());
            todo = next;
        }
        seen
    };
    for (net, registers) in &expected {
        let driven = bits(&module["ports"][format!("{net}.i")]["bits"]);
        assert!(!driven.is_empty(), "{net} isn't cut");
        for register in registers {
            let from = sources(register);
            assert!(
                driven.iter().all(|b| from.contains(b)),
                "{register} doesn't see the value driven on {net}"
            );
        }
    }
}

/// A design with a case statement, which yosys turns into a $pmux.
const DEBUG_CASE: &str = r#"module main(input CLK, output LED0);
  reg [23:0] count = 0;
  always @(posedge CLK) count <= count + 1;
  reg [1:0] step = 0;
  reg blink = 0;
  always @(posedge CLK)
    case (step)
      2'd0: begin blink <= count[23]; step <= 2'd1; end
      2'd1: begin blink <= count[22]; step <= 2'd2; end
      2'd2: begin blink <= count[21]; step <= 2'd0; end
      default: step <= 2'd0;
    endcase
  assign LED0 = blink;
endmodule
"#;

/// A debug build of a design with a case statement gives no warnings: the
/// design the debugger writes for synthesis has no legacy parallel_case
/// comment, which yosys warns about.
#[tokio::test]
async fn a_debug_build_of_a_case_statement_has_no_warnings() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-ecp5");
    std::fs::copy(from.join("main.lpf"), src.join("main.lpf")).unwrap();
    std::fs::write(src.join("main.v"), DEBUG_CASE).unwrap();
    std::fs::write(
        src.join("debug.toml"),
        "clock = \"CLK\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n\n[[watch]]\nnet = \"main.step\"\n",
    )
    .unwrap();
    let out = build_it(
        &state,
        &src,
        json!({
            "board": "icesugar-pro",
            "constraint_file": "main.lpf",
            "debug_file": "debug.toml",
            "build_folder": src.join("_build_debug"),
        }),
    )
    .await
    .unwrap_or_else(|e| panic!("the debug build failed: {e:?}"));
    assert!(out.debug.is_some());
    assert!(
        out.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        out.diagnostics
    );
}

/// An ECP5 PLL as ecppll and the PLL Wizard write it: its loop filter's
/// settings are attributes, which nextpnr-ecp5 reads.
const DEBUG_PLL: &str = r#"module main(input CLK, output LED0);
  wire fast;
  wire lock;
  (* FREQUENCY_PIN_CLKI="25" *)
  (* FREQUENCY_PIN_CLKOP="46.875" *)
  (* ICP_CURRENT="12" *) (* LPF_RESISTOR="8" *) (* MFG_ENABLE_FILTEROPAMP="1" *) (* MFG_GMCREF_SEL="2" *)
  EHXPLLL #(
    .CLKI_DIV(8), .CLKOP_ENABLE("ENABLED"), .CLKOP_DIV(13), .CLKOP_CPHASE(6),
    .CLKOP_FPHASE(0), .FEEDBK_PATH("CLKOP"), .CLKFB_DIV(15)
  ) pll_i (.RST(1'b0), .STDBY(1'b0), .CLKI(CLK), .CLKOP(fast), .CLKFB(fast),
           .PHASESEL0(1'b0), .PHASESEL1(1'b0), .PHASEDIR(1'b1), .PHASESTEP(1'b1),
           .PHASELOADREG(1'b1), .PLLWAKESYNC(1'b0), .ENCLKOP(1'b0), .LOCK(lock));
  reg [23:0] cnt = 0;
  always @(posedge fast) cnt <= cnt + 1;
  assign LED0 = lock & cnt[23];
endmodule
"#;

/// The attributes of the netlist's one EHXPLLL.
fn pll_attributes(netlist: &Path) -> serde_json::Map<String, Value> {
    let json: Value = serde_json::from_str(&std::fs::read_to_string(netlist).unwrap()).unwrap();
    let plls: Vec<&Value> = json["modules"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|m| m["cells"].as_object().into_iter().flat_map(|c| c.values()))
        .filter(|c| c["type"] == "EHXPLLL")
        .collect();
    assert_eq!(plls.len(), 1, "one EHXPLLL in {}", netlist.display());
    plls[0]["attributes"].as_object().unwrap().clone()
}

/// A debug build keeps the design's attributes: an ECP5 PLL without its loop
/// filter's settings doesn't lock (found on an iCESugar-Pro, 2026-12-16), and
/// `src` makes later warnings name the user's files.
#[tokio::test]
async fn a_debug_build_keeps_the_designs_attributes() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/blinky-ecp5");
    std::fs::copy(from.join("main.lpf"), src.join("main.lpf")).unwrap();
    std::fs::write(src.join("main.v"), DEBUG_PLL).unwrap();
    std::fs::write(
        src.join("debug.toml"),
        "clock = \"CLK\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n\n[[watch]]\nnet = \"main.cnt\"\n",
    )
    .unwrap();
    let request = |folder: &str, debug: bool| {
        let mut v = json!({
            "board": "icesugar-pro",
            "constraint_file": "main.lpf",
            "build_folder": src.join(folder),
        });
        if debug {
            v["debug_file"] = json!("debug.toml");
        }
        v
    };
    build_it(&state, &src, request("_build", false))
        .await
        .unwrap_or_else(|e| panic!("the build failed: {e:?}"));
    let out = build_it(&state, &src, request("_build_debug", true))
        .await
        .unwrap_or_else(|e| panic!("the debug build failed: {e:?}"));
    assert!(out.debug.is_some());

    let plain = pll_attributes(&src.join("_build/hardware.json"));
    let debug = pll_attributes(&src.join("_build_debug/hardware.json"));
    for name in [
        "ICP_CURRENT",
        "LPF_RESISTOR",
        "MFG_ENABLE_FILTEROPAMP",
        "MFG_GMCREF_SEL",
        "FREQUENCY_PIN_CLKI",
        "FREQUENCY_PIN_CLKOP",
    ] {
        assert!(plain.contains_key(name), "{name} in {plain:?}");
        assert_eq!(debug.get(name), plain.get(name), "{name} in {debug:?}");
    }
    let design =
        std::fs::read_to_string(src.join("_build_debug/debug_src/design_debug.il")).unwrap();
    // Since December 2026, yosys keeps the places in a table of their own, and
    // the attribute has a number in it.
    let in_line = design.contains("attribute \\src \"main.v:");
    let in_table = design.contains("attribute \\src \"@") && design.contains(" \"main.v\"");
    assert!(in_line || in_table, "{design}");
}

/// A design whose logic runs on an internal clock, half the board's.
const HALF_CLOCK: &str = r#"module main(input CLK, output LED0, output LED1);
  reg half = 0;
  always @(posedge CLK) half <= ~half;
  reg [1:0] wide = 0;
  always @(posedge CLK) wide <= wide + 1;
  reg [22:0] cnt = 0;
  always @(posedge half) cnt <= cnt + 1;
  assign LED0 = cnt[22];
  assign LED1 = wide[1];
endmodule
"#;

#[tokio::test]
async fn a_debug_build_runs_on_an_internal_clock() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main.v"), HALF_CLOCK).unwrap();
    let debug = |toml: &str| {
        std::fs::write(
            src.join("debug.toml"),
            format!("uplink = {{ kind = \"uart\", resource = \"uart\", baud = 115200 }}\n{toml}"),
        )
        .unwrap();
        build_it(
            &state,
            &src,
            json!({
                "debug_file": "debug.toml",
                "build_folder": src.join("_build_debug"),
            }),
        )
    };

    // An internal clock needs its frequency.
    let err = debug("clock = \"main.half\"\n\n[[watch]]\nnet = \"main.cnt\"\n")
        .await
        .expect_err("no clock_mhz");
    assert!(
        err.message.contains("give its frequency as clock_mhz"),
        "{}",
        err.message
    );
    // The debugger can't drive its own clock.
    let err = debug("clock = \"main.half\"\nclock_mhz = 6\n\n[[drive]]\nnet = \"main.half\"\n")
        .await
        .expect_err("a driven clock");
    assert!(
        err.message.contains("can't drive the clock it runs on"),
        "{}",
        err.message
    );
    // A clock is one bit.
    let err = debug("clock = \"main.wide\"\nclock_mhz = 6\n\n[[watch]]\nnet = \"main.cnt\"\n")
        .await
        .expect_err("a two-bit clock");
    assert!(
        err.message.contains("a clock is one bit"),
        "{}",
        err.message
    );
    // A path that isn't from the top module.
    let err = debug("clock = \"other.half\"\nclock_mhz = 6\n\n[[watch]]\nnet = \"main.cnt\"\n")
        .await
        .expect_err("a path outside the top");
    assert!(
        err.message.contains("starting with the top module's name"),
        "{}",
        err.message
    );

    let out = debug("clock = \"main.half\"\nclock_mhz = 6\n\n[[watch]]\nnet = \"main.cnt\"\n")
        .await
        .unwrap_or_else(|e| panic!("the debug build failed: {e:?}"));
    let info = out.debug.expect("a debug build says what it inserted");
    assert_eq!(info.watch.len(), 1);
    let top = std::fs::read_to_string(src.join("_build_debug/debug_src/debug_top.v")).unwrap();
    // 6 MHz / 115200 baud: 52 clocks a bit, on the exposed net.
    assert!(top.contains(".CLKS_PER_BIT(52)"), "{top}");
    assert!(
        top.contains("// half") && top.contains(".clk(logix_dbg_net"),
        "{top}"
    );
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(src.join("_build_debug").join(&info.debug_map)).unwrap(),
    )
    .unwrap();
    assert_eq!(map["clock"], "main.half");
    assert_eq!(map["clock_mhz"], 6.0);
}

#[tokio::test]
async fn a_debug_build_that_doesnt_fit_says_so() {
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/area-test");
    for f in ["main.v", "bram.v", "pinout.pcf"] {
        std::fs::copy(from.join(f), src.join(f)).unwrap();
    }
    std::fs::write(
        src.join("debug.toml"),
        "clock = \"sys_clk\"\nuplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }\n\n[[watch]]\nnet = \"main.leds\"\n",
    )
    .unwrap();
    let err = build_it(
        &state,
        &src,
        json!({
            "source_files": ["main.v", "bram.v"],
            "debug_file": "debug.toml",
            "build_folder": src.join("_build_debug"),
        }),
    )
    .await
    .expect_err("the area test and the debugger don't fit together");
    assert_eq!(err.category, logix_engine::errors::Category::Design);
    assert!(
        err.message
            .starts_with("The design and the debugger don't fit in the FPGA together"),
        "{}",
        err.message
    );
    // The design fills the FPGA's RAM blocks and nearly all its logic cells, so
    // with the debugger both run out: nextpnr names the RAM blocks, or, since
    // December 2026, the logic cells first.
    let (short, cells) = if err.message.contains("there aren't enough RAM blocks") {
        ("Free a RAM block in the design", "ICESTORM_RAM")
    } else {
        ("there aren't enough logic cells", "ICESTORM_LC")
    };
    assert!(
        err.message.contains(short)
            && err
                .message
                .contains("The debugger alone takes about 1 RAM block"),
        "{}",
        err.message
    );
    // nextpnr's own words stay in the details.
    assert!(err.details.contains(cells), "{}", err.details);
}

/// Test points: nets routed to free board pins, for a scope or a logic analyzer.
#[tokio::test]
async fn a_debug_build_routes_test_points_to_pins() {
    let state = engine().await;
    let (_tmp, src) = project();
    std::fs::write(src.join("main.v"), HALF_CLOCK).unwrap();
    let debug = |test_points: &str| {
        std::fs::write(
            src.join("debug.toml"),
            format!(
                "clock = \"CLK\"\nuplink = {{ kind = \"uart\", resource = \"uart\", baud = 115200 }}\n\n[[watch]]\nnet = \"main.cnt\"\n{test_points}"
            ),
        )
        .unwrap();
        build_it(
            &state,
            &src,
            json!({
                "debug_file": "debug.toml",
                "build_folder": src.join("_build_debug"),
            }),
        )
    };

    // A pin the design uses, the debugger's UART, or a pin per bit missing.
    for (test_points, says) in [
        (
            "[[test_point]]\nnet = \"main.half\"\npin = \"45\"\n",
            "is the design's LED0",
        ),
        (
            "[[test_point]]\nnet = \"main.half\"\npin = \"61\"\n",
            "is the debugger's UART",
        ),
        (
            "[[test_point]]\nnet = \"main.wide\"\npin = \"43\"\n",
            "is 2 bits and names 1 pin",
        ),
    ] {
        let err = debug(test_points).await.expect_err(test_points);
        assert!(err.message.contains(says), "{test_points}: {}", err.message);
    }

    // A bit may stay off the pins: main.wide's most significant one here.
    let out = debug(
        "[[test_point]]\nnet = \"main.wide\"\npin = [\"\", \"42\"]\n\n[[test_point]]\nnet = \"main.half\"\nname = \"half\"\npin = \"41\"\n",
    )
    .await
    .unwrap_or_else(|e| panic!("the debug build failed: {e:?}"));
    let info = out.debug.expect("a debug build says what it inserted");
    let test_points: Vec<_> = info
        .test_point
        .iter()
        .map(|t| (t.net.as_str(), t.width, t.pins.join(" ")))
        .collect();
    assert_eq!(
        test_points,
        [
            ("main.wide", 2, " 42".to_string()),
            ("main.half", 1, "41".to_string())
        ]
    );
    let dir = src.join("_build_debug/debug_src");
    let top = std::fs::read_to_string(dir.join("debug_top.v")).unwrap();
    assert!(
        top.contains("output logix_test_point_2; // test point, pin 41"),
        "{top}"
    );
    assert!(!top.contains("logix_test_point_0"), "{top}");
    assert!(
        top.contains("assign logix_test_point_1 = logix_dbg_net"),
        "{top}"
    );
    assert!(top.contains("[0];"), "{top}");
    let pcf = std::fs::read_to_string(dir.join("debug.pcf")).unwrap();
    assert!(!pcf.contains("logix_test_point_0"), "{pcf}");
    for line in [
        "set_io logix_test_point_1 42",
        "set_io logix_test_point_2 41",
    ] {
        assert!(pcf.contains(line), "{pcf}");
    }
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(src.join("_build_debug").join(&info.debug_map)).unwrap(),
    )
    .unwrap();
    assert_eq!(map["test_point"][1]["name"], "half");
    assert_eq!(map["test_point"][0]["pins"], json!(["", "42"]));
}

/// get_catalog's families name the library files of the pinned core's
/// yosys, all there: one for iCE40, two for every other family.
#[tokio::test]
async fn families_name_the_pinned_cores_library_files() {
    use logix_engine::tools::get_catalog::{self, GetCatalogInput};
    let state = engine().await;
    let input: GetCatalogInput =
        serde_json::from_value(serde_json::json!({"families": {"fetch": true}})).unwrap();
    let out = get_catalog::run(&state, input).unwrap();
    assert_eq!(out.families.len(), 8);
    for (id, family) in &out.families {
        let want = if id == "ice40" { 1 } else { 2 };
        assert_eq!(family.libraries.len(), want, "{id}: {:?}", family.libraries);
        for library in &family.libraries {
            let path = Path::new(&library.path);
            assert!(path.is_absolute() && path.is_file(), "{id}: {path:?}");
            let text = std::fs::read_to_string(path).unwrap();
            assert!(text.contains("module "), "{id}: {path:?}");
        }
    }
    let ice40 = std::fs::read_to_string(&out.families["ice40"].libraries[0].path).unwrap();
    assert!(ice40.contains("module SB_RGBA_DRV"));
}

/// The constraint file's extension for an FPGA family.
fn ext_for(family: &str) -> &'static str {
    match family {
        "ice40" => "pcf",
        "ecp5" => "lpf",
        "gw1n" | "gw2a" | "gw5a" => "cst",
        _ => "xdc",
    }
}

/// The constraint that puts `port` on `pin`, in the family's format, with
/// the I/O standard where the toolchain needs one.
fn wizard_test_constraint(family: &str, port: &str, pin: &str, io: Option<&str>) -> String {
    match family {
        "ice40" => format!("set_io {port} {pin}\n"),
        "ecp5" => format!("LOCATE COMP \"{port}\" SITE \"{pin}\";\n"),
        "gw1n" | "gw2a" | "gw5a" => format!("IO_LOC \"{port}\" {pin};\n"),
        _ => format!(
            "set_property PACKAGE_PIN {pin} [get_ports {port}]\nset_property IOSTANDARD {} [get_ports {port}]\n",
            io.unwrap_or("LVCMOS33")
        ),
    }
}

/// The catalog's own Wizards (docs/wizards.md in Logix Catalog) build with
/// the real tools: the PLL Wizard's code, with its defaults for the board
/// (the board's clock in, 48 MHz out), clocking a counter that blinks a pin,
/// on a board of each family it names and each PLL cell it writes. A custom
/// board stands in for GW5A, which no catalog board has yet. Build only:
/// hardware tests are separate.
#[tokio::test]
async fn the_pll_wizard_builds_on_every_family() {
    use logix_engine::tools::{get_fpga_pins, run_wizard};
    let state = engine().await;
    let tmp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(tmp.path()).unwrap();

    // GW5A: a board for the Tang Primer 25K's FPGA, its 50 MHz clock on E2
    // and the output on the first other plain I/O pin.
    let gw5a_fpga = "gw5a-lv25mg121nc1-i0";
    let pins = get_fpga_pins::run(
        &state,
        serde_json::from_value(json!({"fpga_id": gw5a_fpga})).unwrap(),
        &call(),
    )
    .await
    .unwrap();
    let gw5a_out = pins
        .pins
        .iter()
        .find(|p| {
            p.pin != "E2"
                && p.function
                    .as_deref()
                    .is_some_and(|f| f.starts_with("IO") && !f.contains('/'))
        })
        .expect("a plain I/O pin")
        .pin
        .clone();
    let my_gw5a = json!({
        "$schema": "https://www.openlogix.org/schemas/logix-board-v1.json",
        "name": "GW5A test board",
        "fpga_id": gw5a_fpga,
        "variants": [{"selector": {"connection": "usb", "memory": "flash"},
                      "programmer": "openfpgaloader", "args": "${BITSTREAM}",
                      "usb": {"vid": "0403", "pid": "6010"}, "tested": false}],
        "resources": {
            "clk": {"type": "clock", "pin": "E2", "mhz": 50},
            "led": {"type": "leds", "pins": [gw5a_out], "active": "high"}
        }
    });
    let custom = boards_file(&root, "boards", &json!({"my-gw5a": my_gw5a}));

    for (board, family) in [
        ("icesugar-1-5", "ice40"), // SB_PLL40_PAD: its clock is on the PLL's pin
        ("alhambra-ii", "ice40"),  // SB_PLL40_CORE
        ("icesugar-pro", "ecp5"),  // EHXPLLL
        ("sipeed-tang-nano-9k", "gw1n"), // rPLL
        ("sipeed-tang-nano-4k", "gw1n"), // PLLVR
        ("sipeed-tang-nano-1k", "gw1n"), // rPLL, GW1NZ
        ("sipeed-tang-nano-20k", "gw2a"),
        ("my-gw5a", "gw5a"), // PLLA
        ("arty-a7-35t", "artix7"),
        ("arty-s7-25", "spartan7"),
        ("pynq-z1", "zynq7000"),
    ] {
        let def = if board == "my-gw5a" {
            None
        } else {
            Some(serde_json::to_value(&logix_engine::catalog::get().boards[board]).unwrap())
        };
        let boards = match &def {
            Some(_) => json!({}),
            None => json!({"custom_boards_folder": custom}),
        };
        let mut input = json!({"wizard": "pll", "board": board});
        input
            .as_object_mut()
            .unwrap()
            .extend(boards.as_object().unwrap().clone());
        let made = run_wizard::run(&state, serde_json::from_value(input).unwrap(), &call())
            .await
            .unwrap_or_else(|e| panic!("{board}: run_wizard failed: {e:?}"));
        assert!(made.warnings.is_empty(), "{board}: {:?}", made.warnings);
        let file = made.file.clone().expect("the PLL Wizard makes a file");
        let inst = made.instantiation.clone().expect("and its instantiation");

        // The board's clock, and its first LED (or PMOD pin) for the output.
        let resources = match &def {
            Some(d) => d["resources"].clone(),
            None => my_gw5a["resources"].clone(),
        };
        let resources = resources.as_object().unwrap();
        // The board's first clock, which the Wizard starts from: the
        // design's clock input, clk, is on its pin.
        let clk = resources.values().find(|r| r["type"] == "clock").unwrap();
        let clk_name = "clk";
        let out = resources
            .values()
            .find(|r| r["type"] == "leds")
            .or_else(|| resources.values().find(|r| r["type"] == "pmod"))
            .unwrap();
        let io = |r: &Value| r["io_standard"].as_str().map(str::to_string);
        let mut constraints = wizard_test_constraint(
            family,
            clk_name,
            clk["pin"].as_str().unwrap(),
            io(clk).as_deref(),
        );
        if ext_for(family) == "xdc" {
            // As in Logix IDE's examples: nextpnr-xilinx times a clock only
            // from a create_clock, and carries it through the PLL.
            let period = 1000.0 / clk["mhz"].as_f64().unwrap();
            constraints += &format!("create_clock -period {period:.3} [get_ports {clk_name}]\n");
        }
        constraints = constraints
            + &wizard_test_constraint(
                family,
                "led",
                out["pins"][0].as_str().unwrap(),
                io(out).as_deref(),
            );
        let ext = ext_for(family);

        let src = root.join(board);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join(&file), &made.text).unwrap();
        std::fs::write(
            src.join("main.v"),
            format!(
                "module main (\n    input  {clk_name},\n    output led\n);\n{inst}\n  reg [23:0] count = 24'd0;\n  always @(posedge pll_clk_out) count <= count + 24'd1;\n  assign led = count[23];\nendmodule\n"
            ),
        )
        .unwrap();
        let pins_file = format!("main.{ext}");
        std::fs::write(src.join(&pins_file), constraints).unwrap();
        let mut args = json!({
            "board": board,
            "source_files": ["main.v", file],
            "constraint_file": pins_file,
        });
        args.as_object_mut()
            .unwrap()
            .extend(boards.as_object().unwrap().clone());
        let built = build_it(&state, &src, args)
            .await
            .unwrap_or_else(|e| panic!("{board}: the build failed: {e:?}\n{}\n{inst}", made.text));
        assert!(
            built.warnings.is_empty(),
            "{board}: {:?}\n{}",
            built.warnings,
            made.text
        );
        // The PLL's output clocks the counter.
        assert!(
            built
                .clocks_summary
                .iter()
                .any(|c| c.net.contains("pll_clk_out")),
            "{board}: {:?}",
            built.clocks_summary
        );
    }
}
