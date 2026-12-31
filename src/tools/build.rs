//! The build tool (docs/tool-api.md, Tables 6 to 8).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, EngineTool};
use crate::artifacts::{OperationInputs, OperationStatus, Recorder};
use crate::board;
use crate::build::clocks::ClockTarget;
use crate::build::summary::{self, ClockCheck};
use crate::build::{self, BuildOptions, BuildRequest};
use crate::errors::{Action, ActionCode, Category, Diagnostic, ToolError};
use crate::paths;
use crate::progress::ProgressSink;
use crate::state::EngineState;

pub struct Build;

impl EngineTool for Build {
    const NAME: &'static str = "build";
    const DESCRIPTION: &'static str = "Builds an FPGA design into a bitstream: synthesizes the \
        Verilog or SystemVerilog sources, places and routes them on the board's FPGA using the \
        constraint file, which maps top-level ports to pins (.pcf for iCE40, .lpf for ECP5, .cst for Gowin, .xdc for Xilinx), and packs the bitstream into \
        the build folder. Give the source files explicitly; the engine doesn't search for them, \
        though `include files are found next to the including file or in the source folder. A \
        build with no changes since the last one returns at once with up_to_date set. The first \
        build may download the toolchain package first, which takes a few minutes. Design \
        problems come back as a design error with diagnostics at file and line. Set lint to \
        true to check the design with lint first, as an editor's Verify does: its problems \
        join the build's in diagnostics, without repeats, and never stop the build. \
        clocks_summary gives the speed each clock can reach and, when known, the speed it has; \
        set check_clocks to true to fail the build when a clock is too slow, and \
        warnings_as_errors to fail it on any warning. To find out why a build failed, or why \
        a design doesn't fit, is too slow or loses logic, call get_artifacts, which names \
        the build's full logs and reports. After a \
        successful build, program_board programs the bitstream into the board.";
    const READ_ONLY: bool = false;
    const OPEN_WORLD: bool = true;
    type Input = BuildInput;
    type Output = BuildOutput;
}

/// What to build, and where.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildInput {
    /// The target board's ID: a catalog ID such as icesugar-1-5 (get_catalog
    /// lists them), or the ID of a board in custom_boards_folder.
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
    /// Name of the top-level module, such as main.
    pub top_module: String,
    /// The folder with the design files, as an absolute path.
    pub source_folder: String,
    /// The HDL files to build (.v or .sv), relative to the source folder,
    /// with / as the separator, such as ["main.v", "rtl/uart.v"]. Don't list
    /// testbenches or included files.
    #[schemars(length(min = 1))]
    pub source_files: Vec<String>,
    /// The constraint file, relative to the source folder: .pcf for iCE40,
    /// .lpf for ECP5, .cst for Gowin, .xdc for Xilinx. Another extension is
    /// refused, since each family's tools read only their own format.
    pub constraint_file: String,
    /// Where the build writes its files, as an absolute path. One of its last
    /// two folder names must contain "build", such as
    /// /home/user/proj/_build. It may be inside the source folder but
    /// can't be the source folder itself. It is created if needed.
    pub build_folder: String,
    /// Verilog macro definitions, from name to value, such as
    /// {"USE_PLL": "", "WIDTH": "8"}. An empty value defines the macro with
    /// no text, for `ifdef. SYNTHESIZE is always defined.
    #[serde(default)]
    pub defines: BTreeMap<String, String>,
    /// Let the tools print more detail, shown in the live output and the
    /// logs. It doesn't change the result. Defaults to false.
    #[serde(default)]
    pub verbose: bool,
    /// Check the design with lint (Verilator) first, as an editor's Verify
    /// does: lint finds likely mistakes synthesis accepts and gives clearer
    /// errors. Its problems never stop the build, which alone decides
    /// success; they come first in diagnostics (and in a design error's
    /// diagnostics), each with its tool, and a build problem on a line
    /// lint already flagged with the same severity is left out. Defaults
    /// to false.
    #[serde(default)]
    pub lint: bool,
    /// A debug build: the Logix debugger inserted into the design, so a
    /// host can watch and drive its nets on the board while it runs
    /// (open_debug, read_debug, write_debug;
    /// https://www.openlogix.org/logix-engine/debugger/ describes the
    /// file). The debug file, relative to the source folder, such as
    /// debug.toml: the nets to watch and drive, by instance path from the
    /// top module (list_nets lists them), the clock the debugger runs on,
    /// and uplink, where the debugger talks to the host: a UART of the
    /// board by its resource name (resource), or two FPGA pins (tx, rx)
    /// for a USB serial adapter, at baud (default 115200). The design must
    /// not use the uplink's pins. An optional [panel] table holds the debug
    /// panel's settings (refresh_ms, window_s); it costs no logic. The
    /// sources are unchanged; the build writes debug_map.json next to the
    /// bitstream and returns debug. Use a build folder of its own, such as
    /// _build_debug, so a normal build keeps its own. Omitted means a
    /// normal build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_file: Option<String>,
    /// Use the FPGA's DSP blocks, its built-in multipliers, for the
    /// design's multiplications (true), or make them from logic (false).
    /// Omitted means the FPGA's default, dsp_default in get_catalog's
    /// fpgas. Ignored for an FPGA without DSP blocks (dsp_default is
    /// omitted there).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_dsp: Option<bool>,
    /// Write a Xilinx bitstream whole instead of compressed. Bitstreams for
    /// Xilinx FPGAs are compressed, for faster uploads and starts; this is
    /// for a board that fails to start with one. Temporary: once
    /// compression has proved itself on more boards, this is accepted and
    /// does nothing. Ignored for other FPGAs. Defaults to false.
    #[serde(default)]
    pub disable_compression: bool,
    /// Check that the design's clocks are fast enough: the build is a
    /// design error (action fix_clocks) when a clock can't reach its target
    /// speed with its margin, when a clock's speed isn't known and clocks
    /// gives no target, or when clocks names a clock the design doesn't
    /// have. The error's data.build holds the whole build result. A debug
    /// build isn't checked. Defaults to false.
    #[serde(default)]
    pub check_clocks: bool,
    /// The clocks' targets, by the clock's name in clocks_summary, such as
    /// {"clk_pll": {"mhz": 48, "margin_percent": 20}}. A clock not here
    /// has the speed the engine knows it has (a board clock's, a PLL's or an
    /// oscillator's) as its target, and a margin of 20 percent. The targets
    /// are in clocks_summary even without check_clocks.
    #[serde(default)]
    pub clocks: BTreeMap<String, ClockTarget>,
    /// Treat warnings as errors: the build is a design error (action
    /// fix_warnings) when diagnostics would have a warning, the build's or,
    /// with lint, lint's. The error's data.build holds the whole build
    /// result. Ignored for a debug build. Defaults to false.
    #[serde(default)]
    pub warnings_as_errors: bool,
    /// Let synthesis (yosys) print all it has to say, as verbose does for
    /// every tool. The build then always runs, even with no changes since
    /// the last one, so there's something to print. Defaults to false.
    #[serde(default)]
    pub verbose_synthesis: bool,
    /// The same for place and route (nextpnr). Defaults to false.
    #[serde(default)]
    pub verbose_pnr: bool,
}

/// The build result.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildOutput {
    /// Path of the bitstream, relative to the build folder.
    pub bitstream: String,
    /// The board variant the build is for, by its full selector: the one
    /// board_variant picked (the board's first with its values), which
    /// program_board programs by default.
    pub board_variant: crate::catalog::Selector,
    /// True if nothing had changed since the last build, so nothing was
    /// rebuilt.
    pub up_to_date: bool,
    /// Every resource the toolchain reports, sorted by name (ignoring
    /// case): its own name, such as ICESTORM_LC or SLICE_LUTX, a short
    /// description, how many are used and available, and the share used
    /// (None when nextpnr's numbers aren't valid). Many are unused, on
    /// Xilinx FPGAs most: a host shows the used ones first.
    pub resources: Vec<crate::build::summary::Resource>,
    /// The main resources in plain words, for showing to people without
    /// knowing each FPGA family's names: the family's main capacity measure
    /// first (logic cells or LUTs), then flip-flops, RAM blocks, SPRAM
    /// blocks (iCE40 UltraPlus), multipliers, PLLs and I/O pins, each the
    /// FPGA has, such as "27 of 7680 logic cells", with its share.
    pub resources_summary: Vec<crate::build::summary::ResourceSummary>,
    /// The design's clocks, each with a plain name, usually the design's
    /// clock signal, such as "CLK" for the net CLK$SB_IO_IN_$glb_clk, the
    /// net nextpnr reports, the maximum frequency it can run at in MHz,
    /// rounded to 0.01, its target speed and margin, and with check_clocks
    /// its result.
    pub clocks_summary: Vec<crate::build::summary::ClockSummary>,
    /// The clock check: off (the request didn't ask for it), passed, failed
    /// (only in a design error's data.build) or skipped (a debug build).
    pub clock_check: ClockCheck,
    /// The clocks the request gives targets for that the design doesn't
    /// have, such as one renamed since.
    pub unused_clocks: Vec<String>,
    /// The report for people, the preferred way to show a build's resource
    /// use to people, a line each: the main resource always, the
    /// others when used, then each clock, such as "The design uses 27 of
    /// 7680 logic cells (1%)." and "Clock sys_clk: max 194.4 MHz.", with
    /// check_clocks also its target and result. Show it as is; its wording can change in any version.
    pub report: String,
    /// The report's lines, for a host that marks some, such as in color:
    /// each with its text, its level and, for a clock's, the clock. Without
    /// check_clocks, the line of a clock too slow for its target is a
    /// warning and also gives the target.
    #[serde(default)]
    pub report_lines: Vec<summary::ReportLine>,
    /// The report in one line, for a status bar, such as "Uses 1% of
    /// logic cells." Empty when there's nothing to
    /// report.
    pub report_summary: String,
    /// Warnings from the build's tools.
    pub warnings: Vec<Diagnostic>,
    /// Every problem this call found, each with its tool: with lint, lint's
    /// first, then the build's warnings, a build problem left out when lint
    /// flagged the same line with the same severity; without lint, the
    /// warnings.
    pub diagnostics: Vec<Diagnostic>,
    /// The files this call read and checked, named as the request names
    /// files: the listed files, the files they include and the constraint file. A host
    /// replaces these files' earlier problems with this result's; other
    /// files keep theirs. A design error has the same list in
    /// data.checked_files.
    pub checked_files: Vec<String>,
    /// The programs this call ran, in order, each with the exact command and
    /// a shell line that runs it again without the engine, such as for a bug
    /// report to the tool's developers.
    pub commands: Vec<crate::commands::CommandRecord>,
    /// For a debug build (debug_file): its debug map and what the debugger
    /// watches and drives. Omitted for a normal build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug: Option<crate::debug::build::DebugBuildInfo>,
}

pub(super) fn identifier() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_$]*$").unwrap())
}

/// Checks a top module name.
pub fn check_top_module(top_module: &str) -> Result<(), ToolError> {
    if top_module.is_empty()
        || top_module
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        return Err(ToolError::request(format!(
            "top_module {top_module:?} isn't a module name."
        )));
    }
    Ok(())
}

/// Checks macro definitions: Verilog identifiers with single-line values.
pub fn check_defines(defines: &BTreeMap<String, String>) -> Result<(), ToolError> {
    for (name, value) in defines {
        if !identifier().is_match(name) {
            return Err(ToolError::request(format!(
                "The define name {name:?} isn't a Verilog identifier."
            )));
        }
        if value.chars().any(char::is_control) {
            return Err(ToolError::request(format!(
                "The value of define {name} must be a single line of text."
            )));
        }
    }
    Ok(())
}

/// Checks the clocks' targets: a speed above 0, a margin from 0 up.
pub fn check_clock_targets(clocks: &BTreeMap<String, ClockTarget>) -> Result<(), ToolError> {
    for (name, target) in clocks {
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(ToolError::request(format!(
                "clocks: {name:?} isn't a clock's name."
            )));
        }
        if let Some(mhz) = target.mhz
            && !(mhz.is_finite() && mhz > 0.0 && mhz <= 10_000.0)
        {
            return Err(ToolError::request(format!(
                "The target speed of clock {name}, {mhz} MHz, must be above 0 and at most 10000."
            )));
        }
        if let Some(margin) = target.margin_percent
            && !(margin.is_finite() && (0.0..=1000.0).contains(&margin))
        {
            return Err(ToolError::request(format!(
                "The margin of clock {name}, {margin}%, must be 0 or more, and at most 1000."
            )));
        }
    }
    Ok(())
}

/// Checks the source folder and returns its real path.
pub fn check_source_folder(source_folder: &str) -> Result<PathBuf, ToolError> {
    let req = |m: String| ToolError::request(m);
    let src = paths::check_absolute_path(source_folder)
        .map_err(|e| req(format!("source_folder: {e}.")))?;
    let src = dunce::canonicalize(&src).map_err(|e| {
        req(format!(
            "source_folder {source_folder:?} can't be found: {e}."
        ))
    })?;
    if !src.is_dir() {
        return Err(req(format!(
            "source_folder {source_folder:?} isn't a folder."
        )));
    }
    Ok(src)
}

/// Checks that `rel`, from the input field `field`, names a file inside the
/// source folder `src` (a real path).
pub fn check_source_file(src: &Path, field: &str, rel: &str) -> Result<(), ToolError> {
    let req = |m: String| ToolError::request(m);
    paths::check_relative_path(rel).map_err(|e| req(format!("{field}: {e}.")))?;
    let real = paths::resolve_inside(src, rel).map_err(|e| req(format!("{field}: {e}.")))?;
    if !real.is_file() {
        return Err(req(format!("{field}: {rel:?} isn't a file.")));
    }
    Ok(())
}

/// Checks that the constraint file's extension is its FPGA family's format
/// (any case). The tools don't check it: nextpnr-ice40 reads any file given
/// to `--pcf` as PCF, so a misnamed file would otherwise build as if the
/// name were right, or fail with a puzzling parse error.
pub fn check_constraint_extension(
    board: &board::ResolvedBoard,
    rel: &str,
) -> Result<(), ToolError> {
    let family = board.fpga.family;
    let wanted = family.constraint_extension();
    let ext = Path::new(rel).extension().and_then(|e| e.to_str());
    if ext.is_some_and(|e| e.eq_ignore_ascii_case(wanted)) {
        return Ok(());
    }
    // No suggested fix: each family's pin file format is different, so
    // renaming the file is rarely all it takes.
    Err(ToolError::request(format!(
        "The pin file {rel} is the wrong kind for the {}: {} FPGAs use .{wanted} pin files.",
        board.description,
        family.label(),
    )))
}

/// Checks a build folder against the path rules and returns its real path.
pub fn check_build_folder(build_folder: &str, src: &Path) -> Result<PathBuf, ToolError> {
    paths::check_build_folder(build_folder, paths::home_folder().as_deref(), Some(src))
        .map_err(|e| ToolError::request(format!("build_folder: {e}.")))
}

/// Checks the request and turns it into a BuildRequest.
pub fn check(input: BuildInput) -> Result<BuildRequest, ToolError> {
    check_top_module(&input.top_module)?;
    check_defines(&input.defines)?;
    check_clock_targets(&input.clocks)?;
    let src = check_source_folder(&input.source_folder)?;
    let custom = crate::custom_boards::load(input.custom_boards_folder.as_deref())?;
    let board = board::resolve(&input.board, &input.board_variant, &custom)?;
    if input.source_files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    for f in &input.source_files {
        check_source_file(&src, "source_files", f)?;
    }
    check_source_file(&src, "constraint_file", &input.constraint_file)?;
    check_constraint_extension(&board, &input.constraint_file)?;
    let build_folder = check_build_folder(&input.build_folder, &src)?;
    Ok(BuildRequest {
        options: BuildOptions::new(&board.fpga, input.use_dsp, input.disable_compression),
        board,
        top_module: input.top_module,
        source_folder: src,
        source_files: input.source_files,
        constraint_file: input.constraint_file,
        build_folder,
        defines: input.defines,
        verbose_synthesis: input.verbose || input.verbose_synthesis,
        verbose_pnr: input.verbose || input.verbose_pnr,
        always_run: input.verbose_synthesis || input.verbose_pnr,
    })
}

/// The record of a build: a debug build sets it, or else its inner build.
pub type BuildRecorder = OnceLock<Recorder>;

pub async fn run(
    state: &EngineState,
    input: BuildInput,
    call: &Call,
) -> Result<BuildOutput, ToolError> {
    let recorder = BuildRecorder::new();
    let result = run_recorded(state, input, &recorder, call).await;
    if let Some(recorder) = recorder.get() {
        // A build that ended, with a check that failed or not, has taken the
        // call's commands into its result.
        let (up_to_date, commands) = match &result {
            Ok(out) => (out.up_to_date, Some(out.commands.clone())),
            Err(e) => {
                let data = |key: &str| e.data.as_ref().and_then(|d| d.get(key));
                let build = data("build").and_then(|b| b.get("up_to_date"));
                let commands = build
                    .and(data("commands"))
                    .and_then(|c| serde_json::from_value(c.clone()).ok());
                (build == Some(&true.into()), commands)
            }
        };
        let (status, message) = match &result {
            Ok(_) => (OperationStatus::Succeeded, None),
            Err(e) => (OperationStatus::Failed, Some(e.message.clone())),
        };
        match (commands, &result) {
            _ if up_to_date => recorder.up_to_date(status, message),
            (Some(commands), _) => {
                recorder.end_with(status, message, commands.iter().map(Into::into).collect());
            }
            (None, Err(e)) => recorder.failed(e, call),
            (None, Ok(_)) => recorder.end(status, message, call),
        }
    }
    result
}

/// A build, or a debug build's build of its generated files, whose
/// `recorder` is already set.
pub async fn run_recorded(
    state: &EngineState,
    input: BuildInput,
    recorder: &BuildRecorder,
    call: &Call,
) -> Result<BuildOutput, ToolError> {
    if input.debug_file.is_some() {
        return debug_run(state, input, recorder, call).await;
    }
    let lint_request = input.lint.then(|| super::lint::LintInput {
        board: input.board.clone(),
        board_variant: input.board_variant.clone(),
        custom_boards_folder: input.custom_boards_folder.clone(),
        display_paths: None,
        top_module: Some(input.top_module.clone()),
        source_folder: input.source_folder.clone(),
        source_files: input.source_files.clone(),
        testbench_files: Vec::new(),
        defines: input.defines.clone(),
        synthesize: true,
        verbose: input.verbose,
    });
    let targets = input.clocks.clone();
    let check_clocks = input.check_clocks;
    let warnings_as_errors = input.warnings_as_errors;
    let request = check(input)?;
    let build_folder = request.build_folder.clone();
    let recorder = recorder.get_or_init(|| {
        let inputs = OperationInputs {
            top_module: Some(request.top_module.clone()),
            constraint_file: Some(request.constraint_file.clone()),
            defines: request.defines.clone(),
            ..OperationInputs::new(
                &request.board,
                &request.source_folder,
                &request.source_files,
            )
        };
        Recorder::build(&build_folder, inputs)
    });
    let board_clocks = board_clock_pins(&request);
    let checked = super::checked_files(
        &request.source_folder,
        &request.source_files,
        &[&request.constraint_file],
    );
    let arch = request.board.fpga.toolchain();
    let board_variant = request.board.variant.selector.clone();
    // Lint first, then the build, each with its own progress phases on one
    // increasing scale.
    let (linted, build_call) = match lint_request {
        None => (Vec::new(), None),
        Some(lint_input) => {
            let stage = Arc::new(Stage::new(call.progress.clone(), 0.0));
            let lint_call = call.with_progress(stage.clone());
            let linted = match super::lint::check(lint_input) {
                Ok(req) => match crate::sim::lint::lint(state, req, &lint_call).await {
                    Ok(r) => r.diagnostics,
                    Err(e) if e.category == crate::errors::Category::Cancelled => return Err(e),
                    Err(e) => vec![lint_failed(&e)],
                },
                Err(e) => vec![lint_failed(&e)],
            };
            let after = Arc::new(Stage::new(call.progress.clone(), stage.end()));
            (linted, Some(call.with_progress(after)))
        }
    };
    let call = build_call.as_ref().unwrap_or(call);
    let r = match super::with_checked(
        build::build(state, request, &|| recorder.begin(), call).await,
        &checked,
    ) {
        Ok(r) => r,
        Err(mut e) => {
            if e.category != crate::errors::Category::Cancelled {
                e.diagnostics = merge_diagnostics(linted, std::mem::take(&mut e.diagnostics));
            }
            return Err(e);
        }
    };
    let resources = summary::summarize(arch, &r.resources_usage);
    let (clocks, unused) = summary::summarize_clocks(
        &r.clocks,
        &targets,
        &|port| board_clocks.get(port).copied(),
        check_clocks,
    );
    let failed = check_clocks
        && (!unused.is_empty()
            || clocks
                .iter()
                .any(|c| c.result != Some(build::clocks::ClockResult::Ok)));
    let diagnostics = merge_diagnostics(linted, r.warnings.clone());
    let warnings = if warnings_as_errors {
        let is_warning = |d: &&Diagnostic| d.severity == crate::errors::Severity::Warning;
        diagnostics.iter().filter(is_warning).count()
    } else {
        0
    };
    build::set_checks_failed(&build_folder, failed || warnings > 0)?;
    let clock_check = match (check_clocks, failed) {
        (false, _) => ClockCheck::Off,
        (true, false) => ClockCheck::Passed,
        (true, true) => ClockCheck::Failed,
    };
    let out = BuildOutput {
        resources: summary::resources(arch, &r.resources_usage),
        report: summary::report(&resources, &clocks, clock_check, &unused),
        report_lines: summary::report_lines(&resources, &clocks, clock_check, &unused),
        report_summary: summary::report_summary(&resources),
        resources_summary: resources,
        clocks_summary: clocks,
        clock_check,
        unused_clocks: unused,
        commands: call.commands.take(),
        bitstream: r.bitstream,
        board_variant,
        up_to_date: r.up_to_date,
        diagnostics,
        checked_files: checked,
        warnings: r.warnings,
        debug: None,
    };
    if failed || warnings > 0 {
        Err(checks_failed(out, warnings))
    } else {
        Ok(out)
    }
}

/// The top-level ports on the board's clock pins, with each clock's MHz.
fn board_clock_pins(request: &BuildRequest) -> BTreeMap<String, f64> {
    let file = request.source_folder.join(&request.constraint_file);
    // A file that can't be read is the build's error, not this one's.
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let board = &request.board;
    let clocks: BTreeMap<&str, f64> = board
        .resources
        .values()
        .filter_map(|r| match r {
            crate::resources::Resource::Clock(c) => Some((c.pin.as_str(), c.mhz)),
            _ => None,
        })
        .collect();
    crate::debug::build::constraint_pins(board.fpga.toolchain(), &text)
        .into_iter()
        .filter_map(|(port, pin)| Some((port, *clocks.get(pin.as_str())?)))
        .collect()
}

/// The error of a build that failed only what the request asks to check, its
/// clocks or its warnings (how many count as errors): the report says what's
/// wrong with each clock, and data.build is the whole result, for a host to
/// show as it does a build's.
fn checks_failed(mut out: BuildOutput, warnings: usize) -> ToolError {
    let n = out.unused_clocks.len()
        + out
            .clocks_summary
            .iter()
            .filter(|c| c.result != Some(build::clocks::ClockResult::Ok))
            .count();
    let clocks_failed = out.clock_check == ClockCheck::Failed;
    let mut problems = Vec::new();
    if clocks_failed {
        let clocks = if n == 1 { "clock" } else { "clocks" };
        problems.push(format!("{n} {clocks} didn't pass the clock check."));
    }
    match warnings {
        0 => {}
        1 => problems.push("1 warning is treated as an error.".into()),
        _ => problems.push(format!("{warnings} warnings are treated as errors.")),
    }
    let mut e = ToolError::new(Category::Design, problems.join(" "));
    e.details = out.report.clone();
    e.diagnostics = out.diagnostics.clone();
    e.action = Some(if clocks_failed {
        Action::new(
            ActionCode::FixClocks,
            "Make the design faster, or change the clocks' target speeds and margins.",
        )
    } else {
        Action::new(
            ActionCode::FixWarnings,
            "Fix the warnings, or build without treating warnings as errors.",
        )
    });
    let mut data = serde_json::Map::new();
    data.insert("checked_files".into(), serde_json::json!(out.checked_files));
    data.insert("hint".into(), serde_json::json!(build::LOGS_HINT));
    // The error has its own list of commands.
    let commands = std::mem::take(&mut out.commands);
    data.insert("commands".into(), serde_json::json!(commands));
    data.insert("build".into(), serde_json::json!(out));
    e.data = Some(data);
    e
}

/// A debug build (debug_file): lint the design's own sources first when
/// asked, then crate::debug::build, whose own build of the generated
/// sources runs without lint.
async fn debug_run(
    state: &EngineState,
    mut input: BuildInput,
    recorder: &BuildRecorder,
    call: &Call,
) -> Result<BuildOutput, ToolError> {
    let debug_file = input.debug_file.take().unwrap_or_default();
    let check_clocks = input.check_clocks;
    check_clock_targets(&input.clocks)?;
    let mut linted = Vec::new();
    let mut after = None;
    if input.lint {
        input.lint = false;
        let stage = Arc::new(Stage::new(call.progress.clone(), 0.0));
        let lint_call = call.with_progress(stage.clone());
        let lint_input = super::lint::LintInput {
            board: input.board.clone(),
            board_variant: input.board_variant.clone(),
            custom_boards_folder: input.custom_boards_folder.clone(),
            display_paths: None,
            top_module: Some(input.top_module.clone()),
            source_folder: input.source_folder.clone(),
            source_files: input.source_files.clone(),
            testbench_files: Vec::new(),
            defines: input.defines.clone(),
            synthesize: true,
            verbose: input.verbose,
        };
        linted = match super::lint::check(lint_input) {
            Ok(req) => match crate::sim::lint::lint(state, req, &lint_call).await {
                Ok(r) => r.diagnostics,
                Err(e) if e.category == crate::errors::Category::Cancelled => return Err(e),
                Err(e) => vec![lint_failed(&e)],
            },
            Err(e) => vec![lint_failed(&e)],
        };
        after = Some(call.with_progress(Arc::new(Stage::new(call.progress.clone(), stage.end()))));
    }
    let call = after.as_ref().unwrap_or(call);
    match crate::debug::build::run(state, input, debug_file, recorder, call).await {
        Ok(mut r) => {
            r.diagnostics = merge_diagnostics(linted, std::mem::take(&mut r.diagnostics));
            if check_clocks {
                r.clock_check = ClockCheck::Skipped;
                r.report
                    .push_str("\nThe clock speeds aren't checked in a debug build.");
                r.report_lines = summary::plain_lines(&r.report);
            }
            // The debugger's top module has other clocks.
            r.unused_clocks.clear();
            Ok(r)
        }
        Err(mut e) => {
            if e.category != crate::errors::Category::Cancelled {
                e.diagnostics = merge_diagnostics(linted, std::mem::take(&mut e.diagnostics));
            }
            Err(e)
        }
    }
}

/// Lint's problems, then the build's, without the build problems lint
/// already reported: one with lint's severity at the same file and line
/// (or, without a file, the same text), as Verilator and yosys often flag
/// the same mistake. Each list keeps all of its own.
pub fn merge_diagnostics(lint: Vec<Diagnostic>, build: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let repeated = |d: &Diagnostic| {
        lint.iter().any(|l| {
            l.severity == d.severity
                && l.file == d.file
                && l.line == d.line
                && (d.file.is_some() || l.text == d.text)
        })
    };
    let build: Vec<Diagnostic> = build.into_iter().filter(|d| !repeated(d)).collect();
    lint.into_iter().chain(build).collect()
}

/// A warning for a lint run that failed, such as a tool failure: the build
/// still runs.
fn lint_failed(e: &ToolError) -> Diagnostic {
    Diagnostic {
        file: None,
        line: None,
        column: None,
        severity: crate::errors::Severity::Warning,
        text: format!("Lint couldn't check the design: {}", e.message),
        tool: Some("verilator".into()),
        time_ns: None,
    }
}

/// One stage of a call that runs several operations, each with its own
/// phases (lint, then build): its progress goes after the stages before it,
/// on one increasing scale, as MCP requires.
struct Stage {
    inner: Arc<dyn ProgressSink>,
    base: f64,
    total: std::sync::Mutex<f64>,
}

impl Stage {
    fn new(inner: Arc<dyn ProgressSink>, base: f64) -> Self {
        Stage {
            inner,
            base,
            total: std::sync::Mutex::new(0.0),
        }
    }

    /// Where the next stage starts: after this one's whole scale.
    fn end(&self) -> f64 {
        self.base + *self.total.lock().unwrap()
    }
}

impl ProgressSink for Stage {
    fn report(&self, progress: f64, total: f64, message: Option<String>) {
        *self.total.lock().unwrap() = total;
        self.inner
            .report(self.base + progress, self.base + total, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(id: &str) -> board::ResolvedBoard {
        board::resolve(id, &Default::default(), &Default::default()).unwrap()
    }

    #[test]
    fn lint_and_build_problems_merge_without_repeats() {
        use crate::errors::Severity;
        let d =
            |tool: &str, file: Option<&str>, line: Option<u32>, severity, text: &str| Diagnostic {
                file: file.map(Into::into),
                line,
                column: None,
                severity,
                text: text.into(),
                tool: Some(tool.into()),
                time_ns: None,
            };
        let lint = vec![
            d(
                "verilator",
                Some("main.v"),
                Some(3),
                Severity::Error,
                "syntax error, unexpected assign",
            ),
            d(
                "verilator",
                Some("main.v"),
                Some(3),
                Severity::Warning,
                "another on the line",
            ),
            d(
                "verilator",
                None,
                None,
                Severity::Warning,
                "Lint couldn't check the design: x",
            ),
        ];
        let build = vec![
            // The same line and severity: lint said it already.
            d(
                "yosys",
                Some("main.v"),
                Some(3),
                Severity::Error,
                "syntax error, unexpected TOK_ASSIGN",
            ),
            // Another severity, another line or another text: kept.
            d("yosys", Some("main.v"), Some(3), Severity::Info, "note"),
            d("yosys", Some("main.v"), Some(4), Severity::Error, "x"),
            d(
                "nextpnr",
                None,
                None,
                Severity::Warning,
                "no clock constraint",
            ),
        ];
        let merged = merge_diagnostics(lint.clone(), build.clone());
        let texts: Vec<&str> = merged.iter().map(|d| d.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "syntax error, unexpected assign",
                "another on the line",
                "Lint couldn't check the design: x",
                "note",
                "x",
                "no clock constraint",
            ]
        );
        // Without lint, the build's own, all of them.
        assert_eq!(merge_diagnostics(Vec::new(), build.clone()), build);
    }

    #[test]
    fn constraint_file_must_match_the_family() {
        let ice40 = board("alhambra-ii");
        assert!(check_constraint_extension(&ice40, "pinout.pcf").is_ok());
        assert!(check_constraint_extension(&ice40, "pins/Pinout.PCF").is_ok());
        for bad in ["pinout.lpf", "pinout", "pinout.pcf.txt", "pcf"] {
            let err = check_constraint_extension(&ice40, bad).unwrap_err();
            assert_eq!(err.category, crate::errors::Category::Request, "{bad}");
        }
        let err = check_constraint_extension(&ice40, "pins/pinout.lpf").unwrap_err();
        assert_eq!(
            err.message,
            "The pin file pins/pinout.lpf is the wrong kind for the Alhambra II: iCE40 FPGAs use .pcf pin files."
        );
        // No suggested fix: the formats differ, so a rename isn't enough.
        assert!(err.action.is_none());
        assert!(err.data.is_none());
        assert!(check_constraint_extension(&board("icesugar-pro"), "main.lpf").is_ok());
        assert!(check_constraint_extension(&board("sipeed-tang-nano-9k"), "main.cst").is_ok());
        assert!(check_constraint_extension(&board("arty-a7-35t"), "main.xdc").is_ok());
        assert!(check_constraint_extension(&board("arty-a7-35t"), "main.pcf").is_err());
    }
}
