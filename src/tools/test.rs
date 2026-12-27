//! The test tool (docs/tool-api.md, "test tool").

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::build::check_build_folder;
use super::lint::check_sources;
use super::{Call, EngineTool};
use crate::artifacts::OperationTool;
use crate::errors::{Diagnostic, ToolError};
use crate::progress::Phases;
use crate::sim::testbench::{self, Ending, RunOptions, TestbenchRun};
use crate::sim::{SimLibrary, Sources, toolchain};
use crate::state::EngineState;

pub struct Test;

impl EngineTool for Test {
    const NAME: &'static str = "test";
    const DESCRIPTION: &'static str = "Runs testbenches with Icarus Verilog: \
        compiles the design files with each testbench, runs it, and reports whether it passed. \
        A testbench fails by calling $fatal or $error, or by printing a failure line from \
        common testbench assertion macros (*** ASSERTION FAILED or ERROR at file:line); it must end \
        with $finish, and must not \
        call $dumpfile, since the engine sets where its waveform goes (call $dumpvars to \
        write one). Report a failed check with $error (expected and actual values) and keep \
        going; use $fatal only when going on makes no sense, since it ends the run and the \
        waveform there even in simulate. Every listed testbench runs, even after one fails; \
        each stops at its first failure unless stop_at_first_failure is false. A failing testbench is \
        the result, not an error: passed is false, and each testbench's diagnostics and output \
        say why. Compile errors are a design error with diagnostics at file and line. The \
        first call may download the toolchain package first, which takes a few minutes. To \
        look at a testbench's signals in a waveform viewer, use simulate.";
    const READ_ONLY: bool = false;
    const OPEN_WORLD: bool = true;
    type Input = TestInput;
    type Output = TestOutput;
}

/// Which testbenches to run.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestInput {
    /// The target board's ID: a catalog ID such as icesugar-1-5 (get_catalog
    /// lists them), or the ID of a board in custom_boards_folder. It selects the FPGA's
    /// primitive models, such as SB_IO for iCE40, EHXPLLL for ECP5, rPLL for
    /// Gowin or PLLE2_BASE for Xilinx.
    #[schemars(pattern(r"^[a-z0-9-]+$"))]
    pub board: String,
    /// The board variant: some or all of the selector of one of the board's
    /// variants, which get_catalog lists, such as {"connection": "usb",
    /// "memory": "ram"} or just {"memory": "ram"}. The board's first
    /// variant with these values is used. Omitted or {} means its first
    /// variant, its default.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// The host's own boards: the absolute path of a folder of board files,
    /// one board each in the catalog's format, named by board ID, such as
    /// boards/my-board.json (a project's boards folder). board can name one
    /// of them; one with a catalog board's ID replaces that board in this
    /// request. Problems in any file come back as a request error with a
    /// diagnostic for each, at file, line and column. Send the same folder to
    /// every tool. Omitted means none.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// How to name paths in what people read (diagnostics, messages,
    /// testbench output, live tool output, diagram labels): files named as
    /// a whole, then folders whose files keep their path below the folder
    /// under the folder's new name ("" gives names relative to it); the
    /// first match in each list wins. Paths are compared by real location.
    /// Never applied to command lines or fields that are paths. Omitted
    /// means paths read as the request gave them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_paths: Option<crate::display_paths::DisplayPaths>,
    /// The folder with the design files, as an absolute path. The testbenches
    /// run in it, so they read data files, such as with $readmemh, relative
    /// to it.
    pub source_folder: String,
    /// The design files (.v or .sv), relative to the source folder, with / as
    /// the separator, such as ["main.v", "rtl/uart.v"]. Don't list
    /// testbenches or included files.
    #[schemars(length(min = 1))]
    pub source_files: Vec<String>,
    /// The testbenches to run, in order, relative to the source folder, such
    /// as ["main_tb.v", "rtl/uart_tb.v"]. Each is compiled with the design
    /// files and run on its own.
    #[schemars(length(min = 1))]
    pub testbench_files: Vec<String>,
    /// Where the compiled testbenches and their waveforms go, as an absolute
    /// path. One of its last two folder names must contain "build", such as
    /// /home/user/proj/_build. It is created if needed.
    pub build_folder: String,
    /// Verilog macro definitions, from name to value, such as
    /// {"WIDTH": "8"}. An empty value defines the macro with no text, for
    /// `ifdef. LOGIX_SIM is always defined as 0.
    #[serde(default)]
    pub defines: BTreeMap<String, String>,
    /// Stop each testbench at its first failure ($fatal, $error or a
    /// failure line from common testbench assertion macros), so a failing run ends
    /// fast. Its output and waveform then end there. False runs each
    /// testbench to the end, to see every failure. Defaults to true.
    #[serde(default = "default_true")]
    pub stop_at_first_failure: bool,
    /// Stop each testbench when simulated time reaches this many
    /// nanoseconds, such as one that never calls $finish. A testbench
    /// stopped this way fails. Defaults to no limit.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub max_sim_time_ns: Option<u64>,
    /// Stop each testbench after this many seconds of real time, such as one
    /// stuck in a loop. A testbench stopped this way fails. Defaults to 600;
    /// 0 means no limit.
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
    /// Let iverilog print more detail, shown in the live output and the
    /// logs. It doesn't change the result. Defaults to false.
    #[serde(default)]
    pub verbose: bool,
}

fn default_true() -> bool {
    true
}

fn default_timeout() -> u64 {
    600
}

/// One testbench's result.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestbenchResult {
    /// The testbench, relative to the source folder.
    pub file: String,
    /// True when it ended itself with $finish, without $fatal, $error or a
    /// failure line from common testbench assertion macros (*** ASSERTION FAILED, ERROR
    /// at).
    pub passed: bool,
    /// Compile warnings and the testbench's $fatal, $error and $warning
    /// messages, at file and line.
    pub diagnostics: Vec<Diagnostic>,
    /// What the testbench printed, such as with $display. May span several
    /// lines. Long output is cut in the middle: get_artifacts names the file
    /// with all of it.
    pub output: String,
    /// The waveform (.vcd), relative to the build folder, when the testbench
    /// wrote one with $dumpvars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform_file: Option<String>,
    /// How the run ended: finished (the testbench ended itself),
    /// first_failure, sim_time_limit or timeout (the engine stopped it, and
    /// its output and waveform end there), or no_finish (it ran out of
    /// things to simulate without calling $finish, a failure).
    pub ending: Ending,
    /// For people, when the engine stopped it at a limit or it never called
    /// $finish (ending timeout, sim_time_limit or no_finish), such as
    /// "main_tb.v was stopped because it ran too long. Does it end with
    /// $finish?". Omitted otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending_text: Option<String>,
    /// How many failures the testbench reported. diagnostics lists the first
    /// 100 of them, each with its time.
    pub failure_count: u64,
}

impl From<TestbenchRun> for TestbenchResult {
    fn from(r: TestbenchRun) -> Self {
        TestbenchResult {
            ending_text: r.ending.text(&r.file),
            file: r.file,
            passed: r.passed,
            diagnostics: r.diagnostics,
            output: r.output,
            waveform_file: r.waveform_file,
            ending: r.ending,
            failure_count: r.failure_count,
        }
    }
}

/// The test results.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestOutput {
    /// True when every testbench passed.
    pub passed: bool,
    /// Each testbench's result, in the order given.
    pub testbenches: Vec<TestbenchResult>,
    /// The files this call read and checked, named as the request names
    /// files: the listed files, the files they include and the testbenches. A host
    /// replaces these files' earlier problems with this result's; other
    /// files keep theirs. A design error has the same list in
    /// data.checked_files.
    pub checked_files: Vec<String>,

    /// The programs this call ran, in order, each with the exact command and
    /// a shell line that runs it again without the engine, such as for a bug
    /// report to the tool's developers.
    pub commands: Vec<crate::commands::CommandRecord>,
}

pub async fn run(
    state: &EngineState,
    input: TestInput,
    call: &Call,
) -> Result<TestOutput, ToolError> {
    if input.max_sim_time_ns == Some(0) {
        return Err(ToolError::request("max_sim_time_ns must be at least 1."));
    }
    let options = RunOptions {
        interactive: false,
        stop_at_first_failure: input.stop_at_first_failure,
        max_sim_time_ns: input.max_sim_time_ns,
        timeout: (input.timeout_seconds > 0)
            .then(|| std::time::Duration::from_secs(input.timeout_seconds)),
    };
    if input.testbench_files.is_empty() {
        return Err(ToolError::request("testbench_files is empty."));
    }
    let sources: Sources = check_sources(
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
        &input.source_folder,
        input.source_files,
        input.testbench_files,
        input.defines,
        input.verbose,
    )?;
    let build_folder = check_build_folder(&input.build_folder, &sources.source_folder)?;
    for tb in &sources.testbench_files {
        testbench::check_no_dumpfile(&sources.source_folder, tb)?;
    }
    let includes = sources.include_args()?;
    let checked = super::checked_files(&sources.source_folder, &sources.all_files(), &[]);
    let results = super::with_checked(
        run_testbenches(state, &sources, &includes, &build_folder, options, call).await,
        &checked,
    )?;
    Ok(TestOutput {
        commands: call.commands.take(),
        passed: results.iter().all(|r| r.passed),
        testbenches: results,
        checked_files: checked,
    })
}

/// Compiles and runs each testbench, in order.
async fn run_testbenches(
    state: &EngineState,
    sources: &Sources,
    includes: &[std::ffi::OsString],
    build_folder: &std::path::Path,
    options: RunOptions,
    call: &Call,
) -> Result<Vec<TestbenchResult>, ToolError> {
    let needed = state
        .packages
        .needing_download(&[crate::packages::CORE])
        .await?;
    let phases = Phases::new(
        call.progress.clone(),
        needed.len() + 2 * sources.testbench_files.len(),
    );
    let (bin, package) = toolchain(state, &needed, &phases, call).await?;
    let lib = SimLibrary::for_board(&sources.board, &package);

    let mut results = Vec::new();
    for tb in &sources.testbench_files {
        let recorder = testbench::recorder(OperationTool::Test, sources, build_folder, tb, call);
        let r = testbench::compile_and_run(
            "test",
            sources,
            &lib,
            includes,
            &bin,
            build_folder,
            tb,
            options,
            &phases,
            call,
        )
        .await
        .inspect_err(|e| recorder.failed(e, call))?;
        r.record(&recorder, call);
        results.push(TestbenchResult::from(r));
    }
    Ok(results)
}
