//! A debug build: build with debug_file, the engine's build with the
//! debugger inserted (docs/debugger.md, Build integration).
//!
//! 1. A yosys pre-pass on the user's sources flattens the design and
//!    exposes the debug file's nets as ports of the top module (`expose`,
//!    and `expose -cut` for nets the debugger drives), writing
//!    debug_src/design_debug.il. It's RTLIL, yosys's own format, read back
//!    as it was written: every attribute stays (such as an ECP5 PLL's loop
//!    filter settings, and `src`, so later warnings name the user's files),
//!    with no Verilog written and parsed again in between, so synthesis
//!    sees the same design as in a build without the debugger.
//! 2. The engine writes debug_src/debug_top.v (the design, the debugger and
//!    the override muxes), debug_src/debug.<ext> (the user's constraints
//!    plus the UART pins, in the family's format) and
//!    debug_src/logix_debugger.v.
//! 3. The engine's own build builds those into the build folder, and
//!    debug_map.json goes next to the bitstream.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::artifacts::{OperationInputs, Recorder};
use crate::catalog::{Toolchain, VariantChoice};
use crate::errors::{ActionCode, Category, Diagnostic, ToolError};
use crate::state::EngineState;
use crate::tools::Call;
use crate::tools::build as engine_build;

use super::config::{self, DebugConfig};
use super::protocol::{self, DebugMap, MapDrive, MapTestPoint, MapWatch};

/// The debugger's Verilog, written into each debug build.
const DEBUGGER_V: &str = include_str!("hdl/logix_debugger.v");

/// The pre-pass's design, in RTLIL: every attribute kept, and nothing
/// written and parsed again between the pre-pass and synthesis (`-selected`
/// leaves out the black boxes of the family's cells, which synthesis reads
/// itself).
const DESIGN_FILE: &str = "design_debug.il";
/// The folder in the build folder for the generated sources.
pub const GEN_FOLDER: &str = "debug_src";
/// The generated top module, and the debugger's UART ports.
pub const TOP: &str = "logix_debug_top";
/// The pre-pass's log, in GEN_FOLDER.
pub const PREPASS_LOG: &str = "prepass.log";
const TX_PORT: &str = "logix_debug_tx";
const RX_PORT: &str = "logix_debug_rx";

/// The debug build's request, from build's.
struct DebugBuildInput {
    board: String,
    board_variant: Option<VariantChoice>,
    custom_boards_folder: Option<String>,
    display_paths: Option<crate::display_paths::DisplayPaths>,
    top_module: String,
    source_folder: String,
    source_files: Vec<String>,
    constraint_file: String,
    debug_file: String,
    build_folder: String,
    defines: BTreeMap<String, String>,
    verbose: bool,
    verbose_synthesis: bool,
    verbose_pnr: bool,
    use_dsp: Option<bool>,
    disable_compression: bool,
    clocks: BTreeMap<String, crate::build::clocks::ClockTarget>,
}

/// A debug build's own result, build's debug.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugBuildInfo {
    /// The debug map, relative to the build folder: debug_map.json.
    pub debug_map: String,
    /// The build ID the debugger reports, 8 hex digits.
    pub build_id: String,
    /// The nets the debugger drives.
    pub drive: Vec<MapDrive>,
    /// The nets the debugger reads.
    pub watch: Vec<MapWatch>,
    /// The nets routed to board pins (test points).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_point: Vec<MapTestPoint>,
    /// The debugger's own share, synthesized alone.
    pub debugger: DebuggerUse,
}

/// The debugger's resources, from synthesizing it alone (an estimate:
/// placing it with the design can pack it a little differently).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebuggerUse {
    pub luts: u32,
    pub flip_flops: u32,
    /// Each as a share of the FPGA's LUTs and flip-flops (on iCE40, its
    /// logic cells, each of which has one of each), such as "8%": rounded
    /// up, so "0%" only when none. Omitted when the build didn't report
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub luts_percent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_flops_percent: Option<String>,
    /// For people, such as "The debugger uses about 460 LUTs (9%) and 250
    /// flip-flops (5%) of the FPGA's 5280 logic cells."
    pub report: String,
}

/// The FPGA's LUTs and flip-flops, from the engine build's resources.
#[derive(Clone, Copy)]
struct Capacity {
    luts: u64,
    flip_flops: u64,
}

fn capacity(toolchain: Toolchain, build: &Value) -> Option<Capacity> {
    let available = |name: &str| {
        build["resources"]
            .as_array()?
            .iter()
            .find(|r| r["name"] == name)?["available"]
            .as_u64()
            .filter(|&n| n > 0)
    };
    match toolchain {
        // ICESTORM_LC: one LUT and one flip-flop each.
        Toolchain::Ice40 => available("ICESTORM_LC").map(|n| Capacity {
            luts: n,
            flip_flops: n,
        }),
        Toolchain::Ecp5 => Some(Capacity {
            luts: available("TRELLIS_COMB")?,
            flip_flops: available("TRELLIS_FF")?,
        }),
        Toolchain::Gowin => Some(Capacity {
            luts: available("LUT4")?,
            flip_flops: available("DFF")?,
        }),
        Toolchain::Openxc7 => Some(Capacity {
            luts: available("SLICE_LUTX")?,
            flip_flops: available("SLICE_FFX")?,
        }),
    }
}

/// The toolchain's folder in yosys's share, such as ice40.
fn yosys_arch(toolchain: Toolchain) -> &'static str {
    match toolchain {
        Toolchain::Ice40 => "ice40",
        Toolchain::Ecp5 => "ecp5",
        Toolchain::Gowin => "gowin",
        Toolchain::Openxc7 => "xilinx",
    }
}

/// The toolchain's yosys cell library, such as +/ice40/cells_sim.v.
pub(crate) fn cells_sim(toolchain: Toolchain) -> String {
    format!("+/{}/cells_sim.v", yosys_arch(toolchain))
}

/// The family's yosys synth command, without -top, as the engine runs it.
fn synth_command(family: crate::catalog::Family) -> String {
    let toolchain = family.toolchain();
    let mut cmd = format!("synth_{}", yosys_arch(toolchain));
    if toolchain == Toolchain::Openxc7 {
        cmd.push_str(" -arch xc7");
    } else if let Some(f) = family.yosys_family() {
        cmd.push_str(&format!(" -family {f}"));
    }
    cmd
}

/// A share, rounded up as the engine's reports do: "0%" only for none.
fn percent(used: u32, total: u64) -> String {
    format!("{}%", (used as u64 * 100).div_ceil(total))
}

/// Builds `request` with the debugger from `debug_file` inserted.
pub async fn run(
    state: &EngineState,
    request: engine_build::BuildInput,
    debug_file: String,
    recorder: &engine_build::BuildRecorder,
    call: &Call,
) -> Result<engine_build::BuildOutput, ToolError> {
    let input = DebugBuildInput {
        board: request.board,
        board_variant: request.board_variant,
        custom_boards_folder: request.custom_boards_folder,
        display_paths: request.display_paths,
        top_module: request.top_module,
        source_folder: request.source_folder,
        source_files: request.source_files,
        constraint_file: request.constraint_file,
        debug_file,
        build_folder: request.build_folder,
        defines: request.defines,
        verbose: request.verbose,
        verbose_synthesis: request.verbose_synthesis,
        verbose_pnr: request.verbose_pnr,
        use_dsp: request.use_dsp,
        disable_compression: request.disable_compression,
        clocks: request.clocks,
    };
    // The request, checked as build checks it.
    engine_build::check_top_module(&input.top_module)?;
    engine_build::check_defines(&input.defines)?;
    let src = engine_build::check_source_folder(&input.source_folder)?;
    if input.source_files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    for f in &input.source_files {
        engine_build::check_source_file(&src, "source_files", f)?;
    }
    engine_build::check_source_file(&src, "constraint_file", &input.constraint_file)?;
    engine_build::check_source_file(&src, "debug_file", &input.debug_file)?;
    let out = engine_build::check_build_folder(&input.build_folder, &src)?;

    let config_text = read(&src.join(&input.debug_file), "the debug file")?;
    let config = config::parse(&config_text)
        .and_then(|c| in_top(c, &input.top_module))
        .map_err(|e| file_error(&input.debug_file, &e))?;

    state.ensure_packages(call).await?;
    let custom = crate::custom_boards::load(input.custom_boards_folder.as_deref())?;
    let board = crate::board::resolve(&input.board, &input.board_variant, &custom)?;
    let toolchain = board.fpga.family.toolchain();
    engine_build::check_constraint_extension(&board, &input.constraint_file)?;
    let pcf_text = read(&src.join(&input.constraint_file), "the constraint file")?;
    let pins = constraint_pins(toolchain, &pcf_text);
    let link = uplink(
        &config,
        &input.top_module,
        &board,
        &pins,
        &input.constraint_file,
    )?;
    let test_point_pins = test_point_pins(&config, &board, &pins, &link, &input.constraint_file)?;

    // The toolchain, as the engine's build gets it.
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

    let gen_dir = out.join(GEN_FOLDER);
    std::fs::create_dir_all(&gen_dir)
        .map_err(|e| ToolError::engine(format!("Can't create {}: {e}", gen_dir.display())))?;

    // When a step before the engine's build fails, the last build's outputs
    // go, as when that build fails: they aren't this design's.
    let stale = StaleOutputs(Some(&out));
    let inputs = OperationInputs {
        top_module: Some(input.top_module.clone()),
        constraint_file: Some(input.constraint_file.clone()),
        debug_file: Some(input.debug_file.clone()),
        defines: input.defines.clone(),
        ..OperationInputs::new(&board, &src, &input.source_files)
    };
    recorder
        .get_or_init(|| Recorder::build(&out, inputs))
        .begin();

    // 1. The pre-pass.
    let pin_ports = pin_ports(&config, &pins, &input.constraint_file)?;
    let mut nets: Vec<_> = unique_nets(&config)
        .into_iter()
        .filter(|(n, _)| !pin_ports.contains_key(n))
        .collect();
    // An internal clock, such as a PLL's output, is exposed like a watched
    // net, and the debugger can't drive the clock it runs on.
    if link.internal_clock {
        match nets.iter().find(|(n, _)| *n == link.clock) {
            Some((_, true)) => {
                return Err(in_setting(
                    file_error(
                        &input.debug_file,
                        &format!(
                            "The debug file drives its clock, {}: the debugger can't drive the clock it runs on.",
                            config.clock
                        ),
                    ),
                    "clock",
                ));
            }
            Some(_) => {}
            None => nets.push((link.clock.clone(), false)),
        }
    }
    let mut design = prepass(
        &input,
        &config_text,
        toolchain,
        &nets,
        &src,
        &gen_dir,
        &bin,
        call,
    )
    .await?;
    if link.internal_clock && design.widths.get(&link.clock) != Some(&1) {
        return Err(in_setting(
            file_error(
                &input.debug_file,
                &format!(
                    "The debug file's clock, {}, is {} bits: a clock is one bit.",
                    config.clock,
                    design.widths.get(&link.clock).copied().unwrap_or(0)
                ),
            ),
            "clock",
        ));
    }
    for pin in pin_ports.keys() {
        design.widths.insert(pin.clone(), 1);
    }
    design.pin_ports = pin_ports;

    // 2. The layout, the build ID and the generated files.
    let mut map = layout(&input, &config, &design, &link, &test_point_pins)?;
    let design_il = read(&gen_dir.join(DESIGN_FILE), "the pre-pass output")?;
    let mut hasher = Sha256::new();
    hasher.update(design_il.as_bytes());
    // The debugger's own Verilog too: a board with an older debugger must
    // not pass as this build.
    hasher.update(DEBUGGER_V.as_bytes());
    hasher.update(serde_json::to_string(&map).unwrap_or_default().as_bytes());
    let digest = hasher.finalize();
    let id = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]);
    map.build_id = format!("{id:08x}");
    map.panel = config.panel.clone();
    // The rows' colors, like the panel settings, after the build ID.
    for (m, c) in map.watch.iter_mut().zip(&config.watch) {
        m.color = c.color.map(|c| c.as_str().to_string());
    }
    for (m, c) in map.drive.iter_mut().zip(&config.drive) {
        m.color = c.color.map(|c| c.as_str().to_string());
    }

    let parts: Vec<Vec<String>> = config.watch.iter().map(|i| i.parts.clone()).collect();
    let out_parts: Vec<Vec<String>> = config.drive.iter().map(|o| o.parts.clone()).collect();
    let test_point_parts: Vec<Vec<String>> =
        config.test_point.iter().map(|t| t.parts.clone()).collect();
    let top_v = debug_top(
        &input.top_module,
        &design,
        &map,
        &parts,
        &out_parts,
        &test_point_parts,
        &link,
        id,
    );
    write(&gen_dir.join("debug_top.v"), &top_v)?;
    // The map names nets as the debug file does, from the top module.
    for i in &mut map.watch {
        if !i.net.starts_with(PIN_PREFIX) && i.members.is_empty() {
            i.net = format!("{}.{}", input.top_module, i.net);
        }
    }
    for o in &mut map.drive {
        if o.members.is_empty() {
            o.net = format!("{}.{}", input.top_module, o.net);
        }
    }
    for t in &mut map.test_point {
        if t.members.is_empty() {
            t.net = format!("{}.{}", input.top_module, t.net);
        }
    }
    write(&gen_dir.join("logix_debugger.v"), DEBUGGER_V)?;
    let mut constraints = format!(
        "{}\n{} Added by the debug build: the debugger's UART.\n{}",
        pcf_text.trim_end(),
        toolchain.constraint_comment(),
        uart_constraints(toolchain, &link)
    );
    if !map.test_point.is_empty() {
        let _ = writeln!(
            constraints,
            "{} Added by the debug build: the test points.",
            toolchain.constraint_comment()
        );
        for (port, pin, io) in test_point_ports(&map) {
            constraints.push_str(&pin_constraint(toolchain, &port, pin, io));
        }
    }
    let constraint_name = format!("debug.{}", toolchain.constraint_extension());
    write(&gen_dir.join(&constraint_name), &constraints)?;

    // 3. The engine's build of the generated files, which handles the last
    // build's outputs itself.
    stale.keep();
    let inner = engine_build::BuildInput {
        board: input.board.clone(),
        board_variant: input.board_variant.clone(),
        custom_boards_folder: input.custom_boards_folder.clone(),
        display_paths: input.display_paths.clone(),
        top_module: TOP.into(),
        source_folder: gen_dir.to_string_lossy().to_string(),
        source_files: vec![
            DESIGN_FILE.into(),
            "debug_top.v".into(),
            "logix_debugger.v".into(),
        ],
        constraint_file: constraint_name,
        build_folder: out.to_string_lossy().to_string(),
        defines: BTreeMap::new(),
        verbose: input.verbose,
        verbose_synthesis: input.verbose_synthesis,
        verbose_pnr: input.verbose_pnr,
        lint: false,
        debug_file: None,
        use_dsp: input.use_dsp,
        disable_compression: input.disable_compression,
        check_clocks: false,
        warnings_as_errors: false,
        clocks: input.clocks.clone(),
    };
    let mut build = match Box::pin(engine_build::run_recorded(state, inner, recorder, call)).await {
        Ok(build) => build,
        Err(err) => {
            let Some(short) = out_of_room(&err) else {
                return Err(err);
            };
            let debugger =
                debugger_use(board.fpga.family, &map, &link, &gen_dir, &bin, call, None).await;
            let stat =
                std::fs::read_to_string(gen_dir.join("debugger_stat.txt")).unwrap_or_default();
            return Err(doesnt_fit(
                err,
                toolchain,
                &short,
                &debugger,
                ram_blocks(toolchain, &stat),
            ));
        }
    };
    let value = serde_json::to_value(&build).unwrap_or_default();

    write(
        &out.join(protocol::MAP_FILE),
        &(serde_json::to_string_pretty(&map).unwrap_or_default() + "\n"),
    )?;
    let debugger = debugger_use(
        board.fpga.family,
        &map,
        &link,
        &gen_dir,
        &bin,
        call,
        capacity(toolchain, &value),
    )
    .await;
    // Its share goes into the build's live output too, so every host's
    // build log says it (R10; the user's decision, 2026-12-05).
    call.output.message(&debugger.report);

    // The design's own files are the ones checked, as for a normal build.
    build.checked_files = super::super::tools::checked_files(
        &src,
        &input.source_files,
        &[&input.constraint_file, &input.debug_file],
    );
    build.debug = Some(DebugBuildInfo {
        debug_map: protocol::MAP_FILE.into(),
        build_id: map.build_id.clone(),
        watch: map.watch,
        drive: map.drive,
        test_point: map.test_point,
        debugger,
    });
    Ok(build)
}

/// Deletes the last build's outputs when dropped, unless told to keep them.
struct StaleOutputs<'a>(Option<&'a Path>);

impl StaleOutputs<'_> {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for StaleOutputs<'_> {
    fn drop(&mut self) {
        if let Some(folder) = self.0
            && let Err(e) = crate::build::delete_outputs(folder)
        {
            log::warn!("{}", e.message);
        }
    }
}

/// What a path to a package pin starts with: pin.18 is the pin the
/// constraint file puts at 18.
const PIN_PREFIX: &str = "pin.";

/// For each watched pin.<pin>, the top-level port bit the constraint file
/// puts on that pin, as a Verilog expression such as sw[0].
fn pin_ports(
    config: &DebugConfig,
    pins: &BTreeMap<String, String>,
    pcf_name: &str,
) -> Result<BTreeMap<String, String>, ToolError> {
    let mut out = BTreeMap::new();
    for part in config.watch.iter().flat_map(|i| &i.parts) {
        let Some(pin) = part.strip_prefix(PIN_PREFIX) else {
            continue;
        };
        let port = pins
            .iter()
            .find(|(_, p)| p.as_str() == pin)
            .map(|(port, _)| port.clone())
            .ok_or_else(|| {
                in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "{part}: {pcf_name} puts no port on pin {pin}. A pin path reads the port the constraint file places there."
                        ),
                    ),
                    "nets",
                )
            })?;
        let expr = match port.split_once('[') {
            Some((base, bit)) => format!("{}[{bit}", vid(base)),
            None => vid(&port),
        };
        out.insert(part.clone(), expr);
    }
    Ok(out)
}

/// The debug file's nets without the top module's name, which every path
/// starts with (main.u_ctrl.state), as the pre-pass names them
/// (u_ctrl.state). Host names default to the whole path.
fn in_top(mut config: DebugConfig, top: &str) -> Result<DebugConfig, String> {
    if top == "pin" {
        return Err(
            "The top module is called pin, which debug paths use for package pins (pin.18): rename the top module to debug it."
                .into(),
        );
    }
    for p in config.drive.iter().flat_map(|o| &o.parts) {
        if p.starts_with(PIN_PREFIX) {
            return Err(format!(
                "{p}: version 1 reads pins but can't drive them. Drive an internal net instead."
            ));
        }
    }
    let strip = |net: &mut String, name: &mut Option<String>| -> Result<(), String> {
        if net.starts_with(PIN_PREFIX) {
            name.get_or_insert_with(|| net.clone());
            return Ok(());
        }
        let rest = net
            .strip_prefix(top)
            .and_then(|r| r.strip_prefix('.'))
            .filter(|r| !r.is_empty())
            .ok_or_else(|| {
                format!(
                    "The net {net:?} must start with the top module's name, {top}: write {top}.{net}."
                )
            })?;
        let rest = rest.to_string();
        name.get_or_insert_with(|| net.clone());
        *net = rest;
        Ok(())
    };
    for i in &mut config.watch {
        if i.is_list() {
            for p in &mut i.parts {
                strip(p, &mut None)?;
            }
        } else {
            strip(&mut i.net, &mut i.name)?;
            i.parts = vec![i.net.clone()];
        }
    }
    for o in &mut config.drive {
        if o.is_list() {
            for p in &mut o.parts {
                strip(p, &mut None)?;
            }
        } else {
            strip(&mut o.net, &mut o.name)?;
            o.parts = vec![o.net.clone()];
        }
    }
    for t in &mut config.test_point {
        if matches!(t.spec, config::NetSpec::List(_)) {
            for p in &mut t.parts {
                strip(p, &mut None)?;
            }
        } else {
            strip(&mut t.net, &mut t.name)?;
            t.parts = vec![t.net.clone()];
        }
    }
    Ok(config)
}

// --- The uplink -------------------------------------------------------------

struct Link {
    /// The clock as the pre-pass names it: a top-level port (sys_clk), or
    /// an internal net's path without the top module (u_pll.clk_out).
    clock: String,
    /// Whether the clock is an internal net rather than a port on a pin.
    internal_clock: bool,
    tx: String,
    rx: String,
    /// The board's UART resource the pins come from: the one uplink names,
    /// or, with neither resource nor pins, the board's first UART. None for
    /// pins given in the debug file.
    resource: Option<String>,
    /// The pins' I/O standard, such as LVCMOS33, when the catalog's UART
    /// gives one.
    io_standard: Option<String>,
    baud: u32,
    clock_mhz: f64,
    clks_per_bit: u32,
}

/// The error for a design whose ports sit on the debugger's UART pins
/// (Q6: version 1 can't share the UART), naming every such port, with the
/// choose_debug_uart action and the ports in data.ports, so a host can ask
/// for another UART, each port's pin in data.pins, and the UART's pins in
/// data.tx and data.rx, and each port's role on the UART (TX or RX) in
/// data.roles. None when no port is on them.
fn uart_conflict(pins: &BTreeMap<String, String>, tx: &str, rx: &str) -> Option<ToolError> {
    let mut on: Vec<(&String, &String)> = pins
        .iter()
        .filter(|(_, pin)| pin.as_str() == tx || pin.as_str() == rx)
        .collect();
    on.sort_by_key(|(_, pin)| pin.as_str() != tx);
    if on.is_empty() {
        return None;
    }
    let placed: Vec<String> = on
        .iter()
        .map(|(port, pin)| {
            let role = if pin.as_str() == tx { "TX" } else { "RX" };
            format!("{role} pin {pin} ({port})")
        })
        .collect();
    let ports: Vec<&String> = on.iter().map(|(port, _)| *port).collect();
    let port_pins: BTreeMap<&String, &String> = on.iter().copied().collect();
    let roles: BTreeMap<&String, &str> = on
        .iter()
        .map(|(port, pin)| (*port, if pin.as_str() == tx { "TX" } else { "RX" }))
        .collect();
    let message = format!(
        "The debugger's UART pins are already used by the design: {}. Remove them from the design, or choose another UART for the debugger.",
        join_and(&placed),
    );
    Some(
        ToolError::new(Category::Design, message)
            .with_action(
                ActionCode::ChooseDebugUart,
                "Remove the design's ports on the debugger's UART pins, or choose another UART for the debugger (uplink's tx and rx), such as a USB serial adapter's.",
            )
            .for_people("Remove the design's ports on the debugger's UART pins, or choose another UART for the debugger, such as a USB serial adapter's.")
            .with_data("ports", ports)
            .with_data("pins", port_pins)
            .with_data("roles", roles)
            .with_data("tx", tx)
            .with_data("rx", rx),
    )
}

/// "a", "a and b", "a, b and c".
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The UART's pins and speed, and the clock's frequency, checked.
fn uplink(
    config: &DebugConfig,
    top: &str,
    board: &crate::board::ResolvedBoard,
    pins: &BTreeMap<String, String>,
    pcf_name: &str,
) -> Result<Link, ToolError> {
    let resources = serde_json::to_value(&board.resources).unwrap_or_default();
    let of_type = |t: &str| {
        resources
            .as_object()
            .and_then(|m| m.values().find(|r| r["type"] == t).cloned())
    };
    let up = &config.uplink;
    let mut io_standard = None;
    let uarts: Vec<String> = resources
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(_, r)| r["type"] == "uart")
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    // Decided (2026-12-06): with neither resource nor pins, the debugger
    // uses the board's first resource of type uart, whatever its name.
    let resource = match (&up.resource, &up.tx) {
        (Some(name), _) => Some(name.clone()),
        (None, None) => match uarts.first() {
            Some(first) => Some(first.clone()),
            None => {
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "{} has no UART in the catalog: give the debugger's tx and rx pins in uplink.",
                            board.name
                        ),
                    ),
                    "uplink",
                ));
            }
        },
        (None, Some(_)) => None,
    };
    let (tx, rx) = match &resource {
        Some(name) => {
            let known = if uarts.is_empty() {
                format!(
                    "{} has no UART in the catalog: give tx and rx pins instead",
                    board.name
                )
            } else {
                format!("{}'s UARTs: {}", board.name, uarts.join(", "))
            };
            let r = &resources[name.as_str()];
            if r.is_null() {
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "uplink.resource {name:?} isn't a resource of {}. {known}.",
                            board.name
                        ),
                    ),
                    "uplink",
                ));
            }
            if r["type"] != "uart" {
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "uplink.resource {name:?} is of type {}, not uart. {known}.",
                            r["type"].as_str().unwrap_or("resource")
                        ),
                    ),
                    "uplink",
                ));
            }
            let pin = |f: &str| r[f].as_str().map(str::to_string);
            io_standard = pin("io_standard");
            match (pin("tx"), pin("rx")) {
                (Some(tx), Some(rx)) => (tx, rx),
                _ => {
                    return Err(in_setting(
                        ToolError::request(format!(
                            "The catalog's {name} on {} lacks its tx or rx pin: give tx and rx instead.",
                            board.name
                        )),
                        "uplink",
                    ));
                }
            }
        }
        None => (
            up.tx.clone().unwrap_or_default(),
            up.rx.clone().unwrap_or_default(),
        ),
    };
    let baud = up.baud.unwrap_or(115_200);
    if tx == rx {
        return Err(in_setting(
            ToolError::request("uplink.tx and uplink.rx are the same pin."),
            "uplink",
        ));
    }
    // Decided (Q6): the design can't use the debugger's UART pins.
    if let Some(e) = uart_conflict(pins, &tx, &rx) {
        return Err(e);
    }
    // The clock: a top-level port (sys_clk, or main.sys_clk), whose
    // frequency the catalog gives when it's on the board's clock pin, or an
    // internal net by its path from the top module (main.u_pll.clk_out),
    // whose frequency the debug file gives.
    let (clock, path) = match config.clock.split_once('.') {
        Some((first, rest)) => {
            if first != top || rest.is_empty() {
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "The debug file's clock {:?} must be a top-level port, such as sys_clk, or a net's path starting with the top module's name, {top}, such as {top}.u_pll.clk_out.",
                            config.clock
                        ),
                    ),
                    "clock",
                ));
            }
            (rest.to_string(), true)
        }
        None => (config.clock.clone(), false),
    };
    let (internal_clock, clock_mhz) = match pins.get(&clock) {
        Some(clock_pin) => {
            let board_clock = of_type("clock")
                .filter(|c| c["pin"].as_str() == Some(clock_pin.as_str()))
                .and_then(|c| c["mhz"].as_f64());
            match (config.clock_mhz, board_clock) {
                (Some(m), _) | (None, Some(m)) => (false, m),
                (None, None) => {
                    return Err(in_setting(
                        ToolError::request(format!(
                            "The clock {} is on pin {clock_pin}, which isn't the board's clock in the catalog: give its frequency as clock_mhz in the debug file.",
                            config.clock
                        )),
                        "clock",
                    ));
                }
            }
        }
        None if !path => {
            return Err(in_setting(
                ToolError::new(
                    Category::Design,
                    format!(
                        "The debug file's clock {:?} isn't a port in {pcf_name}: name the design's clock input, or an internal clock by its path, such as {top}.u_pll.clk_out.",
                        config.clock
                    ),
                ),
                "clock",
            ));
        }
        None => match config.clock_mhz {
            Some(m) => (true, m),
            None => {
                return Err(in_setting(
                    ToolError::request(format!(
                        "The clock {} is an internal net: give its frequency as clock_mhz in the debug file.",
                        config.clock
                    )),
                    "clock",
                ));
            }
        },
    };
    let ratio = clock_mhz * 1e6 / baud as f64;
    let clks_per_bit = ratio.round() as u32;
    let off = (ratio - clks_per_bit as f64).abs() / ratio;
    if clks_per_bit < 8 || off > 0.02 {
        return Err(in_setting(
            ToolError::request(format!(
                "A {clock_mhz} MHz clock can't make {baud} baud closely enough: choose another baud in uplink."
            )),
            "uplink",
        ));
    }
    Ok(Link {
        resource,
        clock,
        internal_clock,
        tx,
        rx,
        io_standard,
        baud,
        clock_mhz,
        clks_per_bit,
    })
}

/// Port to pin, from the toolchain's constraint file.
pub(crate) fn constraint_pins(toolchain: Toolchain, text: &str) -> BTreeMap<String, String> {
    match toolchain {
        Toolchain::Ecp5 => lpf_pins(text),
        Toolchain::Gowin => cst_pins(text),
        Toolchain::Openxc7 => xdc_pins(text),
        Toolchain::Ice40 => pcf_pins(text),
    }
}

/// The constraints that put the debugger's UART on its pins, in the
/// toolchain's format.
fn uart_constraints(toolchain: Toolchain, link: &Link) -> String {
    [(TX_PORT, &link.tx), (RX_PORT, &link.rx)]
        .into_iter()
        .map(|(port, pin)| pin_constraint(toolchain, port, pin, link.io_standard.as_deref()))
        .collect()
}

/// The constraint that puts a port on a pin, with its I/O standard if
/// any, in the toolchain's format.
fn pin_constraint(toolchain: Toolchain, port: &str, pin: &str, io: Option<&str>) -> String {
    let mut out = String::new();
    match toolchain {
        Toolchain::Ecp5 => {
            let _ = writeln!(out, "LOCATE COMP \"{port}\" SITE \"{pin}\";");
            if let Some(io) = io {
                let _ = writeln!(out, "IOBUF PORT \"{port}\" IO_TYPE={io};");
            }
        }
        Toolchain::Gowin => {
            let _ = writeln!(out, "IO_LOC \"{port}\" {pin};");
            if let Some(io) = io {
                let _ = writeln!(out, "IO_PORT \"{port}\" IO_TYPE={io};");
            }
        }
        Toolchain::Openxc7 => {
            let _ = writeln!(out, "set_property PACKAGE_PIN {pin} [get_ports {port}]");
            if let Some(io) = io {
                let _ = writeln!(out, "set_property IOSTANDARD {io} [get_ports {port}]");
            }
        }
        Toolchain::Ice40 => {
            let _ = writeln!(out, "set_io {port} {pin}");
        }
    }
    out
}

// --- Test points -------------------------------------------------------------------

/// A test point's pins, most significant bit first, and their I/O standard.
struct TestPointPins {
    pins: Vec<String>,
    io_standard: Option<String>,
}

/// The prefix of the debug top's test point ports, one per pin: logix_test_point_0 and on.
const TEST_POINT_PORT: &str = "logix_test_point_";

/// Each test point pin's port, pin and I/O standard, in the map's order.
/// Ports are numbered by bit, over every test point's bits; a bit without a
/// pin (an empty entry) has none.
fn test_point_ports(map: &DebugMap) -> Vec<(String, &str, Option<&str>)> {
    map.test_point
        .iter()
        .flat_map(|t| {
            t.pins
                .iter()
                .map(|p| (p.as_str(), t.io_standard.as_deref()))
        })
        .enumerate()
        .filter(|(_, (pin, _))| !pin.is_empty())
        .map(|(k, (pin, io))| (format!("{TEST_POINT_PORT}{k}"), pin, io))
        .collect()
}

/// The FPGA pins of a board resource: every pin it names (pin, pins, tx,
/// rx, an RGB LED's red, green and blue, a header's positions, and so on).
fn resource_pins(r: &serde_json::Value) -> Vec<String> {
    pin_labels("", r).into_iter().map(|(_, pin)| pin).collect()
}

/// A resource's fields that hold no FPGA pins: text for people and settings.
const NOT_PINS: [&str; 13] = [
    "type",
    "source",
    "user_notes",
    "maintainer_notes",
    "ai_hints",
    "requires",
    "grid",
    "io_standard",
    "active",
    "mhz",
    "usb_interface",
    "label",
    "type_label",
];

/// Every FPGA pin a board resource named `name` names, each with its label:
/// `name` for its `pin`, `name[3]` for the third of its `pins` (from 1, as
/// a header's pins are counted) or its header position 3, `name.tx` for
/// another field (`name.colors.red` deeper). A header's positions give
/// only their `pin`, not their power or board nets.
pub(crate) fn pin_labels(name: &str, r: &serde_json::Value) -> Vec<(String, String)> {
    fn walk(v: &serde_json::Value, label: String, out: &mut Vec<(String, String)>) {
        match v {
            serde_json::Value::String(s) => out.push((label, s.clone())),
            serde_json::Value::Array(a) => a
                .iter()
                .enumerate()
                .for_each(|(i, x)| walk(x, format!("{label}[{}]", i + 1), out)),
            serde_json::Value::Object(o) => o
                .iter()
                .for_each(|(k, x)| walk(x, format!("{label}.{k}"), out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let Some(o) = r.as_object() else {
        return out;
    };
    for (k, v) in o {
        match k.as_str() {
            k if NOT_PINS.contains(&k) => {}
            "pin" => walk(v, name.to_string(), &mut out),
            "pins" => walk(v, name.to_string(), &mut out),
            "positions" => {
                for (pos, p) in v.as_object().into_iter().flatten() {
                    if let Some(pin) = p["pin"].as_str() {
                        out.push((format!("{name}[{pos}]"), pin.to_string()));
                    }
                }
            }
            _ => walk(v, format!("{name}.{k}"), &mut out),
        }
    }
    out
}

/// Each test point's pins, checked: free (not in the constraint file, nor the
/// debugger's UART), with their I/O standard: the test point's own, or the board
/// resource's that has its first pin.
fn test_point_pins(
    config: &DebugConfig,
    board: &crate::board::ResolvedBoard,
    pins: &BTreeMap<String, String>,
    link: &Link,
    pcf_name: &str,
) -> Result<Vec<TestPointPins>, ToolError> {
    let resources = serde_json::to_value(&board.resources).unwrap_or_default();
    let mut out = Vec::new();
    for t in &config.test_point {
        let name = t.name.as_deref().unwrap_or(&t.net);
        let list: Vec<String> = t.pins().iter().map(|p| p.trim().to_string()).collect();
        for pin in list.iter().filter(|p| !p.is_empty()) {
            let busy = |why: String| {
                Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "test point {name}: pin {pin} {why}: give the test point a free pin, such as one on a header."
                        ),
                    ),
                    "test_point",
                ))
            };
            if let Some((port, _)) = pins.iter().find(|(_, p)| *p == pin) {
                return busy(format!("is the design's {port} in {pcf_name}"));
            }
            if *pin == link.tx || *pin == link.rx {
                return busy("is the debugger's UART".into());
            }
        }
        let io_standard = t.io_standard.clone().or_else(|| {
            resources.as_object().and_then(|m| {
                m.values()
                    .find(|r| {
                        let first = list.iter().find(|p| !p.is_empty());
                        resource_pins(r).iter().any(|p| Some(p) == first)
                    })
                    .and_then(|r| r["io_standard"].as_str().map(str::to_string))
            })
        });
        out.push(TestPointPins {
            pins: list,
            io_standard,
        });
    }
    Ok(out)
}

/// Port to pin, from a .lpf's LOCATE COMP statements, such as
/// LOCATE COMP "led[0]" SITE "A11"; (statements end at ;, comments start
/// with # or //).
pub fn lpf_pins(text: &str) -> BTreeMap<String, String> {
    let code: String = text
        .lines()
        .map(|l| {
            let l = l.split('#').next().unwrap_or("");
            l.split("//").next().unwrap_or("")
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut pins = BTreeMap::new();
    for statement in code.split(';') {
        let words: Vec<String> = statement
            .split_whitespace()
            .map(|w| w.trim_matches('"').to_string())
            .collect();
        let is = |i: usize, w: &str| words.get(i).is_some_and(|x| x.eq_ignore_ascii_case(w));
        if is(0, "LOCATE")
            && is(1, "COMP")
            && is(3, "SITE")
            && let Some(pin) = words.get(4)
        {
            pins.insert(words[2].clone(), pin.clone());
        }
    }
    pins
}

/// Port to pin, from a .cst's IO_LOC statements, such as
/// IO_LOC "led[0]" 10; (statements end at ;, comments start with //).
pub fn cst_pins(text: &str) -> BTreeMap<String, String> {
    let code: String = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ");
    let mut pins = BTreeMap::new();
    for statement in code.split(';') {
        let words: Vec<String> = statement
            .split_whitespace()
            .map(|w| w.trim_matches('"').to_string())
            .collect();
        if words
            .first()
            .is_some_and(|w| w.eq_ignore_ascii_case("IO_LOC"))
            && let [_, port, pin, ..] = words.as_slice()
        {
            pins.insert(port.clone(), pin.clone());
        }
    }
    pins
}

/// Port to pin, from a .xdc's PACKAGE_PIN properties, in either form:
/// set_property PACKAGE_PIN E3 [get_ports sys_clk] or
/// set_property -dict { PACKAGE_PIN E3 IOSTANDARD LVCMOS33 } [get_ports { sys_clk }]
/// (comments start with #; braces and quotes around names are dropped).
pub fn xdc_pins(text: &str) -> BTreeMap<String, String> {
    // A name without the brackets, braces, quotes and ; around it, keeping
    // its own index brackets, as in led[0].
    fn name(word: &str) -> String {
        let mut w = word.trim_end_matches(';').to_string();
        while w.ends_with(']') && w.matches(']').count() > w.matches('[').count() {
            w.pop();
        }
        w.trim_matches(|c| c == '{' || c == '}' || c == '"')
            .to_string()
    }
    let mut pins = BTreeMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let words: Vec<String> = line
            .split_whitespace()
            .map(name)
            .filter(|w| !w.is_empty())
            .collect();
        if words.first().map(String::as_str) != Some("set_property") {
            continue;
        }
        let after = |key: &str| {
            let i = words
                .iter()
                .position(|w| w.trim_start_matches('[').eq_ignore_ascii_case(key))?;
            words.get(i + 1)
        };
        if let (Some(pin), Some(port)) = (after("PACKAGE_PIN"), after("get_ports")) {
            pins.insert(port.clone(), pin.clone());
        }
    }
    pins
}

/// Port to pin, from a .pcf's set_io lines.
pub fn pcf_pins(text: &str) -> BTreeMap<String, String> {
    let mut pins = BTreeMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() != Some(&"set_io") {
            continue;
        }
        let rest: Vec<&str> = words[1..]
            .iter()
            .copied()
            .filter(|w| !w.starts_with('-'))
            .collect();
        if let [port, pin, ..] = rest.as_slice() {
            pins.insert(port.to_string(), pin.to_string());
        }
    }
    pins
}

// --- The pre-pass -----------------------------------------------------------

/// Every net the file names, once, with whether the debugger drives it.
fn unique_nets(config: &DebugConfig) -> Vec<(String, bool)> {
    let mut nets: Vec<(String, bool)> = Vec::new();
    for p in config.watch.iter().flat_map(|i| &i.parts) {
        if !nets.iter().any(|(n, _)| n == p) {
            nets.push((p.clone(), false));
        }
    }
    for o in &config.drive {
        for p in &o.parts {
            match nets.iter_mut().find(|(n, _)| n == p) {
                Some((_, d)) => *d = true,
                None => nets.push((p.clone(), true)),
            }
        }
    }
    // A test point reads its net, as watch does.
    for p in config.test_point.iter().flat_map(|t| &t.parts) {
        if !nets.iter().any(|(n, _)| n == p) {
            nets.push((p.clone(), false));
        }
    }
    nets
}

/// A top-level port of the design after the pre-pass.
#[derive(Debug, Clone)]
struct Port {
    name: String,
    direction: String,
    width: usize,
    /// Its declared range, such as "[3:0] ", or "" for one bit.
    range: String,
}

struct Design {
    /// The top module's own ports, as the user's top declares them.
    ports: Vec<Port>,
    /// Widths of the nets the file names.
    widths: BTreeMap<String, usize>,
    /// The watched pin.<pin>s' port bits (pin_ports).
    pin_ports: BTreeMap<String, String>,
}

/// A yosys select pattern for a net. Brackets are wildcards in patterns, so
/// they become ?, and the count check catches any other match.
fn pattern(net: &str) -> String {
    format!("w:{}", net.replace(['[', ']'], "?"))
}

/// The yosys commands that read a design's modules (its files are yosys's
/// arguments) and flatten it, with each of the nets `buffered` (patterns)
/// apart from what sets it: a net set by a plain connection, to a constant
/// (`wire en = 1'b0;`) or another net, gets a buffer cell. `expose -cut`
/// needs a driver cell to cut at, and would otherwise move the net's loads
/// onto the constant.
///
/// The buffers go in before proc turns the `always` blocks into cells: proc
/// follows plain connections, so a register that reads such a net
/// (`go_d <= en;`) would get the constant itself, and never see the
/// debugger's value. That needs the design flattened first, for nets inside
/// submodules. proc is given as its own passes, in its order, for buffers
/// between proc_dlatch, which connects the nets of `always @*` blocks, and
/// proc_dff, which would follow those. No opt_expr and no opt_clean either:
/// they too put a constant into a net's loads. Synthesis optimizes later.
pub(crate) fn read_design(toolchain: Toolchain, top: &str, buffered: &[String]) -> String {
    let insbuf = if buffered.is_empty() {
        String::new()
    } else {
        format!("insbuf {}; ", buffered.join(" "))
    };
    format!(
        "read_verilog -lib {cells}; hierarchy -top {top}; flatten; {insbuf}\
         proc_clean; proc_rmdead; proc_prune; proc_init; proc_arst; proc_rom; proc_mux; \
         proc_dlatch; {insbuf}proc_dff; proc_memwr; proc_clean; ",
        cells = cells_sim(toolchain),
    )
}

#[allow(clippy::too_many_arguments)]
async fn prepass(
    input: &DebugBuildInput,
    config_text: &str,
    toolchain: Toolchain,
    nets: &[(String, bool)],
    src: &Path,
    gen_dir: &Path,
    bin: &Path,
    call: &Call,
) -> Result<Design, ToolError> {
    let q = |p: &Path| format!("\"{}\"", p.to_string_lossy());
    let cuts: Vec<String> = nets
        .iter()
        .filter(|(_, d)| *d)
        .map(|(n, _)| pattern(n))
        .collect();
    let mut script = format!(
        "{design}select {top}; write_json -selected {pre}; select -clear; ",
        design = read_design(toolchain, &input.top_module, &cuts),
        top = input.top_module,
        pre = q(&gen_dir.join("pre.json"))
    );
    for (net, _) in nets {
        let _ = write!(script, "select -assert-count 1 {}; ", pattern(net));
    }
    let reads: Vec<String> = nets.iter().map(|(n, _)| pattern(n)).collect();
    let _ = write!(script, "expose {}; ", reads.join(" "));
    if !cuts.is_empty() {
        let _ = write!(script, "expose -cut {}; ", cuts.join(" "));
    }
    let _ = write!(
        script,
        "opt_clean; write_rtlil -selected {il}; select {top}; write_json -selected {post}",
        il = q(&gen_dir.join(DESIGN_FILE)),
        top = input.top_module,
        post = q(&gen_dir.join("post.json"))
    );
    let mut args: Vec<OsString> = vec![
        "-l".into(),
        gen_dir.join(PREPASS_LOG).into(),
        "-p".into(),
        script.into(),
        "-DSYNTHESIZE".into(),
        // Lets a design differ in debug builds.
        "-DLOGIX_DEBUG".into(),
    ];
    if !input.verbose {
        args.insert(0, "-q".into());
    }
    for (name, value) in &input.defines {
        args.push(format!("-D{name}={value}").into());
    }
    args.extend(input.source_files.iter().map(OsString::from));
    let program = crate::commands::program_in(bin, "yosys");
    let run = crate::runner::run_tool(&program, &args, src, bin, &call.cancel)
        .await
        .map_err(|e| match e {
            crate::runner::RunError::Cancelled => {
                ToolError::cancelled("The debug build was cancelled.")
            }
            crate::runner::RunError::Spawn(e) => ToolError::setup(format!("Can't run yosys: {e}")),
        })?;
    if !run.status.success() {
        return Err(prepass_error(&run.output, nets, input, src));
    }

    let pre = read_json(&gen_dir.join("pre.json"))?;
    let post = read_json(&gen_dir.join("post.json"))?;
    let top = &input.top_module;
    // Nets only the FPGA's pins may take, refused here rather than by the
    // place and route, in the debug file's terms.
    let pre_top = &pre["modules"][top];
    for (net, _) in nets {
        let bits = &pre_top["netnames"][net]["bits"];
        if let Some(why) = crate::debug::pads::unreachable(pre_top, bits, top) {
            let full = format!("{top}.{net}");
            let quoted = format!("\"{full}\"");
            let line = config_text
                .lines()
                .position(|l| l.contains(&quoted))
                .map_or(1, |i| i as u32 + 1);
            let message = format!("The debugger can't watch or drive {full}. {why}");
            let mut err = ToolError::new(
                Category::Design,
                format!("{}: {message} (at line {line}).", input.debug_file),
            );
            err.diagnostics = vec![diagnostic(&input.debug_file, line, &message)];
            return Err(in_setting(err, "nets"));
        }
    }
    let own: Vec<String> = pre["modules"][top]["ports"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let module = &post["modules"][top];
    let port = |name: &str| -> Option<Port> {
        let p = &module["ports"][name];
        let direction = p["direction"].as_str()?.to_string();
        let width = p["bits"].as_array()?.len();
        let n = &module["netnames"][name];
        let offset = n["offset"].as_u64().unwrap_or(0) as usize;
        let upto = n["upto"].as_u64() == Some(1);
        let range = if width == 1 && offset == 0 {
            String::new()
        } else if upto {
            format!("[{}:{}] ", offset, offset + width - 1)
        } else {
            format!("[{}:{}] ", offset + width - 1, offset)
        };
        Some(Port {
            name: name.to_string(),
            direction,
            width,
            range,
        })
    };
    let ports: Vec<Port> = own.iter().filter_map(|n| port(n)).collect();
    let mut widths = BTreeMap::new();
    for &(ref net, drives) in nets {
        let is_port = own.contains(net);
        if is_port && drives {
            return Err(in_setting(
                ToolError::new(
                    Category::Design,
                    format!(
                        "The debug file drives {}.{net}, a port of the top module: version 1 can drive internal nets only.",
                        input.top_module
                    ),
                ),
                "nets",
            ));
        }
        let found = port(net).filter(|p| is_port || p.direction == "output");
        // A cut net must keep its driver: had the cut put the net's loads
        // on its driver's side, the two ports would share their bits.
        let bits = |name: &str| module["ports"][name]["bits"].clone();
        let cut_ok = !drives
            || (port(&format!("{net}.i")).is_some() && bits(net) != bits(&format!("{net}.i")));
        // A driven net must still reach something, or the debugger would
        // drive nothing.
        if drives && cut_ok && !used(module, &bits(&format!("{net}.i")), &format!("{net}.i")) {
            return Err(in_setting(
                ToolError::new(
                    Category::Design,
                    format!(
                        "Nothing in the design uses {}.{net}, so driving it would change nothing: debug a net the design reads.",
                        input.top_module
                    ),
                ),
                "nets",
            ));
        }
        // A driven net needs a value of its own for when it is released.
        if drives && cut_ok && !driven(module, &bits(net)) {
            return Err(in_setting(
                ToolError::new(
                    Category::Design,
                    format!(
                        "Nothing in the design drives {}.{net}, so released it would have no value. Give it one for the debugger to override, such as `wire {net} = 1'b0;`.",
                        input.top_module
                    ),
                ),
                "nets",
            ));
        }
        match found {
            Some(p) if cut_ok => {
                widths.insert(net.clone(), p.width);
            }
            _ => {
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "The pre-pass couldn't expose {}.{net}. It may have no driver or be a constant: debug another net.",
                            input.top_module
                        ),
                    ),
                    "nets",
                ));
            }
        }
    }
    Ok(Design {
        ports,
        widths,
        pin_ports: BTreeMap::new(),
    })
}

/// True when a cell, or a port other than `own`, reads any of `bits`.
fn used(module: &Value, bits: &Value, own: &str) -> bool {
    let Some(bits) = bits.as_array() else {
        return false;
    };
    let wanted: Vec<&Value> = bits.iter().filter(|b| b.is_number()).collect();
    let hit = |v: &Value| {
        v.as_array()
            .is_some_and(|list| list.iter().any(|b| wanted.contains(&b)))
    };
    let in_cells = module["cells"].as_object().is_some_and(|cells| {
        cells.values().any(|c| {
            c["connections"]
                .as_object()
                .is_some_and(|conns| conns.values().any(hit))
        })
    });
    let in_ports = module["ports"]
        .as_object()
        .is_some_and(|ports| ports.iter().any(|(n, p)| n != own && hit(&p["bits"])));
    in_cells || in_ports
}

/// Whether every bit of a net has a driver: a constant, a cell's output or
/// one of the module's inputs.
fn driven(module: &Value, bits: &Value) -> bool {
    let Some(bits) = bits.as_array() else {
        return false;
    };
    let mut drivers: Vec<&Value> = Vec::new();
    if let Some(cells) = module["cells"].as_object() {
        for c in cells.values() {
            let Some(conns) = c["connections"].as_object() else {
                continue;
            };
            for (port, list) in conns {
                if c["port_directions"][port].as_str() != Some("input") {
                    drivers.extend(list.as_array().into_iter().flatten());
                }
            }
        }
    }
    if let Some(ports) = module["ports"].as_object() {
        for p in ports.values() {
            if p["direction"].as_str() == Some("input") {
                drivers.extend(p["bits"].as_array().into_iter().flatten());
            }
        }
    }
    bits.iter().all(|b| match b.as_str() {
        Some(c) => c == "0" || c == "1",
        None => drivers.contains(&b),
    })
}

/// The pre-pass's failure, in the user's terms.
fn prepass_error(
    output: &str,
    nets: &[(String, bool)],
    input: &DebugBuildInput,
    src: &Path,
) -> ToolError {
    let missing = output.lines().find_map(|l| {
        let rest = l.split("Assertion failed: selection contains ").nth(1)?;
        let count = rest.split_whitespace().next()?.to_string();
        let pat = rest.rsplit(": ").next()?.trim().to_string();
        let net = nets.iter().find(|(n, _)| pattern(n) == pat)?.0.clone();
        Some((net, count))
    });
    if let Some((net, count)) = missing {
        let what = if count == "0" {
            "isn't in the design".to_string()
        } else {
            format!("matches {count} nets")
        };
        return in_setting(ToolError::new(
            Category::Design,
            format!(
                "{}: the net {}.{net} {what}. Name a whole net by its instance path, starting with the top module, such as {}.u_ctrl.state.",
                input.debug_file, input.top_module, input.top_module
            ),
        )
        .with_details(output), "nets");
    }
    let parsed = crate::build::parse::parse_yosys(output, &src.to_string_lossy());
    let first = parsed
        .errors
        .first()
        .map(|d| d.text.clone())
        .unwrap_or_else(|| "yosys failed".into());
    let mut err = ToolError::new(Category::Design, format!("The design has errors. {first}"))
        .with_details(output);
    err.diagnostics = parsed.errors;
    err
}

// --- Layout and the generated top ------------------------------------------

fn layout(
    input: &DebugBuildInput,
    config: &DebugConfig,
    design: &Design,
    link: &Link,
    test_point_pins: &[TestPointPins],
) -> Result<DebugMap, ToolError> {
    let mut inputs = Vec::new();
    let mut offset = 0;
    // A list combines one-bit nets: each member must be one.
    let members_one_bit = |list: &str, is_list: bool, parts: &[String]| -> Result<(), ToolError> {
        if !is_list {
            return Ok(());
        }
        for p in parts {
            let w = design.widths[p];
            if w != 1 {
                let path = if p.starts_with(PIN_PREFIX) {
                    p.clone()
                } else {
                    format!("{}.{p}", input.top_module)
                };
                return Err(in_setting(
                    ToolError::new(
                        Category::Design,
                        format!(
                            "{}: the bus {list} lists {path}, which is {w} bits. A net list combines one-bit nets: list its bits' nets, or name the whole bus as one net.",
                            input.debug_file
                        ),
                    ),
                    "nets",
                ));
            }
        }
        Ok(())
    };
    for i in &config.watch {
        members_one_bit(&i.net, i.is_list(), &i.parts)?;
        let width = i.parts.iter().map(|p| design.widths[p]).sum();
        let members = match &i.spec {
            config::NetSpec::List(list) => list.clone(),
            _ => Vec::new(),
        };
        inputs.push(MapWatch {
            name: i.name.clone().unwrap_or_else(|| i.net.clone()),
            net: i.net.clone(),
            members,
            width,
            offset,
            format: i.format.map(|f| f.as_str().to_string()),
            color: None,
        });
        offset += width;
    }
    let read_bits = offset;
    let mut outputs = Vec::new();
    let mut offset = 0;
    let mut enables = 0;
    for o in &config.drive {
        members_one_bit(&o.net, o.is_list(), &o.parts)?;
        let width = o.parts.iter().map(|p| design.widths[p]).sum();
        let members = match &o.spec {
            config::NetSpec::List(list) => list.clone(),
            _ => Vec::new(),
        };
        let enable_bit = enables;
        enables += 1;
        outputs.push(MapDrive {
            name: o.name.clone().unwrap_or_else(|| o.net.clone()),
            net: o.net.clone(),
            width,
            offset,
            members,
            format: o.format.map(|f| f.as_str().to_string()),
            color: None,
            enable_bit,
        });
        offset += width;
    }
    // Each test point has a pin per bit.
    let mut test_points = Vec::new();
    for (t, tp) in config.test_point.iter().zip(test_point_pins) {
        let is_list = matches!(t.spec, config::NetSpec::List(_));
        members_one_bit(&t.net, is_list, &t.parts)?;
        let width: usize = t.parts.iter().map(|p| design.widths[p]).sum();
        let name = t.name.clone().unwrap_or_else(|| t.net.clone());
        if width != tp.pins.len() {
            return Err(in_setting(
                ToolError::new(
                    Category::Design,
                    format!(
                        "{}: test point {name} is {width} bit{} and names {} pin{}: give one pin per bit, the first for the most significant.",
                        input.debug_file,
                        if width == 1 { "" } else { "s" },
                        tp.pins.len(),
                        if tp.pins.len() == 1 { "" } else { "s" },
                    ),
                ),
                "test_point",
            ));
        }
        test_points.push(MapTestPoint {
            name,
            net: t.net.clone(),
            members: match &t.spec {
                config::NetSpec::List(list) => list.clone(),
                _ => Vec::new(),
            },
            width,
            pins: tp.pins.clone(),
            io_standard: tp.io_standard.clone(),
        });
    }
    // A READ reply carries the read nets, the write values and the enables.
    let (read_bits, write_bits, enables) = (read_bits.max(1), offset.max(1), enables.max(1));
    let reply_bits = read_bits + write_bits + enables;
    if reply_bits.div_ceil(8) > protocol::MAX_PAYLOAD {
        return Err(in_setting(
            ToolError::new(
                Category::Design,
                format!(
                    "The debug file watches {read_bits} bits and drives {write_bits}, {} bytes with the enables; version 1 takes at most {} ({} bits): watch or drive fewer nets.",
                    reply_bits.div_ceil(8),
                    protocol::MAX_PAYLOAD,
                    protocol::MAX_PAYLOAD * 8
                ),
            ),
            "nets",
        ));
    }
    Ok(DebugMap {
        format: protocol::MAP_FORMAT.into(),
        protocol: protocol::PROTOCOL_VERSION,
        build_id: String::new(),
        board: input.board.clone(),
        top_module: input.top_module.clone(),
        clock: config.clock.clone(),
        clock_mhz: link.clock_mhz,
        baud: link.baud,
        uplink_resource: link.resource.clone(),
        tx_pin: link.tx.clone(),
        rx_pin: link.rx.clone(),
        read_bits,
        write_bits,
        enables,
        watch: inputs,
        drive: outputs,
        test_point: test_points,
        panel: None,
    })
}

/// A Verilog identifier for a name, escaped when it isn't a plain one.
fn vid(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if plain {
        name.to_string()
    } else {
        format!("\\{name} ")
    }
}

/// `parts`, `out_parts`: each watched and driven entry's paths, most significant
/// first (as the pre-pass names them).
#[allow(clippy::too_many_arguments)]
fn debug_top(
    user_top: &str,
    design: &Design,
    map: &DebugMap,
    parts: &[Vec<String>],
    out_parts: &[Vec<String>],
    test_point_parts: &[Vec<String>],
    link: &Link,
    id: u32,
) -> String {
    let read_w = map.watch.iter().map(|i| i.width).sum::<usize>();
    let write_w = map.drive.iter().map(|o| o.width).sum::<usize>();
    let enables = map.drive.len();
    let own = |n: &str| design.ports.iter().any(|p| p.name == n);

    // One wire per exposed design net, named by its order.
    let mut wires: Vec<(String, usize)> = Vec::new();
    let mut wire_of = BTreeMap::new();
    let clock = link.internal_clock.then_some(&link.clock);
    for net in parts
        .iter()
        .flatten()
        .chain(out_parts.iter().flatten())
        .chain(test_point_parts.iter().flatten())
        .chain(clock)
    {
        if !own(net) && !design.pin_ports.contains_key(net) && !wire_of.contains_key(net) {
            wire_of.insert(net.clone(), format!("logix_dbg_net{}", wires.len()));
            wires.push((net.clone(), design.widths[net]));
        }
    }
    let signal = |net: &str| {
        design
            .pin_ports
            .get(net)
            .or(wire_of.get(net))
            .cloned()
            .unwrap_or_else(|| vid(net))
    };

    let mut v = String::new();
    let _ = writeln!(
        v,
        "// Generated by Logix Engine's debug build: {user_top} with the Logix debugger.\n\
         // Build ID {id:08x}. Don't edit: each debug build writes it again.\n"
    );
    let test_point_ports = test_point_ports(map);
    let names: Vec<String> = design
        .ports
        .iter()
        .map(|p| vid(&p.name))
        .chain([TX_PORT.to_string(), RX_PORT.to_string()])
        .chain(test_point_ports.iter().map(|(port, _, _)| port.clone()))
        .collect();
    let _ = writeln!(v, "module {TOP} ({});", names.join(", "));
    for p in &design.ports {
        let _ = writeln!(v, "  {} {}{};", p.direction, p.range, vid(&p.name));
    }
    let _ = writeln!(v, "  output {TX_PORT};\n  input {RX_PORT};");
    for (port, pin, _) in &test_point_ports {
        let _ = writeln!(v, "  output {port}; // test point, pin {pin}");
    }
    let _ = writeln!(v);
    let _ = writeln!(v, "  wire [{}:0] logix_dbg_rd;", read_w.max(1) - 1);
    let _ = writeln!(v, "  wire [{}:0] logix_dbg_wr;", write_w.max(1) - 1);
    let _ = writeln!(v, "  wire [{}:0] logix_dbg_en;", enables.max(1) - 1);
    let _ = writeln!(v, "  wire [{}:0] logix_dbg_pl;", enables.max(1) - 1);
    for (net, width) in &wires {
        let _ = writeln!(v, "  wire [{}:0] {}; // {net}", width - 1, wire_of[net]);
    }

    // The design, with its exposed nets.
    let mut conns: Vec<String> = design
        .ports
        .iter()
        .map(|p| format!(".{}({})", vid(&p.name), vid(&p.name)))
        .collect();
    for (net, _) in &wires {
        conns.push(format!(".{}({})", vid(net), wire_of[net]));
    }
    // What the design sees of each driven net: the debugger's value while
    // driven, the design's own while released, and flipped during a pulse.
    // Watching a driven net reads this, not the design's side of the cut.
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (o, ps) in map.drive.iter().zip(out_parts) {
        // The parts take the entry's bits, the first the most significant.
        let mut top_bit = o.offset + o.width;
        for p in ps {
            let w = design.widths[p];
            let value = format!("logix_dbg_wr[{}:{}]", top_bit - 1, top_bit - w);
            top_bit -= w;
            let b = o.enable_bit;
            let mut driven = format!("logix_dbg_en[{b}] ? {value} : {}", signal(p));
            // A one-bit entry can pulse: its value flips for one clock.
            if o.width == 1 {
                driven = format!("logix_dbg_pl[{b}] ^ ({driven})");
            }
            let name = format!("{}_seen", signal(p));
            let _ = writeln!(v, "  wire [{}:0] {name} = {driven};", w - 1);
            conns.push(format!(".{}({name})", vid(&format!("{p}.i"))));
            seen.insert(p.clone(), name);
        }
    }
    let _ = writeln!(
        v,
        "\n  {} u_design (\n      {}\n  );\n",
        vid(user_top),
        conns.join(",\n      ")
    );

    // The read space, first net in the low bits.
    // Each watched entry's parts are already most significant first.
    let bits: Vec<String> = parts
        .iter()
        .rev()
        .flatten()
        .map(|p| seen.get(p).cloned().unwrap_or_else(|| signal(p)))
        .collect();
    let rd = if bits.is_empty() {
        "1'b0".to_string()
    } else {
        format!("{{{}}}", bits.join(", "))
    };
    let _ = writeln!(v, "  assign logix_dbg_rd = {rd};\n");
    // The test points: each net straight to its pins, the most significant bit
    // on the first, skipping bits without a pin. A driven net's test point
    // shows what the design sees.
    let has_pin: Vec<bool> = map
        .test_point
        .iter()
        .flat_map(|t| t.pins.iter().map(|p| !p.is_empty()))
        .collect();
    let mut k = 0;
    let mut wrote = false;
    for ps in test_point_parts {
        for p in ps {
            let s = seen.get(p).cloned().unwrap_or_else(|| signal(p));
            let w = design.widths[p];
            for bit in (0..w).rev() {
                let src = if w == 1 {
                    s.clone()
                } else {
                    format!("{s}[{bit}]")
                };
                if has_pin[k] {
                    let _ = writeln!(v, "  assign {TEST_POINT_PORT}{k} = {src};");
                    wrote = true;
                }
                k += 1;
            }
        }
    }
    if wrote {
        let _ = writeln!(v);
    }
    let _ = writeln!(
        v,
        "  logix_debugger #(\n      .CLKS_PER_BIT({}),\n      .READ_W({}),\n      .WRITE_W({}),\n      .OVR_W({}),\n      .BUILD_ID(32'h{id:08x})\n  ) u_logix_debugger (\n      .clk({}),\n      .rx({RX_PORT}),\n      .tx({TX_PORT}),\n      .rd_in(logix_dbg_rd),\n      .wr_out(logix_dbg_wr),\n      .ovr_en(logix_dbg_en),\n      .pulse(logix_dbg_pl)\n  );\n\nendmodule",
        link.clks_per_bit,
        read_w.max(1),
        write_w.max(1),
        enables.max(1),
        signal(&link.clock)
    );
    v
}

// --- A debug build that doesn't fit ----------------------------------------

/// The toolchain type that ran out when a build failed for lack of room,
/// such as ICESTORM_RAM, from nextpnr's messages (`out_of_cells`) or "Failed
/// to expand region ... of 8259 ICESTORM_LCs"; "" when it failed for lack of room without naming one,
/// None for any other failure.
fn out_of_room(err: &ToolError) -> Option<String> {
    if err.category != Category::Design {
        return None;
    }
    let text = format!("{}\n{}", err.message, err.details);
    if let Some(cell) = crate::build::out_of_cells(&text) {
        // A yosys cell type ($_TBUF_ and the like) is one synthesis left
        // unmapped: the FPGA has none at all, so it isn't a lack of room.
        if cell.starts_with('$') {
            return None;
        }
        return Some(cell.to_string());
    }
    if let Some(at) = text.find("Failed to expand region") {
        let line = text[at..].lines().next().unwrap_or_default();
        let last = line.split_whitespace().last().unwrap_or_default();
        return Some(last.strip_suffix('s').unwrap_or(last).to_string());
    }
    None
}

/// RAM blocks in the debugger's own synthesis (yosys's stat), in the
/// FPGA's RAM blocks (on Xilinx, an 18 Kbit block is half of one, rounded
/// up).
fn ram_blocks(toolchain: Toolchain, stat: &str) -> u32 {
    let (mut whole, mut halves) = (0u32, 0u32);
    for line in stat.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        let [n, cell] = w.as_slice() else { continue };
        let Ok(n) = n.parse::<u32>() else { continue };
        match (toolchain, *cell) {
            (Toolchain::Ice40, "SB_RAM40_4K") | (Toolchain::Ecp5, "DP16KD") => whole += n,
            (Toolchain::Gowin, c)
                if ["SP", "SPX9", "SDPB", "SDPX9B", "DPB", "DPX9B"].contains(&c) =>
            {
                whole += n
            }
            (Toolchain::Openxc7, "RAMB36E1") => whole += n,
            (Toolchain::Openxc7, "RAMB18E1") => halves += n,
            _ => {}
        }
    }
    whole + halves.div_ceil(2)
}

/// The error for a debug build whose design and debugger don't fit
/// together, in plain words, with what the debugger takes and what to do;
/// the build's own message stays in the details.
fn doesnt_fit(
    err: ToolError,
    toolchain: Toolchain,
    short: &str,
    debugger: &DebuggerUse,
    debugger_rams: u32,
) -> ToolError {
    let kind = crate::build::summary::kind_name(toolchain, short);
    let mut message = String::from("The design and the debugger don't fit in the FPGA together");
    match kind {
        Some(kind) => message.push_str(&format!(": there aren't enough {kind}.")),
        None => message.push('.'),
    }
    let blocks = match debugger_rams {
        0 => String::new(),
        1 => "1 RAM block, ".into(),
        n => format!("{n} RAM blocks, "),
    };
    if debugger.luts > 0 {
        message.push_str(&format!(
            " The debugger alone takes about {blocks}{} LUTs and {} flip-flops.",
            debugger.luts, debugger.flip_flops
        ));
    }
    if kind == Some("RAM blocks") && debugger_rams > 0 {
        message.push_str(" Free a RAM block in the design for the debugger's buffer.");
    } else {
        message.push_str(" Watch or drive fewer nets or bits, or make room in the design.");
    }
    let mut out = ToolError::new(Category::Design, message);
    out.details = if err.details.is_empty() {
        err.message
    } else {
        format!("{}\n\n{}", err.message, err.details)
    };
    out.diagnostics = err.diagnostics;
    out.action = err.action;
    out.data = err.data;
    out
}

// --- The debugger's own share ----------------------------------------------

async fn debugger_use(
    family: crate::catalog::Family,
    map: &DebugMap,
    link: &Link,
    gen_dir: &Path,
    bin: &Path,
    call: &Call,
    cap: Option<Capacity>,
) -> DebuggerUse {
    let toolchain = family.toolchain();
    let synth = synth_command(family);
    let read_w = map.watch.iter().map(|i| i.width).sum::<usize>().max(1);
    let write_w = map.drive.iter().map(|o| o.width).sum::<usize>().max(1);
    let enables = map.drive.len().max(1);
    let script = format!(
        "read_verilog logix_debugger.v; chparam -set CLKS_PER_BIT {} -set READ_W {read_w} \
         -set WRITE_W {write_w} -set OVR_W {enables} logix_debugger; \
         {synth} -top logix_debugger; flatten; tee -o debugger_stat.txt stat",
        link.clks_per_bit,
    );
    let args: Vec<OsString> = vec!["-q".into(), "-p".into(), script.into()];
    let program = crate::commands::program_in(bin, "yosys");
    let ok = crate::runner::run_tool(&program, &args, gen_dir, bin, &call.cancel)
        .await
        .is_ok_and(|r| r.status.success());
    let stat = if ok {
        std::fs::read_to_string(gen_dir.join("debugger_stat.txt")).unwrap_or_default()
    } else {
        String::new()
    };
    let (mut luts, mut ffs) = (0u32, 0u32);
    for line in stat.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if let [n, cell] = w.as_slice()
            && let Ok(n) = n.parse::<u32>()
        {
            let (l, f) = cell_use(toolchain, cell);
            luts += l * n;
            ffs += f * n;
        }
    }
    let luts_percent = cap.map(|c| percent(luts, c.luts));
    let flip_flops_percent = cap.map(|c| percent(ffs, c.flip_flops));
    let report = match (luts, cap) {
        (0, _) => "The debugger's own share couldn't be measured.".to_string(),
        (_, Some(c)) if toolchain == Toolchain::Ice40 => format!(
            "The debugger uses about {luts} LUTs ({}) and {ffs} flip-flops ({}) of the FPGA's {} logic cells.",
            percent(luts, c.luts),
            percent(ffs, c.flip_flops),
            c.luts
        ),
        (_, Some(c)) => format!(
            "The debugger uses about {luts} of the FPGA's {} LUTs ({}) and {ffs} of its {} flip-flops ({}).",
            c.luts,
            percent(luts, c.luts),
            c.flip_flops,
            percent(ffs, c.flip_flops)
        ),
        (_, None) => format!("The debugger uses about {luts} LUTs and {ffs} flip-flops of that."),
    };
    DebuggerUse {
        luts,
        flip_flops: ffs,
        luts_percent,
        flip_flops_percent,
        report,
    }
}

/// The LUTs and flip-flops one cell of the synthesized debugger takes.
fn cell_use(toolchain: Toolchain, cell: &str) -> (u32, u32) {
    match toolchain {
        Toolchain::Ice40 if cell == "SB_LUT4" => (1, 0),
        Toolchain::Ice40 if cell.starts_with("SB_DFF") => (0, 1),
        Toolchain::Ecp5 if cell == "LUT4" => (1, 0),
        // A carry cell is two LUTs of a slice.
        Toolchain::Ecp5 if cell == "CCU2C" => (2, 0),
        Toolchain::Ecp5 if cell == "TRELLIS_FF" => (0, 1),
        // LUT1 to LUT4 each take a LUT4; an ALU (adder bit) takes one too.
        Toolchain::Gowin if cell.starts_with("LUT") || cell == "ALU" => (1, 0),
        Toolchain::Gowin if cell.starts_with("DFF") => (0, 1),
        // LUT1 to LUT6, inverters and shift registers each take a slice
        // LUT, and a RAM64M or RAM32M (LUT RAM) four; FDRE, FDSE, FDCE and
        // FDPE a slice flip-flop. CARRY4 has its own logic.
        Toolchain::Openxc7 if cell == "RAM64M" || cell == "RAM32M" => (4, 0),
        Toolchain::Openxc7
            if cell.starts_with("LUT") || cell.starts_with("SRL") || cell == "INV" =>
        {
            (1, 0)
        }
        Toolchain::Openxc7 if cell.starts_with("FD") => (0, 1),
        _ => (0, 0),
    }
}

// --- Files ------------------------------------------------------------------

fn read(path: &Path, what: &str) -> Result<String, ToolError> {
    std::fs::read_to_string(path)
        .map_err(|e| ToolError::request(format!("Can't read {what}, {}: {e}", path.display())))
}

pub(crate) fn read_json(path: &Path) -> Result<Value, ToolError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        ToolError::new(
            Category::Tool,
            format!("The pre-pass wrote no {}: {e}", path.display()),
        )
    })?;
    serde_json::from_str(&text).map_err(|e| {
        ToolError::new(
            Category::Tool,
            format!("Can't read {}: {e}", path.display()),
        )
    })
}

fn write(path: &Path, text: &str) -> Result<(), ToolError> {
    std::fs::write(path, text)
        .map_err(|e| ToolError::engine(format!("Can't write {}: {e}", path.display())))
}

/// A problem in one of the debug file's settings, which the user may fix:
/// `setting` is "uplink" (the debugger's UART and baud), "clock" (its clock
/// and frequency) or "nets" (the nets it watches and drives). The error gets
/// the fix_debug_file action and data.setting, so a host can open its debug
/// settings where the problem is. An error that has an action keeps it.
fn in_setting(err: ToolError, setting: &str) -> ToolError {
    if err.action.is_some() {
        return err;
    }
    let what = match setting {
        "uplink" => "the debugger's UART",
        "clock" => "the debugger's clock",
        "test_point" => "the test points",
        _ => "the nets to watch and drive",
    };
    err.with_action(
        ActionCode::FixDebugFile,
        format!("Fix {what} in the debug file."),
    )
    .with_data("setting", setting)
}

/// A problem in the debug file, as a design error on that file.
fn file_error(file: &str, message: &str) -> ToolError {
    let line = message
        .split("at line ")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.trim_end_matches(',').parse::<u32>().ok());
    let mut err = ToolError::new(Category::Design, format!("{file}: {message}"));
    err.diagnostics = vec![diagnostic(file, line.unwrap_or(1), message)];
    err
}

fn diagnostic(file: &str, line: u32, message: &str) -> Diagnostic {
    Diagnostic {
        file: Some(file.to_string()),
        line: Some(line),
        column: None,
        severity: crate::errors::Severity::Error,
        text: message.to_string(),
        tool: Some("build".into()),
        time_ns: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uart_conflict_names_every_port_and_asks_for_another_uart() {
        let pins: BTreeMap<String, String> = [("uart_rx", "62"), ("uart_tx", "61"), ("leds", "45")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let e = uart_conflict(&pins, "61", "62").unwrap();
        assert_eq!(
            e.message,
            "The debugger's UART pins are already used by the design: TX pin 61 (uart_tx) and RX pin 62 (uart_rx). Remove them from the design, or choose another UART for the debugger."
        );
        assert_eq!(e.action.unwrap().code, ActionCode::ChooseDebugUart);
        let data = e.data.unwrap();
        assert_eq!(data["ports"], serde_json::json!(["uart_tx", "uart_rx"]));
        assert_eq!(
            data["pins"],
            serde_json::json!({"uart_rx": "62", "uart_tx": "61"})
        );
        assert_eq!(
            data["roles"],
            serde_json::json!({"uart_rx": "RX", "uart_tx": "TX"})
        );
        assert_eq!(
            (data["tx"].as_str(), data["rx"].as_str()),
            (Some("61"), Some("62"))
        );
        assert!(uart_conflict(&pins, "1", "2").is_none());
    }

    #[test]
    fn setting_errors_say_which_setting_and_keep_their_action() {
        let e = in_setting(
            ToolError::request("uplink.tx and uplink.rx are the same pin."),
            "uplink",
        );
        let action = e.action.unwrap();
        assert_eq!(action.code, ActionCode::FixDebugFile);
        assert_eq!(
            action.description,
            "Fix the debugger's UART in the debug file."
        );
        assert_eq!(e.data.unwrap()["setting"], "uplink");
        // An error that has an action, such as choose_debug_uart, keeps it.
        let pins: BTreeMap<String, String> = [("uart_tx".to_string(), "61".to_string())].into();
        let e = in_setting(uart_conflict(&pins, "61", "62").unwrap(), "uplink");
        assert_eq!(e.action.unwrap().code, ActionCode::ChooseDebugUart);
        assert!(!e.data.unwrap().contains_key("setting"));
    }

    #[test]
    fn out_of_room_names_what_ran_out() {
        let design = |m: &str, d: &str| {
            let mut e = ToolError::new(Category::Design, m);
            e.details = d.into();
            e
        };
        let ram = design(
            "The design has errors. Unable to place cell 'x_RAM', no BELs remaining to implement cell type 'ICESTORM_RAM'",
            "",
        );
        assert_eq!(out_of_room(&ram).as_deref(), Some("ICESTORM_RAM"));
        let unmapped = design(
            "The design has errors. Unable to place cell 'x', no BELs remaining to implement cell type '$_TBUF_'",
            "",
        );
        assert_eq!(out_of_room(&unmapped), None);
        let cells = design(
            "The design has errors.",
            "ERROR: Failed to expand region (0, 0) |_> (33, 33) of 8259 ICESTORM_LCs\n",
        );
        assert_eq!(out_of_room(&cells).as_deref(), Some("ICESTORM_LC"));
        assert_eq!(
            crate::build::summary::kind_name(Toolchain::Ice40, "ICESTORM_LC"),
            Some("logic cells")
        );
        assert_eq!(
            out_of_room(&design("The design has errors. main.v:3: syntax error", "")),
            None
        );
        assert_eq!(
            ram_blocks(Toolchain::Ice40, "   1   SB_RAM40_4K\n  460   SB_LUT4\n"),
            1
        );
        assert_eq!(ram_blocks(Toolchain::Openxc7, "   3   RAMB18E1\n"), 2);
    }

    #[test]
    fn a_debugger_without_a_free_ram_block_says_what_to_free() {
        let debugger = DebuggerUse {
            luts: 227,
            flip_flops: 199,
            luts_percent: None,
            flip_flops_percent: None,
            report: String::new(),
        };
        let e = |cells| {
            let err = ToolError::new(Category::Design, "nextpnr's message");
            doesnt_fit(err, Toolchain::Ice40, cells, &debugger, 1)
        };
        let ram = e("ICESTORM_RAM");
        assert_eq!(
            ram.message,
            "The design and the debugger don't fit in the FPGA together: there aren't enough RAM blocks. The debugger alone takes about 1 RAM block, 227 LUTs and 199 flip-flops. Free a RAM block in the design for the debugger's buffer."
        );
        assert_eq!(ram.details, "nextpnr's message");
        assert!(
            e("ICESTORM_LC")
                .message
                .ends_with("Watch or drive fewer nets or bits, or make room in the design.")
        );
    }

    #[test]
    fn lpf_pins_read_locate_comp() {
        let p = lpf_pins(
            "# x\nLOCATE COMP \"sys_clk\" SITE \"P6\";\nIOBUF PORT \"sys_clk\" IO_TYPE=LVCMOS33;\n\
             locate comp \"led[0]\"\n  site \"A11\"; // c\nLOCATE COMP x SITE B9; LOCATE COMP y SITE A9;\n",
        );
        assert_eq!(p["sys_clk"], "P6");
        assert_eq!(p["led[0]"], "A11");
        assert_eq!(p["x"], "B9");
        assert_eq!(p["y"], "A9");
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn cst_pins_read_io_loc() {
        let p = cst_pins(
            "// x\nIO_LOC \"sys_clk\" 52;\nIO_PORT \"sys_clk\" IO_TYPE=LVCMOS33;\n\
             io_loc \"led[0]\" 10; // c\nIO_LOC x 17; IO_LOC y 18;\n",
        );
        assert_eq!(p["sys_clk"], "52");
        assert_eq!(p["led[0]"], "10");
        assert_eq!(p["x"], "17");
        assert_eq!(p["y"], "18");
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn xdc_pins_read_package_pin() {
        let p = xdc_pins(
            "# x\nset_property PACKAGE_PIN E3 [get_ports sys_clk]\n\
             set_property IOSTANDARD LVCMOS33 [get_ports sys_clk]\n\
             set_property -dict { PACKAGE_PIN H5 IOSTANDARD LVCMOS33 } [get_ports { led[0] }]; # c\n\
             set_property -dict {PACKAGE_PIN J5} [get_ports {led[1]}]\n",
        );
        assert_eq!(p["sys_clk"], "E3");
        assert_eq!(p["led[0]"], "H5");
        assert_eq!(p["led[1]"], "J5");
        assert_eq!(p.len(), 3);
    }

    #[test]
    fn pcf_pins_read_set_io() {
        let p = pcf_pins("# x\nset_io sys_clk 35\nset_io -nowarn led[0] 40 # c\n");
        assert_eq!(p["sys_clk"], "35");
        assert_eq!(p["led[0]"], "40");
    }

    #[test]
    fn paths_start_with_the_top() {
        let c = config::tests::parse_json(
            r#"{"clock":"c","uplink":{"kind":"uart","resource":"uart"},"watch":[{"net":"main.u.count"},{"net":"main.blink","name":"b"}]}"#,
        )
        .unwrap();
        let c = in_top(c, "main").unwrap();
        assert_eq!(c.watch[0].net, "u.count");
        assert_eq!(c.watch[0].name.as_deref(), Some("main.u.count"));
        assert_eq!(c.watch[1].name.as_deref(), Some("b"));
        for bad in ["u.count", "mainx.count", "main"] {
            let c =
                config::tests::parse_json(&format!(r#"{{"clock":"c","uplink":{{"kind":"uart","resource":"uart"}},"watch":[{{"net":"{bad}"}}]}}"#)).unwrap();
            assert!(
                in_top(c, "main").unwrap_err().contains("must start"),
                "{bad}"
            );
        }
    }

    #[test]
    fn pins_read_the_port_placed_there() {
        let c = config::tests::parse_json(
            r#"{"clock":"c","uplink":{"kind":"uart","resource":"uart"},"watch":[{"net":"pin.18"},{"net":"pin.19"}]}"#,
        )
        .unwrap();
        let c = in_top(c, "main").unwrap();
        assert_eq!(c.watch[0].net, "pin.18");
        let pins = pcf_pins("set_io sw[0] 18\nset_io key 19\n");
        let p = pin_ports(&c, &pins, "p.pcf").unwrap();
        assert_eq!(p["pin.18"], "sw[0]");
        assert_eq!(p["pin.19"], "key");
        let none = pcf_pins("set_io key 20\n");
        assert!(pin_ports(&c, &none, "p.pcf").is_err());
        assert!(in_top(c.clone(), "pin").is_err());
    }

    #[test]
    fn debug_file_errors_carry_their_line() {
        let e = config::parse("clock = \"c\"\nuplink = { kind = \"uart\"\n").unwrap_err();
        let err = file_error("debug.toml", &e);
        assert_eq!(err.diagnostics[0].line, Some(2), "{e}");
    }

    #[test]
    fn percents_round_up() {
        assert_eq!(percent(550, 7680), "8%");
        assert_eq!(percent(1, 7680), "1%");
        assert_eq!(percent(0, 7680), "0%");
        assert_eq!(percent(7680, 7680), "100%");
    }

    #[test]
    fn identifiers_escape_paths() {
        assert_eq!(vid("count"), "count");
        assert_eq!(vid("u_counter.count"), "\\u_counter.count ");
        assert_eq!(pattern("gen[2].u.err"), "w:gen?2?.u.err");
    }
}
