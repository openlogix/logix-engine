//! The clock domains of a design's nets, for the debugger's clock check
//! (docs/debugger.md, Clock domains): version 1 samples every watched net
//! and sets every driven net on the debugger's clock, so a net of another
//! clock is read or set across clock domains.
//!
//! It reads yosys's JSON of the flattened top module, as `list_nets` makes
//! it (read, hierarchy, proc, flatten, insbuf), where registers are yosys's
//! own flip-flop cells (`$dff`, `$adff`, ...) and whatever a design
//! instantiates by hand from its FPGA's cell library.
//!
//! - A clock is named by its root: the net a clock comes from, back through
//!   buffers (insbuf's `$_BUF_`, which a plain `assign` becomes, and the
//!   FPGA's clock buffers), by its best name.
//! - A net's clocks (watch) are those of the registers its value comes
//!   from: a register's own clock, or for a combinational net the clocks
//!   of the registers before it. A top-level input or a constant has none.
//! - A net's reading clocks (drive) are those of the registers that read
//!   it, directly or through combinational logic.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

/// Cells that pass a clock on unchanged: (type, input, output).
const BUFFERS: &[(&str, &str, &str)] = &[
    ("$_BUF_", "A", "Y"),
    ("$buf", "A", "Y"),
    ("$pos", "A", "Y"),
    // iCE40.
    (
        "SB_GB",
        "USER_SIGNAL_TO_GLOBAL_BUFFER",
        "GLOBAL_BUFFER_OUTPUT",
    ),
    ("SB_GB_IO", "PACKAGE_PIN", "GLOBAL_BUFFER_OUTPUT"),
    // ECP5.
    ("DCCA", "CLKI", "CLKO"),
    ("DCSC", "CLK0", "DCSOUT"),
    // Gowin.
    ("BUFG", "I", "O"),
    ("DQCE", "CLKIN", "CLKOUT"),
    ("DCS", "CLK0", "CLKOUT"),
    // Xilinx.
    ("BUFGCE", "I", "O"),
    ("BUFH", "I", "O"),
    ("BUFR", "I", "O"),
    ("IBUF", "I", "O"),
    ("IBUFG", "I", "O"),
];

/// Too many steps in one search: a huge design's net gets no clocks rather
/// than a slow list_nets.
const MAX_STEPS: usize = 200_000;
/// Too many cells in a row, the same way.
const MAX_DEPTH: usize = 1000;

type Bit = i64;

/// A design's clocks, for its nets.
pub(crate) struct Clocks {
    /// Each bit's driver: (cell, port).
    driver: HashMap<Bit, (String, String)>,
    /// Each bit's readers: (cell, port).
    readers: HashMap<Bit, Vec<(String, String)>>,
    cells: BTreeMap<String, Value>,
    /// Each clock root's name.
    names: HashMap<Bit, String>,
    /// Each clock root's register bits.
    registers: HashMap<Bit, usize>,
    /// Each bit's clock roots, back from where its value comes.
    memo: std::cell::RefCell<HashMap<Bit, BTreeSet<Bit>>>,
}

fn bits(v: &Value) -> Vec<Bit> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .collect()
}

/// Whether a cell's port is one of its outputs.
fn is_output(cell: &Value, port: &str) -> bool {
    match cell["port_directions"][port].as_str() {
        Some(d) => d == "output",
        // Without directions: yosys's own cells' outputs by name.
        None => matches!(port, "Y" | "Q" | "DATA" | "RD_DATA" | "O"),
    }
}

/// A cell's clock ports, when its outputs are registers: yosys's
/// flip-flops and memory ports, and the FPGA's cells with a clock input,
/// other than PLLs and clock buffers (whose outputs are clocks).
fn clock_ports(kind: &str, cell: &Value) -> Vec<&'static str> {
    if kind.starts_with("$_") && (kind.contains("FF") || kind.contains("DLATCH")) {
        return if kind.contains("DLATCH") {
            vec!["E"]
        } else {
            vec!["C"]
        };
    }
    if kind.starts_with('$') {
        let ff = matches!(
            kind,
            "$dff"
                | "$dffe"
                | "$adff"
                | "$adffe"
                | "$sdff"
                | "$sdffe"
                | "$sdffce"
                | "$aldff"
                | "$aldffe"
                | "$dffsr"
                | "$dffsre"
                | "$memwr"
                | "$memwr_v2"
        );
        let clocked_read = matches!(kind, "$memrd" | "$memrd_v2")
            && cell["parameters"]["CLK_ENABLE"]
                .as_str()
                .is_some_and(|v| v.contains('1'))
            || cell["parameters"]["CLK_ENABLE"].as_i64() == Some(1);
        return if ff || clocked_read {
            vec!["CLK"]
        } else {
            Vec::new()
        };
    }
    let upper = kind.to_ascii_uppercase();
    if upper.contains("PLL") || upper.contains("MMCM") || upper.contains("DCM") {
        return Vec::new();
    }
    if BUFFERS.iter().any(|(t, _, _)| *t == kind) {
        return Vec::new();
    }
    const NAMES: &[&str] = &[
        "C",
        "CLK",
        "CLKA",
        "CLKB",
        "RCLK",
        "WCLK",
        "CLKAR",
        "CLKBW",
        "CLKARDCLK",
        "CLKBWRCLK",
        "RDCLK",
        "WRCLK",
        "CLKIN",
    ];
    NAMES
        .iter()
        .copied()
        .filter(|p| !is_output(cell, p) && !bits(&cell["connections"][*p]).is_empty())
        .collect()
}

impl Clocks {
    /// The clocks of `module`, the flattened top module `top` in yosys's JSON.
    pub(crate) fn new(module: &Value, top: &str) -> Self {
        let cells: BTreeMap<String, Value> = module["cells"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut driver = HashMap::new();
        let mut readers: HashMap<Bit, Vec<(String, String)>> = HashMap::new();
        for (name, cell) in &cells {
            for (port, list) in cell["connections"].as_object().into_iter().flatten() {
                for bit in bits(list) {
                    if is_output(cell, port) {
                        driver.insert(bit, (name.clone(), port.clone()));
                    } else {
                        readers
                            .entry(bit)
                            .or_default()
                            .push((name.clone(), port.clone()));
                    }
                }
            }
        }
        let mut clocks = Clocks {
            driver,
            readers,
            cells,
            names: HashMap::new(),
            registers: HashMap::new(),
            memo: Default::default(),
        };
        // Each clock root's register bits.
        let mut registers: HashMap<Bit, usize> = HashMap::new();
        for cell in clocks.cells.values() {
            let kind = cell["type"].as_str().unwrap_or_default();
            let ports = clock_ports(kind, cell);
            if ports.is_empty() {
                continue;
            }
            let outputs: usize = cell["connections"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(p, _)| is_output(cell, p))
                .map(|(_, l)| bits(l).len())
                .sum();
            for port in ports {
                for bit in bits(&cell["connections"][port]) {
                    *registers.entry(clocks.root(bit)).or_default() += outputs;
                }
            }
        }
        // Each root's best name: an input of the top module, else the
        // named one-bit net with the fewest levels, then alphabetically.
        let ports = &module["ports"];
        let mut named: Vec<(Bit, (u8, usize, String), String)> = Vec::new();
        for (name, n) in module["netnames"].as_object().into_iter().flatten() {
            if n["hide_name"].as_u64() == Some(1) || name.starts_with('$') {
                continue;
            }
            let b = bits(&n["bits"]);
            if b.len() != 1 || n["bits"].as_array().map_or(0, Vec::len) != 1 {
                continue;
            }
            let input = ports[name]["direction"] == "input";
            let display = if input {
                name.clone()
            } else {
                format!("{top}.{name}")
            };
            let rank = (u8::from(!input), name.matches('.').count(), name.clone());
            named.push((clocks.root(b[0]), rank, display));
        }
        named.sort_by(|a, b| a.1.cmp(&b.1));
        let mut names = HashMap::new();
        for (root, _, display) in named {
            names.entry(root).or_insert(display);
        }
        clocks.names = names;
        clocks.registers = registers;
        clocks
    }

    /// A bit's clock root: back through buffers to where the clock comes
    /// from.
    pub(crate) fn root(&self, mut bit: Bit) -> Bit {
        for _ in 0..1000 {
            let Some((cell, port)) = self.driver.get(&bit) else {
                return bit;
            };
            let kind = self.cells[cell]["type"].as_str().unwrap_or_default();
            let Some((_, input, _)) = BUFFERS
                .iter()
                .find(|(t, _, out)| *t == kind && *out == port.as_str())
            else {
                return bit;
            };
            match bits(&self.cells[cell]["connections"][*input]).first() {
                Some(&b) => bit = b,
                None => return bit,
            }
        }
        bit
    }

    /// The cell that drives a net, and its output, when one does.
    pub(crate) fn driver_of(&self, bit: Bit) -> Option<(&Value, &str)> {
        let (cell, port) = self.driver.get(&bit)?;
        Some((&self.cells[cell], port.as_str()))
    }

    /// A clock root's name, as a debug file's clock names it where it can.
    fn name(&self, root: Bit) -> String {
        self.names
            .get(&root)
            .cloned()
            .unwrap_or_else(|| format!("an unnamed clock (bit {root})"))
    }

    /// The name of the clock a one-bit net carries (its root's name, the
    /// net itself unless it copies another through buffers), as clocks and
    /// reading_clocks name it.
    pub(crate) fn clock_of(&self, net_bits: &Value) -> Option<String> {
        match bits(net_bits).as_slice() {
            [bit] => Some(self.name(self.root(*bit))),
            _ => None,
        }
    }

    /// The register bits a one-bit net clocks, as a clock (its root's).
    pub(crate) fn registers(&self, net_bits: &Value) -> usize {
        match bits(net_bits).as_slice() {
            [bit] => self.registers.get(&self.root(*bit)).copied().unwrap_or(0),
            _ => 0,
        }
    }

    /// The clocks of the registers a net's value comes from, by name.
    pub(crate) fn clocks(&self, net_bits: &Value) -> Vec<String> {
        let mut roots = BTreeSet::new();
        let mut steps = 0;
        for bit in bits(net_bits) {
            match self.from(bit, &mut HashSet::new(), &mut steps) {
                Some(r) => roots.extend(r),
                None => return Vec::new(),
            }
        }
        self.names_of(roots)
    }

    /// The clocks of the registers that read a net, by name.
    pub(crate) fn reading_clocks(&self, net_bits: &Value) -> Vec<String> {
        let mut roots = BTreeSet::new();
        let mut seen: HashSet<Bit> = HashSet::new();
        let mut todo: Vec<Bit> = bits(net_bits);
        while let Some(bit) = todo.pop() {
            if !seen.insert(bit) {
                continue;
            }
            if seen.len() > MAX_STEPS {
                return Vec::new();
            }
            for (name, port) in self.readers.get(&bit).into_iter().flatten() {
                let cell = &self.cells[name];
                let kind = cell["type"].as_str().unwrap_or_default();
                let ports = clock_ports(kind, cell);
                if !ports.is_empty() {
                    // A register reads it, unless it is the register's clock.
                    if !ports.contains(&port.as_str()) {
                        for p in ports {
                            roots.extend(
                                bits(&cell["connections"][p])
                                    .into_iter()
                                    .map(|b| self.root(b)),
                            );
                        }
                    }
                    continue;
                }
                for (p, list) in cell["connections"].as_object().into_iter().flatten() {
                    if is_output(cell, p) {
                        todo.extend(bits(list));
                    }
                }
            }
        }
        self.names_of(roots)
    }

    fn names_of(&self, roots: BTreeSet<Bit>) -> Vec<String> {
        let names: BTreeSet<String> = roots.into_iter().map(|r| self.name(r)).collect();
        names.into_iter().collect()
    }

    /// The clock roots a bit's value comes from; None past MAX_STEPS.
    fn from(&self, bit: Bit, path: &mut HashSet<Bit>, steps: &mut usize) -> Option<BTreeSet<Bit>> {
        if let Some(r) = self.memo.borrow().get(&bit) {
            return Some(r.clone());
        }
        *steps += 1;
        if *steps > MAX_STEPS {
            return None;
        }
        // Too deep a chain of logic, for the stack.
        if path.len() > MAX_DEPTH {
            return None;
        }
        // A combinational loop: its other bits give the clocks.
        if !path.insert(bit) {
            return Some(BTreeSet::new());
        }
        let mut roots = BTreeSet::new();
        if let Some((name, _)) = self.driver.get(&bit) {
            let cell = &self.cells[name];
            let kind = cell["type"].as_str().unwrap_or_default();
            let ports = clock_ports(kind, cell);
            if !ports.is_empty() {
                for p in ports {
                    roots.extend(
                        bits(&cell["connections"][p])
                            .into_iter()
                            .map(|b| self.root(b)),
                    );
                }
            } else {
                let mut inputs: Vec<Bit> = Vec::new();
                for (p, list) in cell["connections"].as_object().into_iter().flatten() {
                    if !is_output(cell, p) {
                        inputs.extend(bits(list));
                    }
                }
                // An asynchronous memory read: the memory holds what its
                // write ports wrote, on their clocks.
                if kind.starts_with("$memrd") {
                    let id = &cell["parameters"]["MEMID"];
                    for w in self.cells.values() {
                        let wk = w["type"].as_str().unwrap_or_default();
                        if wk.starts_with("$memwr") && w["parameters"]["MEMID"] == *id {
                            roots.extend(
                                bits(&w["connections"]["CLK"])
                                    .into_iter()
                                    .map(|b| self.root(b)),
                            );
                        }
                    }
                }
                for b in inputs {
                    roots.extend(self.from(b, path, steps)?);
                }
            }
        }
        path.remove(&bit);
        self.memo.borrow_mut().insert(bit, roots.clone());
        Some(roots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dff(clk: Bit, d: Value, q: Value) -> Value {
        json!({"type": "$dff", "port_directions": {"CLK": "input", "D": "input", "Q": "output"},
            "connections": {"CLK": [clk], "D": d, "Q": q}})
    }

    fn buf(a: Bit, y: Bit) -> Value {
        json!({"type": "$_BUF_", "port_directions": {"A": "input", "Y": "output"},
            "connections": {"A": [a], "Y": [y]}})
    }

    /// The iCESugar v1.5 pll example, cut down: clk enters the PLL, whose
    /// output (99, copied to clk_pll, 100) clocks a 3-bit count; a 1-bit
    /// lock_sync is on the PLL's output too; and `mixed` combines count
    /// with a register on clk.
    fn module() -> Value {
        json!({
            "ports": {"clk": {"direction": "input", "bits": [2]},
                      "btn": {"direction": "input", "bits": [3]}},
            "cells": {
                "pll": {"type": "SB_PLL40_PAD",
                    "port_directions": {"PACKAGEPIN": "input", "PLLOUTCORE": "output"},
                    "connections": {"PACKAGEPIN": [2], "PLLOUTCORE": [99]}},
                "b1": buf(99, 100),
                "count": dff(100, json!([20, 21, 22]), json!([10, 11, 12])),
                "inc": {"type": "$add", "port_directions": {"A": "input", "B": "input", "Y": "output"},
                    "connections": {"A": [10, 11, 12], "B": [3], "Y": [20, 21, 22]}},
                "slow": dff(2, json!([3]), json!([30])),
                "mix": {"type": "$and", "port_directions": {"A": "input", "B": "input", "Y": "output"},
                    "connections": {"A": [10], "B": [30], "Y": [40]}},
                "sync": dff(99, json!([50]), json!([51])),
                "en_buf": buf(60, 50)
            },
            "netnames": {
                "clk": {"hide_name": 0, "bits": [2]},
                "btn": {"hide_name": 0, "bits": [3]},
                "pll_i.clk_out": {"hide_name": 0, "bits": [99]},
                "clk_pll": {"hide_name": 0, "bits": [100]},
                "count": {"hide_name": 0, "bits": [10, 11, 12]},
                "next": {"hide_name": 0, "bits": [20, 21, 22]},
                "slow": {"hide_name": 0, "bits": [30]},
                "mixed": {"hide_name": 0, "bits": [40]},
                "en": {"hide_name": 0, "bits": [60]}
            }
        })
    }

    #[test]
    fn a_clock_is_named_by_its_root_and_counts_its_registers() {
        let c = Clocks::new(&module(), "main");
        // clk_pll and pll_i.clk_out are one clock, by its shortest name.
        assert_eq!(c.clock_of(&json!([100])).unwrap(), "main.clk_pll");
        assert_eq!(c.clock_of(&json!([99])).unwrap(), "main.clk_pll");
        assert_eq!(c.registers(&json!([99])), 4);
        assert_eq!(c.registers(&json!([2])), 1);
        assert_eq!(c.clock_of(&json!([2])).unwrap(), "clk");
        assert_eq!(c.registers(&json!([30])), 0);
    }

    #[test]
    fn a_nets_clocks_are_those_its_value_comes_from() {
        let c = Clocks::new(&module(), "main");
        assert_eq!(c.clocks(&json!([10, 11, 12])), ["main.clk_pll"]);
        // Combinational, from count and a top input.
        assert_eq!(c.clocks(&json!([20, 21, 22])), ["main.clk_pll"]);
        assert_eq!(c.clocks(&json!([40])), ["clk", "main.clk_pll"]);
        assert!(c.clocks(&json!([3])).is_empty());
        assert!(c.clocks(&json!(["0"])).is_empty());
    }

    #[test]
    fn a_nets_reading_clocks_are_those_of_the_registers_reading_it() {
        let c = Clocks::new(&module(), "main");
        assert_eq!(c.reading_clocks(&json!([60])), ["main.clk_pll"]);
        // btn: count's adder (on clk_pll) and slow (on clk).
        assert_eq!(c.reading_clocks(&json!([3])), ["clk", "main.clk_pll"]);
        // A clock is read as a clock, not as data.
        assert!(c.reading_clocks(&json!([100])).is_empty());
        assert!(c.reading_clocks(&json!([40])).is_empty());
    }
}
