//! What builds, simulations, tests and diagrams leave in a build folder
//! (docs/tool-api.md, "get_artifacts tool").
//!
//! Each operation writes a record of itself in RECORDS, when it starts and
//! when it ends: what it worked on, how it ended and the programs it ran. A
//! new run replaces the record of the last one, as its files do. The files
//! themselves have fixed names, so they're listed here, each with what it
//! holds; the engine never reads them for the caller.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::board::ResolvedBoard;
use crate::catalog::{Family, Selector, Toolchain};
use crate::debug::{build as debug_build, protocol};
use crate::errors::{Category, ToolError};
use crate::tools::Call;

/// The folder of the records, in the build folder.
const RECORDS: &str = ".logix-artifacts";

/// The tool that made the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OperationTool {
    Build,
    Simulate,
    Test,
    Diagram,
}

/// How an operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OperationStatus {
    /// It did its job, and a testbench passed.
    Succeeded,
    /// It failed, a testbench didn't pass, or a build didn't pass its checks
    /// (check_clocks, warnings_as_errors): message says why. The files are
    /// those of the steps that ran, and the last one may be incomplete.
    Failed,
    /// The host cancelled it, so files may be missing or incomplete.
    Cancelled,
    /// It's still running, or the engine stopped in the middle of it, so
    /// files may be missing or incomplete.
    Unfinished,
}

/// What an operation worked on, as its request gave it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OperationInputs {
    /// The board's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_variant: Option<Selector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fpga_family: Option<Family>,
    /// The FPGA's part number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fpga_part_number: Option<String>,
    /// The design's top module, or the module a diagram starts at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_module: Option<String>,
    /// The source folder, as an absolute path.
    pub source_folder: String,
    /// The design files, relative to the source folder, without the files
    /// they include.
    pub source_files: Vec<String>,
    /// The testbench of simulate and test, relative to the source folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub testbench_file: Option<String>,
    /// A build's constraint file, relative to the source folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_file: Option<String>,
    /// The debug file of a build with the debugger, relative to the source
    /// folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_file: Option<String>,
    /// The request's macro definitions.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub defines: BTreeMap<String, String>,
    /// The values a diagram gave its top module's parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, String>,
}

impl OperationInputs {
    pub fn new(board: &ResolvedBoard, source_folder: &Path, source_files: &[String]) -> Self {
        OperationInputs {
            board: board.board_id.clone(),
            board_variant: Some(board.variant.selector.clone()),
            fpga_family: Some(board.fpga.family),
            fpga_part_number: Some(board.fpga.part_number.clone()),
            source_folder: source_folder.display().to_string(),
            source_files: source_files.to_vec(),
            ..Default::default()
        }
    }
}

/// A program an operation ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OperationCommand {
    /// The program's name, such as yosys.
    pub tool: String,
    /// The package it came from, with its version, such as
    /// "logix-core 2026.12.27 (oss-cad-suite)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The shell command line that runs it again the same way.
    pub shell: String,
}

impl From<&crate::commands::CommandRecord> for OperationCommand {
    fn from(c: &crate::commands::CommandRecord) -> Self {
        OperationCommand {
            tool: c.tool.clone(),
            package: c.package.clone(),
            shell: c.shell.clone(),
        }
    }
}

/// An operation's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub tool: OperationTool,
    pub status: OperationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// In milliseconds since 1970. None for a build whose files are from
    /// before the engine kept records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<u64>,
    /// The version of Logix Engine that ran it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_version: Option<String>,
    pub inputs: OperationInputs,
    #[serde(default)]
    pub commands: Vec<OperationCommand>,
}

fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map(|d| d.as_millis() as u64).unwrap_or_default()
}

/// Keeps the record of one operation. A record that can't be written only
/// costs get_artifacts that operation, so it isn't an error.
pub struct Recorder {
    folder: PathBuf,
    file: PathBuf,
    /// How many commands the call had run before this operation.
    commands_before: usize,
    /// The record of the last run, whose files an up-to-date build keeps.
    last: Option<Record>,
    record: Mutex<Record>,
    began: std::sync::atomic::AtomicBool,
}

impl Recorder {
    /// The recorder of an operation in `folder`, a build folder's real path.
    /// `name` tells operations of one kind apart: a testbench's path without
    /// its extension, or a diagram's module.
    fn new(folder: &Path, name: &str, tool: OperationTool, inputs: OperationInputs) -> Self {
        let file = folder.join(RECORDS).join(format!("{name}.json"));
        Recorder {
            folder: folder.to_path_buf(),
            commands_before: 0,
            last: read(&file),
            file,
            record: Mutex::new(Record {
                tool,
                status: OperationStatus::Unfinished,
                message: None,
                started_ms: None,
                finished_ms: None,
                engine_version: Some(crate::state::ENGINE_VERSION.into()),
                inputs,
                commands: Vec::new(),
            }),
            began: false.into(),
        }
    }

    pub fn build(folder: &Path, inputs: OperationInputs) -> Self {
        Self::new(folder, "build", OperationTool::Build, inputs)
    }

    /// simulate and test make the same files for a testbench, so they share
    /// its record.
    pub fn testbench(
        folder: &Path,
        tool: OperationTool,
        inputs: OperationInputs,
        call: &Call,
    ) -> Self {
        let testbench = inputs.testbench_file.as_deref().unwrap_or_default();
        let name = format!("testbench/{}", crate::sim::testbench::build_stem(testbench));
        Recorder {
            commands_before: call.commands.len(),
            ..Self::new(folder, &name, tool, inputs)
        }
    }

    pub fn diagram(folder: &Path, inputs: OperationInputs) -> Self {
        let name = format!(
            "diagram/{}",
            inputs.top_module.as_deref().unwrap_or_default()
        );
        Self::new(folder, &name, OperationTool::Diagram, inputs)
    }

    /// The operation starts to replace the last run's files.
    pub fn begin(&self) {
        use std::sync::atomic::Ordering;
        if !self.began.swap(true, Ordering::Relaxed) {
            let mut record = self.record.lock().unwrap();
            record.started_ms = Some(now_ms());
            self.write(&record);
        }
    }

    /// The operation ended. Without `begin`, it stopped before it changed
    /// any file, so the last run's record stays.
    pub fn end(&self, status: OperationStatus, message: Option<String>, call: &Call) {
        self.end_with(status, message, call.commands.since(self.commands_before));
    }

    /// The same, for an operation whose commands are already in its result.
    pub fn end_with(
        &self,
        status: OperationStatus,
        message: Option<String>,
        commands: Vec<OperationCommand>,
    ) {
        if !self.began.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let mut record = self.record.lock().unwrap();
        record.status = status;
        record.message = message;
        record.finished_ms = Some(now_ms());
        record.commands = commands;
        self.write(&record);
    }

    /// The operation failed.
    pub fn failed(&self, e: &ToolError, call: &Call) {
        let status = match e.category {
            Category::Cancelled => OperationStatus::Cancelled,
            _ => OperationStatus::Failed,
        };
        self.end(status, Some(e.message.clone()), call);
    }

    /// The build was up to date: its files are the last run's, but its
    /// checks may have ended otherwise.
    pub fn up_to_date(&self, status: OperationStatus, message: Option<String>) {
        let mut record = self.record.lock().unwrap();
        record.status = status;
        record.message = message;
        let last = self.last.as_ref();
        record.started_ms = last.and_then(|l| l.started_ms);
        record.finished_ms = last.and_then(|l| l.finished_ms);
        record.engine_version = last.and_then(|l| l.engine_version.clone());
        record.commands = last.map(|l| l.commands.clone()).unwrap_or_default();
        self.write(&record);
    }

    fn write(&self, record: &Record) {
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(self.file.parent().unwrap_or(&self.folder))?;
            fs::write(
                self.folder.join(crate::build::MARKER),
                crate::build::MARKER_TEXT,
            )?;
            let text = serde_json::to_string_pretty(record).unwrap_or_default() + "\n";
            crate::wave::write_atomically(&self.file, text.as_bytes())
        };
        if let Err(e) = write() {
            log::warn!("Can't write {}: {e}", self.file.display());
        }
    }
}

fn read(file: &Path) -> Option<Record> {
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

/// One file an operation made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    /// The file, as an absolute path.
    pub path: String,
    /// What the file holds and what it's good for.
    pub description: String,
    /// The file's format, in words, such as "JSON, yosys's netlist format".
    pub format: String,
    /// The program that wrote it, such as nextpnr, or Logix Engine.
    pub made_by: String,
    /// When it was last written, in UTC, such as 2026-12-27T18:04:05Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    /// The file's size. Search a large file rather than reading it whole.
    pub size_bytes: u64,
}

/// What a file is: its description, its format and the program that makes it.
type Kind = (&'static str, &'static str, &'static str);

/// The files of every build, by name, the logs first. A new output of a
/// build needs its line here or in `build_files`.
const BUILD_FILES: &[(&str, Kind)] = &[
    (
        "synth.log",
        (
            "The full log of synthesis: warnings, the memories and state machines it recognized, \
             the logic it removed and, near the end, how many cells of each type the design uses. \
             Complete whether or not the build was verbose.",
            "Text, yosys's log",
            "yosys",
        ),
    ),
    (
        "pnr.log",
        (
            "The full log of place and route: how the pins and clocks were assigned, how much of \
             the FPGA the design uses and, near the end, each clock's highest speed and its \
             slowest (critical) path. Complete whether or not the build was verbose.",
            "Text, nextpnr's log",
            "nextpnr",
        ),
    ),
    (
        "hardware.pnr",
        (
            "The report of place and route: each clock's highest speed in MHz (fmax), the slowest \
             paths step by step, with delays in nanoseconds (critical_paths), and the FPGA \
             resources used and available (utilization).",
            "JSON, nextpnr's report (--report)",
            "nextpnr",
        ),
    ),
    (
        "hardware.names.json",
        (
            "The design before synthesis, flattened into the top module, with the names of its \
             nets and ports.",
            "JSON, yosys's netlist format (write_json)",
            "yosys",
        ),
    ),
    (
        "hardware.json",
        (
            "The design after synthesis: the FPGA cells it became, with their parameters and \
             connections, and src attributes that give source files and lines. It also describes \
             the FPGA's own cell types as modules, so it can be large: the design is the top \
             module.",
            "JSON, yosys's netlist format (write_json)",
            "yosys",
        ),
    ),
    (
        "hardware.asc",
        (
            "The placed and routed design: the configuration of each tile of the FPGA.",
            "Text, Project IceStorm's .asc format",
            "nextpnr",
        ),
    ),
    (
        "hardware.config",
        (
            "The placed and routed design: the configuration of each tile of the FPGA.",
            "Text, Project Trellis's configuration format",
            "nextpnr",
        ),
    ),
    (
        "hardware.pnr.json",
        (
            "The placed and routed design: its cells with their places, and its nets with their \
             routes, as attributes.",
            "JSON, nextpnr's netlist format (--write)",
            "nextpnr",
        ),
    ),
    (
        "hardware.fasm",
        (
            "The placed and routed design: the features of the FPGA it turns on, one per line.",
            "Text, FASM (FPGA assembly)",
            "nextpnr",
        ),
    ),
    (
        "hardware.frames",
        (
            "The FPGA's configuration frames, a step between hardware.fasm and the bitstream.",
            "Text, a frame per line: its address, then its words, in hexadecimal",
            "fasm2frames",
        ),
    ),
];

const BITSTREAM: &str = "The bitstream, which program_board programs into the board.";

/// What a bitstream is.
fn bitstream(toolchain: Toolchain) -> Kind {
    let (format, tool) = match toolchain {
        Toolchain::Ice40 => ("Binary, the FPGA's own format", "icepack"),
        Toolchain::Ecp5 => ("Binary, the FPGA's own format", "ecppack"),
        Toolchain::Gowin => (
            "Text, Gowin's .fs format: lines of 0 and 1 characters",
            "gowin_pack",
        ),
        Toolchain::Openxc7 => ("Binary, the FPGA's own format", "xc7frames2bit"),
    };
    (BITSTREAM, format, tool)
}

const DFU_COPY: Kind = (
    "A copy of the bitstream made to upload it with dfu-util, with the suffix dfu-util checks.",
    "Binary, DFU",
    "Logix Engine",
);
const DEBUG_MAP: Kind = (
    "What the debugger in this build watches and drives, and where each net is in its messages. \
     open_debug reads it.",
    "JSON, Logix Engine's own",
    "Logix Engine",
);
const PREPASS_LOG: Kind = (
    "The full log of the step before synthesis in a build with the debugger, which reads the \
     design and connects its nets to the debugger.",
    "Text, yosys's log",
    "yosys",
);

const WAVEFORM: Kind = (
    "The waveform: every change of the signals the testbench's $dumpvars selects, with its time.",
    "Text, VCD (value change dump, IEEE 1364): $timescale gives the time unit, and $var lines \
     give each signal the short code its changes use",
    "vvp",
);
const WAVEFORM_PAGE: Kind = (
    "The waveform viewer, a page for people with the waveform in it. For analysis, read the .vcd.",
    "HTML",
    "Logix Engine",
);
const VIEW: Kind = (
    "What the waveform viewer shows and how: the signals a person chose, their order, formats and \
     colors, the zoom and the cursors.",
    "JSON, Logix Engine's own",
    "Logix Engine",
);
const OUTPUT: Kind = (
    "Everything the testbench printed, in full: a result shortens it when it's long.",
    "Text",
    "vvp",
);
const COMPILED: Kind = (
    "The compiled testbench and design, which vvp runs.",
    "Text, vvp assembly (Icarus Verilog)",
    "iverilog",
);
const TIMESCALE: Kind = (
    "A generated source compiled with the design: the time unit of files without a `timescale.",
    "Verilog",
    "Logix Engine",
);
const TIME_LIMIT: Kind = (
    "A generated source compiled with the testbench, which stops it at the request's \
     max_sim_time_ns.",
    "Verilog",
    "Logix Engine",
);

const DIAGRAM_PAGE: Kind = (
    "The diagram viewer, a page for people with every module's diagram in it. For analysis, read \
     diagram/diagram.json.",
    "HTML",
    "Logix Engine",
);
const DIAGRAM_MODEL: Kind = (
    "The model of the diagrams: for each module, its blocks, ports, pins, labels, signals and \
     clocks, how they're connected and their places in the source files.",
    "JSON, Logix Engine's own (docs: tool-api, diagram tool)",
    "Logix Engine",
);
const DIAGRAM_NETLIST: Kind = (
    "The design as read from its sources, before synthesis, module by module.",
    "JSON, yosys's netlist format (write_json)",
    "yosys",
);
const DIAGRAM_SVG: Kind = (
    "The drawing of one module, which the file's name gives.",
    "SVG",
    "Logix Engine",
);

/// The file `name` in `folder`, when it's there.
fn artifact(folder: &Path, name: &str, kind: Kind) -> Option<Artifact> {
    let path = name.split('/').fold(folder.to_path_buf(), |p, n| p.join(n));
    let meta = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
    let (description, format, made_by) = kind;
    Some(Artifact {
        path: path.display().to_string(),
        description: description.into(),
        format: format.into(),
        made_by: made_by.into(),
        modified_at: modified(&path).map(|t| utc(t.as_millis() as u64)),
        size_bytes: meta.len(),
    })
}

fn modified(path: &Path) -> Option<std::time::Duration> {
    let time = fs::metadata(path).ok()?.modified().ok()?;
    time.duration_since(UNIX_EPOCH).ok()
}

/// A time as the API gives it.
pub fn utc(ms: u64) -> String {
    crate::packages::remote_config::utc_time(ms / 1000)
}

fn build_files(folder: &Path, inputs: &OperationInputs) -> Vec<Artifact> {
    let mut files: Vec<_> = BUILD_FILES
        .iter()
        .filter_map(|(name, kind)| artifact(folder, name, *kind))
        .collect();
    let debug = inputs.debug_file.is_some();
    // The build record comes last: without it, the packing step may have
    // left a part of the bitstream.
    if let Some(record) = crate::build::read_record(folder) {
        let toolchain = record.board.fpga.toolchain();
        let name = crate::build::bitstream_name(toolchain);
        files.extend(artifact(folder, name, bitstream(toolchain)));
        files.extend(artifact(folder, crate::programmers::DFU_FILE, DFU_COPY));
        if debug {
            files.extend(artifact(folder, protocol::MAP_FILE, DEBUG_MAP));
        }
    }
    // The debugger's files stay in the folder when a build without it runs
    // there.
    if debug {
        let name = format!("{}/{}", debug_build::GEN_FOLDER, debug_build::PREPASS_LOG);
        files.extend(artifact(folder, &name, PREPASS_LOG));
    }
    files
}

fn testbench_files(folder: &Path, inputs: &OperationInputs) -> Vec<Artifact> {
    let testbench = inputs.testbench_file.as_deref().unwrap_or_default();
    let stem = crate::sim::testbench::build_stem(testbench);
    let file = |ext: &str, kind| artifact(folder, &format!("{stem}.{ext}"), kind);
    let mut files: Vec<_> = file("vcd", WAVEFORM).into_iter().collect();
    // simulate writes the page after its waveform. An older one is of an
    // earlier run.
    let written = |ext: &str| modified(&folder.join(format!("{stem}.{ext}")));
    if written("vcd").is_some() && written("html") >= written("vcd") {
        files.extend(file("html", WAVEFORM_PAGE));
    }
    files.extend(file(crate::sim::testbench::OUTPUT_EXTENSION, OUTPUT));
    files.extend(file(crate::wave::VIEW_EXTENSION, VIEW));
    files.extend(file("out", COMPILED));
    files.extend(file("timescale.v", TIMESCALE));
    files.extend(file("limit.v", TIME_LIMIT));
    files
}

/// The files of a diagram. Only the last diagram's own folder is there
/// (`last`); each starting module keeps its page.
fn diagram_files(folder: &Path, inputs: &OperationInputs, last: bool) -> Vec<Artifact> {
    use crate::diagram::{FOLDER, MODEL, NETLIST, page_name};
    let top = inputs.top_module.as_deref().unwrap_or_default();
    let mut files: Vec<_> = artifact(folder, &page_name(top), DIAGRAM_PAGE)
        .into_iter()
        .collect();
    if last {
        files.extend(artifact(
            folder,
            &format!("{FOLDER}/{MODEL}"),
            DIAGRAM_MODEL,
        ));
        files.extend(artifact(
            folder,
            &format!("{FOLDER}/{NETLIST}"),
            DIAGRAM_NETLIST,
        ));
        let mut svgs: Vec<String> = fs::read_dir(folder.join(FOLDER))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".svg"))
            .collect();
        svgs.sort();
        files.extend(
            svgs.iter()
                .filter_map(|n| artifact(folder, &format!("{FOLDER}/{n}"), DIAGRAM_SVG)),
        );
    }
    files
}

/// Every record in `dir`, a folder of records or a folder inside one.
fn records(dir: &Path, found: &mut Vec<Record>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            records(&path, found);
        } else if path.extension().is_some_and(|e| e == "json") {
            found.extend(read(&path));
        }
    }
}

/// The last run of each operation in `folder`, the newest first, with its
/// files.
pub fn list(folder: &Path) -> Vec<(Record, Vec<Artifact>)> {
    let mut found = Vec::new();
    records(&folder.join(RECORDS), &mut found);
    found.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
    let mut diagrams = 0;
    found
        .into_iter()
        .map(|record| {
            let files = match record.tool {
                OperationTool::Build => build_files(folder, &record.inputs),
                OperationTool::Simulate | OperationTool::Test => {
                    testbench_files(folder, &record.inputs)
                }
                OperationTool::Diagram => {
                    diagrams += 1;
                    diagram_files(folder, &record.inputs, diagrams == 1)
                }
            };
            (record, files)
        })
        .collect()
}
