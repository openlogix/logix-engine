//! check_debug_file: what Logix Engine says of a debug file's text, and a
//! copy with what it would refuse taken out, comments and layout kept, for
//! hosts that edit the file (docs/debugger.md, The debug configuration
//! file). Stateless: it reads only the text it's given and, with the
//! design inputs, the design (as list_nets reads it), and checks the file
//! against the design and the board, each problem located and coded, for a
//! host's debug settings (such as Logix IDE's net picker).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use crate::errors::ToolError;
use crate::state::EngineState;
use crate::tools::list_nets::{self, Design, ListNetsInput, Net};
use crate::tools::{Call, EngineTool};

use super::config;

pub struct CheckDebugFile;

impl EngineTool for CheckDebugFile {
    const NAME: &'static str = "check_debug_file";
    const DESCRIPTION: &'static str = "Checks a debug file's text (debug.toml, \
        schemas/logix-debug-v1.json) without a design or a board: problem says why a debug \
        build would refuse it, as build with debug_file would. When it holds lines that \
        aren't TOML, or settings the engine refuses (unknown keys, values of the wrong kind, entries without a net, a \
        test point of a net list without pins, the reserved trigger, count and capture), cleaned is the \
        text with them taken out (a line that isn't TOML whole, the rest kept), its comments and layout kept, removed says what was taken \
        out, for people, and cleaned_problem what is still wrong (such as no clock). For \
        hosts that edit the file, so they never hand a build one it can't read. With the \
        design inputs (board, top_module, source_folder, source_files and the optional \
        board_variant, custom_boards_folder, defines and constraint_file, as for list_nets and \
        build), it also reads the design as list_nets does and checks the file against it and \
        the board, as a debug build would, and gives problems: every problem it finds, each \
        with a stable code, the place in the file (clock, clock_mhz, uplink, watch, drive, \
        test_point or file), the entry's index, net and pin where they apply, and a message \
        for people; an empty list when the file is ready for a debug build. A host shows \
        each problem by its field, so a person fixes them all at once. Without the design \
        inputs, problems is omitted. A few problems only the debug build finds (such as a \
        driven net that the design also sets from a constant it optimizes away) still come \
        with the build.";
    const READ_ONLY: bool = true;
    type Input = CheckDebugFileInput;
    type Output = CheckDebugFileOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckDebugFileInput {
    /// The debug file's text.
    pub text: String,
    /// The target board's ID, as for build. With it (and top_module,
    /// source_folder and source_files), the file is checked against the
    /// design too, and problems is given.
    #[serde(default)]
    pub board: Option<String>,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The design's top module, as for build.
    #[serde(default)]
    pub top_module: Option<String>,
    /// The absolute folder the source files are in, as for build.
    #[serde(default)]
    pub source_folder: Option<String>,
    /// The design's Verilog files, relative to source_folder, as for build.
    #[serde(default)]
    pub source_files: Option<Vec<String>>,
    /// Verilog defines, as for build.
    #[serde(default)]
    pub defines: BTreeMap<String, String>,
    /// The design's constraint (pin) file, relative to source_folder, as
    /// for build: which pins the design's ports are on.
    #[serde(default)]
    pub constraint_file: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckDebugFileOutput {
    /// Why a debug build would refuse the text, in one line; omitted when
    /// it's fine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The text with what the engine refuses taken out, comments and
    /// layout kept; a list of inline tables (watch = [{ net = "a" }])
    /// becomes [[watch]] entries; a line that isn't TOML is taken out
    /// whole, and the lines that still read are kept. Omitted when
    /// nothing was taken out, or when no line of the text reads as TOML.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned: Option<String>,
    /// What cleaned took out, for people, such as "the unknown setting
    /// `colour` of [[watch]] main.led" or "line 3, `clock =`, which isn't
    /// valid TOML".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Why a debug build would still refuse cleaned; omitted when it's
    /// fine, or when there's no cleaned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned_problem: Option<String>,
    /// With the design inputs only: every problem a debug build would find
    /// in the file, checked against the design and the board (the cleaned
    /// copy's, when the text itself can't be read); empty when the file is
    /// ready for a debug build.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<Problem>>,
}

/// A watched or driven net on another clock than the debugger's: the
/// debugger samples a watched net and sets a driven one on its own clock,
/// so one of another clock domain is read or set across domains.
fn domain_problem(n: &Net, clock: Option<&Net>, part: &str, place: &str) -> Option<Problem> {
    let root = clock?.clock_root.as_deref()?;
    let (clocks, what) = if place == "drive" {
        (&n.reading_clocks, "is read on")
    } else {
        (&n.clocks, "comes from registers on")
    };
    match clocks.as_slice() {
        [] => None,
        [one] if one == root => None,
        [one] => Some(Problem::new(
            "net_on_other_clock",
            place,
            format!("{part} {what} the clock {one}, not the debugger's clock ({root}): choose a net on {root}, or make {one} the debugger's clock."),
        ).net(part)),
        many => Some(Problem::new(
            "net_on_mixed_clocks",
            place,
            format!("{part} {what} several clocks, {}: the debugger can only {} a net on its own clock ({root}). Choose a net on {root} alone.", many.join(" and "), if place == "drive" { "drive" } else { "watch" }),
        ).net(part)),
    }
}

/// A problem of the debug file, against the design and the board.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Problem {
    /// What the problem is, stable for hosts: file_refused, no_nets,
    /// clock_missing, clock_not_in_design, clock_not_one_bit,
    /// clock_not_on_pin, clock_driven, clock_mhz_missing, clock_unreachable,
    /// uplink_missing, no_uart, uart_not_on_board, uart_pins_missing,
    /// uart_pins_same, uart_pin_not_on_board, uart_in_use, baud_invalid,
    /// baud_unreachable, clock_mhz_invalid, top_named_pin, net_outside_top,
    /// net_not_in_design, net_cannot_watch, net_cannot_drive,
    /// net_on_other_clock, net_on_mixed_clocks, pin_without_port,
    /// drive_pin, list_member_not_one_bit,
    /// test_point_width, test_point_no_pin, test_point_pin_in_use,
    /// test_point_pin_uplink, test_point_pin_taken,
    /// test_point_pin_not_on_board or too_many_bits. More may come.
    pub code: String,
    /// Where it is in the file: file (the whole file), clock, clock_mhz,
    /// uplink (its UART, pins or baud), watch, drive or test_point.
    pub place: String,
    /// The entry's index in its list (watch, drive or test_point), from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    /// The net it is about, by its path as the file names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// The FPGA pin it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// The design's port it is about, such as one on the debugger's UART
    /// pins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// What is wrong and what to do, for people, in one line.
    pub message: String,
}

impl Problem {
    fn new(code: &str, place: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            place: place.into(),
            index: None,
            net: None,
            pin: None,
            port: None,
            message: message.into(),
        }
    }
    fn at(mut self, index: usize) -> Self {
        self.index = Some(index);
        self
    }
    fn net(mut self, net: &str) -> Self {
        self.net = Some(net.into());
        self
    }
    fn pin(mut self, pin: &str) -> Self {
        self.pin = Some(pin.into());
        self
    }
    fn port(mut self, port: &str) -> Self {
        self.port = Some(port.into());
        self
    }
}

pub async fn run(
    state: &EngineState,
    input: CheckDebugFileInput,
    call: &Call,
) -> Result<CheckDebugFileOutput, ToolError> {
    let design_input = design_input(&input)?;
    let mut out = check_text(&input.text);
    if let Some(design_input) = design_input {
        let design = list_nets::design(state, &design_input, call).await?;
        let top = &design_input.top_module;
        let constraints = design_input.constraint_file.is_some();
        // The text itself, which keeps what a person is still choosing (a
        // test point without its pin); its cleaned copy when only that
        // can be read.
        let mut found = problems(&input.text, top, &design, constraints);
        if let Some(cleaned) = &out.cleaned
            && found.iter().any(|p| p.code == "file_refused")
        {
            found = problems(cleaned, top, &design, constraints);
        }
        out.problems = Some(found);
    }
    Ok(out)
}

/// list_nets' input, from the design inputs; None without them.
fn design_input(input: &CheckDebugFileInput) -> Result<Option<ListNetsInput>, ToolError> {
    let Some(board) = &input.board else {
        if input.top_module.is_some()
            || input.source_folder.is_some()
            || input.source_files.is_some()
            || input.constraint_file.is_some()
        {
            return Err(ToolError::request(
                "The design inputs need board: give board, top_module, source_folder and source_files, or none of them.",
            ));
        }
        return Ok(None);
    };
    let need = |v: &Option<String>, name: &str| {
        v.clone().ok_or_else(|| {
            ToolError::request(format!(
                "With board, give {name} too: the design inputs are board, top_module, source_folder and source_files."
            ))
        })
    };
    Ok(Some(ListNetsInput {
        board: board.clone(),
        board_variant: input.board_variant.clone(),
        custom_boards_folder: input.custom_boards_folder.clone(),
        top_module: need(&input.top_module, "top_module")?,
        source_folder: need(&input.source_folder, "source_folder")?,
        source_files: input.source_files.clone().ok_or_else(|| {
            ToolError::request(
                "With board, give source_files too: the design inputs are board, top_module, source_folder and source_files.",
            )
        })?,
        defines: input.defines.clone(),
        constraint_file: input.constraint_file.clone(),
    }))
}

/// What check_debug_file says of a text without the design.
pub fn check_text(text: &str) -> CheckDebugFileOutput {
    let problem = config::parse(text).err();
    let mut out = CheckDebugFileOutput {
        problem,
        cleaned: None,
        removed: Vec::new(),
        cleaned_problem: None,
        problems: None,
    };
    if out.problem.is_none() {
        return out;
    }
    let (mut doc, mut removed) = match text.parse::<DocumentMut>() {
        Ok(doc) => (doc, Vec::new()),
        Err(_) => match salvage(text) {
            Some(found) => found,
            None => return out,
        },
    };
    removed.extend(clean(&mut doc));
    if !removed.is_empty() {
        let text = doc.to_string();
        out.cleaned_problem = config::parse(&text).err();
        out.cleaned = Some(text);
        out.removed = removed;
    }
    out
}

/// An entry of watch, drive or test_point: its net as written, whether it
/// is a list, and its paths.
type Entry<'a> = (&'a String, bool, &'a Vec<String>);

/// The prefix of a package pin's path (pin.18).
const PIN_PREFIX: &str = "pin.";

/// Every problem of a debug file's text against the design, in the file's
/// order: the file, the clock, the uplink, then the entries.
pub(crate) fn problems(text: &str, top: &str, design: &Design, constraints: bool) -> Vec<Problem> {
    let mut out = Vec::new();
    let Ok(mut doc) = text.parse::<DocumentMut>() else {
        let why = config::parse(text).err().unwrap_or_default();
        return vec![Problem::new("file_refused", "file", why)];
    };
    // What the design checks can go on without: a missing clock or uplink,
    // or no nets yet, each its own problem, as a host's fields show them.
    if !doc.contains_key("clock") {
        out.push(Problem::new(
            "clock_missing",
            "clock",
            "Choose the debugger's clock: clock is missing.",
        ));
        doc["clock"] = toml_edit::value("");
    }
    if !doc.contains_key("uplink") {
        out.push(Problem::new(
            "uplink_missing",
            "uplink",
            "uplink is missing: add uplink = { kind = \"uart\" } for the board's first UART, or choose one.",
        ));
        let mut t = toml_edit::InlineTable::new();
        t.insert("kind", "uart".into());
        doc["uplink"] = toml_edit::value(t);
    }
    // A clock frequency that isn't one: its own problem, as a host's field
    // shows it.
    if let Some(item) = doc.get("clock_mhz") {
        let mhz = item
            .as_float()
            .or_else(|| item.as_integer().map(|i| i as f64));
        if !mhz.is_some_and(|m| m > 0.0 && m <= 1000.0) {
            let shown = item
                .as_value()
                .map_or(String::new(), |v| v.to_string().trim().to_string());
            out.push(Problem::new(
                "clock_mhz_invalid",
                "clock_mhz",
                format!("clock_mhz {shown} isn't a clock frequency: give a number of MHz above 0, at most 1000."),
            ));
            doc.remove("clock_mhz");
        }
    }
    // Test points without pins, or with a pin another test point has: a
    // host's test point fields, while a person chooses; the file can't
    // build with them, so they are problems here and left out of the rest.
    let mut kept: Vec<usize> = Vec::new();
    if let Some(item) = doc.get_mut("test_point") {
        let mut taken: BTreeMap<String, String> = BTreeMap::new();
        let mut index = 0usize;
        let mut keep = |net: String, pins: Vec<String>| {
            let i = index;
            index += 1;
            let pins: Vec<String> = pins.iter().map(|p| p.trim().to_string()).collect();
            if pins.iter().all(|p| p.is_empty()) {
                out.push(
                    Problem::new(
                        "test_point_no_pin",
                        "test_point",
                        format!("Choose a pin for {net}'s test point."),
                    )
                    .at(i)
                    .net(&net),
                );
                return false;
            }
            let mut mine = BTreeSet::new();
            for pin in pins.iter().filter(|p| !p.is_empty()) {
                let twice = if !mine.insert(pin) {
                    Some(format!("Pin {pin} is on two bits of {net}'s test point."))
                } else {
                    taken
                        .get(pin)
                        .map(|other| format!("Pin {pin} is in two test points: {other} and {net}."))
                };
                if let Some(message) = twice {
                    out.push(
                        Problem::new("test_point_pin_taken", "test_point", message)
                            .at(i)
                            .net(&net)
                            .pin(pin),
                    );
                    return false;
                }
            }
            for pin in pins.into_iter().filter(|p| !p.is_empty()) {
                taken.insert(pin, net.clone());
            }
            kept.push(i);
            true
        };
        let fields = |net: Option<&toml_edit::Value>, pin: Option<&toml_edit::Value>| {
            let net = match net {
                Some(toml_edit::Value::String(s)) => s.value().clone(),
                Some(v) => v.to_string().trim().to_string(),
                None => String::new(),
            };
            let pins = match pin {
                Some(toml_edit::Value::String(s)) => vec![s.value().clone()],
                Some(toml_edit::Value::Array(a)) => a
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
                _ => Vec::new(),
            };
            (net, pins)
        };
        if let Some(a) = item.as_array_of_tables_mut() {
            a.retain(|t| {
                let (net, pins) = fields(
                    t.get("net").and_then(Item::as_value),
                    t.get("pin").and_then(Item::as_value),
                );
                keep(net, pins)
            });
        } else if let Some(a) = item.as_array_mut() {
            a.retain(|v| match v.as_inline_table() {
                Some(t) => {
                    let (net, pins) = fields(t.get("net"), t.get("pin"));
                    keep(net, pins)
                }
                None => true,
            });
        }
    }
    let count = |doc: &DocumentMut, key: &str| match doc.get(key) {
        Some(Item::ArrayOfTables(a)) => a.len(),
        Some(i) => i.as_array().map_or(1, |a| a.len()),
        None => 0,
    };
    let no_nets = ["watch", "drive", "test_point"]
        .iter()
        .all(|k| count(&doc, k) == 0);
    if no_nets {
        if !out.iter().any(|p| p.place == "test_point") {
            out.push(Problem::new(
                "no_nets",
                "watch",
                "The file names no nets: choose some to watch, drive or wire to test points.",
            ));
        }
        doc.remove("watch");
        let mut t = Table::new();
        t.insert("net", toml_edit::value(format!("{top}.logix_placeholder")));
        let mut a = ArrayOfTables::new();
        a.push(t);
        doc.insert("watch", Item::ArrayOfTables(a));
    }
    let mut config = match config::parse(&doc.to_string()) {
        Ok(c) => c,
        Err(why) => {
            out.push(Problem::new("file_refused", "file", why));
            return out;
        }
    };
    if no_nets {
        config.watch.clear();
    }
    let nets: BTreeMap<&str, &Net> = design.nets.iter().map(|n| (n.path.as_str(), n)).collect();
    let on_board =
        |pin: &str| design.board_pins.is_empty() || design.board_pins.iter().any(|b| b.pin == pin);
    let port_on = |pin: &str| {
        design
            .pins
            .iter()
            .find(|(_, p)| p.as_str() == pin)
            .map(|(port, _)| port.clone())
    };

    // The clock.
    let mut clock_mhz = config.clock_mhz;
    let mut clock_net: Option<&Net> = None;
    if top == "pin" {
        out.push(Problem::new(
            "top_named_pin",
            "file",
            "The top module is called pin, which debug paths use for package pins (pin.18): rename the top module to debug it.",
        ));
    }
    if config.clock.is_empty() {
        if doc.contains_key("clock") && !out.iter().any(|p| p.code == "clock_missing") {
            out.push(Problem::new(
                "clock_missing",
                "clock",
                "Choose the debugger's clock.",
            ));
        }
    } else {
        let clock = config.clock.as_str();
        let dotted = clock.contains('.');
        if dotted && !clock.starts_with(&format!("{top}.")) {
            out.push(Problem::new(
                "clock_not_in_design",
                "clock",
                format!("The clock {clock:?} must be a top-level port, such as sys_clk, or a net's path starting with the top module's name, {top}, such as {top}.u_pll.clk_out."),
            ).net(clock));
        } else {
            let path = if dotted {
                clock.to_string()
            } else {
                format!("{top}.{clock}")
            };
            match nets.get(path.as_str()) {
                None => out.push(
                    Problem::new(
                        "clock_not_in_design",
                        "clock",
                        format!("The clock {clock} isn't in the design: choose another clock."),
                    )
                    .net(clock),
                ),
                Some(n) if n.width != 1 => out.push(
                    Problem::new(
                        "clock_not_one_bit",
                        "clock",
                        format!("The clock {clock} is {} bits: a clock is one bit.", n.width),
                    )
                    .net(clock),
                ),
                Some(n) if !n.can_watch => out.push(
                    Problem::new(
                        "clock_unreachable",
                        "clock",
                        format!(
                            "The clock {clock} can't clock the debugger. {}",
                            n.why_not.clone().unwrap_or_default()
                        )
                        .trim_end()
                        .to_string(),
                    )
                    .net(clock),
                ),
                Some(n) => {
                    clock_net = Some(n);
                    let port = path.strip_prefix(&format!("{top}.")).unwrap_or(&path);
                    let pin = design.pins.get(port);
                    if constraints && !dotted && pin.is_none() {
                        out.push(Problem::new(
                            "clock_not_on_pin",
                            "clock",
                            format!("The clock {clock} isn't a port on a pin in the constraint file: name the design's clock input, or an internal clock by its path, such as {top}.u_pll.clk_out."),
                        ).net(clock));
                    }
                    if pin.is_none() && dotted {
                        let driven = config
                            .drive
                            .iter()
                            .any(|o| o.parts.iter().any(|p| p == &path));
                        if driven {
                            out.push(Problem::new(
                                "clock_driven",
                                "clock",
                                format!("The clock {clock} is driven by the debugger: it can't drive its own clock."),
                            ).net(clock));
                        }
                    }
                    if clock_mhz.is_none() {
                        clock_mhz = n.clock_mhz;
                    }
                    if clock_mhz.is_none() {
                        out.push(Problem::new(
                            "clock_mhz_missing",
                            "clock_mhz",
                            format!("Give the clock {clock}'s frequency as clock_mhz: it isn't the board's clock."),
                        ).net(clock));
                    }
                }
            }
        }
    }

    // The uplink.
    let up = &config.uplink;
    let mut uplink_pins: Vec<String> = Vec::new();
    match (&up.resource, &up.tx, &up.rx) {
        (None, Some(tx), Some(rx)) => {
            let (tx, rx) = (tx.trim(), rx.trim());
            if tx.is_empty() || rx.is_empty() {
                out.push(Problem::new(
                    "uart_pins_missing",
                    "uplink",
                    "Give the debugger's TX and RX pins.",
                ));
            } else if tx == rx {
                out.push(
                    Problem::new(
                        "uart_pins_same",
                        "uplink",
                        "TX and RX can't be the same pin.",
                    )
                    .pin(tx),
                );
            } else {
                for pin in [tx, rx] {
                    if !on_board(pin) {
                        out.push(
                            Problem::new(
                                "uart_pin_not_on_board",
                                "uplink",
                                format!("{pin} isn't one of the FPGA's pins."),
                            )
                            .pin(pin),
                        );
                    }
                }
                uplink_pins = vec![tx.to_string(), rx.to_string()];
            }
        }
        (resource, _, _) => {
            let uart = match resource {
                Some(name) => design.uarts.iter().find(|u| &u.resource == name).or_else(|| {
                    let known = if design.uarts.is_empty() {
                        format!("{} has no UART in the catalog: give tx and rx pins instead.", design.board_name)
                    } else {
                        let names: Vec<&str> = design.uarts.iter().map(|u| u.resource.as_str()).collect();
                        format!("{}'s UARTs: {}.", design.board_name, names.join(", "))
                    };
                    out.push(Problem::new(
                        "uart_not_on_board",
                        "uplink",
                        format!("The UART {name} isn't on {}: choose another UART. {known}", design.board_name),
                    ));
                    None
                }),
                None => design.uarts.first().or_else(|| {
                    out.push(Problem::new(
                        "no_uart",
                        "uplink",
                        format!("{} has no UART in the catalog: give the debugger's tx and rx pins in uplink.", design.board_name),
                    ));
                    None
                }),
            };
            if let Some(u) = uart {
                match (&u.tx, &u.rx) {
                    (Some(tx), Some(rx)) => uplink_pins = vec![tx.clone(), rx.clone()],
                    _ => out.push(Problem::new(
                        "uart_pins_missing",
                        "uplink",
                        format!("The catalog's {} on {} lacks its tx or rx pin: give tx and rx instead.", u.resource, design.board_name),
                    )),
                }
            }
        }
    }
    for (role, pin) in ["TX", "RX"].iter().zip(&uplink_pins) {
        if let Some(port) = port_on(pin) {
            out.push(Problem::new(
                "uart_in_use",
                "uplink",
                format!("The design uses {role} pin {pin} ({port}): choose another UART, or take it out of the design."),
            ).pin(pin).port(&port));
        }
    }
    let baud = up.baud.unwrap_or(list_nets::DEFAULT_BAUD);
    if baud == 0 {
        out.push(Problem::new(
            "baud_invalid",
            "uplink",
            "The baud must be a whole number above 0.",
        ));
    } else if let Some(mhz) = clock_mhz.filter(|_| clock_net.is_some()) {
        let ratio = mhz * 1e6 / baud as f64;
        let clks = ratio.round();
        if clks < 8.0 || (ratio - clks).abs() / ratio > 0.02 {
            out.push(Problem::new(
                "baud_unreachable",
                "uplink",
                format!(
                    "A {mhz} MHz clock can't make {baud} baud closely enough: choose another baud."
                ),
            ));
        }
    }

    // The entries.
    let mut read_bits = 0usize;
    let mut write_bits = 0usize;
    let sections: [(&str, Vec<Entry>); 3] = [
        (
            "watch",
            config
                .watch
                .iter()
                .map(|i| (&i.net, i.is_list(), &i.parts))
                .collect(),
        ),
        (
            "drive",
            config
                .drive
                .iter()
                .map(|o| (&o.net, o.is_list(), &o.parts))
                .collect(),
        ),
        (
            "test_point",
            config
                .test_point
                .iter()
                .map(|t| (&t.net, matches!(t.spec, config::NetSpec::List(_)), &t.parts))
                .collect(),
        ),
    ];
    for (place, entries) in &sections {
        for (index, (net, is_list, parts)) in entries.iter().enumerate() {
            let mut width = Some(0usize);
            for part in parts.iter() {
                let at = if *place == "test_point" {
                    kept.get(index).copied().unwrap_or(index)
                } else {
                    index
                };
                let problem = |code: &str, message: String| {
                    Problem::new(code, place, message).at(at).net(part)
                };
                if let Some(pin) = part.strip_prefix(PIN_PREFIX) {
                    if *place == "drive" {
                        out.push(problem("drive_pin", format!("{part}: the debugger reads pins but can't drive them: drive an internal net instead.")));
                    } else if constraints && port_on(pin).is_none() {
                        out.push(problem("pin_without_port", format!("{part}: the constraint file puts no port on pin {pin}. A pin path reads the port the constraint file places there.")).pin(pin));
                    }
                    width = width.map(|w| w + 1);
                    continue;
                }
                if !part.starts_with(&format!("{top}.")) {
                    out.push(problem("net_outside_top", format!("The net {part:?} must start with the top module's name, {top}: write {top}.{part}.")));
                    width = None;
                    continue;
                }
                let Some(n) = nets.get(part.as_str()) else {
                    out.push(problem("net_not_in_design", format!("The net {part} isn't in the design: choose another net, or take it out.")));
                    width = None;
                    continue;
                };
                let why = n.why_not.clone().unwrap_or_default();
                if *place == "drive" && !n.can_drive {
                    out.push(problem(
                        "net_cannot_drive",
                        format!("The debugger can't drive {part}. {why}")
                            .trim_end()
                            .to_string(),
                    ));
                } else if *place != "drive" && !n.can_watch {
                    out.push(problem(
                        "net_cannot_watch",
                        format!("The debugger can't read {part}. {why}")
                            .trim_end()
                            .to_string(),
                    ));
                }
                if *place != "test_point"
                    && let Some(problem) = domain_problem(n, clock_net, part, place)
                {
                    out.push(problem.at(at));
                }
                if *is_list && n.width != 1 {
                    out.push(problem("list_member_not_one_bit", format!("The list {net} names {part}, which is {} bits. A net list combines one-bit nets: list its bits' nets, or name the whole bus as one net.", n.width)));
                }
                width = width.map(|w| w + n.width);
            }
            match *place {
                "watch" => read_bits += width.unwrap_or(0),
                "drive" => write_bits += width.unwrap_or(0),
                _ => {
                    let t = &config.test_point[index];
                    let pins: Vec<String> = t.pins().iter().map(|p| p.trim().to_string()).collect();
                    let at = kept.get(index).copied().unwrap_or(index);
                    let tp = |code: &str, message: String| {
                        Problem::new(code, "test_point", message).at(at).net(net)
                    };
                    if let Some(w) = width
                        && w != pins.len()
                    {
                        out.push(tp("test_point_width", format!(
                            "Test point {net} is {w} bit{} and names {} pin{}: give one pin per bit, the first for the most significant.",
                            if w == 1 { "" } else { "s" },
                            pins.len(),
                            if pins.len() == 1 { "" } else { "s" },
                        )));
                    }
                    for pin in pins.iter().filter(|p| !p.is_empty()) {
                        if let Some(port) = port_on(pin) {
                            out.push(tp("test_point_pin_in_use", format!("Pin {pin} is the design's {port}: choose a free pin for {net}.")).pin(pin).port(&port));
                        } else if uplink_pins.contains(pin) {
                            out.push(tp("test_point_pin_uplink", format!("Pin {pin} is the debugger's UART: choose another for {net}.")).pin(pin));
                        } else if !on_board(pin) {
                            out.push(tp("test_point_pin_not_on_board", format!("{pin} isn't one of the FPGA's pins: choose another for {net}.")).pin(pin));
                        }
                    }
                }
            }
        }
    }
    // A READ reply carries the read nets, the write values and the enables.
    let enables = config.drive.len().max(1);
    let reply_bits = read_bits.max(1) + write_bits.max(1) + enables;
    let max = crate::debug::protocol::MAX_PAYLOAD;
    if reply_bits.div_ceil(8) > max {
        out.push(Problem::new(
            "too_many_bits",
            "watch",
            format!(
                "The file watches {read_bits} bits and drives {write_bits}, {} bytes with the enables; the debugger takes at most {max} ({} bits): watch or drive fewer nets.",
                reply_bits.div_ceil(8),
                max * 8
            ),
        ));
    }
    out
}

/// The most lines salvage takes out before it gives up on a text.
const SALVAGE_LINES: usize = 20;

/// Text that isn't TOML, as a document of the lines that still read: takes
/// out the line each parse error is on, one at a time, until the rest
/// parses, and says which lines it took (their numbers in the text given).
/// None when that takes more than SALVAGE_LINES lines, or leaves nothing.
pub(crate) fn salvage(text: &str) -> Option<(DocumentMut, Vec<String>)> {
    let ends_with_newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut lines: Vec<(usize, &str)> = body.split('\n').enumerate().collect();
    let mut removed = Vec::new();
    for _ in 0..SALVAGE_LINES {
        let mut joined = lines.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("\n");
        if ends_with_newline {
            joined.push('\n');
        }
        let err = match joined.parse::<DocumentMut>() {
            Ok(doc) => return (!removed.is_empty()).then_some((doc, removed)),
            Err(err) => err,
        };
        // The line the error starts on; past the end, the last line.
        let at = err
            .span()
            .map_or(joined.len(), |s| s.start)
            .min(joined.len());
        let line = joined[..at]
            .matches('\n')
            .count()
            .min(lines.len().checked_sub(1)?);
        let (number, bad) = lines.remove(line);
        let shown: String = bad.trim().chars().take(40).collect();
        let more = if bad.trim().chars().count() > 40 {
            "…"
        } else {
            ""
        };
        removed.push(format!(
            "line {}, `{shown}{more}`, which isn't valid TOML",
            number + 1
        ));
        if lines.is_empty() {
            return None;
        }
    }
    None
}

/// The keys logix-debug-v1.json allows, by place.
const TOP_KEYS: &[&str] = &[
    "clock",
    "clock_mhz",
    "uplink",
    "drive",
    "watch",
    "test_point",
    "panel",
];
/// Keys version 1 reserves for later phases and refuses.
const RESERVED_KEYS: &[&str] = &["trigger", "count", "capture"];
const UPLINK_KEYS: &[&str] = &["kind", "resource", "tx", "rx", "baud"];
const NET_KEYS: &[&str] = &["name", "net", "format", "color"];
const TEST_POINT_KEYS: &[&str] = &["name", "net", "pin", "io_standard"];
const PANEL_KEYS: &[&str] = &["refresh_ms", "window_s"];
const FORMATS: &[&str] = &["hex", "dec", "bin"];
const COLORS: &[&str] = &[
    "default", "green", "blue", "orange", "purple", "magenta", "teal",
];

/// An entry's net, as text for messages: the path, or a list joined.
fn net_label(t: &Table) -> Option<String> {
    let net = t.get("net")?;
    if let Some(one) = net.as_str() {
        return Some(one.to_string());
    }
    let arr = net.as_array()?;
    let nets: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
    (nets.len() == arr.len() && !nets.is_empty()).then(|| nets.join(", "))
}

/// Takes out of the file what parse refuses by its shape (unknown settings,
/// values of the wrong kind, entries without a net), and says what it took.
/// What needs judgment (a missing clock, no nets, two entries of one name)
/// stays, for cleaned_problem to say.
pub(crate) fn clean(doc: &mut DocumentMut) -> Vec<String> {
    let mut out = Vec::new();
    let keys: Vec<String> = doc.iter().map(|(k, _)| k.to_string()).collect();
    for k in keys {
        if RESERVED_KEYS.contains(&k.as_str()) {
            doc.remove(&k);
            out.push(format!("`{k}`, which isn't supported yet"));
        } else if !TOP_KEYS.contains(&k.as_str()) {
            doc.remove(&k);
            out.push(format!("the unknown setting `{k}`"));
        }
    }
    let wrong = |doc: &mut DocumentMut,
                 key: &str,
                 ok: fn(&Item) -> bool,
                 what: &str,
                 out: &mut Vec<String>| {
        if doc.get(key).is_some_and(|i| !ok(i)) {
            doc.remove(key);
            out.push(format!("`{key}`, which isn't {what}"));
        }
    };
    wrong(doc, "clock", Item::is_str, "a net's name", &mut out);
    wrong(
        doc,
        "clock_mhz",
        |i| i.is_float() || i.is_integer(),
        "a number",
        &mut out,
    );
    wrong(doc, "uplink", Item::is_table_like, "a table", &mut out);
    wrong(doc, "panel", Item::is_table_like, "a table", &mut out);
    if let Some(up) = doc.get_mut("uplink").and_then(Item::as_table_like_mut) {
        let keys: Vec<String> = up.iter().map(|(k, _)| k.to_string()).collect();
        for k in keys {
            let item = up.get(&k);
            let bad = match k.as_str() {
                "kind" => item.and_then(Item::as_str) != Some("uart"),
                "resource" | "tx" | "rx" => !item.is_some_and(Item::is_str),
                "baud" => !item
                    .and_then(Item::as_integer)
                    .is_some_and(|n| u32::try_from(n).is_ok_and(|n| n > 0)),
                _ => true,
            };
            if bad {
                up.remove(&k);
                out.push(if UPLINK_KEYS.contains(&k.as_str()) {
                    format!("the uplink's `{k}`, which isn't valid")
                } else {
                    format!("the unknown uplink setting `{k}`")
                });
            }
        }
    }
    if let Some(panel) = doc.get_mut("panel").and_then(Item::as_table_like_mut) {
        let keys: Vec<String> = panel.iter().map(|(k, _)| k.to_string()).collect();
        for k in keys {
            let ok = PANEL_KEYS.contains(&k.as_str())
                && panel
                    .get(&k)
                    .and_then(Item::as_integer)
                    .is_some_and(|n| u32::try_from(n).is_ok_and(|n| n > 0));
            if !ok {
                panel.remove(&k);
                out.push(format!("the panel setting `{k}`, which isn't valid"));
            }
        }
    }
    for key in ["watch", "drive", "test_point"] {
        // Inline tables in a list, as [[key]] entries.
        let inline: Option<ArrayOfTables> = doc.get(key).and_then(Item::as_array).and_then(|a| {
            a.iter()
                .map(|v| v.as_inline_table().map(|t| t.clone().into_table()))
                .collect::<Option<Vec<Table>>>()
                .map(|ts| ts.into_iter().collect())
        });
        if let Some(arr) = inline {
            doc[key] = Item::ArrayOfTables(arr);
        }
        if doc.get(key).is_some_and(|i| !i.is_array_of_tables()) {
            doc.remove(key);
            out.push(format!("`{key}`, which isn't a list of [[{key}]] entries"));
            continue;
        }
        let Some(arr) = doc.get_mut(key).and_then(Item::as_array_of_tables_mut) else {
            continue;
        };
        let allowed = if key == "test_point" {
            TEST_POINT_KEYS
        } else {
            NET_KEYS
        };
        let mut kept = ArrayOfTables::new();
        for t in arr.iter() {
            let Some(label) = net_label(t) else {
                out.push(format!("a [[{key}]] entry without a net"));
                continue;
            };
            let mut t = t.clone();
            let keys: Vec<String> = t.iter().map(|(k, _)| k.to_string()).collect();
            for k in keys {
                let item = t.get(&k);
                let bad = if !allowed.contains(&k.as_str()) {
                    Some(format!("the unknown setting `{k}` of [[{key}]] {label}"))
                } else {
                    let ok = match k.as_str() {
                        "name" | "io_standard" => item.is_some_and(Item::is_str),
                        "format" => item
                            .and_then(Item::as_str)
                            .is_some_and(|f| FORMATS.contains(&f)),
                        "color" => item
                            .and_then(Item::as_str)
                            .is_some_and(|c| COLORS.contains(&c)),
                        "pin" => item.is_some_and(|p| {
                            p.is_str() || p.as_array().is_some_and(|a| a.iter().all(|v| v.is_str()))
                        }),
                        _ => true,
                    };
                    (!ok).then(|| format!("the {k} of [[{key}]] {label}, which isn't valid"))
                };
                if let Some(why) = bad {
                    t.remove(&k);
                    out.push(why);
                }
            }
            // A net list's test point without pins is taken out: a host's
            // picker can't give a list its pins. One net's stays, for a
            // host to choose its pin (cleaned_problem says it has none).
            if key == "test_point"
                && t.get("pin").is_none()
                && t.get("net").is_some_and(|n| n.as_array().is_some())
            {
                out.push(format!("[[test_point]] {label}, which has no pins"));
                continue;
            }
            kept.push(t);
        }
        // Removed and inserted again, so an inline list's key (`watch = `)
        // leaves no spacing in the [[watch]] headers.
        doc.remove(key);
        if !kept.is_empty() {
            doc.insert(key, Item::ArrayOfTables(kept));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> CheckDebugFileOutput {
        check_text(text)
    }

    const GOOD: &str =
        "clock = \"clk\"\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\n";

    #[test]
    fn a_good_file_has_no_problem() {
        let out = run(GOOD);
        assert!(out.problem.is_none() && out.cleaned.is_none() && out.removed.is_empty());
    }

    #[test]
    fn text_with_nothing_readable_has_a_problem_and_no_cleaned_copy() {
        let out = run("clock = ");
        assert!(out.problem.is_some());
        assert!(out.cleaned.is_none());
        let out = run("[[watch\n");
        assert!(out.cleaned.is_none());
    }

    #[test]
    fn lines_that_arent_toml_are_taken_out_and_the_rest_kept() {
        let out = run(
            "# my file\nclock =\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\nformat = \"hex\n\n[[watch]]\nnet = \"main.count\"\n",
        );
        assert!(out.problem.is_some());
        let cleaned = out.cleaned.unwrap();
        assert_eq!(
            cleaned,
            "# my file\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\n\n[[watch]]\nnet = \"main.count\"\n"
        );
        assert_eq!(
            out.removed,
            [
                "line 2, `clock =`, which isn't valid TOML",
                "line 7, `format = \"hex`, which isn't valid TOML",
            ]
        );
        // What only the user can fix: the clock.
        assert!(
            out.cleaned_problem
                .as_deref()
                .unwrap_or("")
                .contains("clock"),
            "{:?}",
            out.cleaned_problem
        );
    }

    #[test]
    fn salvaged_text_is_cleaned_too() {
        let out = run(
            "clock = \"clk\"\nuplink = { kind = \"uart\" }\ncolour = \nshade = 1\n\n[[watch]]\nnet = \"a.b\"\n",
        );
        assert_eq!(
            out.removed,
            [
                "line 3, `colour =`, which isn't valid TOML",
                "the unknown setting `shade`",
            ]
        );
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
    }

    #[test]
    fn cleaning_keeps_comments_and_takes_out_what_is_refused() {
        let text = format!(
            "colour = \"red\"\n# my nets\n{GOOD}\n[[watch]]\nnet = \"main.count\" # the counter\nformat = \"octal\"\n\n[[drive]]\nname = \"x\"\n\n[[test_point]]\nnet = [\"main.a\", \"main.b\"]\n\n[trigger]\nwhen = 1\n"
        );
        let out = run(&text);
        assert!(out.problem.is_some());
        let cleaned = out.cleaned.unwrap();
        assert!(cleaned.contains("# my nets"), "{cleaned}");
        assert!(cleaned.contains("# the counter"), "{cleaned}");
        assert!(
            !cleaned.contains("colour") && !cleaned.contains("octal"),
            "{cleaned}"
        );
        assert!(
            !cleaned.contains("trigger") && !cleaned.contains("test_point"),
            "{cleaned}"
        );
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
        assert_eq!(
            out.removed,
            [
                "the unknown setting `colour`",
                "`trigger`, which isn't supported yet",
                "the format of [[watch]] main.count, which isn't valid",
                "a [[drive]] entry without a net",
                "[[test_point]] main.a, main.b, which has no pins",
            ]
        );
    }

    #[test]
    fn what_cleaning_cant_fix_is_still_a_problem() {
        let out =
            run("uplink = { kind = \"uart\", speed = 9600 }\n\n[[watch]]\nnet = \"main.led\"\n");
        assert!(out.cleaned.is_some());
        assert!(
            out.cleaned_problem
                .as_deref()
                .unwrap_or("")
                .contains("clock"),
            "{:?}",
            out.cleaned_problem
        );
    }

    #[test]
    fn inline_lists_become_entries() {
        let out = run(
            "clock = \"clk\"\nuplink = { kind = \"uart\" }\nwatch = [{ net = \"a.b\", shade = 1 }]\n",
        );
        let cleaned = out.cleaned.unwrap();
        assert!(cleaned.contains("[[watch]]"), "{cleaned}");
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
    }

    mod design {
        use super::super::*;
        use crate::tools::list_nets::{BoardPin, Uart};

        fn net(path: &str, width: usize, kind: &str) -> Net {
            Net {
                path: path.into(),
                width,
                kind: kind.into(),
                can_watch: true,
                can_drive: kind == "internal",
                why_not: None,
                pin: None,
                clock_mhz: None,
                clock_name: None,
                clocks: Vec::new(),
                reading_clocks: Vec::new(),
                clock_root: (width == 1).then(|| {
                    if kind == "input" {
                        path.trim_start_matches("top.").to_string()
                    } else {
                        path.to_string()
                    }
                }),
                registers: 0,
            }
        }

        fn board_pin(pin: &str) -> BoardPin {
            BoardPin {
                pin: pin.into(),
                header: None,
                position: None,
                on: Vec::new(),
                io_standard: None,
                port: None,
                function: None,
            }
        }

        fn design() -> Design {
            let mut clk = net("top.clk", 1, "input");
            clk.clock_mhz = Some(12.0);
            let mut constant = net("top.k", 1, "internal");
            constant.can_drive = false;
            constant.can_watch = false;
            constant.why_not = Some("The design makes it a constant.".into());
            Design {
                nets: vec![
                    clk,
                    net("top.led", 1, "output"),
                    net("top.btn", 1, "input"),
                    net("top.count", 8, "internal"),
                    net("top.u_pll.clk_out", 1, "internal"),
                    net("top.a", 1, "internal"),
                    net("top.b", 1, "internal"),
                    constant,
                    net("top.wide", 2048, "internal"),
                ],
                board_pins: ["35", "10", "18", "6", "4", "1", "2", "3", "9"]
                    .into_iter()
                    .map(board_pin)
                    .collect(),
                uarts: vec![
                    Uart {
                        resource: "uart".into(),
                        tx: Some("6".into()),
                        rx: Some("4".into()),
                        io_standard: None,
                    },
                    Uart {
                        resource: "half".into(),
                        tx: None,
                        rx: Some("9".into()),
                        io_standard: None,
                    },
                ],
                pins: [("clk", "35"), ("led", "10"), ("btn", "18")]
                    .into_iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
                board_name: "Test Board".into(),
            }
        }

        const GOOD: &str =
            "clock = \"clk\"\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"top.count\"\n";

        fn codes(text: &str) -> Vec<String> {
            found(text).into_iter().map(|p| p.code).collect()
        }

        fn found(text: &str) -> Vec<Problem> {
            problems(text, "top", &design(), true)
        }

        fn with(lines: &str) -> String {
            format!("clock = \"clk\"\nuplink = {{ kind = \"uart\" }}\n{lines}")
        }

        #[test]
        fn a_good_file_has_none() {
            assert_eq!(codes(GOOD), Vec::<String>::new());
            let all = with(
                "[[watch]]\nnet = \"pin.18\"\n[[watch]]\nname = \"ab\"\nnet = [\"top.a\", \"top.b\"]\n\
                 [[drive]]\nnet = \"top.count\"\n[[test_point]]\nnet = \"top.a\"\npin = \"1\"\n",
            );
            assert_eq!(codes(&all), Vec::<String>::new());
        }

        #[test]
        fn a_missing_clock_and_uplink_are_problems_and_the_rest_is_checked() {
            let p = found("[[watch]]\nnet = \"top.nope\"\n");
            let c: Vec<&str> = p.iter().map(|p| p.code.as_str()).collect();
            assert_eq!(c, ["clock_missing", "uplink_missing", "net_not_in_design"]);
            assert_eq!(p[0].place, "clock");
            assert_eq!(p[1].place, "uplink");
            assert_eq!(
                (p[2].place.as_str(), p[2].index, p[2].net.as_deref()),
                ("watch", Some(0), Some("top.nope"))
            );
        }

        #[test]
        fn an_empty_clock_and_no_nets_are_problems() {
            let c = codes("clock = \"\"\nuplink = { kind = \"uart\" }\n");
            assert_eq!(c, ["no_nets", "clock_missing"]);
        }

        #[test]
        fn a_clock_only_a_pins_cell_may_take_is_a_problem() {
            let mut d = design();
            let clk = d.nets.iter_mut().find(|n| n.path == "top.clk").unwrap();
            clk.can_watch = false;
            clk.can_drive = false;
            clk.why_not = Some("It is wired to SB_PLL40_PAD's PACKAGEPIN, the PLL's input pin, which only the PLL may take: use the PLL's output (top.u_pll.clk_out) instead.".into());
            let p = problems(GOOD, "top", &d, true);
            assert_eq!(p.len(), 1);
            assert_eq!(
                (p[0].code.as_str(), p[0].place.as_str()),
                ("clock_unreachable", "clock")
            );
            assert!(p[0].message.starts_with(
                "The clock clk can't clock the debugger. It is wired to SB_PLL40_PAD"
            ));
        }

        #[test]
        fn nets_on_another_clock_or_a_mix_are_problems() {
            let mut d = design();
            let set = |d: &mut Design, path: &str, clocks: &[&str], reading: &[&str]| {
                let n = d.nets.iter_mut().find(|n| n.path == path).unwrap();
                n.clocks = clocks.iter().map(|c| c.to_string()).collect();
                n.reading_clocks = reading.iter().map(|c| c.to_string()).collect();
            };
            set(&mut d, "top.count", &["clk"], &["clk"]);
            set(
                &mut d,
                "top.a",
                &["top.u_pll.clk_out"],
                &["top.u_pll.clk_out"],
            );
            set(
                &mut d,
                "top.b",
                &["clk", "top.u_pll.clk_out"],
                &["clk", "top.u_pll.clk_out"],
            );
            let text = with(
                "[[watch]]\nnet = \"top.count\"\n[[watch]]\nnet = \"top.a\"\n[[watch]]\nname = \"ab\"\nnet = [\"top.b\", \"top.btn\"]\n\
                 [[drive]]\nnet = \"top.count\"\n[[drive]]\nnet = \"top.b\"\n[[test_point]]\nnet = \"top.a\"\npin = \"1\"\n",
            );
            let p = problems(&text, "top", &d, true);
            let got: Vec<(&str, &str, Option<usize>)> = p
                .iter()
                .map(|p| (p.code.as_str(), p.place.as_str(), p.index))
                .collect();
            assert_eq!(
                got,
                [
                    ("net_on_other_clock", "watch", Some(1)),
                    ("net_on_mixed_clocks", "watch", Some(2)),
                    ("net_on_mixed_clocks", "drive", Some(1)),
                ]
            );
            assert_eq!(
                p[0].message,
                "top.a comes from registers on the clock top.u_pll.clk_out, not the debugger's clock (clk): choose a net on clk, or make top.u_pll.clk_out the debugger's clock."
            );
            assert!(
                p[1].message
                    .contains("several clocks, clk and top.u_pll.clk_out")
            );
            // On the PLL's clock, top.a is fine and top.count isn't.
            let pll = text.replace("\"clk\"", "\"top.u_pll.clk_out\"\nclock_mhz = 48");
            let p = problems(&pll, "top", &d, true);
            let got: Vec<(&str, Option<usize>)> =
                p.iter().map(|p| (p.code.as_str(), p.index)).collect();
            assert_eq!(
                got,
                [
                    ("net_on_other_clock", Some(0)),
                    ("net_on_mixed_clocks", Some(2)),
                    ("net_on_other_clock", Some(0)),
                    ("net_on_mixed_clocks", Some(1)),
                ]
            );
        }

        #[test]
        fn clock_problems() {
            assert_eq!(
                codes(&GOOD.replace("\"clk\"", "\"nope\"")),
                ["clock_not_in_design"]
            );
            assert_eq!(
                codes(&GOOD.replace("\"clk\"", "\"other.x\"")),
                ["clock_not_in_design"]
            );
            assert_eq!(
                codes(&GOOD.replace("\"clk\"", "\"top.count\"")),
                ["clock_not_one_bit"]
            );
            // An internal clock needs its frequency.
            assert_eq!(
                codes(&GOOD.replace("\"clk\"", "\"top.u_pll.clk_out\"")),
                ["clock_mhz_missing"]
            );
            let pll = GOOD.replace("\"clk\"", "\"top.u_pll.clk_out\"\nclock_mhz = 48");
            assert_eq!(codes(&pll), Vec::<String>::new());
            // A port without a pin, and one not on the board's clock.
            let mut d = design();
            d.pins.remove("clk");
            let p = problems(GOOD, "top", &d, true);
            let c: Vec<&str> = p.iter().map(|p| p.code.as_str()).collect();
            assert_eq!(c, ["clock_not_on_pin"]);
            // Without a constraint file, pins aren't checked.
            assert!(problems(GOOD, "top", &d, false).is_empty());
            assert_eq!(
                codes(&GOOD.replace("\"clk\"", "\"btn\"")),
                ["clock_mhz_missing"]
            );
            let driven = with("clock_mhz = 48\n[[drive]]\nnet = \"top.u_pll.clk_out\"\n")
                .replace("\"clk\"", "\"top.u_pll.clk_out\"");
            assert_eq!(codes(&driven), ["clock_driven"]);
        }

        #[test]
        fn clock_mhz_that_isnt_a_frequency() {
            let c = codes(&GOOD.replace("\"clk\"", "\"clk\"\nclock_mhz = 0"));
            assert_eq!(c, ["clock_mhz_invalid"]);
            let c = codes(&GOOD.replace("\"clk\"", "\"clk\"\nclock_mhz = \"fast\""));
            assert_eq!(c, ["clock_mhz_invalid"]);
        }

        #[test]
        fn uart_problems() {
            let u = |uplink: &str| codes(&GOOD.replace("{ kind = \"uart\" }", uplink));
            assert_eq!(
                u("{ kind = \"uart\", resource = \"nope\" }"),
                ["uart_not_on_board"]
            );
            assert_eq!(
                u("{ kind = \"uart\", resource = \"half\" }"),
                ["uart_pins_missing"]
            );
            assert_eq!(
                u("{ kind = \"uart\", tx = \"1\", rx = \"1\" }"),
                ["uart_pins_same"]
            );
            assert_eq!(
                u("{ kind = \"uart\", tx = \"1\", rx = \"77\" }"),
                ["uart_pin_not_on_board"]
            );
            assert_eq!(
                u("{ kind = \"uart\", tx = \"10\", rx = \"2\" }"),
                ["uart_in_use"]
            );
            assert_eq!(
                u("{ kind = \"uart\", tx = \"1\", rx = \"2\" }"),
                Vec::<String>::new()
            );
            assert_eq!(u("{ kind = \"uart\", baud = 0 }"), ["baud_invalid"]);
            // 12 MHz can't make 2 Mbaud (6 clocks a bit), or 1.3 Mbaud
            // closely enough (9.23 clocks a bit).
            assert_eq!(
                u("{ kind = \"uart\", baud = 2000000 }"),
                ["baud_unreachable"]
            );
            assert_eq!(
                u("{ kind = \"uart\", baud = 1300000 }"),
                ["baud_unreachable"]
            );
            assert_eq!(u("{ kind = \"uart\", baud = 9600 }"), Vec::<String>::new());
            let p = found(&GOOD.replace(
                "{ kind = \"uart\" }",
                "{ kind = \"uart\", tx = \"10\", rx = \"2\" }",
            ));
            assert_eq!(
                (p[0].pin.as_deref(), p[0].port.as_deref()),
                (Some("10"), Some("led"))
            );
            let mut d = design();
            d.uarts.clear();
            let p = problems(GOOD, "top", &d, true);
            assert_eq!(p[0].code, "no_uart");
        }

        #[test]
        fn net_problems() {
            assert_eq!(
                codes(&with("[[watch]]\nnet = \"count\"\n")),
                ["net_outside_top"]
            );
            assert_eq!(
                codes(&with("[[watch]]\nnet = \"top.k\"\n")),
                ["net_cannot_watch"]
            );
            assert_eq!(
                codes(&with("[[drive]]\nnet = \"top.k\"\n")),
                ["net_cannot_drive"]
            );
            assert_eq!(
                codes(&with("[[drive]]\nnet = \"top.btn\"\n")),
                ["net_cannot_drive"]
            );
            assert_eq!(
                codes(&with("[[watch]]\nnet = \"pin.2\"\n")),
                ["pin_without_port"]
            );
            assert_eq!(
                codes(&with(
                    "[[watch]]\nname = \"ac\"\nnet = [\"top.a\", \"top.count\"]\n"
                )),
                ["list_member_not_one_bit"]
            );
            let p = found(&with(
                "[[watch]]\nnet = \"top.a\"\n[[watch]]\nnet = \"top.nope\"\n",
            ));
            assert_eq!(
                (p[0].code.as_str(), p[0].index),
                ("net_not_in_design", Some(1))
            );
            assert_eq!(
                codes(&with("[[watch]]\nnet = \"top.wide\"\n")),
                ["too_many_bits"]
            );
            let p = problems(GOOD, "pin", &design(), true);
            assert_eq!(p[0].code, "top_named_pin");
        }

        #[test]
        fn a_pin_in_drive_is_refused_by_the_file_itself() {
            // config::parse refuses it before the design is looked at.
            let c = codes(&with("[[drive]]\nnet = \"pin.18\"\n"));
            assert!(c == ["file_refused"] || c == ["drive_pin"], "{c:?}");
        }

        #[test]
        fn test_point_problems() {
            let t = |entries: &str| codes(&with(entries));
            assert_eq!(
                t("[[test_point]]\nnet = \"top.a\"\npin = \"\"\n"),
                ["test_point_no_pin"]
            );
            assert_eq!(
                t("[[test_point]]\nnet = \"top.a\"\npin = [\"1\", \"2\"]\n"),
                ["test_point_width"]
            );
            assert_eq!(
                t("[[test_point]]\nnet = \"top.a\"\npin = \"10\"\n"),
                ["test_point_pin_in_use"]
            );
            assert_eq!(
                t("[[test_point]]\nnet = \"top.a\"\npin = \"6\"\n"),
                ["test_point_pin_uplink"]
            );
            assert_eq!(
                t("[[test_point]]\nnet = \"top.a\"\npin = \"77\"\n"),
                ["test_point_pin_not_on_board"]
            );
            assert_eq!(
                t(
                    "[[test_point]]\nname = \"ab\"\nnet = [\"top.a\", \"top.b\"]\npin = [\"1\", \"1\"]\n"
                ),
                ["test_point_pin_taken"]
            );
            let p = found(&with(
                "[[test_point]]\nnet = \"top.a\"\npin = \"\"\n[[test_point]]\nnet = \"top.b\"\npin = \"1\"\n\
                 [[test_point]]\nnet = \"top.led\"\npin = \"1\"\n[[test_point]]\nnet = \"top.btn\"\npin = \"10\"\n",
            ));
            let got: Vec<(&str, Option<usize>, Option<&str>)> = p
                .iter()
                .map(|p| (p.code.as_str(), p.index, p.net.as_deref()))
                .collect();
            assert_eq!(
                got,
                [
                    ("test_point_no_pin", Some(0), Some("top.a")),
                    ("test_point_pin_taken", Some(2), Some("top.led")),
                    ("test_point_pin_in_use", Some(3), Some("top.btn")),
                ]
            );
        }

        #[test]
        fn text_that_isnt_toml_is_refused() {
            assert_eq!(codes("clock = \n[[watch"), ["file_refused"]);
        }

        #[test]
        fn design_inputs_need_board_and_the_rest() {
            let base = CheckDebugFileInput {
                text: GOOD.into(),
                board: None,
                board_variant: None,
                custom_boards_folder: None,
                top_module: None,
                source_folder: None,
                source_files: None,
                defines: BTreeMap::new(),
                constraint_file: None,
            };
            assert!(design_input(&base).unwrap().is_none());
            let only_top = CheckDebugFileInput {
                top_module: Some("top".into()),
                ..base
            };
            assert!(design_input(&only_top).is_err());
            let board = CheckDebugFileInput {
                board: Some("b".into()),
                ..only_top
            };
            assert!(design_input(&board).is_err());
            let all = CheckDebugFileInput {
                source_folder: Some("/x".into()),
                source_files: Some(vec!["top.v".into()]),
                ..board
            };
            let d = design_input(&all).unwrap().unwrap();
            assert_eq!(d.top_module, "top");
        }
    }
}
