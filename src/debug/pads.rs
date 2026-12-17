//! Nets the debugger can't reach: those wired to a cell port that may
//! connect only to the FPGA's own pins, such as an I/O buffer's pad or the
//! outputs of the iCE40 UltraPlus RGB LED driver (`SB_RGBA_DRV`). Watching
//! one gives it a second load inside the FPGA, which the place and route
//! refuses ("SB_RGB_DRV/SB_RGBA_DRV port connected to more than just
//! package pin"), and driving one would cut it from its pin. So `list_nets`
//! marks them, and the debug build refuses them with this reason before
//! synthesis.
//!
//! The list holds the pad ports of the cells in the cell libraries the
//! engine reads (yosys's `cells_sim.v` for each toolchain) that designs
//! instantiate by hand; yosys adds its own I/O buffers only after the
//! debugger is in, so a plain top-level port is never one of them.

use serde_json::Value;

/// Each cell type's ports that may connect only to the FPGA's pins.
const PAD_PORTS: &[(&str, &[&str])] = &[
    // iCE40.
    ("SB_IO", &["PACKAGE_PIN"]),
    ("SB_GB_IO", &["PACKAGE_PIN"]),
    ("SB_IO_OD", &["PACKAGEPIN"]),
    ("SB_IO_I3C", &["PACKAGE_PIN"]),
    ("SB_RGBA_DRV", &["RGB0", "RGB1", "RGB2"]),
    ("SB_RGB_DRV", &["RGB0", "RGB1", "RGB2"]),
    // A hard wire to SB_RGB_DRV's RGBPU, not to a pin, but as fixed.
    ("SB_LED_DRV_CUR", &["LEDPU"]),
    // A PLL whose input is its own pin: the clock that enters there can
    // drive only the PLL ("clock input ... can only drive PLL").
    ("SB_PLL40_PAD", &["PACKAGEPIN"]),
    ("SB_PLL40_2_PAD", &["PACKAGEPIN"]),
    ("SB_PLL40_2F_PAD", &["PACKAGEPIN"]),
    // ECP5.
    ("TRELLIS_IO", &["B"]),
    // Gowin and Xilinx.
    ("IBUF", &["I"]),
    ("IBUFG", &["I"]),
    ("OBUF", &["O"]),
    ("OBUFT", &["O"]),
    ("TBUF", &["O"]),
    ("IOBUF", &["IO"]),
    ("ELVDS_OBUF", &["O", "OB"]),
    ("TLVDS_OBUF", &["O", "OB"]),
];

/// Why the debugger can't watch or drive a net with these bits (a netname's
/// `bits` in yosys's JSON of the flattened top module), or None when it can.
/// `top` names the module in the reason's net names.
pub(crate) fn unreachable(module: &Value, bits: &Value, top: &str) -> Option<String> {
    let wanted: Vec<&Value> = bits.as_array()?.iter().filter(|b| b.is_number()).collect();
    for cell in module["cells"].as_object()?.values() {
        let Some(kind) = cell["type"].as_str() else {
            continue;
        };
        let Some((_, ports)) = PAD_PORTS.iter().find(|(t, _)| *t == kind) else {
            continue;
        };
        for port in *ports {
            let hit = cell["connections"][*port]
                .as_array()
                .is_some_and(|list| list.iter().any(|b| wanted.contains(&b)));
            if !hit {
                continue;
            }
            // The RGB LED drivers: their inputs are what the design sets.
            if kind.ends_with("RGBA_DRV") || kind.ends_with("RGB_DRV") {
                let input = format!("{port}PWM");
                let by = net_named(module, &cell["connections"][&input])
                    .map(|n| format!(" ({top}.{n})"))
                    .unwrap_or_default();
                return Some(format!(
                    "It is wired to {kind}'s {port}, the RGB LED driver's output, which only its pin may take: watch or drive the driver's input, {input}{by}, instead."
                ));
            }
            // A PLL's input pin: its outputs are the design's clocks.
            if kind.starts_with("SB_PLL40") {
                let out = ["PLLOUTGLOBAL", "PLLOUTGLOBALA", "PLLOUTCORE", "PLLOUTCOREA"]
                    .iter()
                    .map(|o| &cell["connections"][*o])
                    .filter(|bits| bits.as_array().is_some_and(|b| !b.is_empty()))
                    .find_map(|bits| net_named(module, bits).map(|n| format!("{top}.{n}")));
                let by = out.map(|n| format!(" ({n})")).unwrap_or_default();
                return Some(format!(
                    "It is wired to {kind}'s {port}, the PLL's input pin, which only the PLL may take: use the PLL's output{by} instead."
                ));
            }
            return Some(format!(
                "It is wired to {kind}'s {port}, which only the FPGA's pin may take: watch or drive the net on the design's side of the {kind} instead."
            ));
        }
    }
    None
}

/// A named net with exactly these bits, if there is one.
/// A named net with exactly `bits`; else, back through buffer cells
/// (insbuf's `$_BUF_`, which a plain connection becomes), the net they copy.
fn net_named<'a>(module: &'a Value, bits: &Value) -> Option<&'a str> {
    let mut bits = bits.clone();
    for _ in 0..100 {
        if !bits
            .as_array()
            .is_some_and(|b| b.iter().all(Value::is_number))
        {
            return None;
        }
        let named = module["netnames"]
            .as_object()?
            .iter()
            .filter(|(name, n)| n["hide_name"].as_u64() != Some(1) && !name.starts_with('$'))
            .find(|(_, n)| n["bits"] == bits)
            .map(|(name, _)| name.as_str());
        if named.is_some() {
            return named;
        }
        let back = |bit: &Value| {
            module["cells"].as_object()?.values().find_map(|c| {
                (c["type"] == "$_BUF_" && c["connections"]["Y"][0] == *bit)
                    .then(|| c["connections"]["A"][0].clone())
            })
        };
        let prev: Option<Vec<Value>> = bits.as_array()?.iter().map(back).collect();
        bits = Value::Array(prev?);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rgb() -> Value {
        json!({
            "cells": {"rgb": {"type": "SB_RGBA_DRV", "connections": {
                "RGB0PWM": [5], "RGB1PWM": [6], "RGB2PWM": [7],
                "RGB0": [2], "RGB1": [3], "RGB2": [4]
            }}},
            "netnames": {
                "rgb_led": {"hide_name": 0, "bits": [2, 3, 4]},
                "green_on": {"hide_name": 0, "bits": [5]},
                "count": {"hide_name": 0, "bits": [5, 6, 7]}
            }
        })
    }

    #[test]
    fn the_rgb_drivers_outputs_are_unreachable() {
        let m = rgb();
        let why = unreachable(&m, &json!([2, 3, 4]), "main").unwrap();
        assert!(why.contains("SB_RGBA_DRV's RGB0"), "{why}");
        assert!(why.contains("RGB0PWM (main.green_on)"), "{why}");
        // One bit of a bus is enough.
        assert!(unreachable(&m, &json!([4]), "main").is_some());
    }

    #[test]
    fn the_drivers_inputs_and_other_nets_are_reachable() {
        let m = rgb();
        assert_eq!(unreachable(&m, &json!([5]), "main"), None);
        assert_eq!(unreachable(&m, &json!([5, 6, 7]), "main"), None);
        assert_eq!(unreachable(&m, &json!(["0"]), "main"), None);
    }

    #[test]
    fn the_hint_names_the_net_a_buffer_copies() {
        // After insbuf: the driver's input is a submodule's port, a copy of
        // green_on.
        let m = json!({
            "cells": {
                "rgb": {"type": "SB_RGBA_DRV", "connections": {"RGB0PWM": [8], "RGB0": [2]}},
                "$buf$1": {"type": "$_BUF_", "connections": {"A": [5], "Y": [8]}}
            },
            "netnames": {
                "rgb_led": {"hide_name": 0, "bits": [2]},
                "green_on": {"hide_name": 0, "bits": [5]},
                "u.on": {"hide_name": 0, "bits": [8, 9]}
            }
        });
        let why = unreachable(&m, &json!([2]), "main").unwrap();
        assert!(why.contains("RGB0PWM (main.green_on)"), "{why}");
    }

    #[test]
    fn io_buffer_pads_are_unreachable() {
        let m = json!({
            "cells": {"io": {"type": "SB_IO", "connections": {
                "PACKAGE_PIN": [9], "D_IN_0": [10]
            }}},
            "netnames": {}
        });
        let why = unreachable(&m, &json!([9]), "main").unwrap();
        assert!(why.contains("SB_IO's PACKAGE_PIN"), "{why}");
        assert_eq!(unreachable(&m, &json!([10]), "main"), None);
    }

    #[test]
    fn a_plls_input_pin_is_unreachable_and_names_its_output() {
        // iCESugar v1.5's pll example: clk enters on the PLL's own pin.
        let m = json!({
            "cells": {
                "pll": {"type": "SB_PLL40_PAD", "connections": {
                    "PACKAGEPIN": [101], "PLLOUTCORE": [99], "PLLOUTGLOBAL": [], "LOCK": [102]
                }},
                "$buf$1": {"type": "$_BUF_", "connections": {"A": [2], "Y": [101]}}
            },
            "netnames": {
                "clk": {"hide_name": 0, "bits": [2]},
                "pll_i.clk_in": {"hide_name": 0, "bits": [101]},
                "pll_i.clk_out": {"hide_name": 0, "bits": [99]}
            }
        });
        let why = unreachable(&m, &json!([101]), "main").unwrap();
        assert!(why.contains("the PLL's input pin"), "{why}");
        assert!(why.contains("(main.pll_i.clk_out)"), "{why}");
        assert_eq!(unreachable(&m, &json!([99]), "main"), None);
    }
}
