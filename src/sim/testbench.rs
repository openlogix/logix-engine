//! Compiling and running testbenches with Icarus Verilog, for test and
//! simulate: iverilog compiles the design, the FPGA's primitive models and
//! one testbench into the build folder, then vvp runs it and writes its
//! waveform there, with the standard commands.
//!
//! Build folder files, for a testbench `rtl/uart_tb.v`: `rtl/uart_tb.out`
//! (the compiled simulation) and `rtl/uart_tb.vcd` (the waveform), the
//! testbench's path without its extension.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SimLibrary, Sources, dedup, parse};
use crate::artifacts::{OperationInputs, OperationStatus, OperationTool, Recorder};
use crate::build::{MARKER, run_logged, run_watched, tool_failed};
use crate::errors::{Category, Diagnostic, Severity, ToolError};
use crate::text::to_multiline_text;
use crate::tools::Call;

/// How a testbench run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// The testbench ended itself, with $finish or $fatal.
    Finished,
    /// The engine stopped it at its first failure.
    FirstFailure,
    /// The engine stopped it when simulated time reached max_sim_time_ns.
    SimTimeLimit,
    /// The engine stopped it when it ran longer than timeout_seconds.
    Timeout,
    /// It ran out of things to simulate without calling $finish, which
    /// usually means it stopped early by mistake. Counts as a failure.
    NoFinish,
}

impl Ending {
    /// How the run ended, for people, when it didn't end itself or stop at
    /// a failure: why the testbench was stopped, or that it never called
    /// $finish, naming the testbench (`file`, as the request names it).
    pub fn text(self, file: &str) -> Option<String> {
        match self {
            Ending::Timeout => Some(format!(
                "{file} was stopped because it ran too long. Does it end with $finish?"
            )),
            Ending::SimTimeLimit => Some(format!(
                "{file} was stopped at its simulation time limit. Does it end with $finish?"
            )),
            Ending::NoFinish => Some(format!(
                "{file} ended without calling $finish, which usually means it stopped early by mistake."
            )),
            Ending::Finished | Ending::FirstFailure => None,
        }
    }
}

/// How to run a testbench.
#[derive(Debug, Clone, Copy)]
pub struct RunOptions {
    /// Define LOGIX_SIM as 1 (simulate) rather than 0 (test).
    pub interactive: bool,
    /// Stop at the first failure.
    pub stop_at_first_failure: bool,
    /// Stop when simulated time reaches this many nanoseconds.
    pub max_sim_time_ns: Option<u64>,
    /// Stop when the run takes longer than this.
    pub timeout: Option<std::time::Duration>,
}

/// One testbench's run.
#[derive(Debug, Clone, PartialEq)]
pub struct TestbenchRun {
    /// The testbench, relative to the source folder.
    pub file: String,
    /// True when the testbench ended itself without a failure.
    pub passed: bool,
    /// How the run ended.
    pub ending: Ending,
    /// Compile warnings and the testbench's $fatal, $error and $warning
    /// messages, and the failure lines of common testbench assertion macros.
    pub diagnostics: Vec<Diagnostic>,
    /// What the testbench printed, shortened to its first and last
    /// MAX_OUTPUT_LINES / 2 lines when longer.
    pub output: String,
    /// The waveform, relative to the build folder, when the testbench wrote
    /// one.
    pub waveform_file: Option<String>,
    /// How many failures the testbench reported. Diagnostics list the first
    /// MAX_FAILURES_LISTED.
    pub failure_count: u64,
}

impl TestbenchRun {
    /// How the run ended, for its record.
    pub fn summary(&self) -> (OperationStatus, Option<String>) {
        if self.passed {
            return (OperationStatus::Succeeded, None);
        }
        let failures = match self.failure_count {
            0 => None,
            1 => Some(format!("{} reported 1 failure.", self.file)),
            n => Some(format!("{} reported {n} failures.", self.file)),
        };
        let texts: Vec<String> = failures
            .into_iter()
            .chain(self.ending.text(&self.file))
            .collect();
        let message = if texts.is_empty() {
            format!("{} failed.", self.file)
        } else {
            texts.join(" ")
        };
        (OperationStatus::Failed, Some(message))
    }

    pub fn record(&self, recorder: &Recorder, call: &Call) {
        let (status, message) = self.summary();
        recorder.end(status, message, call);
    }
}

/// The record of a testbench's run, which begins now.
pub fn recorder(
    tool: OperationTool,
    sources: &Sources,
    build_folder: &Path,
    testbench: &str,
    call: &Call,
) -> Recorder {
    let inputs = OperationInputs {
        testbench_file: Some(testbench.to_string()),
        defines: sources.defines.clone(),
        ..OperationInputs::new(
            &sources.board,
            &sources.source_folder,
            &sources.source_files,
        )
    };
    let recorder = Recorder::testbench(build_folder, tool, inputs, call);
    recorder.begin();
    recorder
}

/// The most lines of a testbench's output a result includes: the first and
/// last half of them, when there are more. The whole output is in the build
/// folder (OUTPUT_EXTENSION). More than an AI agent's client accepts would
/// lose the whole result (found with clean agents, 2026-12-27).
pub const MAX_OUTPUT_LINES: usize = 400;

/// The file of a testbench's whole output, next to its other files.
pub const OUTPUT_EXTENSION: &str = "output.txt";

/// What the time limit module prints when it stops the run.
const LIMIT_REACHED: &str = "LOGIX ENGINE: simulation time limit reached";

/// The default time unit, compiled right after the FPGA's models: design
/// files without a `timescale of their own get 1 ns / 1 ps, on every
/// family, instead of whatever came before them (iverilog's 1 s, or a
/// model's 1 ps, as iCE40's cells_sim.v has).
pub const DEFAULT_TIMESCALE: &str = "// Generated by Logix Engine: the time unit of files without a `timescale.\n`timescale 1ns / 1ps\n";

/// A module the engine compiles with the testbench to stop it at a
/// simulated time. Icarus runs every module nothing instantiates as a top
/// level, so the user's files stay untouched. Its 1 ns time unit and
/// precision make the waveform's unit at most 1 ns.
pub fn time_limit_module(limit_ns: u64) -> String {
    format!(
        "// Generated by Logix Engine: stops the simulation at max_sim_time_ns.\n\
         module logix_engine_sim_time_limit;\n\
         \x20 timeunit 1ns; timeprecision 1ns;\n\
         \x20 initial begin\n\
         \x20   #{limit_ns};\n\
         \x20   $display(\"{LIMIT_REACHED}\");\n\
         \x20   $finish;\n\
         \x20 end\n\
         endmodule\n"
    )
}

/// Shortens long output to its first and last lines, with a line saying how
/// many were left out.
pub fn shorten_output(lines: &[&str], max: usize) -> String {
    if lines.len() <= max {
        return lines.join("\n");
    }
    let half = max / 2;
    let left_out = lines.len() - 2 * half;
    let mut out: Vec<String> = lines[..half].iter().map(|l| l.to_string()).collect();
    out.push(format!("[... {left_out} lines left out ...]"));
    out.extend(lines[lines.len() - half..].iter().map(|l| l.to_string()));
    out.join("\n")
}

fn finish_line() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r": \$finish called at ").unwrap())
}

/// The testbench's path in the build folder without an extension, such as
/// rtl/uart_tb for rtl/uart_tb.v.
pub fn build_stem(testbench: &str) -> String {
    match testbench.rsplit_once('.') {
        Some((stem, ext)) if !ext.contains('/') => stem.to_string(),
        _ => testbench.to_string(),
    }
}

fn dumpfile_call() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$dumpfile\s*\(").unwrap())
}

/// The rule: a testbench must not call $dumpfile, since the engine
/// decides where the waveform goes. A design error naming the line.
pub fn check_no_dumpfile(source_folder: &Path, testbench: &str) -> Result<(), ToolError> {
    let text = fs::read_to_string(source_folder.join(testbench))
        .map_err(|e| ToolError::request(format!("Can't read {testbench}: {e}")))?;
    let Some(line) = text.lines().position(|l| dumpfile_call().is_match(l)) else {
        return Ok(());
    };
    let message = format!(
        "{testbench} calls $dumpfile. Remove it: the engine sets where the waveform is written."
    );
    let mut err = ToolError::new(Category::Design, message.clone());
    err.diagnostics.push(Diagnostic {
        file: Some(testbench.to_string()),
        line: Some(line as u32 + 1),
        column: None,
        severity: Severity::Error,
        text: "Don't call $dumpfile in a testbench: the engine sets where the waveform is written."
            .into(),
        tool: None,
        time_ns: None,
    });
    Err(err)
}

/// iverilog's arguments, in this order: the output file, the request's
/// macros, LOGIX_SIM (1 when simulating for a viewer, 0 when testing), the
/// FPGA's models, the default time unit (`timescale_file`, holding
/// DEFAULT_TIMESCALE), then the design files and the testbench.
pub fn iverilog_args(
    sources: &Sources,
    lib: &SimLibrary,
    includes: &[OsString],
    testbench: &str,
    out_file: &Path,
    timescale_file: &Path,
    interactive: bool,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-g2012".into()];
    if sources.verbose {
        args.push("-v".into());
    }
    args.push("-o".into());
    args.push(out_file.into());
    args.extend(sources.define_args());
    args.push(format!("-DLOGIX_SIM={}", u8::from(interactive)).into());
    args.extend(lib.defines.iter().map(OsString::from));
    args.extend(includes.iter().cloned());
    let mut lib_dir = OsString::from("-I");
    lib_dir.push(&lib.include_dir);
    args.push(lib_dir);
    args.extend(lib.files.iter().map(OsString::from));
    args.push(timescale_file.into());
    args.extend(sources.source_files.iter().map(OsString::from));
    args.push(testbench.into());
    args
}

/// Turns failed compile output into a design error, or a tool failure when
/// iverilog said nothing readable.
fn compile_error(run: &crate::runner::ToolRun, errors: Vec<Diagnostic>) -> ToolError {
    if errors.is_empty() {
        return tool_failed("iverilog", "compiling", run);
    }
    let first = &errors[0];
    let place = match (&first.file, first.line) {
        (Some(f), Some(l)) => format!("{f}:{l}: "),
        _ => String::new(),
    };
    let mut err = ToolError::new(
        Category::Design,
        format!("The design has errors. {place}{}", first.text),
    );
    err.details = to_multiline_text(&run.output);
    err.diagnostics = errors;
    err
}

/// Writes the build folder marker and creates the folder for the
/// testbench's files.
pub fn prepare_build_folder(build_folder: &Path, stem: &str) -> Result<PathBuf, ToolError> {
    let io = |e: std::io::Error| ToolError::setup(format!("Can't write in the build folder: {e}"));
    fs::create_dir_all(build_folder).map_err(io)?;
    fs::write(build_folder.join(MARKER), crate::build::MARKER_TEXT).map_err(io)?;
    let base = build_folder.join(stem);
    if let Some(parent) = base.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    Ok(base)
}

/// Compiles and runs one testbench. Compile errors are a design error; a
/// testbench that fails is a result. With `stop_at_first_failure`, the
/// engine stops the run at the testbench's first failure (after its "Time:"
/// line), so a batch run fails fast without the testbench knowing the mode.
/// The limits in `options` stop runs that don't end. `operation` names the
/// operation in the cancel message. The tools run in the source folder, so a testbench reads
/// data files, such as with $readmemh, relative to it.
#[allow(clippy::too_many_arguments)]
pub async fn compile_and_run(
    operation: &str,
    sources: &Sources,
    lib: &SimLibrary,
    includes: &[OsString],
    bin: &Path,
    build_folder: &Path,
    testbench: &str,
    options: RunOptions,
    phases: &crate::progress::Phases,
    call: &Call,
) -> Result<TestbenchRun, ToolError> {
    let src = &sources.source_folder;
    let src_text = src.to_string_lossy().to_string();
    let stem = build_stem(testbench);
    let base = prepare_build_folder(build_folder, &stem)?;
    let out_file = base.with_extension("out");
    let vcd = base.with_extension("vcd");
    let limit_file = base.with_extension("limit.v");
    let timescale_file = base.with_extension("timescale.v");
    fs::write(&timescale_file, DEFAULT_TIMESCALE)
        .map_err(|e| ToolError::setup(format!("Can't write in the build folder: {e}")))?;
    let output_file = base.with_extension(OUTPUT_EXTENSION);
    for f in [&out_file, &vcd, &limit_file, &output_file] {
        if f.is_file() {
            fs::remove_file(f)
                .map_err(|e| ToolError::setup(format!("Can't delete {}: {e}", f.display())))?;
        }
    }

    phases.start(format!("Compiling {testbench}"));
    let mut args = iverilog_args(
        sources,
        lib,
        includes,
        testbench,
        &out_file,
        &timescale_file,
        options.interactive,
    );
    if let Some(limit) = options.max_sim_time_ns {
        fs::write(&limit_file, time_limit_module(limit))
            .map_err(|e| ToolError::setup(format!("Can't write in the build folder: {e}")))?;
        args.push(limit_file.clone().into());
    }
    let run = run_logged(operation, "iverilog", bin, &args, src, call).await?;
    let mut compiled = parse::parse_iverilog(&run.output, &src_text);
    // The limit module's explicit time unit makes iverilog warn about
    // testbenches without one. The engine caused it, so it isn't reported.
    if options.max_sim_time_ns.is_some() {
        compiled.retain(|d| {
            !d.text
                .starts_with("Found both default and explicit timescale")
        });
    }
    dedup(&mut compiled);
    if !run.status.success() {
        let errors = compiled
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        return Err(compile_error(&run, errors));
    }
    let mut diagnostics: Vec<Diagnostic> = compiled
        .into_iter()
        .filter(|d| d.severity != Severity::Error)
        .collect();

    phases.start(format!("Running {testbench}"));
    let mut dumpfile = OsString::from("-dumpfile=");
    dumpfile.push(&vcd);
    // -i makes vvp send each line at once rather than when it exits, so a
    // failure is seen while the testbench still runs.
    let args: Vec<OsString> = vec!["-i".into(), out_file.clone().into(), dumpfile];
    let stop = call.cancel.child_token();
    // Why the engine stopped the run, when it did.
    let reason: std::sync::Arc<Mutex<Option<Ending>>> = Default::default();
    // The lines so far, and whether a failure was seen whose "Time:" line is
    // still to come.
    let seen: Mutex<(Vec<String>, bool)> = Mutex::new((Vec::new(), false));
    let stop_for = |why: Ending| {
        reason.lock().unwrap().get_or_insert(why);
        stop.cancel();
    };
    let watch = |line: &str| {
        let mut seen = seen.lock().unwrap();
        // Lines that arrive while the run is being stopped aren't part of
        // the result, which ends at the stop.
        if stop.is_cancelled() {
            return;
        }
        seen.0.push(line.to_string());
        if !options.stop_at_first_failure {
            return;
        }
        if seen.1 {
            stop_for(Ending::FirstFailure);
            return;
        }
        match parse::classify_vvp_line(line) {
            parse::VvpLine::TaggedFailure => seen.1 = true,
            parse::VvpLine::MacroFailure => stop_for(Ending::FirstFailure),
            parse::VvpLine::Other => {}
        }
    };
    let timer = options.timeout.map(|timeout| {
        let (stop, reason) = (stop.clone(), reason.clone());
        tokio::spawn(async move {
            tokio::time::sleep(timeout).await;
            reason.lock().unwrap().get_or_insert(Ending::Timeout);
            stop.cancel();
        })
    });
    let run = run_watched(operation, "vvp", bin, &args, src, call, &stop, &watch).await;
    if let Some(timer) = timer {
        timer.abort();
    }
    let run = run?;
    let (lines, _) = seen.into_inner().unwrap();
    let (output, exited_ok, ending) = match &run {
        Some(run) => {
            let ending = if run.output.lines().any(|l| l == LIMIT_REACHED) {
                Ending::SimTimeLimit
            } else if !run.status.success() || run.output.lines().any(|l| finish_line().is_match(l))
            {
                Ending::Finished
            } else {
                Ending::NoFinish
            };
            (run.output.clone(), run.status.success(), ending)
        }
        None => {
            let ending = reason.lock().unwrap().unwrap_or(Ending::FirstFailure);
            log::info!("Stopped {testbench}: {ending:?}");
            (lines.join("\n"), false, ending)
        }
    };
    let messages = parse::parse_vvp(&output, &src_text);
    let failed = messages
        .iter()
        .any(|m| m.diagnostic.severity == Severity::Error);
    let waveform = vcd.is_file();
    // From the waveform, else from the compiled testbench: a run stopped
    // at once (Stop on Windows) may leave the waveform's header unwritten.
    let ns_per_tick = if waveform {
        fs::File::open(&vcd)
            .ok()
            .and_then(|f| parse::vcd_timescale_ns(std::io::BufReader::new(f)))
    } else {
        None
    }
    .or_else(|| {
        fs::File::open(&out_file)
            .ok()
            .and_then(|f| parse::vvp_precision_ns(std::io::BufReader::new(f)))
    });
    let failure_count = messages
        .iter()
        .filter(|m| m.diagnostic.severity == Severity::Error)
        .count();
    let mut failures_listed = 0;
    let messages: Vec<_> = messages
        .into_iter()
        .filter(|m| {
            if m.diagnostic.severity != Severity::Error {
                return true;
            }
            failures_listed += 1;
            failures_listed <= super::MAX_FAILURES_LISTED
        })
        .collect();
    diagnostics.extend(messages.into_iter().map(|m| {
        let mut d = m.diagnostic;
        if let (Some(ticks), Some(ns)) = (m.ticks, ns_per_tick) {
            d.time_ns = Some(ticks as f64 * ns);
        }
        d
    }));
    dedup(&mut diagnostics);
    let output_lines: Vec<&str> = output
        .lines()
        .filter(|l| !l.starts_with("VCD info: dumpfile"))
        .collect();
    if let Err(e) = fs::write(&output_file, output_lines.join("\n") + "\n") {
        log::warn!("Can't write {}: {e}", output_file.display());
    }
    let output = shorten_output(&output_lines, MAX_OUTPUT_LINES);
    Ok(TestbenchRun {
        file: testbench.to_string(),
        passed: exited_ok && !failed && ending == Ending::Finished,
        ending,
        diagnostics,
        output: to_multiline_text(&output),
        waveform_file: waveform.then(|| format!("{stem}.vcd")),
        failure_count: failure_count as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_is_shortened_in_the_middle() {
        let lines: Vec<String> = (1..=10).map(|i| format!("line {i}")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(shorten_output(&lines, 10), lines.join("\n"));
        assert_eq!(
            shorten_output(&lines, 4),
            "line 1\nline 2\n[... 6 lines left out ...]\nline 9\nline 10"
        );
    }

    #[test]
    fn the_time_limit_module() {
        let m = time_limit_module(250);
        assert!(m.contains("module logix_engine_sim_time_limit;"));
        assert!(m.contains("    #250;\n"), "{m}");
        assert!(m.contains(LIMIT_REACHED));
    }

    #[test]
    fn build_stems() {
        assert_eq!(build_stem("main_tb.v"), "main_tb");
        assert_eq!(build_stem("rtl/uart_tb.sv"), "rtl/uart_tb");
        assert_eq!(build_stem("v1.2/x_tb.v"), "v1.2/x_tb");
    }

    #[test]
    fn dumpfile_is_a_design_error_at_its_line() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("a_tb.v"),
            "module a_tb;\ninitial begin\n  $dumpfile (\"x.vcd\");\nend\nendmodule\n",
        )
        .unwrap();
        fs::write(
            tmp.path().join("b_tb.v"),
            "module b_tb; initial $dumpvars; endmodule\n",
        )
        .unwrap();
        let err = check_no_dumpfile(tmp.path(), "a_tb.v").unwrap_err();
        assert_eq!(err.category, Category::Design);
        assert_eq!(err.diagnostics[0].line, Some(3));
        assert!(check_no_dumpfile(tmp.path(), "b_tb.v").is_ok());
    }
}
