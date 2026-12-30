//! The edit_constraint_file tool (docs/tool-api.md): reads and edits a pin
//! file's text (crate::pin_file) for a board, so a host can show it as a
//! form. As edit_debug_file and edit_wizards_file, it takes the text and
//! gives it back, and writes no files.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::list_ports::{Port, PortDirection};
use super::{Call, EngineTool};
use crate::board_pins::{self, BoardPins, PinInfo, bank_voltage, is_plain, standard_text};
use crate::catalog::Toolchain;
use crate::errors::ToolError;
use crate::pin_file::{OtherLine, PULL_UPS, PinFile, Placed, Setting, mhz_text, settings_of};
use crate::pin_options::{PinOption, Use, file_options, port_options};
use crate::state::EngineState;

pub struct EditConstraintFile;

impl EngineTool for EditConstraintFile {
    const NAME: &'static str = "edit_constraint_file";
    const DESCRIPTION: &'static str = "Reads and edits a pin (constraint) file's text (.pcf, \
        .lpf, .cst or .xdc, by the board's FPGA family), changing only what the operations \
        say: comments, layout and lines it doesn't read stay as they are. Give the board, the \
        text (absent or empty for a new file) and operations, applied in order, each an \
        object with its op and the port as pin files name it (clk, or one bit of a bus, \
        led[0]): set_pin (pin: the FPGA pin; it also sets the I/O standard the board uses \
        on that pin and, for an input on a board clock, the clock's speed, so call it alone \
        for the usual case; without pin, the port leaves the file with its settings); \
        set_io_standard (value, such as LVCMOS33), set_pull (value: up, down or none, \
        or a stronger pull-up, such as up_10k, from get_board_pins' pulls), \
        set_drive (ma), set_clock (mhz), set_global_clock (value, such as BUFG; Gowin), \
        set_bank_voltage (value, such as 3.3; Gowin), set_option (a port's other settings: name and value, \
        as get_board_pins' settings.options lists them, such as slew_rate and fast) and \
        set_file_option (name and value, from settings.file_options), each without its value to take the \
        setting out. get_board_pins gives the pins and values to choose from. It returns \
        the new text, for the host to write, changed, entries (every port the file names, \
        with its pin and settings, and its problems: a pin used twice, a pin the FPGA \
        doesn't have, a voltage other than the board's), missing (with ports, the bits \
        without a pin) and other_lines, which it keeps but doesn't read. With ports \
        (list_ports' answer, passed as it is), it also checks the file against the design. \
        Without operations it only reads the file. It writes no files.";
    const READ_ONLY: bool = true;
    type Input = EditConstraintFileInput;
    type Output = EditConstraintFileOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditConstraintFileInput {
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The pin file's text; absent or empty for a new file.
    #[serde(default)]
    pub text: Option<String>,
    /// What to change, applied in order; none to only read the file.
    #[serde(default)]
    pub operations: Vec<PinOperation>,
    /// The design's ports, as list_ports gives them, to check the file
    /// against them.
    #[serde(default)]
    pub ports: Option<Vec<Port>>,
}

/// One change to the pin file, of one port: a port of one bit by its name
/// (clk), a bus one bit at a time (led[0]).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PinOperation {
    /// Puts the port on an FPGA pin, with the I/O standard the board uses
    /// there and, on a board clock, its speed (one set by hand stays).
    /// Without pin, takes the port out of the file with its settings.
    SetPin {
        port: String,
        #[serde(default)]
        pin: Option<String>,
    },
    /// Sets the I/O standard, such as LVCMOS33.
    SetIoStandard {
        port: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// Sets the pull resistor: up, down or none, or on iCE40 UltraPlus a
    /// stronger pull-up, one of get_board_pins' settings.pulls (up_10k,
    /// up_6.8k, up_3.3k).
    SetPull {
        port: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// Sets the drive strength in mA.
    SetDrive {
        port: String,
        #[serde(default)]
        ma: Option<u32>,
    },
    /// Sets the speed of the clock on the port, in MHz.
    SetClock {
        port: String,
        #[serde(default)]
        mhz: Option<f64>,
    },
    /// Sets the clock line the port's signal takes, such as BUFG (Gowin).
    SetGlobalClock {
        port: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// Sets the supply voltage of the pin's bank, such as 3.3 (Gowin).
    SetBankVoltage {
        port: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// Sets one of a port's other settings, get_board_pins' settings.options:
    /// name and one of its values, such as slew_rate and fast.
    SetOption {
        port: String,
        name: Setting,
        #[serde(default)]
        value: Option<String>,
    },
    /// Sets one of the whole design's settings, get_board_pins'
    /// settings.file_options: name and one of its values (ECP5's SYSCONFIG).
    SetFileOption {
        name: Setting,
        #[serde(default)]
        value: Option<String>,
    },
}

/// How serious a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemLevel {
    /// The build fails or the design can't work.
    Error,
    /// Worth a look.
    Warning,
    /// Only good to know.
    Info,
}

/// Something to know about a port's place or settings.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PinProblem {
    pub level: ProblemLevel,
    /// For people, in a sentence.
    pub text: String,
}

/// A port as the pin file has it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PinEntry {
    /// The port, or one bit of a bus, as the file names it.
    pub port: String,
    /// Whether the design has it; omitted without ports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_design: Option<bool>,
    /// The line that places it (or its first line), from 1.
    pub line: usize,
    /// Its FPGA pin; omitted when the file only has settings for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub io_standard: Option<String>,
    /// up, down, keeper or none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_ma: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_mhz: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_clock: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bank_voltage: Option<String>,
    /// Its other settings that the file sets, by name (get_board_pins'
    /// settings.options), such as {"slew_rate": "fast"}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// Its settings for people, such as "3.3 V, pull-up"; empty for none.
    pub settings_text: String,
    /// The settings to offer for it: those its direction has a use for, and
    /// those it has.
    pub offers: Vec<Setting>,
    /// What the file says about it that this tool doesn't read, as written,
    /// such as HYSTERESIS=ON. Edits keep it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<PinProblem>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EditConstraintFileOutput {
    /// The new text, for the host to write.
    pub text: String,
    /// Whether text differs from the text given.
    pub changed: bool,
    /// Every port the file names, in the file's order.
    pub entries: Vec<PinEntry>,
    /// The design's bits that have no pin, in the ports' order; empty
    /// without ports.
    pub missing: Vec<String>,
    /// The whole design's settings that the file sets, by name
    /// (get_board_pins' settings.file_options).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub file_options: BTreeMap<String, String>,
    /// The lines that aren't one port's pin or setting, such as SYSCONFIG.
    /// Edits keep them.
    pub other_lines: Vec<OtherLine>,
}

pub async fn run(
    state: &EngineState,
    input: EditConstraintFileInput,
    call: &Call,
) -> Result<EditConstraintFileOutput, ToolError> {
    let (board, pins) = super::get_board_pins::read(
        state,
        call,
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
    )
    .await?;
    edit(
        board.fpga.family.toolchain(),
        &pins,
        input.text.as_deref().unwrap_or(""),
        &input.operations,
        input.ports.as_deref(),
    )
}

/// The text with the operations applied, and what it says.
fn edit(
    toolchain: Toolchain,
    board: &BoardPins,
    text: &str,
    operations: &[PinOperation],
    ports: Option<&[Port]>,
) -> Result<EditConstraintFileOutput, ToolError> {
    let mut file = PinFile::read(toolchain, text);
    for (i, op) in operations.iter().enumerate() {
        apply(&mut file, board, ports, op)
            .map_err(|why| ToolError::request(format!("operations[{i}]: {why}")))?;
    }
    let mut placed = file.ports();
    for p in &mut placed {
        p.port = name_in_design(ports, &p.port);
    }
    let view = View {
        toolchain,
        board,
        ports,
        all: &placed,
    };
    let missing = ports
        .into_iter()
        .flatten()
        .flat_map(|p| &p.bits)
        .filter(|b| !placed.iter().any(|p| p.port == **b && p.pin.is_some()))
        .cloned()
        .collect();
    Ok(EditConstraintFileOutput {
        changed: file.text() != text,
        entries: placed.iter().map(|p| view.entry(p)).collect(),
        missing,
        file_options: owned(&file.options()),
        other_lines: file.others().to_vec(),
        text: file.text().to_string(),
    })
}

fn owned(options: &BTreeMap<&str, &str>) -> BTreeMap<String, String> {
    options
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Whether a port's name can be in a pin file: a name, or a bus's bit.
fn check_port(port: &str) -> Result<(), String> {
    let ok = !port.is_empty()
        && port
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_$[].".contains(c));
    ok.then_some(())
        .ok_or_else(|| format!("{port:?} isn't a port's name, such as clk or led[0]."))
}

fn apply(
    file: &mut PinFile,
    board: &BoardPins,
    ports: Option<&[Port]>,
    op: &PinOperation,
) -> Result<(), String> {
    use PinOperation::*;
    let (port, setting, value) = match op {
        SetPin { port, pin } => {
            check_port(port)?;
            let port = &name_in_file(file, ports, port);
            return match pin.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
                Some(pin) => place(file, board, ports, port, pin),
                None => {
                    file.remove(port);
                    Ok(())
                }
            };
        }
        SetIoStandard { port, value } => (port, Setting::IoStandard, value.clone()),
        SetPull { port, value } => (port, Setting::Pull, value.clone()),
        SetDrive { port, ma } => (port, Setting::DriveMa, ma.map(|m| m.to_string())),
        SetClock { port, mhz } => (port, Setting::ClockMhz, mhz.map(|m| m.to_string())),
        SetGlobalClock { port, value } => (port, Setting::GlobalClock, value.clone()),
        SetBankVoltage { port, value } => (port, Setting::BankVoltage, value.clone()),
        SetOption { port, name, value } => {
            let o = port_options(file.toolchain())
                .iter()
                .find(|o| o.setting == *name)
                .ok_or("This board's pin file has no such setting of a port.")?;
            let own = &name_in_file(file, ports, port);
            if value.is_some()
                && let Some(p) = file.port(own)
                && let Some(why) = refused(o, file.toolchain(), board, &p)
            {
                return Err(why.into());
            }
            (port, *name, value.clone())
        }
        SetFileOption { name, value } => {
            if !file_options(file.toolchain())
                .iter()
                .any(|o| o.setting == *name)
            {
                return Err(
                    "This board's pin file has no such setting of the whole design.".into(),
                );
            }
            return file.set_option(*name, value.as_deref().filter(|v| !v.is_empty()));
        }
    };
    check_port(port)?;
    let port = &name_in_file(file, ports, port);
    if value
        .as_deref()
        .is_some_and(|v| lacks_strength(board, setting, v))
    {
        return Err(NO_STRENGTHS.into());
    }
    file.set(port, setting, value.as_deref().filter(|v| !v.is_empty()))
}

/// The pin file's name for a port of the design (name_in_design).
fn name_in_file(file: &PinFile, ports: Option<&[Port]>, port: &str) -> String {
    if file.port(port).is_some() {
        return port.to_string();
    }
    file.ports()
        .into_iter()
        .map(|p| p.port)
        .find(|p| name_in_design(ports, p) == port)
        .unwrap_or_else(|| port.to_string())
}

/// Why a port's pin or I/O standard can't have an option.
fn refused(
    o: &PinOption,
    toolchain: Toolchain,
    board: &BoardPins,
    p: &Placed,
) -> Option<&'static str> {
    if !board.settings.options.iter().any(|x| x.name == o.setting) {
        return Some("This board's FPGA has no such setting: the build ignores it.");
    }
    let info = board.pins.iter().find(|i| Some(&i.pin) == p.pin.as_ref());
    let bank = info.and_then(|i| i.bank.as_deref());
    o.refused(toolchain, bank, p.io_standard.as_deref())
}

/// Whether a value is a pull-up strength the board's FPGA doesn't have.
fn lacks_strength(board: &BoardPins, setting: Setting, value: &str) -> bool {
    setting == Setting::Pull
        && PULL_UPS[1..].iter().any(|p| p.0 == value)
        && !board.settings.pulls.iter().any(|c| c.value == value)
}

const NO_STRENGTHS: &str = "This FPGA's pull-ups have only one strength.";

/// Puts a port on a pin, with what the board says of that pin.
fn place(
    file: &mut PinFile,
    board: &BoardPins,
    ports: Option<&[Port]>,
    port: &str,
    pin: &str,
) -> Result<(), String> {
    let Some(new) = board.pins.iter().find(|p| p.pin.eq_ignore_ascii_case(pin)) else {
        return Err(format!("This FPGA has no pin {pin}."));
    };
    let has = |s| board.settings.settings.contains(&s);
    let was = file.port(port);
    let old = was
        .as_ref()
        .and_then(|w| board.pins.iter().find(|p| Some(&p.pin) == w.pin.as_ref()));
    file.place(port, &new.pin);
    if let Some(standard) = new
        .io_standard
        .as_deref()
        .filter(|_| has(Setting::IoStandard))
    {
        file.set(port, Setting::IoStandard, Some(standard))?;
        let was = was.as_ref();
        if was.is_some_and(|w| w.bank_voltage.is_some()) {
            file.set(port, Setting::BankVoltage, bank_voltage(standard))?;
        }
        // A strength the new voltage doesn't have goes.
        let strengths = board_pins::drives(file.toolchain(), standard);
        if was
            .and_then(|w| w.drive_ma)
            .is_some_and(|ma| !strengths.contains(&ma))
        {
            file.set(port, Setting::DriveMa, None)?;
        }
    }
    // The clock's speed follows the board's clocks, unless it was set to
    // something else by hand.
    if has(Setting::ClockMhz) && direction(ports, port) != Some(PortDirection::Output) {
        let set = was.as_ref().and_then(|w| w.clock_mhz);
        let follows = match (set, old.and_then(|o| o.clock_mhz)) {
            // iCE40's build knows the board's clocks without it.
            (None, _) => file.toolchain() != Toolchain::Ice40,
            (Some(a), Some(b)) => same_speed(a, b),
            (Some(_), None) => false,
        };
        if follows {
            let mhz = new.clock_mhz.map(|m| m.to_string());
            file.set(port, Setting::ClockMhz, mhz.as_deref())?;
        }
    }
    Ok(())
}

/// Whether two speeds are the same, as pin files round them.
fn same_speed(a: f64, b: f64) -> bool {
    (a - b).abs() <= b * 1e-4
}

fn port_of<'a>(ports: Option<&'a [Port]>, bit: &str) -> Option<&'a Port> {
    ports?.iter().find(|p| p.bits.iter().any(|b| b == bit))
}

/// The design's name for a port the pin file names. nextpnr takes a port of
/// one bit with or without [0]: led for `output [0:0] led`, or led[0] for
/// `output led`.
fn name_in_design(ports: Option<&[Port]>, port: &str) -> String {
    let plain = |s: &str| s.strip_suffix("[0]").unwrap_or(s).to_string();
    let one = || {
        ports?
            .iter()
            .filter_map(|p| match p.bits.as_slice() {
                [one] => Some(one),
                _ => None,
            })
            .find(|one| plain(one) == plain(port))
    };
    if port_of(ports, port).is_some() {
        return port.to_string();
    }
    one().cloned().unwrap_or_else(|| port.to_string())
}

fn direction(ports: Option<&[Port]>, bit: &str) -> Option<PortDirection> {
    port_of(ports, bit).map(|p| p.direction)
}

/// What entries are made from.
struct View<'a> {
    toolchain: Toolchain,
    board: &'a BoardPins,
    ports: Option<&'a [Port]>,
    all: &'a [Placed],
}

/// A Gowin I/O's own name, which nextpnr takes in place of a pin's.
fn is_io_name(pin: &str) -> bool {
    pin.len() > 4 && pin.starts_with("IO") && pin[2..].starts_with(['T', 'B', 'L', 'R'])
}

/// "3.3 V" runs, "LVDS" is used.
fn board_uses(standard: &str) -> String {
    if is_plain(standard) {
        format!("The board runs this pin at {}.", standard_text(standard))
    } else {
        format!("The board uses {standard} on this pin.")
    }
}

impl View<'_> {
    fn info(&self, pin: &str) -> Option<&PinInfo> {
        self.board.pins.iter().find(|p| p.pin == pin)
    }

    fn entry(&self, p: &Placed) -> PinEntry {
        PinEntry {
            port: p.port.clone(),
            in_design: self.ports.map(|_| port_of(self.ports, &p.port).is_some()),
            line: p.line,
            pin: p.pin.clone(),
            io_standard: p.io_standard.clone(),
            pull: p.pull.clone(),
            drive_ma: p.drive_ma,
            clock_mhz: p.clock_mhz,
            global_clock: p.global_clock.clone(),
            bank_voltage: p.bank_voltage.clone(),
            options: owned(&p.options),
            settings_text: settings_text(self.toolchain, p),
            offers: self.offers(p),
            unread: p.unread.clone(),
            problems: self.problems(p),
        }
    }

    fn offers(&self, p: &Placed) -> Vec<Setting> {
        let direction = direction(self.ports, &p.port);
        let output = direction == Some(PortDirection::Output);
        let input = direction == Some(PortDirection::Input);
        let plain = p.io_standard.as_deref().is_none_or(is_plain);
        settings_of(self.toolchain)
            .iter()
            .copied()
            .filter(|s| match s {
                Setting::ClockMhz => !output || p.clock_mhz.is_some(),
                // An output that drives its pin has no use for one.
                Setting::Pull => {
                    !output || p.pull.is_some() || p.options.get("open_drain") == Some(&"on")
                }
                Setting::DriveMa => p.drive_ma.is_some() || (!input && plain),
                Setting::GlobalClock => {
                    p.global_clock.is_some() || self.clocks(p) || direction.is_none()
                }
                _ => true,
            })
            .chain(
                port_options(self.toolchain)
                    .iter()
                    .filter(|o| {
                        let used = match o.used_by {
                            Use::Inputs => !output,
                            Use::Outputs => !input,
                            Use::All => true,
                        };
                        p.options.contains_key(o.name)
                            || (used && refused(o, self.toolchain, self.board, p).is_none())
                    })
                    .map(|o| o.setting),
            )
            .collect()
    }

    /// Whether the port clocks the design.
    fn clocks(&self, p: &Placed) -> bool {
        port_of(self.ports, &p.port).is_some_and(|x| x.clock)
    }

    fn problems(&self, p: &Placed) -> Vec<PinProblem> {
        let mut out = Vec::new();
        let mut say = |level, text: String| out.push(PinProblem { level, text });
        use ProblemLevel::*;
        if p.placed > 1 {
            say(Error, "Several lines give this port a pin.".into());
        }
        if p.pull
            .as_deref()
            .is_some_and(|v| lacks_strength(self.board, Setting::Pull, v))
        {
            say(Error, NO_STRENGTHS.into());
        }
        if let Some(s) = p.io_standard.as_deref()
            && let Some(c) = self
                .board
                .settings
                .io_standards
                .iter()
                .find(|c| c.value == s)
            && let (Some(only), Some(is)) = (c.only, direction(self.ports, &p.port))
            && only != is
        {
            let which = if only == PortDirection::Input {
                "input"
            } else {
                "output"
            };
            say(Error, format!("Only an {which} can use {s}."));
        }
        for o in port_options(self.toolchain) {
            if p.options.contains_key(o.name)
                && let Some(why) = refused(o, self.toolchain, self.board, p)
            {
                say(Error, why.into());
            }
        }
        let Some(pin) = p.pin.as_deref() else {
            return out;
        };
        let Some(info) = self.info(pin) else {
            if self.toolchain != Toolchain::Gowin || !is_io_name(pin) {
                say(Error, format!("This FPGA has no pin {pin}."));
            }
            return out;
        };
        // Only the design's ports share a pin: a line of another port does
        // nothing.
        let twin = self.all.iter().find(|o| {
            o.port != p.port
                && o.pin.as_deref() == Some(pin)
                && (self.ports.is_none() || port_of(self.ports, &o.port).is_some())
        });
        if let Some(t) = twin {
            say(Error, format!("{} is on this pin too.", t.port));
        }
        // A port named as the pin a design must drive is that drive.
        if let Some(w) = &info.warning
            && !info.places.contains(&p.port)
        {
            say(Warning, w.clone());
        }
        let has = |s| settings_of(self.toolchain).contains(&s);
        if has(Setting::IoStandard) {
            match (&info.io_standard, &p.io_standard) {
                (Some(b), Some(s)) if b != s => say(Warning, board_uses(b)),
                (Some(b), None) => say(Warning, format!("No voltage is set. {}", board_uses(b))),
                (None, None) if self.toolchain == Toolchain::Openxc7 => {
                    say(Warning, "No voltage is set.".into())
                }
                _ => {}
            }
        }
        if let (Some(b), Some(v)) = (
            info.io_standard.as_deref().and_then(bank_voltage),
            p.bank_voltage.as_deref(),
        ) && b.parse::<f64>().ok() != v.parse::<f64>().ok()
        {
            say(
                Warning,
                format!("The board supplies this pin's group with {b} V."),
            );
        }
        if let (Some(s), Some(ma)) = (p.io_standard.as_deref(), p.drive_ma)
            && is_plain(s)
            && !board_pins::drives(self.toolchain, s).contains(&ma)
        {
            say(
                Warning,
                format!("{} pins have no {ma} mA drive strength.", standard_text(s)),
            );
        }
        if has(Setting::ClockMhz) {
            match (info.clock_mhz, p.clock_mhz) {
                (_, None) if self.clocks(p) && self.toolchain != Toolchain::Ice40 => say(
                    Warning,
                    "This port clocks your design, but its speed isn't set.".into(),
                ),
                (Some(b), Some(m)) if !same_speed(m, b) => say(
                    Warning,
                    format!("The board's clock runs at {} MHz.", mhz_text(b)),
                ),
                _ => {}
            }
            if (self.clocks(p) || p.clock_mhz.is_some()) && info.clock_pin == Some(false) {
                say(Warning, "This isn't one of the FPGA's clock pins.".into());
            }
        }
        if twin.is_none() && info.places.len() > 1 {
            say(Info, format!("Also {}.", info.places[1..].join(" and ")));
        }
        out
    }
}

/// A port's settings for people.
fn settings_text(toolchain: Toolchain, p: &Placed) -> String {
    let options = port_options(toolchain).iter().filter_map(|o| {
        let value = p.options.get(o.name)?;
        let name = o.text.to_lowercase();
        Some(match *value {
            "on" => name,
            "off" => format!("no {name}"),
            v => format!("{} {name}", o.value_text(v)?.to_lowercase()),
        })
    });
    let pull = p.pull.as_deref().map(|p| match p {
        "up" => "pull-up".to_string(),
        "down" => "pull-down".to_string(),
        "none" => "no pull".to_string(),
        "keeper" => "keeps its value".to_string(),
        other => match PULL_UPS.iter().find(|p| p.0 == other) {
            Some((_, _, ohms)) => format!("pull-up {ohms}"),
            None => other.to_string(),
        },
    });
    [
        p.clock_mhz.map(|m| format!("{} MHz", mhz_text(m))),
        p.io_standard
            .as_deref()
            .map(|s| standard_text(s).to_string()),
        pull,
        p.drive_ma.map(|m| format!("{m} mA")),
        p.global_clock.as_ref().map(|_| "global clock".to_string()),
        p.bank_voltage.as_ref().map(|v| format!("group {v} V")),
    ]
    .into_iter()
    .flatten()
    .chain(options)
    .collect::<Vec<_>>()
    .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board_pins::PinSettings;
    use serde_json::json;

    /// Pins as (pin, places, standard, clock, clock pin).
    type Pin<'a> = (&'a str, &'a [&'a str], Option<&'a str>, Option<f64>);

    fn board(toolchain: Toolchain, pins: &[Pin]) -> BoardPins {
        BoardPins {
            groups: Vec::new(),
            pins: pins
                .iter()
                .map(|(pin, places, io, mhz)| PinInfo {
                    pin: pin.to_string(),
                    places: places.iter().map(|s| s.to_string()).collect(),
                    io_standard: io.map(String::from),
                    clock_mhz: *mhz,
                    warning: None,
                    bank: None,
                    clock_pin: (toolchain == Toolchain::Openxc7).then_some(mhz.is_some()),
                })
                .collect(),
            settings: PinSettings {
                settings: settings_of(toolchain).to_vec(),
                io_standards: Vec::new(),
                pulls: Vec::new(),
                default_pull: None,
                default_drive_ma: None,
                options: board_pins::offered(port_options(toolchain)),
                file_options: board_pins::offered(file_options(toolchain)),
                global_clocks: Vec::new(),
                bank_voltages: Vec::new(),
            },
        }
    }

    fn arty() -> BoardPins {
        board(
            Toolchain::Openxc7,
            &[
                ("F14", &["Clock, 12 MHz"], Some("LVCMOS33"), Some(12.0)),
                ("R2", &["Clock, 100 MHz"], Some("SSTL135"), Some(100.0)),
                ("E18", &["LED 0", "PMOD JA, pin 1"], Some("LVCMOS33"), None),
                ("A1", &[], None, None),
            ],
        )
    }

    fn ports() -> Vec<Port> {
        serde_json::from_value(json!([
            {"name": "clk", "direction": "input", "bits": ["clk"], "clock": true},
            {"name": "led", "direction": "output", "range": "[1:0]", "bits": ["led[0]", "led[1]"]},
        ]))
        .unwrap()
    }

    fn run(
        t: Toolchain,
        b: &BoardPins,
        text: &str,
        ops: serde_json::Value,
    ) -> EditConstraintFileOutput {
        let ops: Vec<PinOperation> = serde_json::from_value(ops).unwrap();
        edit(t, b, text, &ops, Some(&ports())).unwrap()
    }

    #[test]
    fn a_pin_brings_the_boards_voltage_and_clock() {
        let b = arty();
        let t = Toolchain::Openxc7;
        let one = run(
            t,
            &b,
            "",
            json!([{"op": "set_pin", "port": "clk", "pin": "f14"}]),
        );
        assert_eq!(
            one.text,
            "set_property -dict {PACKAGE_PIN F14 IOSTANDARD LVCMOS33} [get_ports {clk}]\n\
             create_clock -period 83.333 [get_ports {clk}]\n"
        );
        assert_eq!(one.entries[0].settings_text, "12 MHz, 3.3 V");
        assert!(one.entries[0].problems.is_empty());
        assert_eq!(one.missing, ["led[0]", "led[1]"]);
        let two = run(
            t,
            &b,
            &one.text,
            json!([{"op": "set_pin", "port": "clk", "pin": "R2"}]),
        );
        assert_eq!(
            two.text,
            "set_property -dict {PACKAGE_PIN R2 IOSTANDARD SSTL135} [get_ports {clk}]\n\
             create_clock -period 10.000 [get_ports {clk}]\n"
        );
        // A speed set by hand stays.
        let own = run(
            t,
            &b,
            &one.text,
            json!([
            {"op": "set_clock", "port": "clk", "mhz": 50}, {"op": "set_pin", "port": "clk", "pin": "R2"}]),
        );
        assert_eq!(own.entries[0].clock_mhz, Some(50.0));
        assert_eq!(
            own.entries[0].problems[0].text,
            "The board's clock runs at 100 MHz."
        );
        let none = run(t, &b, &two.text, json!([{"op": "set_pin", "port": "clk"}]));
        assert_eq!((none.text.as_str(), none.changed), ("", true));
    }

    #[test]
    fn pull_up_strengths_are_the_ultraplus_only() {
        let t = Toolchain::Ice40;
        let mut b = board(t, &[("2", &[], None, None)]);
        let text = "set_io -pullup yes -pullup_resistor 3P3K clk 2\n";
        let refused = run(t, &b, text, json!([]));
        assert_eq!(refused.entries[0].problems[0].text, NO_STRENGTHS);
        let op: Vec<PinOperation> =
            serde_json::from_value(json!([{"op": "set_pull", "port": "clk", "value": "up_10k"}]))
                .unwrap();
        assert!(edit(t, &b, text, &op, None).is_err());
        b.settings.pulls = PULL_UPS
            .iter()
            .map(|p| board_pins::Choice {
                value: p.0.into(),
                text: p.2.into(),
            })
            .collect();
        let r = edit(t, &b, text, &op, None).unwrap();
        assert_eq!(r.text, "set_io -pullup yes -pullup_resistor 10K clk 2\n");
        assert_eq!(r.entries[0].settings_text, "pull-up 10 kΩ");
        assert!(r.entries[0].problems.is_empty());
    }

    // nextpnr takes a port of one bit with or without [0].
    #[test]
    fn a_port_of_one_bit_goes_by_the_designs_name() {
        let b = board(Toolchain::Gowin, &[("3", &[], None, None)]);
        let ports: Vec<Port> = serde_json::from_value(json!([
            {"name": "q", "direction": "output", "range": "[0:0]", "bits": ["q[0]"]},
            {"name": "led", "direction": "output", "range": "[1:0]", "bits": ["led[0]", "led[1]"]},
        ]))
        .unwrap();
        let ops: Vec<PinOperation> = serde_json::from_value(json!([
            {"op": "set_option", "port": "q[0]", "name": "open_drain", "value": "on"},
            {"op": "set_option", "port": "q[0]", "name": "slew_rate", "value": "slow"},
        ]))
        .unwrap();
        let text = "IO_LOC \"q\" 3;\nIO_LOC \"led\" 4;\n";
        let r = edit(Toolchain::Gowin, &b, text, &ops, Some(&ports)).unwrap();
        assert_eq!(
            r.text,
            "IO_LOC \"q\" 3;\nIO_PORT \"q\" OPEN_DRAIN=ON SLEW_RATE=SLOW;\nIO_LOC \"led\" 4;\n"
        );
        assert_eq!(r.entries[0].port, "q[0]");
        assert_eq!(r.entries[0].in_design, Some(true));
        assert_eq!(r.entries[0].settings_text, "slow slew rate, open drain");
        assert!(r.entries[0].offers.contains(&Setting::OpenDrain));
        // A bus's name alone is no bit of it.
        assert_eq!(r.entries[1].in_design, Some(false));
        assert_eq!(r.missing, ["led[0]", "led[1]"]);
    }

    #[test]
    fn options_are_offered_where_they_work() {
        let mut b = board(
            Toolchain::Ecp5,
            &[("A1", &[], None, None), ("G1", &[], None, None)],
        );
        b.pins[0].bank = Some("0".into());
        b.pins[1].bank = Some("7".into());
        let text = "LOCATE COMP \"clk\" SITE \"G1\";\nIOBUF PORT \"clk\" IO_TYPE=LVCMOS18 CLAMP=ON;\n\
                    LOCATE COMP \"led[0]\" SITE \"A1\";\nSYSCONFIG TRANSFR=ON;\n";
        let r = run(Toolchain::Ecp5, &b, text, json!([]));
        let clk = &r.entries[0];
        assert!(clk.offers.contains(&Setting::Termination));
        assert!(clk.offers.contains(&Setting::Hysteresis));
        assert!(!clk.offers.contains(&Setting::DiffResistor));
        assert!(!clk.offers.contains(&Setting::SlewRate));
        // The file has it, so it's shown, with what's wrong.
        assert!(clk.offers.contains(&Setting::Clamp));
        assert!(clk.problems.iter().any(|p| p.text.contains("clamp")));
        let led = &r.entries[1];
        assert!(led.offers.contains(&Setting::SlewRate));
        assert!(!led.offers.contains(&Setting::Hysteresis));
        assert!(!led.offers.contains(&Setting::Pull));
        assert_eq!(r.file_options["transfr"], "on");

        let ops = |ops: serde_json::Value| {
            let ops: Vec<PinOperation> = serde_json::from_value(ops).unwrap();
            edit(Toolchain::Ecp5, &b, text, &ops, Some(&ports()))
        };
        let r = ops(json!([
            {"op": "set_option", "port": "clk", "name": "clamp"},
            {"op": "set_option", "port": "clk", "name": "termination", "value": "50"},
            {"op": "set_option", "port": "led[0]", "name": "open_drain", "value": "on"},
            {"op": "set_file_option", "name": "transfr"},
            {"op": "set_file_option", "name": "config_clock_mhz", "value": "38.8"},
        ]))
        .unwrap();
        assert_eq!(r.entries[0].options["termination"], "50");
        assert!(
            r.entries[0]
                .problems
                .iter()
                .all(|p| p.level != ProblemLevel::Error)
        );
        // An open drain may need a pull-up.
        assert!(r.entries[1].offers.contains(&Setting::Pull));
        assert_eq!(r.file_options.len(), 1);
        for refused in [
            json!([{"op": "set_option", "port": "clk", "name": "diff_resistor", "value": "100"}]),
            json!([{"op": "set_option", "port": "led[0]", "name": "termination", "value": "50"}]),
            json!([{"op": "set_option", "port": "clk", "name": "pull_strength", "value": "weak"}]),
            json!([{"op": "set_option", "port": "clk", "name": "transfr", "value": "on"}]),
            json!([{"op": "set_file_option", "name": "slew_rate", "value": "fast"}]),
            json!([{"op": "set_file_option", "name": "transfr", "value": "maybe"}]),
        ] {
            assert!(ops(refused.clone()).is_err(), "{refused}");
        }
    }

    #[test]
    fn problems_are_told() {
        let b = arty();
        let text = "set_property -dict {PACKAGE_PIN E18} [get_ports {clk}]\n\
                    set_property -dict {PACKAGE_PIN E18 IOSTANDARD LVCMOS18} [get_ports {led[0]}]\n\
                    set_property -dict {PACKAGE_PIN Z9 IOSTANDARD LVCMOS33} [get_ports {led[1]}]\n\
                    set_property -dict {PACKAGE_PIN E18} [get_ports {old}]\n";
        let r = run(Toolchain::Openxc7, &b, text, json!([]));
        assert!(!r.changed && r.text == text);
        let said = |i: usize| -> Vec<&str> {
            r.entries[i]
                .problems
                .iter()
                .map(|p| p.text.as_str())
                .collect()
        };
        assert_eq!(
            said(0),
            [
                "led[0] is on this pin too.",
                "No voltage is set. The board runs this pin at 3.3 V.",
                "This port clocks your design, but its speed isn't set.",
                "This isn't one of the FPGA's clock pins.",
            ]
        );
        assert_eq!(
            said(1),
            [
                "clk is on this pin too.",
                "The board runs this pin at 3.3 V."
            ]
        );
        assert_eq!(said(2), ["This FPGA has no pin Z9."]);
        assert_eq!(r.entries[3].in_design, Some(false));
        let alone = run(
            Toolchain::Openxc7,
            &b,
            "set_property -dict {PACKAGE_PIN E18 IOSTANDARD LVCMOS33} [get_ports {led[0]}]\n",
            json!([]),
        );
        assert_eq!(
            alone.entries[0].problems,
            [PinProblem {
                level: ProblemLevel::Info,
                text: "Also PMOD JA, pin 1.".into()
            }]
        );
    }

    #[test]
    fn gowins_group_supply_follows_the_pin() {
        let b = board(
            Toolchain::Gowin,
            &[
                ("52", &["Clock, 27 MHz"], Some("LVCMOS33"), Some(27.0)),
                ("10", &["LED 0"], Some("LVCMOS18"), None),
            ],
        );
        let text = "IO_LOC \"clk\" 52;\nIO_PORT \"clk\" IO_TYPE=LVCMOS33 DRIVE=24 BANK_VCCIO=3.3;\nCLOCK_LOC \"clk\" BUFG;\n";
        let r = run(
            Toolchain::Gowin,
            &b,
            text,
            json!([{"op": "set_pin", "port": "clk", "pin": "10"}]),
        );
        assert_eq!(
            r.text,
            "IO_LOC \"clk\" 10;\nIO_PORT \"clk\" IO_TYPE=LVCMOS18 BANK_VCCIO=1.8;\nCLOCK_LOC \"clk\" BUFG;\n"
        );
        assert_eq!(
            r.entries[0].settings_text,
            "1.8 V, global clock, group 1.8 V"
        );
    }

    #[test]
    fn bad_operations_are_refused_and_change_nothing() {
        let b = arty();
        for op in [
            json!({"op": "set_pin", "port": "clk", "pin": "Z9"}),
            json!({"op": "set_pin", "port": "a b", "pin": "F14"}),
            json!({"op": "set_drive", "port": "clk", "ma": 8}),
            json!({"op": "set_global_clock", "port": "clk", "value": "BUFG"}),
        ] {
            let ops: Vec<PinOperation> = serde_json::from_value(json!([op])).unwrap();
            assert!(
                edit(Toolchain::Openxc7, &b, "", &ops, None).is_err(),
                "{op}"
            );
        }
    }
}
