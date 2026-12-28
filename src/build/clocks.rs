//! A design's clocks, from the synthesized netlist: the name each has in
//! the design, where it comes from and how fast it runs, and the clock
//! check, which compares what each clock can reach with its target speed.
//!
//! nextpnr reports a clock by the net it ended up on, which may be a name
//! inside a module (`serial_port.clk`) or one with a buffer's suffix
//! (`clk$SB_IO_IN_$glb_clk`). The netlist tells which of the design's nets
//! it is, so the name here is the one nearest the top module.
//!
//! A clock's speed is known when it comes from a board clock's pin, or from
//! an oscillator in the FPGA, through any number of the FPGA's PLLs and
//! clock dividers, whose settings are in the netlist. Anything else, such
//! as a clock made by a counter, has no known speed. An oscillator's real
//! frequency differs from chip to chip and with the temperature, so its
//! speed is the fastest it may run at, by the FPGA's datasheet.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::summary::clock_name;
use crate::catalog::Toolchain;
use crate::debug::clocks::Clocks;

/// The safety margin of a clock whose target gives none, in percent.
pub const DEFAULT_MARGIN: f64 = 20.0;

/// The attribute a design gives a net that clocks registers but has no speed
/// to reach, such as a ring that oscillates by itself: it isn't one of the
/// design's clocks. In Verilog: `(* logix_untimed_clock *) wire ring;`.
const UNTIMED: &str = "logix_untimed_clock";

type Bit = i64;

/// A clock's target, in the build request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClockTarget {
    /// The clock's target speed in MHz. Omitted means the speed the engine
    /// knows it has: a board clock's, a PLL's output or an oscillator's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mhz: Option<f64>,
    /// The safety margin in percent: the clock must reach its target speed
    /// plus this share of it, such as 57.6 MHz for 48 MHz and 20. Omitted
    /// means 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_percent: Option<f64>,
}

/// Where a clock's known speed comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClockSource {
    /// One of the board's clocks, on an FPGA pin.
    Board,
    /// A PLL or a clock divider in the FPGA.
    Pll,
    /// An oscillator in the FPGA.
    Oscillator,
}

/// How a clock did in the clock check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClockResult {
    /// It reaches its target speed with the margin.
    Ok,
    /// It doesn't.
    TooSlow,
    /// Its speed isn't known and the request gives no target.
    SpeedRequired,
}

/// Where a clock starts, as the netlist tells it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Start {
    /// A top-level input, whose pin's clock gives the speed.
    Port(String),
    /// An oscillator in the FPGA, at this many MHz.
    Oscillator(f64),
}

/// A clock's origin: its start, times what PLLs and dividers make of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub start: Start,
    pub factor: f64,
    /// Whether it goes through a PLL or a divider.
    pub pll: bool,
}

/// One clock nextpnr reports, named and traced. Kept in the build record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClockInfo {
    pub name: String,
    pub net: String,
    pub max_mhz: f64,
    #[serde(default)]
    pub origin: Option<Origin>,
}

/// The design's clocks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DesignClocks {
    /// The clocks nextpnr gives a speed for.
    pub reported: Vec<ClockInfo>,
    /// The names of the other clocks: nextpnr gives no speed for one with
    /// hardly any logic on it.
    #[serde(default)]
    pub others: Vec<String>,
}

fn bits(v: &Value) -> Vec<Option<Bit>> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(Value::as_i64)
        .collect()
}

/// A cell parameter as a number: yosys writes integers as binary digits,
/// and text (such as "10.0") as it is.
fn number(cell: &Value, name: &str) -> Option<f64> {
    match &cell["parameters"][name] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if !s.is_empty() && s.chars().all(|c| c == '0' || c == '1') => {
            u64::from_str_radix(s, 2).ok().map(|n| n as f64)
        }
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text<'a>(cell: &'a Value, name: &str) -> Option<&'a str> {
    cell["parameters"][name].as_str().map(str::trim)
}

/// A net's name and what decides which of a clock's names to show, best
/// first: a top-level input, the fewest modules down, a net of its own
/// rather than a bit of one, the shortest.
type Name = (bool, usize, bool, usize, String);

/// The named bits of a module's nets, but for the names yosys made up,
/// which come with false.
fn named_bits(module: &Value) -> Vec<(Bit, bool, Name)> {
    let mut out = Vec::new();
    for (name, n) in module["netnames"].as_object().into_iter().flatten() {
        let list = bits(&n["bits"]);
        let shown = n["hide_name"].as_u64() != Some(1) && !name.starts_with('$');
        let input = module["ports"][name]["direction"] == "input";
        let offset = n["offset"].as_i64().unwrap_or(0);
        let part = list.len() > 1;
        for (i, bit) in list.iter().enumerate() {
            let Some(bit) = *bit else { continue };
            let full = if part {
                format!("{name}[{}]", offset + i as i64)
            } else {
                name.clone()
            };
            let depth = name.matches('.').count();
            out.push((bit, shown, (!input, depth, part, full.len(), full)));
        }
    }
    out
}

/// The clock roots of the nets marked UNTIMED. Yosys writes an attribute with
/// no value as a 1 in binary digits, and `= 0` as digits that are all 0.
fn untimed(module: &Value, clocks: &Clocks) -> BTreeSet<Bit> {
    let marked = |n: &Value| match &n["attributes"][UNTIMED] {
        Value::String(s) => s.contains('1'),
        Value::Number(v) => v.as_f64() != Some(0.0),
        _ => false,
    };
    let nets = module["netnames"].as_object().into_iter().flatten();
    nets.filter(|(_, n)| marked(n))
        .flat_map(|(_, n)| bits(&n["bits"]))
        .flatten()
        .map(|b| clocks.root(b))
        .collect()
}

/// The names of the design's nets, by bit.
struct Names {
    /// The bit of every name in the netlist, to find nextpnr's nets.
    bit_of: HashMap<String, Bit>,
    /// The names in the netlist, by clock root.
    of_root: HashMap<Bit, Vec<Name>>,
    /// The names in the source, by their bit there, and the bit of each.
    source: HashMap<Bit, Vec<Name>>,
    source_bit: HashMap<String, Bit>,
}

impl Names {
    /// `source` is the design before synthesis, whose optimizations drop
    /// some of a net's names, such as a wire's in the top module when it
    /// only connects two modules' ports.
    fn new(module: &Value, source: &Value, clocks: &Clocks) -> Self {
        let mut names = Names {
            bit_of: HashMap::new(),
            of_root: HashMap::new(),
            source: HashMap::new(),
            source_bit: HashMap::new(),
        };
        for (bit, shown, name) in named_bits(module) {
            names.bit_of.insert(name.4.clone(), bit);
            if shown {
                names
                    .of_root
                    .entry(clocks.root(bit))
                    .or_default()
                    .push(name);
            }
        }
        for (bit, shown, name) in named_bits(source) {
            if shown {
                names.source_bit.insert(name.4.clone(), bit);
                names.source.entry(bit).or_default().push(name);
            }
        }
        names
    }

    /// The name to show for a clock, by its root.
    fn best(&self, root: Bit) -> Option<String> {
        let names = self.of_root.get(&root)?;
        let source_bits: BTreeSet<Bit> = names
            .iter()
            .filter_map(|n| self.source_bit.get(&n.4).copied())
            .collect();
        source_bits
            .iter()
            .flat_map(|b| &self.source[b])
            .chain(names)
            .min()
            .map(|n| n.4.clone())
    }

    /// The bit of a net nextpnr names, which may have added its own prefix
    /// and suffixes for the buffers it put in.
    fn find(&self, net: &str) -> Option<Bit> {
        const SUFFIXES: &[&str] = &[
            "$TRELLIS_IO_IN",
            "_$glb_clk",
            "$glb_clk",
            "$SB_IO_IN",
            "_IBUF_I_O",
        ];
        let mut name = net.strip_prefix("$glbnet$").unwrap_or(net);
        loop {
            if let Some(b) = self.bit_of.get(name) {
                return Some(*b);
            }
            name = SUFFIXES.iter().find_map(|s| name.strip_suffix(s))?;
        }
    }
}

/// What a PLL, divider or oscillator output makes, by its cell's settings.
enum Makes {
    /// Its input net's speed times this.
    Times(Bit, f64),
    Mhz(f64),
}

/// One connection of a cell, when it's a net.
fn net_at(cell: &Value, port: &str) -> Option<Bit> {
    bits(&cell["connections"][port]).first().copied().flatten()
}

/// The speed of an FPGA clock cell's output, from the vendors' formulas;
/// None for a cell or a setting not known here.
fn made_by(cell: &Value, port: &str) -> Option<Makes> {
    let kind = cell["type"].as_str()?;
    let or = |name: &str, default: f64| {
        if cell["parameters"][name].is_null() {
            Some(default)
        } else {
            number(cell, name)
        }
    };
    let input = |names: &[&str]| names.iter().find_map(|p| net_at(cell, p));
    match kind {
        // Lattice FPGA-TN-02052 (iCE40 sysCLOCK PLL).
        k if k.starts_with("SB_PLL40_") && port.starts_with("PLLOUT") => {
            let path = text(cell, "FEEDBACK_PATH").unwrap_or("SIMPLE");
            if path != "SIMPLE" {
                return None;
            }
            // A PLL with two outputs has a setting for each; the plain
            // copy of the input (port A of the 2_PAD) isn't the PLL's.
            let select = match port.chars().last() {
                Some('A') if k.contains("_2F_") => text(cell, "PLLOUT_SELECT_PORTA"),
                Some('B') if k.contains("_2") => text(cell, "PLLOUT_SELECT_PORTB"),
                Some('A') => {
                    return Some(Makes::Times(input(&["PACKAGEPIN"])?, 1.0));
                }
                _ => text(cell, "PLLOUT_SELECT"),
            };
            let half = match select.unwrap_or("GENCLK") {
                "GENCLK" => 1.0,
                "GENCLK_HALF" => 0.5,
                _ => return None,
            };
            let factor =
                (or("DIVF", 0.0)? + 1.0) / ((or("DIVR", 0.0)? + 1.0) * 2f64.powf(or("DIVQ", 0.0)?));
            Some(Makes::Times(
                input(&["REFERENCECLK", "PACKAGEPIN"])?,
                factor * half,
            ))
        }
        "SB_HFOSC" => {
            let div = match text(cell, "CLKHF_DIV").unwrap_or("0b00") {
                "0b00" | "00" => 1.0,
                "0b01" | "01" => 2.0,
                "0b10" | "10" => 4.0,
                "0b11" | "11" => 8.0,
                _ => return None,
            };
            Some(fastest(48.0 / div, 20.0))
        }
        "SB_LFOSC" => Some(fastest(0.01, 10.0)),
        // Lattice FPGA-TN-02200 (ECP5 sysCLOCK PLL).
        "EHXPLLL" => {
            let div = |out: &str| or(&format!("{out}_DIV"), 8.0);
            let path = text(cell, "FEEDBK_PATH").unwrap_or("CLKOP");
            let feedback = match path {
                "CLKOP" | "INT_OP" => "CLKOP",
                "CLKOS" | "INT_OS" => "CLKOS",
                "CLKOS2" | "INT_OS2" => "CLKOS2",
                "CLKOS3" | "INT_OS3" => "CLKOS3",
                _ => return None,
            };
            if !matches!(port, "CLKOP" | "CLKOS" | "CLKOS2" | "CLKOS3") {
                return None;
            }
            let factor =
                or("CLKFB_DIV", 1.0)? * div(feedback)? / (or("CLKI_DIV", 1.0)? * div(port)?);
            Some(Makes::Times(input(&["CLKI"])?, factor))
        }
        "OSCG" => Some(fastest(310.0 / or("DIV", 128.0)?, 20.0)),
        "CLKDIVF" => {
            let div = match text(cell, "DIV").unwrap_or("2.0") {
                "2.0" => 2.0,
                "3.5" => 3.5,
                _ => return None,
            };
            Some(Makes::Times(input(&["CLKI"])?, 1.0 / div))
        }
        // Gowin UG286 (Gowin clock user guide).
        "rPLL" | "PLLVR" => {
            for dynamic in ["DYN_IDIV_SEL", "DYN_FBDIV_SEL", "DYN_ODIV_SEL"] {
                if text(cell, dynamic).is_some_and(|v| v.eq_ignore_ascii_case("true")) {
                    return None;
                }
            }
            let out = (or("FBDIV_SEL", 0.0)? + 1.0) / (or("IDIV_SEL", 0.0)? + 1.0);
            let factor = match port {
                "CLKOUT" | "CLKOUTP" => out,
                "CLKOUTD" => out / or("DYN_SDIV_SEL", 2.0)?,
                "CLKOUTD3" => out / 3.0,
                _ => return None,
            };
            Some(Makes::Times(input(&["CLKIN"])?, factor))
        }
        // Gowin UG286 (On-chip Oscillator) and each FPGA's datasheet. OSCZ
        // is in several FPGAs: the largest tolerance.
        "OSCH" if port == "OSCOUT" => Some(fastest(240.0 / or("FREQ_DIV", 96.0)?, 10.0)),
        "OSCZ" if port == "OSCOUT" => Some(fastest(250.0 / or("FREQ_DIV", 100.0)?, 20.0)),
        "OSC" if port == "OSCOUT" => {
            let device = text(cell, "DEVICE").unwrap_or("GW1N-4");
            let (mhz, tolerance) = match device {
                "GW1N-4" | "GW1NR-4" => (210.0, 12.5),
                d if d.starts_with("GW2A") => (250.0, 20.0),
                _ => (250.0, 10.0),
            };
            Some(fastest(mhz / or("FREQ_DIV", 100.0)?, tolerance))
        }
        // Gowin UG306 (Arora V clock user guide): the VCO is the input
        // over IDIV, times FBDIV and MDIV.
        "PLLA" => {
            let n = port.strip_prefix("CLKOUT")?;
            if n.len() != 1 {
                return None;
            }
            let factor = or("FBDIV_SEL", 1.0)? * or("MDIV_SEL", 8.0)?
                / (or("IDIV_SEL", 1.0)? * or(&format!("ODIV{n}_SEL"), 8.0)?);
            Some(Makes::Times(input(&["CLKIN"])?, factor))
        }
        "CLKDIV" => {
            let div: f64 = text(cell, "DIV_MODE").unwrap_or("2").parse().ok()?;
            Some(Makes::Times(input(&["HCLKIN"])?, 1.0 / div))
        }
        // Xilinx UG472 (7 series clocking).
        "PLLE2_BASE" | "PLLE2_ADV" | "MMCME2_BASE" | "MMCME2_ADV" => {
            let n = port.strip_prefix("CLKOUT")?.trim_end_matches('B');
            let (mult, out) = if kind.starts_with("MMCM") {
                let out = if n == "0" {
                    "CLKOUT0_DIVIDE_F".to_string()
                } else {
                    format!("CLKOUT{n}_DIVIDE")
                };
                ("CLKFBOUT_MULT_F", out)
            } else {
                ("CLKFBOUT_MULT", format!("CLKOUT{n}_DIVIDE"))
            };
            let factor = or(mult, 5.0)? / (or("DIVCLK_DIVIDE", 1.0)? * or(&out, 1.0)?);
            Some(Makes::Times(input(&["CLKIN1"])?, factor))
        }
        // Xilinx DS181 and DS189 (CFGMCLK).
        "STARTUPE2" if port == "CFGMCLK" => Some(fastest(65.0, 50.0)),
        _ => None,
    }
}

/// An oscillator's fastest speed: its frequency plus its tolerance, in
/// percent.
fn fastest(mhz: f64, tolerance: f64) -> Makes {
    Makes::Mhz(mhz * (100.0 + tolerance) / 100.0)
}

/// Where a clock comes from, back through PLLs and dividers.
fn origin(module: &Value, clocks: &Clocks, bit: Bit) -> Option<Origin> {
    let mut bit = clocks.root(bit);
    let mut factor = 1.0;
    let mut pll = false;
    // A design's PLLs may be chained, but never in a loop.
    for _ in 0..8 {
        let Some((cell, port)) = clocks.driver_of(bit) else {
            let ports = module["ports"].as_object()?;
            let (name, _) = ports.iter().find(|(_, p)| {
                p["direction"] != "output" && bits(&p["bits"]).contains(&Some(bit))
            })?;
            return Some(Origin {
                start: Start::Port(name.clone()),
                factor,
                pll,
            });
        };
        match made_by(cell, port)? {
            Makes::Times(from, times) => {
                bit = clocks.root(from);
                factor *= times;
                pll |= times != 1.0;
            }
            Makes::Mhz(mhz) => {
                return Some(Origin {
                    start: Start::Oscillator(mhz),
                    factor,
                    pll,
                });
            }
        }
    }
    None
}

/// The registers' clock pins that count for `others`, by the synthesized
/// cells' types.
fn clock_pin(kind: &str) -> Option<&'static str> {
    if kind.starts_with("SB_DFF") {
        Some("C")
    } else if kind == "TRELLIS_FF" || (kind.starts_with("DFF") && !kind.contains('$')) {
        Some("CLK")
    } else if ["FDRE", "FDSE", "FDCE", "FDPE"].contains(&kind) {
        Some("C")
    } else {
        None
    }
}

/// The design's clocks, but for those it marks UNTIMED, from yosys's netlist (`hardware.json`), the names in
/// the design before synthesis (`names.json`; may be null) and the speeds
/// nextpnr reports by net.
pub fn design_clocks(
    toolchain: Toolchain,
    netlist: &Value,
    source: &Value,
    top: &str,
    timing: &BTreeMap<String, f64>,
) -> DesignClocks {
    let module = &netlist["modules"][top];
    let clocks = Clocks::new(module, top);
    let names = Names::new(module, &source["modules"][top], &clocks);
    let untimed = untimed(module, &clocks);
    let mut reported: Vec<ClockInfo> = Vec::new();
    let mut roots: BTreeMap<Bit, usize> = BTreeMap::new();
    for (net, mhz) in timing {
        let bit = names.find(net);
        let root = bit.map(|b| clocks.root(b));
        if root.is_some_and(|r| untimed.contains(&r)) {
            continue;
        }
        // The nets before and after a buffer are one clock: its slowest.
        if let Some(r) = root
            && let Some(&i) = roots.get(&r)
        {
            if *mhz < reported[i].max_mhz {
                reported[i].max_mhz = *mhz;
                reported[i].net = net.clone();
            }
            continue;
        }
        let name = root
            .and_then(|r| names.best(r))
            .unwrap_or_else(|| clock_name(toolchain, net));
        if let Some(r) = root {
            roots.insert(r, reported.len());
        }
        reported.push(ClockInfo {
            name,
            net: net.clone(),
            max_mhz: *mhz,
            origin: bit.and_then(|b| origin(module, &clocks, b)),
        });
    }
    let others: BTreeSet<Bit> = module["cells"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, c)| net_at(c, clock_pin(c["type"].as_str()?)?))
        .map(|b| clocks.root(b))
        .filter(|r| !roots.contains_key(r) && !untimed.contains(r))
        .collect();
    DesignClocks {
        reported,
        others: others.into_iter().filter_map(|r| names.best(r)).collect(),
    }
}

/// A clock's known speed in MHz and its source. `port_mhz` gives the speed
/// of a top-level input: the board clock's on its pin, or the request's.
pub fn known_speed(
    origin: &Origin,
    port_mhz: &dyn Fn(&str) -> Option<f64>,
) -> Option<(f64, ClockSource)> {
    let (mhz, source) = match &origin.start {
        Start::Port(p) => (port_mhz(p)?, ClockSource::Board),
        Start::Oscillator(m) => (*m, ClockSource::Oscillator),
    };
    let source = if origin.pll { ClockSource::Pll } else { source };
    // Rounded, so 12 MHz × 4 / 3 stays readable.
    Some(((mhz * origin.factor * 1e4).round() / 1e4, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cell(kind: &str, parameters: Value, connections: Value) -> Value {
        let directions: serde_json::Map<String, Value> = connections
            .as_object()
            .unwrap()
            .keys()
            .map(|k| {
                let out = [
                    "Q",
                    "PLLOUT",
                    "CLKO",
                    "CLKHF",
                    "OSC",
                    "CLKLF",
                    "GLOBAL_BUFFER",
                    "O",
                ]
                .iter()
                .any(|p| k.starts_with(p));
                (k.clone(), json!(if out { "output" } else { "input" }))
            })
            .collect();
        json!({"type": kind, "parameters": parameters, "connections": connections,
            "port_directions": directions})
    }

    /// The factor or the MHz a clock cell's output has.
    fn made(kind: &str, parameters: Value, connections: Value, port: &str) -> Option<f64> {
        match made_by(&cell(kind, parameters, connections), port)? {
            Makes::Times(_, f) => Some((f * 1e6).round() / 1e6),
            Makes::Mhz(m) => Some(m),
        }
    }

    #[test]
    fn pll_speeds_follow_the_vendors_formulas() {
        // The PLL Wizard's settings on real boards, as yosys writes them.
        let ice = json!({"DIVF": "0111111", "DIVQ": "101", "DIVR": "0000",
            "FEEDBACK_PATH": "SIMPLE"});
        let pad = json!({"PACKAGEPIN": [2], "PLLOUTCORE": [4]});
        assert_eq!(
            made("SB_PLL40_PAD", ice.clone(), pad, "PLLOUTCORE"),
            Some(2.0)
        );
        let two = json!({"PACKAGEPIN": [2], "PLLOUTGLOBALA": [4], "PLLOUTGLOBALB": [5]});
        // The 2_PAD's port A is the input itself.
        assert_eq!(
            made("SB_PLL40_2_PAD", ice.clone(), two.clone(), "PLLOUTGLOBALA"),
            Some(1.0)
        );
        assert_eq!(made("SB_PLL40_2_PAD", ice, two, "PLLOUTGLOBALB"), Some(2.0));
        let half = json!({"DIVF": "0000111", "DIVQ": "000", "DIVR": "0000",
            "PLLOUT_SELECT": "GENCLK_HALF"});
        let core = json!({"REFERENCECLK": [2], "PLLOUTGLOBAL": [4]});
        assert_eq!(
            made("SB_PLL40_CORE", half, core.clone(), "PLLOUTGLOBAL"),
            Some(4.0)
        );
        // A feedback path the formula isn't for: unknown, not wrong.
        let other = json!({"FEEDBACK_PATH": "PHASE_AND_DELAY"});
        assert_eq!(made("SB_PLL40_CORE", other, core, "PLLOUTGLOBAL"), None);

        let ecp5 = json!({"CLKFB_DIV": "0100", "CLKI_DIV": "0101", "CLKOP_DIV": "011001",
            "CLKOS_DIV": "110010"});
        let pins = json!({"CLKI": [2], "CLKFB": [4], "CLKOP": [4], "CLKOS": [5]});
        assert_eq!(
            made("EHXPLLL", ecp5.clone(), pins.clone(), "CLKOP"),
            Some(0.8)
        );
        assert_eq!(made("EHXPLLL", ecp5, pins, "CLKOS"), Some(0.4));

        let gowin = json!({"FCLKIN": "27.0", "FBDIV_SEL": "0111", "IDIV_SEL": "01000",
            "DYN_SDIV_SEL": "0100"});
        let pins = json!({"CLKIN": [2], "CLKOUT": [4], "CLKOUTD": [5]});
        assert_eq!(
            made("rPLL", gowin.clone(), pins.clone(), "CLKOUT"),
            Some(0.888889)
        );
        assert_eq!(made("rPLL", gowin, pins, "CLKOUTD"), Some(0.222222));
        let arora = json!({"FBDIV_SEL": "01", "IDIV_SEL": "01", "MDIV_SEL": "010000",
            "ODIV0_SEL": "01000"});
        let pins = json!({"CLKIN": [2], "CLKOUT0": [4]});
        assert_eq!(made("PLLA", arora, pins, "CLKOUT0"), Some(2.0));

        let xilinx = json!({"CLKFBOUT_MULT": "01001", "DIVCLK_DIVIDE": "01",
            "CLKOUT0_DIVIDE": "010010"});
        let pins = json!({"CLKIN1": [2], "CLKOUT0": [4]});
        assert_eq!(
            made("PLLE2_BASE", xilinx, pins.clone(), "CLKOUT0"),
            Some(0.5)
        );
        let mmcm = json!({"CLKFBOUT_MULT_F": "10.500", "CLKOUT0_DIVIDE_F": "21.000"});
        assert_eq!(made("MMCME2_BASE", mmcm, pins, "CLKOUT0"), Some(0.5));

        assert_eq!(
            made("SOMETHING", json!({}), json!({"CLKIN": [2]}), "O"),
            None
        );
    }

    #[test]
    fn oscillators_have_their_fastest_speed() {
        let speed = |kind: &str, parameters: Value, port: &str| {
            let mhz = made(kind, parameters, json!({port: [4]}), port)?;
            Some((mhz * 1000.0).round() / 1000.0)
        };
        assert_eq!(speed("SB_HFOSC", json!({}), "CLKHF"), Some(57.6));
        let div = json!({"CLKHF_DIV": "0b10"});
        assert_eq!(speed("SB_HFOSC", div, "CLKHF"), Some(14.4));
        assert_eq!(speed("SB_LFOSC", json!({}), "CLKLF"), Some(0.011));
        assert_eq!(speed("OSCG", json!({"DIV": "00011111"}), "OSC"), Some(12.0));
        let div = |device: &str| json!({"FREQ_DIV": "0010100", "DEVICE": device});
        assert_eq!(speed("OSCH", div(""), "OSCOUT"), Some(13.2));
        assert_eq!(speed("OSCZ", div(""), "OSCOUT"), Some(15.0));
        assert_eq!(speed("OSC", div("GW1N-4"), "OSCOUT"), Some(11.813));
        assert_eq!(speed("OSC", div("GW1N-9C"), "OSCOUT"), Some(13.75));
        assert_eq!(speed("OSC", div("GW2A-18C"), "OSCOUT"), Some(15.0));
        assert_eq!(speed("STARTUPE2", json!({}), "CFGMCLK"), Some(97.5));
        // STARTUPE2's other outputs aren't clocks of a known speed.
        assert_eq!(speed("STARTUPE2", json!({}), "CFGCLK"), None);
    }

    #[test]
    fn clocks_have_the_design_names_and_their_origins() {
        // clk (a pin) feeds a PLL, whose output clocks a module's register
        // through a global buffer; a register divides it.
        let net = |bits: Value| json!({"bits": bits, "hide_name": 0});
        let netlist = json!({"modules": {"main": {
            "ports": {"clk": {"direction": "input", "bits": [2]}},
            "netnames": {"clk": net(json!([2])), "pll.out": net(json!([4])),
                "cpu.clk": net(json!([5])),
                "count": net(json!([6, 7])), "cpu.slow": net(json!([7]))},
            "cells": {
                "pll": cell("SB_PLL40_PAD", json!({"DIVF": "011", "DIVQ": "001"}),
                    json!({"PACKAGEPIN": [2], "PLLOUTCORE": [4]})),
                "gb": cell("SB_GB", json!({}),
                    json!({"USER_SIGNAL_TO_GLOBAL_BUFFER": [4], "GLOBAL_BUFFER_OUTPUT": [5]})),
                "r0": cell("SB_DFF", json!({}), json!({"C": [5], "D": [6], "Q": [6]})),
                "r1": cell("SB_DFF", json!({}), json!({"C": [5], "D": [6], "Q": [7]})),
                "r2": cell("SB_DFF", json!({}), json!({"C": [7], "D": [6], "Q": [8]}))
            }
        }}});
        // The top module's own wire, fast_clk, is gone after synthesis.
        let source = json!({"modules": {"main": {"netnames": {
            "clk": net(json!([9])), "fast_clk": net(json!([3])),
            "pll.out": net(json!([3])), "cpu.clk": net(json!([3]))}}}});
        let timing = BTreeMap::from([("cpu.clk_$glb_clk".to_string(), 90.0)]);
        let clocks = design_clocks(Toolchain::Ice40, &netlist, &source, "main", &timing);
        assert_eq!(clocks.reported.len(), 1);
        let c = &clocks.reported[0];
        assert_eq!((c.name.as_str(), c.max_mhz), ("fast_clk", 90.0));
        let port = |p: &str| (p == "clk").then_some(12.0);
        assert_eq!(
            known_speed(c.origin.as_ref().unwrap(), &port),
            Some((24.0, ClockSource::Pll))
        );
        assert_eq!(clocks.others, ["count[1]"]);

        // Without a netlist: nextpnr's net, tidied, and no origin.
        let bare = design_clocks(
            Toolchain::Ice40,
            &Value::Null,
            &Value::Null,
            "main",
            &timing,
        );
        assert_eq!(bare.reported[0].name, "cpu.clk");
        assert_eq!(bare.reported[0].origin, None);
    }

    #[test]
    fn a_clock_marked_untimed_isnt_one_of_the_designs() {
        // clk clocks a register, and a ring of two nets two others, one of
        // which is too small for nextpnr to give a speed.
        let netlist = |mark: Value| {
            json!({"modules": {"main": {
                "ports": {"clk": {"direction": "input", "bits": [2]}},
                "netnames": {
                    "clk": {"bits": [2], "hide_name": 0, "attributes": {}},
                    "u.ring": {"bits": [4, 5], "hide_name": 0, "attributes": mark}},
                "cells": {
                    "r0": cell("SB_DFF", json!({}), json!({"C": [2], "D": [6], "Q": [6]})),
                    "r1": cell("SB_DFF", json!({}), json!({"C": [4], "D": [7], "Q": [7]})),
                    "r2": cell("SB_DFF", json!({}), json!({"C": [5], "D": [8], "Q": [8]}))
                }
            }}})
        };
        let timing = BTreeMap::from([
            ("clk$SB_IO_IN_$glb_clk".to_string(), 60.0),
            ("u.ring[0]".to_string(), 114.0),
        ]);
        let names = |mark: Value| {
            let c = design_clocks(
                Toolchain::Ice40,
                &netlist(mark),
                &Value::Null,
                "main",
                &timing,
            );
            let reported: Vec<String> = c.reported.into_iter().map(|c| c.name).collect();
            (reported.join(" "), c.others.join(" "))
        };
        let all = ("clk u.ring[0]".to_string(), "u.ring[1]".to_string());
        assert_eq!(names(json!({})), all);
        let one = "00000000000000000000000000000001";
        assert_eq!(
            names(json!({"logix_untimed_clock": one})),
            ("clk".to_string(), String::new())
        );
        assert_eq!(names(json!({"logix_untimed_clock": "0"})), all);
    }
}
