//! list_nets: the nets of a design that a debug file can name, so a host
//! can offer them to choose from (such as Logix IDE's net picker).
//!
//! It runs yosys's read and elaboration only, the same first steps as the
//! debug build's pre-pass (read, hierarchy, proc, flatten), and lists the
//! top module's named nets after flattening, named as debug files name them:
//! from the top module, with a dot between instance levels
//! (`top.u_counter.count`).

use std::collections::BTreeMap;
use std::ffi::OsString;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::debug::build::{cells_sim, constraint_pins, pin_labels, read_json};
use crate::debug::clocks::Clocks;
use crate::debug::pads::unreachable;
use crate::errors::{Category, ToolError};
use crate::state::EngineState;
use crate::tools::build as engine_build;
use crate::tools::{Call, EngineTool};

pub struct ListNets;

impl EngineTool for ListNets {
    const NAME: &'static str = "list_nets";
    const DESCRIPTION: &'static str = "Lists the nets of a design that a debug file can watch \
        or drive: each named net of the top module after the design is read and flattened, \
        with its path as debug files name it (from the top module, such as \
        top.u_counter.count), its width in bits, its kind (input, output or inout for the \
        top module's ports, internal otherwise), whether a debug file can watch it and drive \
        it, and why_not, the reason when it can't do both (a port of the top module can be \
        watched but not driven; a net wired to a cell port only the FPGA's pin may take, \
        such as the iCE40 UltraPlus RGB LED driver's outputs, can be neither, and so can one \
        word of an array, such as top.mem[3], which debug files can't name yet). With \
        constraint_file, a one-bit port also gets its pin, and clock_mhz when that pin is \
        the board's clock. It also gives board_pins, every pin of the board's FPGA, for a \
        host's pin menus: those on a header or PMOD first, with their position, then those \
        no resource names, then the others; each with the resources on it and the design's \
        port on it (with constraint_file). A test point takes any free pin, one on a header \
        or PMOD being the easiest to reach. For a host's debug settings it also gives \
        clock_candidates (the one-bit nets a debug file's clock may name, in the order to \
        offer them: the clocks of the most register bits first, so the first is the design's \
        main clock, then the top module's inputs, then nets named like a clock, then the \
        others; each with clock, its name as debug files write it, registers, the register \
        bits it clocks, and clock_mhz on a board clock), clock_name on each one-bit net, \
        clocks on each net (the clocks of the registers its value comes from; more than one \
        is a mix of clock domains) and reading_clocks on each net it can drive (the clocks of \
        the registers that read it): the debugger reads and drives nets on its own clock, so \
        a net to watch or drive should be on that clock alone, or none, uarts (the board's UART resources and their \
        pins, the first being the debugger's default), default_baud and suggested_bauds. It only reads and elaborates the design (no \
        synthesis), so it is quick. The board is needed for its FPGA's cell library.";
    const READ_ONLY: bool = true;
    type Input = ListNetsInput;
    type Output = ListNetsOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListNetsInput {
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The design's top module.
    pub top_module: String,
    /// The absolute folder the source files are in.
    pub source_folder: String,
    /// The design's Verilog files, relative to source_folder.
    pub source_files: Vec<String>,
    /// Verilog defines, as for build.
    #[serde(default)]
    pub defines: BTreeMap<String, String>,
    /// The design's constraint (pin) file, relative to source_folder, as for
    /// build. With it, each one-bit port it places gets its pin, and
    /// clock_mhz when that pin is the board's clock.
    #[serde(default)]
    pub constraint_file: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListNetsOutput {
    /// The nets, sorted by path.
    pub nets: Vec<Net>,
    /// Every pin of the board's FPGA: those on a header or PMOD first, by
    /// header and position, then those no resource names, in natural order,
    /// then the other resources' pins in the board's order.
    pub board_pins: Vec<BoardPin>,
    /// The nets a debug file's clock may name (every one-bit net it can
    /// watch: a PLL's output is an internal net; a net only an FPGA pin's
    /// cell may take, such as an iCE40 PLL's input pin, isn't one), in the
    /// order to offer them: the clocks of the most register bits first
    /// (registers), then the top module's inputs, then those whose name
    /// (its last part) starts with clk or clock, or has it after a dot or
    /// an underscore, then the others, each group in nets' order. The first
    /// is the one to suggest when the debug file has no clock: the design's
    /// main clock.
    pub clock_candidates: Vec<ClockCandidate>,
    /// The board's UART resources, in the board's order. With neither
    /// resource nor pins in uplink, the debugger takes the first.
    pub uarts: Vec<Uart>,
    /// The debugger's baud when uplink gives none: 115200.
    pub default_baud: u32,
    /// The baud rates to suggest, up to 1 Mbaud. Any other may be given;
    /// the debug build checks that the clock can make it.
    pub suggested_bauds: Vec<u32>,
}

/// The debugger's baud when uplink gives none.
pub const DEFAULT_BAUD: u32 = 115_200;

/// The baud rates to suggest.
pub const SUGGESTED_BAUDS: [u32; 9] = [
    9600, 19200, 38400, 57600, 115_200, 230_400, 460_800, 921_600, 1_000_000,
];

/// A net a debug file's clock may name.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ClockCandidate {
    /// The net's path, as in nets.
    pub net: String,
    /// The clock as a debug file names it: an input of the top module by
    /// its port name (sys_clk), any other net by its path (top.u_pll.clk_out).
    pub clock: String,
    /// The board's clock frequency in MHz, when the net is a port on the
    /// board's clock pin: the debug file then needs no clock_mhz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_mhz: Option<f64>,
    /// How many register bits the design clocks with it (with the nets
    /// that carry the same clock), 0 for a net that clocks none.
    pub registers: usize,
}

/// One of the board's UART resources.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Uart {
    /// The resource's name, as uplink's resource names it.
    pub resource: String,
    /// Its TX pin (the FPGA sends on it), when the catalog gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx: Option<String>,
    /// Its RX pin (the FPGA receives on it), when the catalog gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx: Option<String>,
    /// Its pins' I/O standard, when the catalog gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub io_standard: Option<String>,
}

/// One of the board's FPGA pins, for a host's pin menus (a test point's,
/// the debugger's TX and RX).
#[derive(Debug, Serialize, JsonSchema)]
pub struct BoardPin {
    /// The FPGA pin, as constraint and debug files name it.
    pub pin: String,
    /// The header or PMOD it is on (a pmod or header resource), the
    /// first when several have it. Test points take pins on one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Its position on header: from 1 on a PMOD, the header's own position
    /// name on a header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// Every resource field on it, such as pmod1[2] and uart.tx.
    pub on: Vec<String>,
    /// Its I/O standard, from header or, without one there, the first
    /// resource on it that gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub io_standard: Option<String>,
    /// The design's port the constraint file puts on it (with
    /// constraint_file only): a test point can't take it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// What the pin is, as get_fpga_pins gives it, when the FPGA tools'
    /// database says (Gowin and Xilinx), such as IO_L1P_T0_34.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Net {
    /// Its path as debug files name it, from the top module.
    pub path: String,
    /// Its width in bits.
    pub width: usize,
    /// input, output or inout for a port of the top module; internal otherwise.
    pub kind: String,
    /// Whether a debug file can watch it.
    pub can_watch: bool,
    /// Whether a debug file can drive it.
    pub can_drive: bool,
    /// Why it can't be watched or driven, when it can't be both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
    /// The FPGA pin the constraint file puts it on, for a one-bit port of
    /// the top module (with constraint_file only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// The board's clock frequency in MHz, when pin is the board's clock
    /// pin in the catalog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_mhz: Option<f64>,
    /// For a one-bit net, how a debug file's clock names it: an input of
    /// the top module by its port name, any other net by its path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_name: Option<String>,
    /// The clocks of the registers its value comes from: a register's own
    /// clock, or for a combinational net the clocks of the registers before
    /// it; more than one is a mix of clock domains. Each clock is named as
    /// a debug file's clock names it, by the clock's source: the net it
    /// enters on or is made on (a top-level input, or a PLL's output), as
    /// it is named closest to the top module, through buffers and plain
    /// assigns. Omitted when it has none, such as a top-level input or a
    /// constant. The debugger samples a watched net on its own clock, so a
    /// net to watch should have that clock alone, or none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<String>,
    /// For a net it can drive: the clocks of the registers that read it,
    /// directly or through logic, named as in clocks; omitted when none
    /// does. The debugger sets a driven net on its own clock, so a net to
    /// drive should be read on that clock alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reading_clocks: Vec<String>,
    /// For a one-bit net, the clock it carries, named as in clocks: itself,
    /// or the net it copies.
    #[serde(skip)]
    pub(crate) clock_root: Option<String>,
    /// For a one-bit net, the register bits its clock (clock_root) clocks.
    #[serde(skip)]
    pub(crate) registers: usize,
}

/// What list_nets learns of a design, for list_nets and check_debug_file.
pub(crate) struct Design {
    pub nets: Vec<Net>,
    pub board_pins: Vec<BoardPin>,
    pub uarts: Vec<Uart>,
    /// Port to pin, from the constraint file.
    pub pins: BTreeMap<String, String>,
    /// The board's name, for messages.
    pub board_name: String,
}

pub async fn run(
    state: &EngineState,
    input: ListNetsInput,
    call: &Call,
) -> Result<ListNetsOutput, ToolError> {
    let d = design(state, &input, call).await?;
    Ok(ListNetsOutput {
        clock_candidates: clock_candidates(&d.nets),
        nets: d.nets,
        board_pins: d.board_pins,
        uarts: d.uarts,
        default_baud: DEFAULT_BAUD,
        suggested_bauds: SUGGESTED_BAUDS.to_vec(),
    })
}

/// The board's UART resources, in its order.
fn uarts(resources: &serde_json::Value) -> Vec<Uart> {
    resources
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, r)| r["type"] == "uart")
        .map(|(name, r)| {
            let pin = |f: &str| r[f].as_str().map(str::to_string);
            Uart {
                resource: name.clone(),
                tx: pin("tx"),
                rx: pin("rx"),
                io_standard: pin("io_standard"),
            }
        })
        .collect()
}

/// Whether a net's name (its path's last part) looks like a clock's.
fn clock_like(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    ["clk", "clock"].iter().any(|w| {
        last.match_indices(w)
            .any(|(i, _)| i == 0 || matches!(last.as_bytes()[i - 1], b'_' | b'.'))
    })
}

/// The one-bit nets, in the order to offer them as the debugger's clock.
pub(crate) fn clock_candidates(nets: &[Net]) -> Vec<ClockCandidate> {
    let mut list: Vec<&Net> = nets
        .iter()
        .filter(|n| n.width == 1 && n.can_watch)
        .collect();
    // A stable sort keeps nets' order within each group.
    list.sort_by_key(|n| {
        (
            std::cmp::Reverse(n.registers),
            n.kind != "input",
            !clock_like(&n.path),
        )
    });
    list.into_iter()
        .map(|n| ClockCandidate {
            net: n.path.clone(),
            clock: n.clock_name.clone().unwrap_or_else(|| n.path.clone()),
            clock_mhz: n.clock_mhz,
            registers: n.registers,
        })
        .collect()
}

/// Reads and elaborates the design: its nets, the board's pins and UARTs.
pub(crate) async fn design(
    state: &EngineState,
    input: &ListNetsInput,
    call: &Call,
) -> Result<Design, ToolError> {
    engine_build::check_top_module(&input.top_module)?;
    engine_build::check_defines(&input.defines)?;
    let src = engine_build::check_source_folder(&input.source_folder)?;
    if input.source_files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    for f in &input.source_files {
        engine_build::check_source_file(&src, "source_files", f)?;
    }
    state.ensure_packages(call).await?;
    let custom = crate::custom_boards::load(input.custom_boards_folder.as_deref())?;
    let board = crate::board::resolve(&input.board, &input.board_variant, &custom)?;
    let toolchain = board.fpga.family.toolchain();
    let pins = match &input.constraint_file {
        Some(rel) => {
            engine_build::check_source_file(&src, "constraint_file", rel)?;
            engine_build::check_constraint_extension(&board, rel)?;
            let text = std::fs::read_to_string(src.join(rel)).map_err(|e| {
                ToolError::request(format!("constraint_file: can't read {rel:?}: {e}."))
            })?;
            constraint_pins(toolchain, &text)
        }
        None => BTreeMap::new(),
    };
    let clocks: BTreeMap<String, f64> = serde_json::to_value(&board.resources)
        .unwrap_or_default()
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, r)| r["type"] == "clock")
        .filter_map(|(_, r)| Some((r["pin"].as_str()?.to_string(), r["mhz"].as_f64()?)))
        .collect();

    let json = elaborate(
        state,
        call,
        toolchain,
        &src,
        &Elaborated {
            tool: ListNets::NAME,
            top_module: &input.top_module,
            source_files: &input.source_files,
            defines: &input.defines,
            debug: true,
        },
    )
    .await?;
    let mut nets = nets(&json, &input.top_module);
    place(&mut nets, &input.top_module, &pins, &clocks);
    let resources = serde_json::to_value(&board.resources).unwrap_or_default();
    let core = state.packages.core_dir()?;
    let fpga = board.fpga.clone();
    // Unpacking a Gowin database takes a moment: off the async threads.
    let package = tokio::task::spawn_blocking(move || crate::fpga_pins::read(&core, &fpga))
        .await
        .map_err(|e| ToolError::engine(format!("list_nets failed: {e}")))??;
    let board_pins = board_pins(&resources, &pins, &package);
    Ok(Design {
        nets,
        board_pins,
        uarts: uarts(&resources),
        pins,
        board_name: board.name.clone(),
    })
}

/// A design to read and elaborate, for the tool that asks.
pub(crate) struct Elaborated<'a> {
    pub tool: &'a str,
    pub top_module: &'a str,
    pub source_files: &'a [String],
    pub defines: &'a BTreeMap<String, String>,
    /// As in a debug build (LOGIX_DEBUG defined), for its nets.
    pub debug: bool,
}

/// The design read and elaborated by yosys, flattened, as its JSON.
pub(crate) async fn elaborate(
    state: &EngineState,
    call: &Call,
    toolchain: crate::catalog::Toolchain,
    src: &std::path::Path,
    design: &Elaborated<'_>,
) -> Result<serde_json::Value, ToolError> {
    let needed = state
        .packages
        .needing_download(&[crate::packages::CORE])
        .await?;
    if !needed.is_empty() {
        let phases = crate::progress::Phases::new(call.progress.clone(), needed.len());
        state
            .packages
            .ensure(&needed, state.auto_download, &phases, &call.cancel)
            .await?;
    }
    let bin = state.packages.bin_dir(crate::build::TOOLCHAIN)?;

    let tmp = tempfile::tempdir()
        .map_err(|e| ToolError::engine(format!("Can't make a temporary folder: {e}")))?;
    let json_path = tmp.path().join("nets.json");
    // insbuf, as in a debug build's prepass: a net set by a plain connection
    // (`wire en = 1'b0;`, `wire a = b;`) gets a buffer cell, so it keeps bits
    // of its own and its own loads. Without it, yosys merges it into what
    // sets it, and a constant net looks as if nothing read it, though the
    // debug build can drive it. Then setattr: yosys marks a module with
    // nothing in it but ports a black box, and would leave it out.
    let script = format!(
        "read_verilog -lib {cells}; hierarchy -top {top}; proc -noopt; flatten; \
         insbuf; setattr -mod -unset blackbox ={top}; select {top}; write_json -selected \"{json}\"",
        cells = cells_sim(toolchain),
        top = design.top_module,
        json = json_path.to_string_lossy()
    );
    let mut args: Vec<OsString> = vec![
        "-q".into(),
        "-p".into(),
        script.into(),
        "-DSYNTHESIZE".into(),
    ];
    if design.debug {
        args.push("-DLOGIX_DEBUG".into());
    }
    for (name, value) in design.defines {
        args.push(format!("-D{name}={value}").into());
    }
    args.extend(design.source_files.iter().map(OsString::from));
    let program = crate::commands::program_in(&bin, "yosys");
    let run = crate::runner::run_tool(&program, &args, src, &bin, &call.cancel)
        .await
        .map_err(|e| match e {
            crate::runner::RunError::Cancelled => {
                ToolError::cancelled(format!("{} was cancelled.", design.tool))
            }
            crate::runner::RunError::Spawn(e) => ToolError::setup(format!("Can't run yosys: {e}")),
        })?;
    if !run.status.success() {
        let tail: Vec<&str> = run
            .output
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        let tail = tail[tail.len().saturating_sub(10)..].join("\n");
        return Err(ToolError::new(
            Category::Design,
            format!("yosys couldn't read the design:\n{tail}"),
        ));
    }
    read_json(&json_path)
}

/// The board's FPGA pins (board_pins): those of its resources, then the
/// package's others (`package`, get_fpga_pins'), with the design's port on
/// each from the constraint file's `pins` (port to pin).
fn board_pins(
    resources: &serde_json::Value,
    pins: &BTreeMap<String, String>,
    package: &[crate::fpga_pins::FpgaPin],
) -> Vec<BoardPin> {
    let mut list: Vec<BoardPin> = Vec::new();
    for (name, r) in resources.as_object().into_iter().flatten() {
        let is_header = matches!(r["type"].as_str(), Some("pmod" | "header"));
        let io = r["io_standard"].as_str().map(str::to_string);
        for (label, pin) in pin_labels(name, r) {
            let at = match list.iter().position(|p| p.pin == pin) {
                Some(at) => at,
                None => {
                    list.push(BoardPin {
                        port: pins
                            .iter()
                            .find(|(_, p)| **p == pin)
                            .map(|(port, _)| port.clone()),
                        pin,
                        header: None,
                        position: None,
                        on: Vec::new(),
                        io_standard: None,
                        function: None,
                    });
                    list.len() - 1
                }
            };
            let p = &mut list[at];
            if is_header && p.header.is_none() {
                p.position = label
                    .strip_prefix(&format!("{name}["))
                    .and_then(|x| x.strip_suffix(']'))
                    .map(str::to_string);
                p.header = Some(name.clone());
                if io.is_some() {
                    p.io_standard = io.clone();
                }
            } else if p.io_standard.is_none() && p.header.is_none() {
                p.io_standard = io.clone();
            }
            p.on.push(label);
        }
    }
    // The package's pins no resource names, in natural order.
    for f in package {
        match list.iter_mut().find(|p| p.pin == f.pin) {
            Some(p) => p.function = f.function.clone(),
            None => list.push(BoardPin {
                port: pins
                    .iter()
                    .find(|(_, p)| **p == f.pin)
                    .map(|(port, _)| port.clone()),
                pin: f.pin.clone(),
                header: None,
                position: None,
                on: Vec::new(),
                io_standard: None,
                function: f.function.clone(),
            }),
        }
    }
    // Header pins first, by header in the board's order, then by position;
    // then the pins no resource names; then the other resources' pins.
    let order: Vec<&String> = resources
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k)
        .collect();
    let rank = |p: &BoardPin| match &p.header {
        Some(h) => (0, order.iter().position(|k| *k == h).unwrap_or(0)),
        None if p.on.is_empty() => (1, 0),
        None => (2, 0),
    };
    let position = |p: &BoardPin| {
        p.position
            .as_deref()
            .and_then(|x| x.parse::<u32>().ok())
            .unwrap_or(0)
    };
    // A stable sort keeps the others in the board's order.
    list.sort_by_key(|p| (rank(p), if p.header.is_some() { position(p) } else { 0 }));
    list
}

/// Gives each one-bit port of the top module its pin from the constraint
/// file, and clock_mhz when that pin is one of the board's clocks.
fn place(
    nets: &mut [Net],
    top: &str,
    pins: &BTreeMap<String, String>,
    clocks: &BTreeMap<String, f64>,
) {
    for net in nets
        .iter_mut()
        .filter(|n| n.kind != "internal" && n.width == 1)
    {
        let name = net
            .path
            .strip_prefix(&format!("{top}."))
            .unwrap_or(&net.path);
        if let Some(pin) = pins.get(name) {
            net.clock_mhz = clocks.get(pin).copied();
            net.pin = Some(pin.clone());
        }
    }
}

/// The top module's named nets in yosys's JSON, named from the top module.
pub(crate) fn nets(json: &serde_json::Value, top: &str) -> Vec<Net> {
    let module = &json["modules"][top];
    let domains = Clocks::new(module, top);
    let mut nets: Vec<Net> = module["netnames"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, n)| n["hide_name"].as_u64() != Some(1) && !name.starts_with('$'))
        .map(|(name, n)| {
            let width = n["bits"].as_array().map_or(0, |b| b.len());
            let kind = module["ports"][name]["direction"]
                .as_str()
                .unwrap_or("internal")
                .to_string();
            // A word of an array yosys splits into nets (mem[13]): debug
            // files name whole nets, and brackets only for generate blocks.
            let word = name.rsplit('.').next().is_some_and(|last| last.contains('['));
            let pad = if word {
                Some(format!(
                    "It is one word of the array {}: debug files can't name a word of an array yet.",
                    name.rsplit_once('[').map_or(name.as_str(), |(a, _)| a)
                ))
            } else {
                // Through insbuf's buffers: a port that only renames a
                // pad's net (`.pins(rgb_led)`) is on that pad too.
                unreachable(module, &joined(module, &n["bits"]), top)
            };
            let port = kind != "internal";
            let unread = !port && pad.is_none() && !read(module, &n["bits"]);
            let why_not = pad.clone().or_else(|| {
                port.then(|| {
                    "It is a port of the top module: debug files can watch it, but drive internal nets only.".to_string()
                })
            }).or_else(|| {
                unread.then(|| {
                    "Nothing in the design reads it, so driving it would change nothing: debug files can watch it.".to_string()
                })
            });
            let clock_name = (width == 1).then(|| {
                if kind == "input" {
                    name.clone()
                } else {
                    format!("{top}.{name}")
                }
            });
            let can_drive = pad.is_none() && !port && !unread;
            Net {
                path: format!("{top}.{name}"),
                width,
                kind,
                can_watch: pad.is_none(),
                can_drive,
                why_not,
                pin: None,
                clock_mhz: None,
                clock_name,
                clocks: domains.clocks(&n["bits"]),
                reading_clocks: if can_drive {
                    domains.reading_clocks(&n["bits"])
                } else {
                    Vec::new()
                },
                clock_root: domains.clock_of(&n["bits"]),
                registers: domains.registers(&n["bits"]),
            }
        })
        .collect();
    nets.sort_by(|a, b| a.path.cmp(&b.path));
    nets
}

/// `bits` and every bit insbuf's buffers join to them, either way, as yosys
/// would see them without the buffers: one net under several names.
fn joined(module: &serde_json::Value, bits: &serde_json::Value) -> serde_json::Value {
    let mut all: Vec<serde_json::Value> = bits
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b.is_number())
        .cloned()
        .collect();
    let bufs: Vec<(&serde_json::Value, &serde_json::Value)> = module["cells"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, c)| c["type"] == "$_BUF_")
        .filter_map(|(_, c)| {
            Some((
                c["connections"]["A"].as_array()?.first()?,
                c["connections"]["Y"].as_array()?.first()?,
            ))
        })
        .filter(|(a, y)| a.is_number() && y.is_number())
        .collect();
    loop {
        let before = all.len();
        for (a, y) in &bufs {
            if all.contains(a) && !all.contains(y) {
                all.push((*y).clone());
            } else if all.contains(y) && !all.contains(a) {
                all.push((*a).clone());
            }
        }
        if all.len() == before {
            return serde_json::Value::Array(all);
        }
    }
}

/// Whether anything in the design reads any of `bits`: a cell's input (or
/// a port of a cell whose direction yosys doesn't know), or an output of
/// the top module. A buffer insbuf added reads them only if something reads
/// its output, so a net that only sets an unread net isn't read either.
fn read(module: &serde_json::Value, bits: &serde_json::Value) -> bool {
    read_from(module, bits, 0)
}

/// read, at a depth of buffers: insbuf adds no loops, but a chain of them
/// is cut short rather than followed forever.
fn read_from(module: &serde_json::Value, bits: &serde_json::Value, depth: usize) -> bool {
    let Some(bits) = bits.as_array() else {
        return false;
    };
    let wanted: Vec<&serde_json::Value> = bits.iter().filter(|b| b.is_number()).collect();
    let hit = |v: &serde_json::Value| {
        v.as_array()
            .is_some_and(|list| list.iter().any(|b| wanted.contains(&b)))
    };
    let in_cells = module["cells"].as_object().is_some_and(|cells| {
        cells.values().any(|c| {
            if c["type"] == "$_BUF_" {
                return hit(&c["connections"]["A"])
                    && (depth >= 100 || read_from(module, &c["connections"]["Y"], depth + 1));
            }
            c["connections"].as_object().is_some_and(|conns| {
                conns.iter().any(|(port, list)| {
                    c["port_directions"][port].as_str() != Some("output") && hit(list)
                })
            })
        })
    });
    let in_ports = module["ports"].as_object().is_some_and(|ports| {
        ports
            .values()
            .any(|p| p["direction"].as_str() != Some("input") && hit(&p["bits"]))
    });
    in_cells || in_ports
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_named_nets_from_the_top() {
        let j = json!({"modules": {"top": {
            "ports": {"clk": {"direction": "input", "bits": [2]}},
            "netnames": {
                "clk": {"hide_name": 0, "bits": [2]},
                "u_cnt.count": {"hide_name": 0, "bits": [3, 4, 5, 6]},
                "$auto$1": {"hide_name": 1, "bits": [7]}
            },
            "cells": {"$eq$1": {"type": "$eq",
                "port_directions": {"A": "input", "Y": "output"},
                "connections": {"A": [3, 4, 5, 6], "Y": [7]}}}
        }}});
        let n = nets(&j, "top");
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].path, "top.clk");
        assert_eq!(n[0].kind, "input");
        assert_eq!(n[1].path, "top.u_cnt.count");
        assert_eq!(n[1].width, 4);
        assert_eq!(n[1].kind, "internal");
        assert!(n[0].can_watch && !n[0].can_drive && n[0].why_not.is_some());
        assert!(n[1].can_watch && n[1].can_drive && n[1].why_not.is_none());
    }

    #[test]
    fn nets_on_pad_only_ports_can_be_neither() {
        let j = json!({"modules": {"top": {
            "ports": {"rgb": {"direction": "output", "bits": [2, 3, 4]}},
            "cells": {"drv": {"type": "SB_RGBA_DRV", "connections": {
                "RGB0": [2], "RGB1": [3], "RGB2": [4], "RGB0PWM": [5]
            }}},
            "netnames": {
                "rgb": {"hide_name": 0, "bits": [2, 3, 4]},
                "on": {"hide_name": 0, "bits": [5]}
            }
        }}});
        let n = nets(&j, "top");
        assert_eq!(n[0].path, "top.on");
        assert!(n[0].can_watch && n[0].can_drive);
        assert_eq!(n[1].path, "top.rgb");
        assert!(!n[1].can_watch && !n[1].can_drive);
        assert!(n[1].why_not.as_deref().unwrap().contains("top.on"));
    }

    #[test]
    fn words_of_an_array_can_be_neither() {
        let j = json!({"modules": {"top": {
            "netnames": {
                "mem[13]": {"hide_name": 0, "bits": [2, 3]},
                "gen[0].u.count": {"hide_name": 0, "bits": [4]}
            },
            "cells": {"$not$1": {"type": "$not",
                "port_directions": {"A": "input", "Y": "output"},
                "connections": {"A": [4], "Y": [5]}}}
        }}});
        let n = nets(&j, "top");
        assert_eq!(n[0].path, "top.gen[0].u.count");
        assert!(n[0].can_watch && n[0].can_drive);
        assert_eq!(n[1].path, "top.mem[13]");
        assert!(!n[1].can_watch && !n[1].can_drive);
        assert!(n[1].why_not.as_deref().unwrap().contains("array mem"));
    }

    #[test]
    fn nets_nothing_reads_can_be_watched_not_driven() {
        let j = json!({"modules": {"top": {
            "ports": {"led": {"direction": "output", "bits": [4]}},
            "cells": {"$dff$1": {"type": "$dff",
                "port_directions": {"D": "input", "Q": "output"},
                "connections": {"D": [2], "Q": [3]}},
                "$not$1": {"type": "$not",
                "port_directions": {"A": "input", "Y": "output"},
                "connections": {"A": [5], "Y": [4]}}},
            "netnames": {
                "u.tick_out": {"hide_name": 0, "bits": [3]},
                "u.next": {"hide_name": 0, "bits": [2]},
                "led": {"hide_name": 0, "bits": [4]},
                "on": {"hide_name": 0, "bits": [5]}
            }
        }}});
        let n = nets(&j, "top");
        let get = |p: &str| n.iter().find(|x| x.path == p).unwrap();
        let tick = get("top.u.tick_out");
        assert!(tick.can_watch && !tick.can_drive);
        assert!(
            tick.why_not
                .as_deref()
                .unwrap()
                .contains("Nothing in the design reads it")
        );
        assert!(get("top.u.next").can_drive);
        assert!(get("top.on").can_drive);
    }

    #[test]
    fn a_net_set_by_a_constant_is_read_through_its_buffer() {
        // After insbuf: `wire reverse = 1'b0;` read by a mux, and `wire
        // spare = 1'b0;` that nothing reads; `wire a = b;` with a unread.
        let j = json!({"modules": {"top": {
            "ports": {"led": {"direction": "output", "bits": [9]}},
            "cells": {
                "$buf$1": {"type": "$_BUF_",
                    "port_directions": {"A": "input", "Y": "output"},
                    "connections": {"A": ["0"], "Y": [2]}},
                "$buf$2": {"type": "$_BUF_",
                    "port_directions": {"A": "input", "Y": "output"},
                    "connections": {"A": ["0"], "Y": [3]}},
                "$buf$3": {"type": "$_BUF_",
                    "port_directions": {"A": "input", "Y": "output"},
                    "connections": {"A": [4], "Y": [5]}},
                "$mux$1": {"type": "$mux",
                    "port_directions": {"A": "input", "B": "input", "S": "input", "Y": "output"},
                    "connections": {"A": [6], "B": [7], "S": [2], "Y": [9]}}},
            "netnames": {
                "reverse": {"hide_name": 0, "bits": [2]},
                "spare": {"hide_name": 0, "bits": [3]},
                "b": {"hide_name": 0, "bits": [4]},
                "a": {"hide_name": 0, "bits": [5]},
                "led": {"hide_name": 0, "bits": [9]}
            }
        }}});
        let n = nets(&j, "top");
        let get = |p: &str| n.iter().find(|x| x.path == p).unwrap();
        assert!(get("top.reverse").can_drive);
        assert!(!get("top.spare").can_drive);
        assert!(!get("top.a").can_drive);
        assert!(
            !get("top.b").can_drive,
            "b only sets a, which nothing reads"
        );
    }

    #[test]
    fn a_port_that_renames_a_pad_net_is_on_the_pad() {
        // After insbuf: the top's rgb_led is a submodule's pins, wired to
        // the RGB LED driver's output.
        let j = json!({"modules": {"top": {
            "ports": {"rgb_led": {"direction": "output", "bits": [3]}},
            "cells": {
                "$buf$1": {"type": "$_BUF_",
                    "port_directions": {"A": "input", "Y": "output"},
                    "connections": {"A": [2], "Y": [3]}},
                "drv": {"type": "SB_RGBA_DRV",
                    "port_directions": {"RGB0PWM": "input", "RGB0": "output"},
                    "connections": {"RGB0PWM": [5], "RGB0": [2]}}},
            "netnames": {
                "rgb_led": {"hide_name": 0, "bits": [3]},
                "u.pins": {"hide_name": 0, "bits": [2]}
            }
        }}});
        let n = nets(&j, "top");
        for p in ["top.rgb_led", "top.u.pins"] {
            let net = n.iter().find(|x| x.path == p).unwrap();
            assert!(!net.can_watch && !net.can_drive, "{p}");
            assert!(
                net.why_not.as_deref().unwrap().contains("RGB LED driver"),
                "{p}"
            );
        }
    }

    #[test]
    fn board_pins_list_headers_first_with_what_is_on_them() {
        let resources = json!({
            "sys_clk": {"type": "clock", "pin": "35", "mhz": 12},
            "uart": {"type": "uart", "tx": "6", "rx": "4", "io_standard": "LVCMOS33"},
            "pmod1": {"type": "pmod", "pins": ["10", "6", "3"]},
            "switches": {"type": "switches", "pins": ["18"], "active": "low"},
            "pmod4": {"type": "header", "positions": {
                "1": {"power": "3.3V"}, "3": {"net": "S1"},
                "10": {"pin": "18"}, "7": {"pin": "21"}
            }, "grid": [["1", "3"], ["10", "7"]]}
        });
        let pins: BTreeMap<String, String> = [("tx".to_string(), "6".to_string())].into();
        let package: Vec<crate::fpga_pins::FpgaPin> = ["2", "3", "4", "10", "18", "21", "35", "6"]
            .iter()
            .map(|p| crate::fpga_pins::FpgaPin {
                pin: p.to_string(),
                function: (*p == "2").then(|| "IO_X".to_string()),
            })
            .collect();
        let b = board_pins(&resources, &pins, &package);
        let rows: Vec<_> = b
            .iter()
            .map(|b| (b.pin.as_str(), b.header.as_deref(), b.position.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("10", Some("pmod1"), Some("1")),
                ("6", Some("pmod1"), Some("2")),
                ("3", Some("pmod1"), Some("3")),
                ("21", Some("pmod4"), Some("7")),
                ("18", Some("pmod4"), Some("10")),
                ("2", None, None),
                ("35", None, None),
                ("4", None, None),
            ]
        );
        let six = &b[1];
        assert_eq!(six.on, ["uart.tx", "pmod1[2]"]);
        assert_eq!(six.port.as_deref(), Some("tx"));
        assert_eq!(six.io_standard.as_deref(), Some("LVCMOS33"));
        assert_eq!(b[4].on, ["switches[1]", "pmod4[10]"]);
        assert!(b[5].on.is_empty());
        assert_eq!(b[5].function.as_deref(), Some("IO_X"));
        assert_eq!(b[6].on, ["sys_clk"]);
    }

    #[test]
    fn ports_get_their_pin_and_the_board_clock() {
        let j = json!({"modules": {"top": {
            "ports": {
                "clk": {"direction": "input", "bits": [2]},
                "tx": {"direction": "output", "bits": [3]},
                "leds": {"direction": "output", "bits": [4, 5]}
            },
            "netnames": {
                "clk": {"hide_name": 0, "bits": [2]},
                "tx": {"hide_name": 0, "bits": [3]},
                "leds": {"hide_name": 0, "bits": [4, 5]},
                "free": {"hide_name": 0, "bits": [6]}
            }
        }}});
        let mut n = nets(&j, "top");
        let pins: BTreeMap<String, String> = [("clk", "35"), ("tx", "6"), ("free", "9")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let clocks: BTreeMap<String, f64> = [("35".to_string(), 12.0)].into();
        place(&mut n, "top", &pins, &clocks);
        let get = |p: &str| n.iter().find(|x| x.path == p).unwrap();
        assert_eq!(get("top.clk").pin.as_deref(), Some("35"));
        assert_eq!(get("top.clk").clock_mhz, Some(12.0));
        assert_eq!(get("top.tx").pin.as_deref(), Some("6"));
        assert_eq!(get("top.tx").clock_mhz, None);
        assert_eq!(get("top.leds").pin, None);
        assert_eq!(get("top.free").pin, None);
    }

    #[test]
    fn clock_candidates_follow_the_ides_order() {
        let j = json!({"modules": {"top": {
            "ports": {
                "btn": {"direction": "input", "bits": [2]},
                "sys_clk": {"direction": "input", "bits": [3]},
                "led": {"direction": "output", "bits": [4]}
            },
            "netnames": {
                "btn": {"hide_name": 0, "bits": [2]},
                "sys_clk": {"hide_name": 0, "bits": [3]},
                "led": {"hide_name": 0, "bits": [4]},
                "u_pll.clk_out": {"hide_name": 0, "bits": [5]},
                "aclock": {"hide_name": 0, "bits": [6]},
                "count": {"hide_name": 0, "bits": [7, 8]},
                "busy": {"hide_name": 0, "bits": [9]}
            }
        }}});
        let mut n = nets(&j, "top");
        let pins: BTreeMap<String, String> = [("sys_clk".to_string(), "35".to_string())].into();
        place(&mut n, "top", &pins, &[("35".to_string(), 12.0)].into());
        let c = clock_candidates(&n);
        let order: Vec<(&str, &str)> = c
            .iter()
            .map(|c| (c.net.as_str(), c.clock.as_str()))
            .collect();
        assert_eq!(
            order,
            [
                ("top.sys_clk", "sys_clk"),
                ("top.btn", "btn"),
                ("top.u_pll.clk_out", "top.u_pll.clk_out"),
                ("top.aclock", "top.aclock"),
                ("top.busy", "top.busy"),
                ("top.led", "top.led"),
            ]
        );
        assert_eq!(c[0].clock_mhz, Some(12.0));
        let count = n.iter().find(|x| x.path == "top.count").unwrap();
        assert_eq!(count.clock_name, None);
        assert!(clock_like("top.u.sys_clk") && clock_like("CLOCK") && !clock_like("top.aclock"));
    }

    #[test]
    fn the_clock_of_the_most_registers_comes_first_and_a_pll_pin_is_left_out() {
        // clk enters on the PLL's pin; the PLL's output, copied to clk_pll,
        // clocks a 2-bit count; btn is a register's input.
        let j = json!({"modules": {"top": {
            "ports": {
                "clk": {"direction": "input", "bits": [2]},
                "btn": {"direction": "input", "bits": [3]}
            },
            "cells": {
                "pll": {"type": "SB_PLL40_PAD",
                    "port_directions": {"PACKAGEPIN": "input", "PLLOUTCORE": "output"},
                    "connections": {"PACKAGEPIN": [2], "PLLOUTCORE": [5]}},
                "copy": {"type": "$_BUF_", "port_directions": {"A": "input", "Y": "output"},
                    "connections": {"A": [5], "Y": [6]}},
                "count": {"type": "$dff",
                    "port_directions": {"CLK": "input", "D": "input", "Q": "output"},
                    "connections": {"CLK": [6], "D": [3, 3], "Q": [7, 8]}}
            },
            "netnames": {
                "clk": {"hide_name": 0, "bits": [2]},
                "btn": {"hide_name": 0, "bits": [3]},
                "u_pll.clk_out": {"hide_name": 0, "bits": [5]},
                "clk_pll": {"hide_name": 0, "bits": [6]},
                "count": {"hide_name": 0, "bits": [7, 8]}
            }
        }}});
        let n = nets(&j, "top");
        let c = clock_candidates(&n);
        let order: Vec<(&str, usize)> = c.iter().map(|c| (c.net.as_str(), c.registers)).collect();
        assert_eq!(
            order,
            [("top.clk_pll", 2), ("top.u_pll.clk_out", 2), ("top.btn", 0)]
        );
        let get = |p: &str| n.iter().find(|x| x.path == p).unwrap();
        assert!(!get("top.clk").can_watch);
        assert_eq!(get("top.count").clocks, ["top.clk_pll"]);
        assert!(get("top.btn").clocks.is_empty());
        assert_eq!(
            get("top.clk_pll").clock_root.as_deref(),
            Some("top.clk_pll")
        );
        assert_eq!(
            get("top.u_pll.clk_out").clock_root.as_deref(),
            Some("top.clk_pll")
        );
    }

    #[test]
    fn uarts_in_the_boards_order() {
        let r = json!({
            "sys_clk": {"type": "clock", "pin": "35", "mhz": 12.0},
            "uart": {"type": "uart", "tx": "6", "rx": "4", "io_standard": "LVCMOS33"},
            "uart2": {"type": "uart", "tx": "9"}
        });
        let u = uarts(&r);
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].resource, "uart");
        assert_eq!(u[0].tx.as_deref(), Some("6"));
        assert_eq!(u[0].rx.as_deref(), Some("4"));
        assert_eq!(u[0].io_standard.as_deref(), Some("LVCMOS33"));
        assert_eq!(u[1].rx, None);
    }
}
