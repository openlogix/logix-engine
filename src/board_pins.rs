//! A board's FPGA pins as people know them, for a host's pin form
//! (`get_board_pins`, docs/tool-api.md): each pin named by what the board
//! wires it to ("LED 0", "PMOD 1, pin 3"), in groups in the order to offer
//! them, with the I/O standard the board uses, its clock's speed and what
//! to know before taking it; and the settings the board's pin file has.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use schemars::JsonSchema;
use serde::Serialize;

use crate::board::ResolvedBoard;
use crate::catalog::{Family, Toolchain};
use crate::errors::ToolError;
use crate::fpga_pins;
use crate::pin_file::{PULL_UPS, Setting, mhz_text, settings_of};
use crate::pin_options::{PinOption, file_options, port_options};
use crate::resources::{Position, Requirement, Requires, Resource};
use crate::tools::list_ports::PortDirection;

/// How a group's pins are best shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PinLayout {
    /// One a line, with its text: LEDs, buttons and the like.
    List,
    /// A connector, as it is on the board: grid's rows.
    Grid,
    /// Many alike, side by side: a header without a grid, or the FPGA's
    /// other pins.
    Flow,
}

/// One of a group's pins.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct GroupPin {
    /// The FPGA pin, as the pin file names it.
    pub pin: String,
    /// What it is in the group: "LED 0" in a list, or a connector's
    /// position, such as "7".
    pub text: String,
}

/// One place of a connector's grid.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct GridCell {
    /// The position's name, such as "7"; for a place without a pin, what
    /// it's wired to, such as "GND" or "3.3V".
    pub text: String,
    /// The FPGA pin; omitted when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
}

/// Pins that belong together, such as the LEDs or one PMOD connector.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PinGroup {
    /// Its name for people, such as "LEDs", "PMOD 1" or "Other pins of the
    /// FPGA".
    pub title: String,
    pub layout: PinLayout,
    /// Its pins, in order. With a grid, those of the grid.
    pub pins: Vec<GroupPin>,
    /// A connector's rows, left to right; null for a gap. Only in a grid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grid: Vec<Vec<Option<GridCell>>>,
    /// What must be done before using it, such as removing jumpers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One of the FPGA's pins.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PinInfo {
    /// The pin, as the pin file names it.
    pub pin: String,
    /// What the board wires it to, for people, the main one first, such as
    /// ["Switch 0", "PMOD 4, pin 10"]; empty for a pin the board's data
    /// doesn't describe.
    pub places: Vec<String>,
    /// The I/O standard to use there: the board's, or, for a pin its data
    /// doesn't describe, that of the pins of the same bank, which share
    /// their supply. Omitted when it isn't known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub io_standard: Option<String>,
    /// The speed of the board's clock on it, in MHz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_mhz: Option<f64>,
    /// What to know before a design takes it, in a sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// Whether a clock can enter the FPGA here, when only some pins can
    /// take one (Xilinx). Omitted when that doesn't matter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_pin: Option<bool>,
    /// The FPGA's I/O bank it's in, such as 7: a bank's pins share their
    /// supply. Omitted when it isn't known (iCE40).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bank: Option<String>,
}

/// An I/O standard to offer.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct IoStandardChoice {
    /// As the pin file names it, such as LVCMOS33.
    pub value: String,
    /// For people: "3.3 V", or its name for one that isn't just a voltage,
    /// such as LVDS.
    pub text: String,
    /// Whether it's just a voltage, as most designs need. Show the others
    /// apart, such as at the end of the list.
    pub plain: bool,
    /// The only ports that can have it: input or output. Omitted when every
    /// port can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<PortDirection>,
    /// The drive strengths it has, in mA.
    pub drive_ma: Vec<u32>,
}

/// A value to offer, with its text for people.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Choice {
    pub value: String,
    pub text: String,
}

/// A setting with a few values to choose from.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct OptionChoice {
    /// The setting, as set_option and set_file_option take it.
    pub name: Setting,
    /// Its name for people.
    pub text: String,
    /// What it does, for people, in a sentence.
    pub about: String,
    pub values: Vec<Choice>,
    /// The value it has when the file doesn't set it; omitted when it isn't
    /// known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// The options as hosts get them.
pub fn offered<'a>(options: impl IntoIterator<Item = &'a PinOption>) -> Vec<OptionChoice> {
    options
        .into_iter()
        .map(|o| OptionChoice {
            name: o.setting,
            text: o.text.into(),
            about: o.about.into(),
            values: o
                .values
                .iter()
                .map(|v| Choice {
                    value: v.0.into(),
                    text: v.2.into(),
                })
                .collect(),
            default: o.default.map(String::from),
        })
        .collect()
}

/// What the board's pin file can say about a port, besides its pin.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PinSettings {
    /// The settings the file's format has.
    pub settings: Vec<Setting>,
    /// The I/O standards to offer; empty when the format has none (iCE40).
    pub io_standards: Vec<IoStandardChoice>,
    /// The pull resistors to offer.
    pub pulls: Vec<Choice>,
    /// What an unset pull resistor means, for people, such as "pull-up";
    /// omitted when it isn't known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_pull: Option<String>,
    /// The drive strength when none is set, in mA, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_drive_ma: Option<u32>,
    /// A port's other settings, each with its values, such as the slew rate.
    /// An entry's offers says which ones a port has a use for.
    pub options: Vec<OptionChoice>,
    /// The whole design's settings, not one port's: how an ECP5 starts.
    pub file_options: Vec<OptionChoice>,
    /// The global clock lines to offer (Gowin).
    pub global_clocks: Vec<Choice>,
    /// The bank supply voltages to offer (Gowin).
    pub bank_voltages: Vec<Choice>,
}

/// A board's pins and its pin file's settings.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BoardPins {
    /// The groups, in the order to offer them. A pin wired to several
    /// things is in each one's group.
    pub groups: Vec<PinGroup>,
    /// Every pin of the FPGA, once, in natural order (A2 before A10).
    pub pins: Vec<PinInfo>,
    /// The pin file's settings.
    pub settings: PinSettings,
}

/// An I/O standard for people: its voltage, or its name.
pub fn standard_text(standard: &str) -> &str {
    match standard {
        "LVCMOS33" => "3.3 V",
        "LVCMOS25" => "2.5 V",
        "LVCMOS18" => "1.8 V",
        "LVCMOS15" => "1.5 V",
        "LVCMOS12" => "1.2 V",
        other => other,
    }
}

/// Whether a standard is just a voltage.
pub fn is_plain(standard: &str) -> bool {
    // LVCMOS33D is a pair of pins.
    standard.starts_with("LVCMOS") && !standard.ends_with('D')
}

/// The standards that aren't just a voltage: those the FPGA tools build,
/// tried one by one as an input and as an output (2026-12-26). Left out are
/// those they fail on, such as ECP5's BLVDS25E and Xilinx's SSTL12.
const ECP5_STANDARDS: &str = "LVTTL33 SSTL18_I SSTL18_II SSTL15_I SSTL15_II SSTL135_I SSTL135_II \
    HSUL12 LVDS LVCMOS33D LVCMOS25D LVCMOS18D SSTL18D_I SSTL18D_II SSTL15D_I SSTL15D_II SSTL135D_I \
    SSTL135D_II HSUL12D BLVDS25 MLVDS25 LVPECL33 SLVS SUBLVDS LVDS25E MLVDS25E LVPECL33E";
const GOWIN_STANDARDS: &str = "LVTTL33 SSTL33_I SSTL33_II SSTL25_I SSTL25_II SSTL18_I SSTL18_II \
    SSTL15 HSTL18_I HSTL18_II HSTL15_I LVDS25 LVDS25E BLVDS25 BLVDS25E MLVDS25 MLVDS25E RSDS25 \
    RSDS25E MINILVDS PPLVDS LVPECL33 LVPECL33E LVCMOS33D LVCMOS25D LVCMOS18D LVCMOS15D LVCMOS12D \
    SSTL33D_I SSTL33D_II SSTL25D_I SSTL25D_II SSTL18D_I SSTL18D_II SSTL15D HSTL18D_I HSTL18D_II \
    HSTL15D_I";
const XILINX_STANDARDS: &str = "LVTTL SSTL15 SSTL135 LVDS_25 TMDS_33 DIFF_SSTL15 DIFF_SSTL135";

fn special_standards(toolchain: Toolchain) -> impl Iterator<Item = &'static str> {
    match toolchain {
        Toolchain::Ice40 => "",
        Toolchain::Ecp5 => ECP5_STANDARDS,
        Toolchain::Gowin => GOWIN_STANDARDS,
        Toolchain::Openxc7 => XILINX_STANDARDS,
    }
    .split_whitespace()
}

/// The only ports that can have a standard, when not every one can.
fn only(toolchain: Toolchain, standard: &str) -> Option<PortDirection> {
    if toolchain != Toolchain::Ecp5 {
        return None;
    }
    match standard {
        "BLVDS25" | "MLVDS25" | "LVPECL33" | "SLVS" | "SUBLVDS" => Some(PortDirection::Input),
        "LVDS25E" | "MLVDS25E" | "LVPECL33E" => Some(PortDirection::Output),
        _ => None,
    }
}

/// The voltage of a plain standard as a Gowin bank's supply, such as 3.3.
pub fn bank_voltage(standard: &str) -> Option<&str> {
    is_plain(standard)
        .then(|| standard_text(standard).strip_suffix(" V"))
        .flatten()
}

/// The drive strengths of a standard, in mA.
pub fn drives(toolchain: Toolchain, standard: &str) -> Vec<u32> {
    let list: &[u32] = match (toolchain, standard) {
        (Toolchain::Gowin, "LVCMOS33" | "LVTTL") => &[4, 8, 12, 16, 24],
        (Toolchain::Openxc7, "LVCMOS18" | "LVTTL") => &[4, 8, 12, 16, 24],
        (Toolchain::Openxc7, "LVCMOS15") => &[4, 8, 12, 16],
        // nextpnr sets an ECP5's only at 3.3 V.
        (Toolchain::Ecp5, s) if s != "LVCMOS33" => &[],
        (_, "LVCMOS33" | "LVCMOS25") => &[4, 8, 12, 16],
        (_, "LVCMOS18") | (Toolchain::Openxc7, "LVCMOS12") => &[4, 8, 12],
        (_, "LVCMOS15" | "LVCMOS12") => &[4, 8],
        _ => &[],
    };
    list.to_vec()
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A connector's name for people, from its resource's: "PMOD 1A" for
/// pmod1a, "PMOD JA" for ja, "Header top" for header_top.
fn connector_title(name: &str, pmod: bool) -> String {
    if let Some(rest) = name.strip_prefix("pmod") {
        return format!("PMOD {}", rest.trim_matches('_').to_uppercase())
            .trim_end()
            .to_string();
    }
    if pmod {
        return format!("PMOD {}", name.to_uppercase());
    }
    // A short designator, such as j1 or cn2, as boards print it.
    if name.len() <= 4 && name.ends_with(|c: char| c.is_ascii_digit()) && !name.contains('_') {
        return name.to_uppercase();
    }
    let words = name.replace('_', " ");
    match words.strip_prefix("io ") {
        Some(rest) => format!("IO {rest}"),
        None => capitalized(&words),
    }
}

/// What people must do before using a resource.
fn setup_note(requires: &Requires) -> Option<String> {
    let texts: Vec<String> = requires
        .iter()
        .filter(|r| matches!(r, Requirement::Setup(_)))
        .map(|r| {
            let text = r.text_for_people();
            if text.ends_with('.') {
                text
            } else {
                format!("{text}.")
            }
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

/// A list group's title, its place among the groups, and its pins as (pin,
/// text).
type Listed = (&'static str, u8, Vec<(String, String)>);

/// The resource's group's title, its place among the groups, and its pins
/// as (pin, text) for a list.
fn listed(resource: &Resource, tag: &str) -> Option<Listed> {
    let many = |pins: &[String], one: &str| -> Vec<(String, String)> {
        let single = pins.len() == 1;
        pins.iter()
            .enumerate()
            .map(|(i, p)| {
                let number = if single {
                    String::new()
                } else {
                    format!(" {i}")
                };
                (p.clone(), format!("{one}{number}{tag}"))
            })
            .collect()
    };
    let named = |list: &[(Option<&String>, &str)], what: &str| -> Vec<(String, String)> {
        list.iter()
            .filter_map(|(p, t)| Some(((*p)?.clone(), format!("{what}{tag}, {t}"))))
            .collect()
    };
    Some(match resource {
        Resource::Clock(c) => (
            "Clocks",
            0,
            vec![(c.pin.clone(), format!("Clock, {} MHz", mhz_text(c.mhz)))],
        ),
        Resource::Leds(p) => ("LEDs", 1, many(&p.pins, "LED")),
        Resource::RgbLed(r) => (
            "RGB LEDs",
            2,
            named(
                &[
                    (Some(&r.red), "red"),
                    (Some(&r.green), "green"),
                    (Some(&r.blue), "blue"),
                ],
                "RGB LED",
            ),
        ),
        Resource::LedMatrix(m) => {
            let mut pins = many(&m.leds, "LED");
            pins.extend(named(
                &[
                    (Some(&m.colors.red), "red"),
                    (Some(&m.colors.green), "green"),
                    (Some(&m.colors.blue), "blue"),
                ],
                "LED color",
            ));
            ("LED matrix", 3, pins)
        }
        Resource::Buttons(p) => ("Buttons", 4, many(&p.pins, "Button")),
        Resource::Switches(p) => ("Switches", 5, many(&p.pins, "Switch")),
        Resource::Uart(u) => (
            "Serial port",
            6,
            named(
                &[
                    (Some(&u.tx), "TX (FPGA to computer)"),
                    (Some(&u.rx), "RX (computer to FPGA)"),
                    (u.rts.as_ref(), "RTS"),
                    (u.cts.as_ref(), "CTS"),
                ],
                "Serial port",
            ),
        ),
        Resource::UsbDirect(u) => (
            "USB port wired to the FPGA",
            8,
            named(
                &[
                    (Some(&u.dp), "D+"),
                    (Some(&u.dn), "D-"),
                    (u.pull_up.as_ref(), "pull-up"),
                ],
                "USB",
            ),
        ),
        Resource::SdCard(s) => (
            "SD card slot",
            9,
            named(
                &[
                    (Some(&s.clk), "CLK"),
                    (Some(&s.cmd), "CMD"),
                    (Some(&s.dat0), "DAT0"),
                    (s.dat1.as_ref(), "DAT1"),
                    (s.dat2.as_ref(), "DAT2"),
                    (Some(&s.dat3), "DAT3"),
                    (s.detect.as_ref(), "detect"),
                ],
                "SD",
            ),
        ),
        Resource::SpiFlash(f) => (
            "Flash memory",
            9,
            named(
                &[
                    (Some(&f.cs), "CS"),
                    (f.clk.as_ref(), "CLK"),
                    (Some(&f.mosi), "MOSI"),
                    (Some(&f.miso), "MISO"),
                    (f.wp.as_ref(), "WP"),
                    (f.hold.as_ref(), "HOLD"),
                ],
                "Flash",
            ),
        ),
        Resource::Pmod(_) | Resource::Header(_) | Resource::Unclassified(_) => return None,
    })
}

/// A connector's group.
fn connector(name: &str, resource: &Resource) -> Option<PinGroup> {
    let pin = |id: &str, p: &str| {
        Some(GridCell {
            text: id.to_string(),
            pin: Some(p.to_string()),
        })
    };
    let wired = |t: &str| {
        Some(GridCell {
            text: t.to_string(),
            pin: None,
        })
    };
    let (title, grid, flow) = match resource {
        // A PMOD's two rows: 1 to 4 and 7 to 10, each with its ground and
        // supply after them.
        Resource::Pmod(p) => {
            let row = |from: usize, first: usize| -> Vec<Option<GridCell>> {
                (0..4)
                    .filter_map(|i| Some((i, p.pins.get(from + i)?)))
                    .map(|(i, x)| pin(&(first + i).to_string(), x))
                    .chain([wired("GND"), wired("3.3V")])
                    .collect()
            };
            (
                connector_title(name, true),
                vec![row(0, 1), row(4, 7)],
                None,
            )
        }
        Resource::Header(h) => {
            let cell = |id: &String| match h.positions.get(id) {
                Some(Position::Pin(p)) => pin(id, p),
                Some(Position::Power(t) | Position::Net(t)) => wired(t),
                _ => wired(id),
            };
            match &h.grid {
                Some(rows) => (
                    connector_title(name, false),
                    rows.iter()
                        .map(|r| r.iter().map(|id| cell(id.as_ref()?)).collect())
                        .collect(),
                    None,
                ),
                None => (
                    connector_title(name, false),
                    Vec::new(),
                    Some(h.positions.keys().filter_map(cell).collect::<Vec<_>>()),
                ),
            }
        }
        _ => return None,
    };
    let cells = flow.iter().flatten().chain(grid.iter().flatten().flatten());
    let pins: Vec<GroupPin> = cells
        .filter_map(|c| {
            Some(GroupPin {
                pin: c.pin.clone()?,
                text: c.text.clone(),
            })
        })
        .collect();
    Some(PinGroup {
        title,
        layout: if flow.is_some() {
            PinLayout::Flow
        } else {
            PinLayout::Grid
        },
        pins,
        grid,
        note: setup_note(resource.requires()),
    })
}

/// The board's pins, from its resources and the FPGA tools' databases in
/// the logix-core folder `core`.
pub fn read(core: &Path, board: &ResolvedBoard) -> Result<BoardPins, ToolError> {
    let package = fpga_pins::read(core, &board.fpga)?;
    let banks = fpga_pins::banks(core, &board.fpga)?;
    Ok(board_pins(board, &package, &banks))
}

fn board_pins(
    board: &ResolvedBoard,
    package: &[fpga_pins::FpgaPin],
    banks: &HashMap<String, String>,
) -> BoardPins {
    let toolchain = board.fpga.family.toolchain();
    let mut ranked: Vec<(u8, PinGroup)> = Vec::new();
    let mut places: HashMap<String, Vec<(u8, String)>> = HashMap::new();
    let mut standards: HashMap<String, String> = HashMap::new();
    let mut clocks: HashMap<String, f64> = HashMap::new();
    let mut flash: HashSet<String> = HashSet::new();
    let kind = |r: &Resource| std::mem::discriminant(r);
    for (name, r) in &board.resources {
        // The resource's name, when the board has several of its type.
        let same = board.resources.values().filter(|o| kind(o) == kind(r));
        let tag = if same.count() > 1 && !matches!(r, Resource::Clock(_)) {
            format!(" ({name})")
        } else {
            String::new()
        };
        if let Some(s) = r
            .io_standard()
            .map(|s| s.name())
            .filter(|_| toolchain != Toolchain::Ice40)
        {
            for (_, pin) in r.pins() {
                standards
                    .entry(pin.to_string())
                    .or_insert_with(|| s.clone());
            }
        }
        if let Resource::Clock(c) = r {
            clocks.insert(c.pin.clone(), c.mhz);
        }
        if let Some((title, rank, pins)) = listed(r, &tag) {
            for (pin, text) in &pins {
                places
                    .entry(pin.clone())
                    .or_default()
                    .push((rank, text.clone()));
                if rank == 9 {
                    flash.insert(pin.clone());
                }
            }
            let pins = pins.into_iter().map(|(pin, text)| GroupPin { pin, text });
            let note = setup_note(r.requires());
            match ranked.iter_mut().find(|(_, g)| g.title == title) {
                Some((_, g)) => {
                    g.pins.extend(pins);
                    if let Some(n) = note {
                        g.note = Some(g.note.take().map_or(n.clone(), |o| format!("{o} {n}")));
                    }
                }
                None => ranked.push((
                    rank,
                    PinGroup {
                        title: title.to_string(),
                        layout: PinLayout::List,
                        pins: pins.collect(),
                        grid: Vec::new(),
                        note,
                    },
                )),
            }
        } else if let Some(group) = connector(name, r) {
            for p in &group.pins {
                places
                    .entry(p.pin.clone())
                    .or_default()
                    .push((7, format!("{}, pin {}", group.title, p.text)));
            }
            ranked.push((7, group));
        }
    }
    // Pins every design must drive, such as an ESP32's enable.
    let mut needed: Vec<GroupPin> = Vec::new();
    let mut why: HashMap<String, String> = HashMap::new();
    for r in &board.requires {
        let Requirement::Drive(d) = r else { continue };
        for (i, pin) in d.pins.iter().enumerate() {
            let text = if d.pins.len() == 1 {
                d.name.clone()
            } else {
                format!("{}[{i}]", d.name)
            };
            places
                .entry(pin.clone())
                .or_default()
                .push((10, text.clone()));
            if let Some(s) = d.io_standard.filter(|_| toolchain != Toolchain::Ice40) {
                standards.entry(pin.clone()).or_insert_with(|| s.name());
            }
            why.insert(
                pin.clone(),
                format!("Designs for this board drive this pin {}.", d.level.word()),
            );
            needed.push(GroupPin {
                pin: pin.clone(),
                text,
            });
        }
    }
    if !needed.is_empty() {
        ranked.push((
            10,
            PinGroup {
                title: "Pins every design drives".into(),
                layout: PinLayout::List,
                pins: needed,
                grid: Vec::new(),
                note: None,
            },
        ));
    }
    // A bank's standard, when all its known plain ones agree.
    let mut bank_standards: HashMap<&String, Option<String>> = HashMap::new();
    for (pin, s) in standards.iter().filter(|(_, s)| is_plain(s)) {
        if let Some(bank) = banks.get(pin) {
            bank_standards
                .entry(bank)
                .and_modify(|b| {
                    if b.as_ref() != Some(s) {
                        *b = None
                    }
                })
                .or_insert_with(|| Some(s.clone()));
        }
    }
    let pins: Vec<PinInfo> = package
        .iter()
        .map(|p| {
            let mut on = places.remove(&p.pin).unwrap_or_default();
            // The main one first: a stable sort by the groups' order.
            on.sort_by_key(|(rank, _)| *rank);
            let function = p.function.as_deref().unwrap_or_default();
            let programs = toolchain == Toolchain::Gowin
                && function
                    .split('/')
                    .any(|f| matches!(f, "TMS" | "TCK" | "TDI" | "TDO"));
            let warning = if flash.contains(&p.pin) {
                Some("The board's flash memory uses this pin.".to_string())
            } else if programs {
                Some("The FPGA is programmed through this pin.".to_string())
            } else {
                why.remove(&p.pin)
            };
            PinInfo {
                pin: p.pin.clone(),
                places: on.into_iter().map(|(_, t)| t).collect(),
                io_standard: standards
                    .get(&p.pin)
                    .cloned()
                    .or_else(|| bank_standards.get(banks.get(&p.pin)?).cloned().flatten()),
                clock_mhz: clocks.get(&p.pin).copied(),
                warning,
                bank: banks.get(&p.pin).cloned(),
                // The P side of a pair with a clock input (MRCC, SRCC).
                clock_pin: (toolchain == Toolchain::Openxc7).then(|| {
                    function.contains("P_") && ["MRCC", "SRCC"].iter().any(|c| function.contains(c))
                }),
            }
        })
        .collect();
    let others: Vec<GroupPin> = pins
        .iter()
        // A Xilinx package's transceiver pins aren't for ports.
        .filter(|p| p.places.is_empty() && !is_transceiver(package, &p.pin))
        .map(|p| GroupPin {
            pin: p.pin.clone(),
            text: p.pin.clone(),
        })
        .collect();
    if !others.is_empty() {
        ranked.push((
            11,
            PinGroup {
                title: "Other pins of the FPGA".into(),
                layout: PinLayout::Flow,
                pins: others,
                grid: Vec::new(),
                note: None,
            },
        ));
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut settings = pin_settings(board.fpga.family, standards.values());
    if toolchain == Toolchain::Ice40 && has_pull_up_strengths(&board.fpga.nextpnr_device) {
        settings.pulls = PULL_UPS
            .iter()
            .map(|(value, _, ohms)| Choice {
                value: value.to_string(),
                text: format!("Pull-up, {ohms}"),
            })
            .collect();
    }
    BoardPins {
        groups: ranked.into_iter().map(|(_, g)| g).collect(),
        pins,
        settings,
    }
}

/// Whether a pin is a gigabit transceiver's.
fn is_transceiver(package: &[fpga_pins::FpgaPin], pin: &str) -> bool {
    package
        .iter()
        .find(|p| p.pin == pin)
        .and_then(|p| p.function.as_deref())
        .is_some_and(|f| f.starts_with("MGT"))
}

/// Whether an iCE40's pull-ups come in several strengths: only the
/// UltraPlus's do (nextpnr refuses the option on the others).
fn has_pull_up_strengths(device: &str) -> bool {
    matches!(device, "up5k" | "up3k")
}

/// The settings of a toolchain's pin files, with the standards the board
/// uses.
fn pin_settings<'a>(family: Family, used: impl Iterator<Item = &'a String>) -> PinSettings {
    let toolchain = family.toolchain();
    let choice = |value: &str, text: &str| Choice {
        value: value.into(),
        text: text.into(),
    };
    let mut names: Vec<String> = Vec::new();
    if toolchain != Toolchain::Ice40 {
        names
            .extend(["LVCMOS33", "LVCMOS25", "LVCMOS18", "LVCMOS15", "LVCMOS12"].map(String::from));
        names.extend(special_standards(toolchain).map(String::from));
        let mut more: Vec<String> = used.filter(|s| !names.contains(s)).cloned().collect();
        more.sort();
        more.dedup();
        names.extend(more);
    }
    let mut pulls = vec![choice("up", "Pull-up")];
    if toolchain != Toolchain::Ice40 {
        pulls.push(choice("down", "Pull-down"));
    }
    if matches!(toolchain, Toolchain::Ecp5 | Toolchain::Gowin) {
        pulls.push(choice("none", "None"));
    }
    if matches!(toolchain, Toolchain::Gowin | Toolchain::Openxc7) {
        pulls.push(choice("keeper", "Keep the last value"));
    }
    let gowin = toolchain == Toolchain::Gowin;
    PinSettings {
        settings: settings_of(toolchain).to_vec(),
        io_standards: names
            .into_iter()
            .map(|value| IoStandardChoice {
                text: standard_text(&value).to_string(),
                plain: is_plain(&value),
                only: only(toolchain, &value),
                drive_ma: drives(toolchain, &value),
                value,
            })
            .collect(),
        pulls,
        default_pull: match toolchain {
            Toolchain::Gowin => Some("pull-up".into()),
            Toolchain::Ecp5 => Some("pull-down".into()),
            Toolchain::Ice40 | Toolchain::Openxc7 => Some("none".into()),
        },
        default_drive_ma: match toolchain {
            Toolchain::Gowin => Some(8),
            Toolchain::Openxc7 => Some(12),
            _ => None,
        },
        options: offered(
            port_options(toolchain)
                .iter()
                .filter(|o| o.in_family(family)),
        ),
        file_options: offered(file_options(toolchain)),
        global_clocks: if gowin {
            vec![choice("BUFG", "Yes (BUFG)")]
        } else {
            Vec::new()
        },
        bank_voltages: if gowin {
            ["3.3", "2.5", "1.8", "1.5", "1.2"]
                .map(|v| choice(v, &format!("{v} V")))
                .to_vec()
        } else {
            Vec::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connectors_have_the_names_people_know() {
        for (name, pmod, title) in [
            ("pmod1a", true, "PMOD 1A"),
            ("pmod4", false, "PMOD 4"),
            ("pmod", true, "PMOD"),
            ("ja", true, "PMOD JA"),
            ("j1", false, "J1"),
            ("header_top", false, "Header top"),
            ("io_header_1", false, "IO header 1"),
        ] {
            assert_eq!(connector_title(name, pmod), title);
        }
    }

    fn board(id: &str) -> ResolvedBoard {
        crate::board::resolve(id, &None, &crate::custom_boards::load(None).unwrap()).unwrap()
    }

    /// The board's pins with a package of its resources' pins and `more`.
    fn pins(id: &str, more: &[(&str, &str)], banks: &[(&str, &str)]) -> BoardPins {
        let b = board(id);
        let mut package: Vec<fpga_pins::FpgaPin> = b
            .resources
            .values()
            .flat_map(|r| r.pins())
            .map(|(_, p)| (p, ""))
            .chain(more.iter().copied())
            .map(|(p, f)| fpga_pins::FpgaPin {
                pin: p.into(),
                function: (!f.is_empty()).then(|| f.into()),
            })
            .collect();
        package.sort_by(|a, b| fpga_pins::natural(&a.pin, &b.pin));
        package.dedup_by(|a, b| a.pin == b.pin);
        let banks = banks
            .iter()
            .map(|(p, b)| (p.to_string(), b.to_string()))
            .collect();
        board_pins(&b, &package, &banks)
    }

    #[test]
    fn a_boards_pins_are_named_and_grouped() {
        let p = pins("icesugar-1-5", &[("5", "")], &[]);
        let info = |pin: &str| p.pins.iter().find(|i| i.pin == pin).unwrap();
        assert_eq!(info("35").places, ["Clock, 12 MHz"]);
        assert_eq!(info("35").clock_mhz, Some(12.0));
        assert_eq!(info("18").places, ["Switch 0", "PMOD 4, pin 10"]);
        assert_eq!(
            info("6").places,
            ["Serial port, TX (FPGA to computer)", "PMOD 1, pin 2"]
        );
        assert!(info("16").warning.as_deref().unwrap().contains("flash"));
        assert!(info("5").places.is_empty() && info("5").io_standard.is_none());
        let titles: Vec<&str> = p.groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Clocks",
                "RGB LEDs",
                "Switches",
                "Serial port",
                "PMOD 1",
                "PMOD 2",
                "PMOD 3",
                "PMOD 4",
                "USB port wired to the FPGA",
                "Flash memory",
                "Other pins of the FPGA"
            ]
        );
        let pmod4 = &p.groups[7];
        assert!(pmod4.note.as_deref().unwrap().contains("jumpers"));
        assert_eq!(
            pmod4.grid[1][5].as_ref().unwrap().pin.as_deref(),
            Some("21")
        );
        assert_eq!(p.settings.settings, [Setting::ClockMhz, Setting::Pull]);
        let pulls: Vec<&str> = p.settings.pulls.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            pulls,
            [
                "Pull-up, 100 kΩ",
                "Pull-up, 10 kΩ",
                "Pull-up, 6.8 kΩ",
                "Pull-up, 3.3 kΩ"
            ]
        );
        assert!(p.settings.io_standards.is_empty());
    }

    #[test]
    fn a_pin_the_board_doesnt_describe_takes_its_banks_voltage() {
        // The Tang Nano 9K: pin 52 (3.3 V) and pin 10 (1.8 V).
        let p = pins(
            "sipeed-tang-nano-9k",
            &[("901", "IOR1A/TMS"), ("902", ""), ("903", "")],
            &[("52", "1"), ("901", "1"), ("10", "3"), ("902", "3")],
        );
        let info = |pin: &str| p.pins.iter().find(|i| i.pin == pin).unwrap();
        assert_eq!(info("901").io_standard.as_deref(), Some("LVCMOS33"));
        assert!(
            info("901")
                .warning
                .as_deref()
                .unwrap()
                .contains("programmed")
        );
        assert_eq!(info("902").io_standard.as_deref(), Some("LVCMOS18"));
        assert_eq!(info("903").io_standard, None);
    }

    #[test]
    fn special_standards_are_offered_too() {
        let p = pins("versa", &[], &[]);
        let only = |name: &str| {
            let mut all = p.settings.io_standards.iter();
            all.find(|s| s.value == name).unwrap().only
        };
        assert_eq!(only("SLVS"), Some(PortDirection::Input));
        assert_eq!(only("SSTL15_I"), None);
        assert!(is_plain("LVCMOS33") && !is_plain("LVCMOS33D"));
        let lvds = p
            .settings
            .io_standards
            .iter()
            .find(|s| s.value == "LVDS")
            .unwrap();
        assert!(!lvds.plain && lvds.drive_ma.is_empty());
        let clk = p.pins.iter().find(|i| i.pin == "P3").unwrap();
        assert_eq!(clk.io_standard.as_deref(), Some("LVDS"));
    }
}
