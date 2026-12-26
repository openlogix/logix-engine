//! The list_ports tool (docs/tool-api.md): the ports of a design's top
//! module, each bit named as pin files name it, for a host's pin form.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::build as engine_build;
use super::list_nets::{Elaborated, elaborate, nets};
use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::state::EngineState;

pub struct ListPorts;

impl EngineTool for ListPorts {
    const NAME: &'static str = "list_ports";
    const DESCRIPTION: &'static str = "Lists the ports of a design's top module, in the order \
        they're declared: each with its name, direction, width as written ([7:0]), its bits \
        named as the pin file names them (led[0]), and whether it clocks the design. Every \
        bit needs a pin in the pin file: get_board_pins gives the board's pins to choose \
        from and edit_constraint_file puts the bits on them. It only reads and elaborates \
        the design (no synthesis), so it is quick; a design with a syntax error is a design \
        error. The board is needed for its FPGA's cell library.";
    const READ_ONLY: bool = true;
    type Input = ListPortsInput;
    type Output = ListPortsOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListPortsInput {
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
}

/// A port's direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PortDirection {
    Input,
    Output,
    Inout,
}

/// A port of the top module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Port {
    /// Its name, such as led.
    pub name: String,
    pub direction: PortDirection,
    /// Its range, such as [7:0]; omitted for one bit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// Its bits as pin files name them, by index: ["led[0]", "led[1]"], or
    /// ["clk"] for a port of one bit.
    pub bits: Vec<String>,
    /// Whether it clocks the design's registers, directly or through a PLL.
    #[serde(default)]
    pub clock: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListPortsOutput {
    /// The ports, in the order declared.
    pub ports: Vec<Port>,
}

pub async fn run(
    state: &EngineState,
    input: ListPortsInput,
    call: &Call,
) -> Result<ListPortsOutput, ToolError> {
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
    let json = elaborate(
        state,
        call,
        board.fpga.family.toolchain(),
        &src,
        &Elaborated {
            tool: ListPorts::NAME,
            top_module: &input.top_module,
            source_files: &input.source_files,
            defines: &input.defines,
            debug: false,
        },
    )
    .await?;
    Ok(ListPortsOutput {
        ports: ports(&json, &input.top_module),
    })
}

/// The top module's ports in yosys's JSON.
fn ports(json: &Value, top: &str) -> Vec<Port> {
    let module = &json["modules"][top];
    let clocking: Vec<String> = nets(json, top)
        .into_iter()
        .filter(|n| n.kind == "input" && n.registers > 0)
        .filter_map(|n| n.path.strip_prefix(&format!("{top}.")).map(str::to_string))
        .collect();
    module["ports"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, p)| {
            let direction = match p["direction"].as_str()? {
                "input" => PortDirection::Input,
                "output" => PortDirection::Output,
                _ => PortDirection::Inout,
            };
            let width = p["bits"].as_array().map_or(0, |b| b.len()) as i64;
            let low = p["offset"].as_i64().unwrap_or(0);
            let high = low + width - 1;
            // nextpnr names a single bit at 0 by the port alone.
            let single = width == 1 && low == 0;
            let clock = direction != PortDirection::Output
                && (clocking.contains(name) || feeds_a_pll(module, &p["bits"]));
            Some(Port {
                name: name.clone(),
                direction,
                range: (!single).then(|| {
                    if p["upto"].as_i64() == Some(1) {
                        format!("[{low}:{high}]")
                    } else {
                        format!("[{high}:{low}]")
                    }
                }),
                bits: if single {
                    vec![name.clone()]
                } else {
                    (low..=high).map(|i| format!("{name}[{i}]")).collect()
                },
                clock,
            })
        })
        .collect()
}

/// Whether a one-bit port is the input clock of one of the FPGA's PLLs,
/// through buffers.
fn feeds_a_pll(module: &Value, bits: &Value) -> bool {
    const INPUTS: [&str; 8] = [
        "REFERENCECLK",
        "PACKAGEPIN",
        "CLKI",
        "CLKIN",
        "CLKIN1",
        "CLKIN2",
        "CLKFBIN",
        "CLK_IN",
    ];
    let Some([bit]) = bits.as_array().map(Vec::as_slice) else {
        return false;
    };
    let cells = || module["cells"].as_object().into_iter().flatten();
    let mut same = vec![bit.clone()];
    let mut at = 0;
    while at < same.len() {
        let from = same[at].clone();
        at += 1;
        for (_, c) in cells() {
            let on = |port: &str| {
                c["connections"][port]
                    .as_array()
                    .is_some_and(|b| b.contains(&from))
            };
            let kind = c["type"].as_str().unwrap_or_default();
            if (kind.contains("PLL") || kind.contains("MMCM")) && INPUTS.iter().any(|p| on(p)) {
                return true;
            }
            let out = match kind {
                "$_BUF_" if on("A") => "Y",
                "IBUF" | "IBUFG" | "BUFG" if on("I") => "O",
                "SB_GB" if on("USER_SIGNAL_TO_GLOBAL_BUFFER") => "GLOBAL_BUFFER_OUTPUT",
                _ => continue,
            };
            for b in c["connections"][out].as_array().into_iter().flatten() {
                if b.is_number() && !same.contains(b) {
                    same.push(b.clone());
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bits_are_named_as_pin_files_name_them() {
        let json = json!({"modules": {"main": {
            "ports": {
                "clk": {"direction": "input", "bits": [2]},
                "led": {"direction": "output", "bits": [3, 4]},
                "sw": {"direction": "input", "bits": [5, 6], "offset": 1, "upto": 1},
                "one": {"direction": "inout", "bits": [7], "offset": 3},
            },
            "cells": {
                "b": {"type": "$_BUF_", "connections": {"A": [2], "Y": [9]}},
                "p": {"type": "SB_PLL40_CORE", "connections": {"REFERENCECLK": [9]}},
            },
            "netnames": {},
        }}});
        let p = ports(&json, "main");
        let bits: Vec<_> = p.iter().map(|p| p.bits.join(" ")).collect();
        assert_eq!(bits, ["clk", "led[0] led[1]", "sw[1] sw[2]", "one[3]"]);
        let ranges: Vec<_> = p.iter().map(|p| p.range.as_deref()).collect();
        assert_eq!(ranges, [None, Some("[1:0]"), Some("[1:2]"), Some("[3:3]")]);
        assert_eq!(
            p.iter().map(|p| p.clock).collect::<Vec<_>>(),
            [true, false, false, false]
        );
    }
}
