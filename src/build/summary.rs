//! A build's resource use and clocks for people (docs/tool-api.md, build
//! tool), so hosts don't need to know each FPGA family's names: every
//! resource with a description and a share that's checked (`resources`),
//! the main kinds in plain words ("logic cells" for ICESTORM_LC), clocks by
//! plain names ("CLK" for the net CLK$SB_IO_IN_$glb_clk), and the report's
//! text, so every frontend words it the same way.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::clocks::{
    ClockResult, ClockSource, ClockTarget, DEFAULT_MARGIN, DesignClocks, known_speed,
};
use super::parse::ResourceUsage;
use crate::catalog::Toolchain;
use crate::errors::Severity;

/// One resource the toolchain reports, by its own name, with a short
/// description and how much the design uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    /// The toolchain's name, as nextpnr reports it, such as ICESTORM_LC or
    /// SLICE_LUTX: what people search for and quote.
    pub name: String,
    /// What it is, in a few plain words, such as "Logic cell: a 4-input
    /// LUT, a flip-flop and carry logic". None for a name the engine
    /// doesn't describe yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// How many the design uses, as nextpnr reports it.
    pub used: u64,
    /// How many the FPGA has, as nextpnr reports it.
    pub available: u64,
    /// The share used, in percent, rounded to 0.1. None when it can't be
    /// computed or isn't valid: available is 0, or used is more than
    /// available (nextpnr data the engine doesn't trust, as Apio's report).
    pub percent: Option<f64>,
    /// The share for showing to people, in whole percent: the preferred
    /// way to show the share to people. "0%" is guaranteed only when none
    /// is used and "100%" only when all are used; anything else is rounded
    /// up ("1%" for 27 of 7680, "99%" at most before all are used). None
    /// when percent is.
    pub display_percent: Option<String>,
}

/// One kind of FPGA resource, in plain words, with how much the design uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceSummary {
    /// The kind: logic_cells, luts, flip_flops, ram_blocks, spram_blocks,
    /// multipliers, plls or io_pins. More kinds may be added.
    pub kind: String,
    /// The kind in plain words, plural, such as "logic cells" or "LUTs", for
    /// showing to people.
    pub label: String,
    /// How many the design uses.
    pub used: u64,
    /// How many the FPGA has.
    pub available: u64,
    /// The share used, in percent, rounded to 0.1. None when it can't be
    /// computed or isn't valid, as for resources.
    pub percent: Option<f64>,
    /// The share for showing to people, as for resources.
    pub display_percent: Option<String>,
}

/// The share used, in percent, unrounded, or None when it isn't valid:
/// nothing available, or more used than available.
fn share(used: u64, available: u64) -> Option<f64> {
    (available > 0 && used <= available).then(|| 100.0 * used as f64 / available as f64)
}

fn round1(p: f64) -> f64 {
    (p * 10.0).round() / 10.0
}

/// Every resource the toolchain reports, by name (ignoring case), each with
/// its description and share.
pub fn resources(arch: Toolchain, usage: &BTreeMap<String, ResourceUsage>) -> Vec<Resource> {
    let mut list: Vec<Resource> = usage
        .iter()
        .map(|(name, u)| Resource {
            name: name.clone(),
            description: super::descriptions::describe(arch, name).map(String::from),
            used: u.used,
            available: u.available,
            percent: share(u.used, u.available).map(round1),
            display_percent: display_percent(u.used, u.available),
        })
        .collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.name.cmp(&b.name))
    });
    list
}

/// The label of the DSP blocks, whose use is mostly multiplication.
pub const DSP_LABEL: &str = "multipliers";

/// The plain name of the resource a toolchain cell or site type belongs
/// to, such as "RAM blocks" for ICESTORM_RAM; None for one not listed.
pub fn kind_name(arch: Toolchain, toolchain_name: &str) -> Option<&'static str> {
    kinds(arch)
        .iter()
        .find(|(_, _, names)| names.contains(&toolchain_name))
        .map(|(_, label, _)| *label)
}

/// Per family, the kinds of resources, the family's main capacity measure
/// first, each with the toolchain names whose counts are added up.
fn kinds(arch: Toolchain) -> &'static [(&'static str, &'static str, &'static [&'static str])] {
    match arch {
        Toolchain::Ice40 => &[
            ("logic_cells", "logic cells", &["ICESTORM_LC"]),
            ("ram_blocks", "RAM blocks", &["ICESTORM_RAM"]),
            // The UltraPlus's large single-port RAMs, apart from its 4 Kbit
            // RAM blocks.
            ("spram_blocks", "SPRAM blocks", &["ICESTORM_SPRAM"]),
            ("multipliers", "multipliers", &["ICESTORM_DSP"]),
            ("plls", "PLLs", &["ICESTORM_PLL"]),
            ("io_pins", "I/O pins", &["SB_IO"]),
        ],
        Toolchain::Ecp5 => &[
            ("luts", "LUTs", &["TRELLIS_COMB"]),
            ("flip_flops", "flip-flops", &["TRELLIS_FF"]),
            ("ram_blocks", "RAM blocks", &["DP16KD"]),
            ("multipliers", "multipliers", &["MULT18X18D"]),
            ("plls", "PLLs", &["EHXPLLL"]),
            ("io_pins", "I/O pins", &["TRELLIS_IO"]),
        ],
        Toolchain::Gowin => &[
            ("luts", "LUTs", &["LUT4"]),
            ("flip_flops", "flip-flops", &["DFF"]),
            ("ram_blocks", "RAM blocks", &["BSRAM"]),
            // 18x18 multipliers: the other sizes are made of the same ones
            // (see gowin_multipliers).
            (
                "multipliers",
                "multipliers",
                &[
                    "MULT18X18",
                    "MULT9X9",
                    "MULT36X36",
                    "MULTALU18X18",
                    "MULTALU36X18",
                    "MULTADDALU18X18",
                ],
            ),
            ("plls", "PLLs", &["rPLL", "PLLVR"]),
            ("io_pins", "I/O pins", &["IOB"]),
        ],
        Toolchain::Openxc7 => &[
            ("luts", "LUTs", &["SLICE_LUTX"]),
            ("flip_flops", "flip-flops", &["SLICE_FFX"]),
            // 36 Kbit blocks: an 18 Kbit RAM or FIFO is half of one (the
            // same sites, so their availability isn't added; see
            // xilinx_ram_blocks).
            (
                "ram_blocks",
                "RAM blocks",
                &["RAMB36E1", "RAMBFIFO36E1", "RAMB18E1", "FIFO18E1"],
            ),
            ("multipliers", "multipliers", &["DSP48E1"]),
            ("plls", "PLLs", &["PLLE2_ADV", "MMCME2_ADV"]),
            ("io_pins", "I/O pins", &["PAD"]),
        ],
    }
}

/// Xilinx RAM blocks in 36 Kbit blocks: 36 Kbit RAMs and FIFOs count one,
/// two 18 Kbit ones (rounded up) count one, and the 36 Kbit sites are what
/// the FPGA has (its 18 Kbit sites are halves of the same blocks). None
/// when a count is invalid.
fn xilinx_ram_blocks(usage: &BTreeMap<String, ResourceUsage>) -> Option<(u64, u64, bool)> {
    let get = |n: &str| usage.get(n);
    let r36 = get("RAMB36E1")?;
    let valid = ["RAMB36E1", "RAMBFIFO36E1", "RAMB18E1", "FIFO18E1"]
        .iter()
        .filter_map(|n| get(n))
        .all(|u| u.used <= u.available);
    let used = |n: &str| get(n).map_or(0, |u| u.used);
    let halves = used("RAMB18E1") + used("FIFO18E1");
    Some((
        r36.used + used("RAMBFIFO36E1") + halves.div_ceil(2),
        r36.available,
        valid,
    ))
}

/// Gowin multipliers in 18x18 ones: every size takes its share of the same
/// DSP blocks, whose availability nextpnr gives per size (40 of 9x9, 20 of
/// 18x18 or 5 of 36x36 on a GW1NR-9), so a 9x9 counts half (rounded up in
/// all), a 36x36 four, and one with an ALU two. None when the FPGA's 18x18
/// ones aren't listed; not valid when a count is, or they don't fit together.
fn gowin_multipliers(usage: &BTreeMap<String, ResourceUsage>) -> Option<(u64, u64, bool)> {
    let available = usage.get("MULT18X18")?.available;
    let mut halves = 0;
    let mut valid = true;
    for (name, size) in [
        ("MULT9X9", 1),
        ("MULT18X18", 2),
        ("MULTALU18X18", 4),
        ("MULTALU36X18", 4),
        ("MULTADDALU18X18", 4),
        ("MULT36X36", 8),
    ] {
        if let Some(u) = usage.get(name) {
            halves += u.used * size;
            valid &= u.used <= u.available;
        }
    }
    let used = halves.div_ceil(2);
    Some((used, available, valid && used <= available))
}

/// The summary of a build's resource use: the family's main capacity
/// measure first, then the other kinds, each when the FPGA has any. Kinds
/// whose resources the report doesn't list are left out. A kind's share is
/// None when any of its counts is invalid (more used than available).
pub fn summarize(arch: Toolchain, usage: &BTreeMap<String, ResourceUsage>) -> Vec<ResourceSummary> {
    let mut out = Vec::new();
    for (i, (kind, label, names)) in kinds(arch).iter().enumerate() {
        let (used, available, valid) = if arch == Toolchain::Openxc7 && *kind == "ram_blocks" {
            match xilinx_ram_blocks(usage) {
                Some(t) => t,
                None => continue,
            }
        } else if arch == Toolchain::Gowin && *kind == "multipliers" {
            match gowin_multipliers(usage) {
                Some(t) => t,
                None => continue,
            }
        } else {
            let found: Vec<&ResourceUsage> = names.iter().filter_map(|n| usage.get(*n)).collect();
            if found.is_empty() {
                continue;
            }
            (
                found.iter().map(|u| u.used).sum(),
                found.iter().map(|u| u.available).sum(),
                found.iter().all(|u| u.used <= u.available),
            )
        };
        // The main measure always; others only when the FPGA has them.
        if i == 0 || available > 0 {
            out.push(ResourceSummary {
                kind: kind.to_string(),
                label: label.to_string(),
                used,
                available,
                percent: share(used, available).filter(|_| valid).map(round1),
                display_percent: display_percent(used, available).filter(|_| valid),
            });
        }
    }
    out
}

/// A share for people, in whole percent: "0%" when none is used, otherwise
/// rounded up, so something used is never "0%", and "100%" only when all
/// are used (at most "99%" before that). None when it isn't valid.
fn display_percent(used: u64, available: u64) -> Option<String> {
    share(used, available)?;
    let up = (100 * used).div_ceil(available);
    let p = if used < available { up.min(99) } else { 100 };
    Some(format!("{p}%"))
}

/// The build's report for people, a line each: the main resource always,
/// the others when used, then each clock, such as "The design uses 27 of
/// 7680 logic cells (1%)." and "Clock sys_clk: max 194.4 MHz." With the
/// clock check on, each clock's line also gives its target and its result.
/// A share that isn't valid is left out.
pub fn report(
    summary: &[ResourceSummary],
    clocks: &[ClockSummary],
    check: ClockCheck,
    unused: &[String],
) -> String {
    let mut lines = resource_lines(summary);
    lines.extend(clocks.iter().map(clock_line));
    if check == ClockCheck::Failed {
        let names: Vec<&str> = clocks.iter().map(|c| c.name.as_str()).collect();
        lines.extend(unused.iter().map(|n| unused_line(n, &names)));
    }
    lines.join("\n")
}

/// One line of the build's report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportLine {
    /// The line, such as "Clock clk: max 44.9 MHz."
    pub text: String,
    /// info; error for a clock that failed the clock check; warning for one
    /// too slow for its target when the clocks aren't checked.
    pub level: Severity,
    /// The clock the line is about, by its name. Omitted for the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<String>,
}

/// The report's lines, each with its level. The same text as `report`'s,
/// but with the clocks not checked, a clock too slow for its target also
/// says the target: a warning without a reason would puzzle people.
pub fn report_lines(
    summary: &[ResourceSummary],
    clocks: &[ClockSummary],
    check: ClockCheck,
    unused: &[String],
) -> Vec<ReportLine> {
    let mut lines = plain_lines(&resource_lines(summary).join("\n"));
    lines.extend(clocks.iter().map(|c| {
        let slow = c.required_mhz.is_some_and(|r| c.max_mhz < r);
        let (text, level) = match c.result {
            Some(ClockResult::Ok) => (clock_line(c), Severity::Info),
            Some(_) => (clock_line(c), Severity::Error),
            None if slow && check == ClockCheck::Off => (
                format!("{}{}.", max_text(c), target_text(c)),
                Severity::Warning,
            ),
            None => (clock_line(c), Severity::Info),
        };
        ReportLine {
            text,
            level,
            clock: Some(c.name.clone()),
        }
    }));
    if check == ClockCheck::Failed {
        let names: Vec<&str> = clocks.iter().map(|c| c.name.as_str()).collect();
        lines.extend(unused.iter().map(|n| ReportLine {
            text: unused_line(n, &names),
            level: Severity::Error,
            clock: Some(n.clone()),
        }));
    }
    lines
}

/// A text's lines, all plain.
pub fn plain_lines(text: &str) -> Vec<ReportLine> {
    text.lines()
        .map(|l| ReportLine {
            text: l.to_string(),
            level: Severity::Info,
            clock: None,
        })
        .collect()
}

/// The report's lines about the FPGA's resources.
fn resource_lines(summary: &[ResourceSummary]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for (i, s) in summary.iter().enumerate() {
        if i > 0 && s.used == 0 {
            continue;
        }
        let pct = s
            .display_percent
            .as_ref()
            .map(|p| format!(" ({p})"))
            .unwrap_or_default();
        lines.push(format!(
            "The design uses {} of {} {}{pct}.",
            s.used, s.available, s.label
        ));
    }
    lines
}

/// A frequency for people: at most two decimals, such as 12, 57.6 or 33.33.
pub fn mhz_text(mhz: f64) -> String {
    let t = format!("{mhz:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A clock's line in the report, such as "Clock clk: max 44.9 MHz." or,
/// checked, "Clock pix_clk: max 50.2 MHz, target 48 MHz + 20% = 57.6 MHz.
/// Too slow."
pub fn clock_line(c: &ClockSummary) -> String {
    let max = max_text(c);
    let Some(result) = c.result else {
        return format!("{max}.");
    };
    let result = match result {
        ClockResult::Ok => "OK.",
        ClockResult::TooSlow => "Too slow.",
        ClockResult::SpeedRequired => "Speed required.",
    };
    format!("{max}{}. {result}", target_text(c))
}

/// "Clock clk: max 44.9 MHz", a clock line's start.
fn max_text(c: &ClockSummary) -> String {
    format!("Clock {}: max {:.1} MHz", c.name, c.max_mhz)
}

/// ", target 48 MHz + 20% = 57.6 MHz", a clock line's target; empty
/// without one.
fn target_text(c: &ClockSummary) -> String {
    match (c.target_mhz, c.required_mhz) {
        (Some(t), Some(r)) if c.margin_percent != 0.0 => format!(
            ", target {} MHz + {}% = {} MHz",
            mhz_text(t),
            mhz_text(c.margin_percent),
            mhz_text(r)
        ),
        (Some(t), _) => format!(", target {} MHz", mhz_text(t)),
        _ => String::new(),
    }
}

/// The line of a target whose clock the design doesn't have, with the
/// clocks it has, since the clock may have a new name.
pub fn unused_line(name: &str, clocks: &[&str]) -> String {
    match clocks {
        [] => format!("Clock {name}: not in the design, which has no clocks."),
        [one] => format!("Clock {name}: not in the design, whose clock is {one}."),
        many => format!(
            "Clock {name}: not in the design, whose clocks are {}.",
            many.join(", ")
        ),
    }
}

/// The build's report in one line, for a status bar: the main resource's
/// share, such as "Uses 1% of logic cells." Empty when there's nothing to
/// report.
pub fn report_summary(summary: &[ResourceSummary]) -> String {
    match summary.first() {
        Some(main) => match &main.display_percent {
            Some(p) => format!("Uses {p} of {}.", main.label),
            None => format!("Uses {} {}.", main.used, main.label),
        },
        None => String::new(),
    }
}

/// The clock check's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClockCheck {
    /// The request didn't ask for it.
    Off,
    /// Every clock has a target speed and reaches it with its margin, and
    /// every target's clock is in the design.
    Passed,
    /// Something of that isn't so: the build fails.
    Failed,
    /// A debug build, which is never checked: the debugger's own logic can
    /// slow the design's clocks down.
    Skipped,
}

/// One clock of the design, with a plain name and its maximum frequency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClockSummary {
    /// The clock's name for showing to people, usually the design's clock
    /// signal, such as "CLK".
    pub name: String,
    /// The clock net name nextpnr reports, the key in timing.
    pub net: String,
    /// The maximum frequency the clock can run at, in MHz.
    pub max_mhz: f64,
    /// The speed the engine knows the clock has, in MHz: a board clock's
    /// (from the board's data and the constraint file), what the FPGA's
    /// PLLs and dividers make of one, or the fastest an oscillator in the
    /// FPGA may run at, its frequency being approximate. Omitted when it
    /// can't tell, such as for a clock made by a counter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_mhz: Option<f64>,
    /// Where known_mhz comes from: board, pll or oscillator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_from: Option<ClockSource>,
    /// The target speed in MHz: the request's, else known_mhz. Omitted when
    /// there's neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_mhz: Option<f64>,
    /// The safety margin in percent: the request's, else 20.
    #[serde(default)]
    pub margin_percent: f64,
    /// The target speed with the margin, in MHz, rounded to 0.01: what
    /// max_mhz is compared with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_mhz: Option<f64>,
    /// How the clock did in the clock check: ok, too_slow or
    /// speed_required (its speed isn't known and the request gives no
    /// target). Omitted when the clocks aren't checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ClockResult>,
}

/// A plain name for a clock net, per family, as the toolchains name the
/// net after the signal (the same rules as Apio's build report):
///
/// - iCE40: the part before the first `$`, without trailing `_`
///   (`CLK$SB_IO_IN_$glb_clk` is CLK).
/// - ECP5: the third `$`-separated part (`$glbnet$CLK$TRELLIS_IO_IN` is CLK).
/// - Gowin: the part before the first `$`, without `_IBUF_I_O`
///   (`CLK_IBUF_I_O` is CLK).
/// - Xilinx: the last non-empty part. nextpnr-xilinx from openXC7
///   2026-11-09 names the net after the signal (`CLK`); older ones reported
///   a name synthesis made up (`$abc$21083$aiger$o100`, kept as o100).
///
/// A net that doesn't follow the pattern keeps its full name.
pub fn clock_name(arch: Toolchain, net: &str) -> String {
    let parts: Vec<&str> = net.split('$').collect();
    let name = match arch {
        Toolchain::Ice40 => parts[0].trim_end_matches('_'),
        Toolchain::Ecp5 => parts.get(2).copied().unwrap_or(""),
        Toolchain::Gowin => parts[0].trim_end_matches("_IBUF_I_O"),
        Toolchain::Openxc7 => parts
            .iter()
            .rev()
            .find(|p| !p.is_empty())
            .copied()
            .unwrap_or(""),
    };
    if name.is_empty() { net } else { name }.to_string()
}

/// The design's clocks with their targets, and the names of the targets
/// whose clocks the design doesn't have. `port_mhz` gives the speed of the
/// board clock on a top-level input's pin; `check` gives each its result.
pub fn summarize_clocks(
    clocks: &DesignClocks,
    targets: &BTreeMap<String, ClockTarget>,
    port_mhz: &dyn Fn(&str) -> Option<f64>,
    check: bool,
) -> (Vec<ClockSummary>, Vec<String>) {
    // An input that isn't on a board clock's pin runs at its target speed,
    // which gives the speeds of the PLLs it feeds.
    let port = |p: &str| port_mhz(p).or_else(|| targets.get(p).and_then(|t| t.mhz));
    let list = clocks
        .reported
        .iter()
        .map(|c| {
            let board = |p: &str| if p == c.name { port_mhz(p) } else { port(p) };
            let known = c.origin.as_ref().and_then(|o| known_speed(o, &board));
            let target = targets.get(&c.name);
            let target_mhz = target.and_then(|t| t.mhz).or(known.map(|k| k.0));
            let margin = target
                .and_then(|t| t.margin_percent)
                .unwrap_or(DEFAULT_MARGIN);
            let required = target_mhz.map(|t| (t * (100.0 + margin)).round() / 100.0);
            ClockSummary {
                name: c.name.clone(),
                net: c.net.clone(),
                max_mhz: c.max_mhz,
                known_mhz: known.map(|k| k.0),
                known_from: known.map(|k| k.1),
                target_mhz,
                margin_percent: margin,
                required_mhz: required,
                result: check.then_some(match required {
                    None => ClockResult::SpeedRequired,
                    Some(r) if c.max_mhz < r => ClockResult::TooSlow,
                    Some(_) => ClockResult::Ok,
                }),
            }
        })
        .collect();
    let unused = targets
        .keys()
        .filter(|n| !clocks.reported.iter().any(|c| c.name == **n) && !clocks.others.contains(n))
        .cloned()
        .collect();
    (list, unused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::clocks::ClockInfo;

    #[test]
    fn names_clocks_as_the_design_does() {
        use Toolchain::*;
        assert_eq!(clock_name(Ice40, "CLK$SB_IO_IN_$glb_clk"), "CLK");
        assert_eq!(clock_name(Ice40, "sys_clk$SB_IO_IN"), "sys_clk");
        assert_eq!(clock_name(Ecp5, "$glbnet$CLK$TRELLIS_IO_IN"), "CLK");
        assert_eq!(clock_name(Gowin, "sys_clk_IBUF_I_O"), "sys_clk");
        assert_eq!(clock_name(Openxc7, "$abc$21083$aiger$o100"), "o100");
        assert_eq!(
            clock_name(Openxc7, "sys_clk_IBUF_BUFG"),
            "sys_clk_IBUF_BUFG"
        );
        // Nets that don't follow the pattern keep their name.
        assert_eq!(clock_name(Ecp5, "clk"), "clk");
        assert_eq!(clock_name(Ice40, "$glb$x"), "$glb$x");
    }

    fn clock(name: &str, max_mhz: f64) -> ClockInfo {
        ClockInfo {
            name: name.into(),
            net: format!("{name}$net"),
            max_mhz,
            origin: None,
        }
    }

    #[test]
    fn clocks_are_checked_against_their_targets() {
        use crate::build::clocks::{Origin, Start};
        let from_clk = |factor: f64| {
            Some(Origin {
                start: Start::Port("clk".into()),
                factor,
                pll: factor != 1.0,
            })
        };
        let design = DesignClocks {
            reported: vec![
                ClockInfo {
                    origin: from_clk(1.0),
                    ..clock("clk", 14.0)
                },
                ClockInfo {
                    origin: from_clk(4.0),
                    ..clock("pix_clk", 57.59)
                },
                clock("spi_clk", 88.0),
                clock("tick", 10.0),
            ],
            others: vec!["quiet".into()],
        };
        let target = |mhz, margin_percent| ClockTarget {
            mhz,
            margin_percent,
        };
        let targets = BTreeMap::from([
            ("clk".to_string(), target(None, Some(10.0))),
            ("tick".to_string(), target(Some(10.0), Some(0.0))),
            ("quiet".to_string(), target(Some(1.0), None)),
            ("old".to_string(), target(Some(1.0), None)),
        ]);
        let board = |p: &str| (p == "clk").then_some(12.0);
        let (clocks, unused) = summarize_clocks(&design, &targets, &board, true);
        // A clock nextpnr gives no speed for is still in the design.
        assert_eq!(unused, ["old"]);
        // The same text line by line, with what failed marked.
        let marked = report_lines(&[], &clocks, ClockCheck::Failed, &unused);
        let texts: Vec<&str> = marked.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts.join("\n"),
            report(&[], &clocks, ClockCheck::Failed, &unused)
        );
        for l in &marked {
            assert_eq!(l.level == Severity::Info, l.text.ends_with(" OK."), "{l:?}");
        }
        let lines: Vec<String> = report(&[], &clocks, ClockCheck::Failed, &unused)
            .lines()
            .map(String::from)
            .collect();
        assert_eq!(
            lines,
            [
                "Clock clk: max 14.0 MHz, target 12 MHz + 10% = 13.2 MHz. OK.",
                "Clock pix_clk: max 57.6 MHz, target 48 MHz + 20% = 57.6 MHz. Too slow.",
                "Clock spi_clk: max 88.0 MHz. Speed required.",
                "Clock tick: max 10.0 MHz, target 10 MHz. OK.",
                "Clock old: not in the design, whose clocks are clk, pix_clk, spi_clk, tick.",
            ]
        );
        assert_eq!(clocks[1].known_from, Some(ClockSource::Pll));

        // Without the check: the same targets, no results, no complaints.
        let (clocks, unused) = summarize_clocks(&design, &targets, &board, false);
        assert_eq!(clocks[1].required_mhz, Some(57.6));
        assert!(clocks.iter().all(|c| c.result.is_none()));
        let text = report(&[], &clocks, ClockCheck::Off, &unused);
        // Line by line, a clock too slow for its target is marked, and says
        // the target.
        let lines = report_lines(&[], &clocks, ClockCheck::Off, &unused);
        assert_eq!(lines.len(), clocks.len());
        for (l, c) in lines.iter().zip(&clocks) {
            let slow = c.required_mhz.is_some_and(|r| c.max_mhz < r);
            assert_eq!(l.clock.as_ref(), Some(&c.name));
            assert_eq!(l.level == Severity::Warning, slow, "{l:?}");
            assert_eq!(l.text.contains(", target "), slow, "{l:?}");
        }
        assert!(lines.iter().any(|l| l.level == Severity::Warning));
        assert_eq!(text.lines().count(), 4);
        assert_eq!(text.lines().next(), Some("Clock clk: max 14.0 MHz."));

        // An input on another pin runs at its target, and so do the PLLs
        // it feeds; its own speed stays unknown.
        let targets = BTreeMap::from([("clk".to_string(), target(Some(25.0), None))]);
        let (clocks, _) = summarize_clocks(&design, &targets, &|_| None, true);
        assert_eq!(
            (clocks[0].known_mhz, clocks[0].target_mhz),
            (None, Some(25.0))
        );
        assert_eq!(clocks[1].known_mhz, Some(100.0));
    }

    fn usage(pairs: &[(&str, u64, u64)]) -> BTreeMap<String, ResourceUsage> {
        pairs
            .iter()
            .map(|(n, used, available)| {
                (
                    n.to_string(),
                    ResourceUsage {
                        used: *used,
                        available: *available,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn names_resources_in_plain_words_main_first() {
        let ice40 = usage(&[
            ("ICESTORM_LC", 27, 7680),
            ("ICESTORM_RAM", 0, 32),
            ("SB_IO", 2, 107),
            ("SB_GB", 1, 8),
        ]);
        let s = summarize(Toolchain::Ice40, &ice40);
        let kinds: Vec<_> = s
            .iter()
            .map(|r| (r.kind.as_str(), r.used, r.available))
            .collect();
        assert_eq!(
            kinds,
            [
                ("logic_cells", 27, 7680),
                ("ram_blocks", 0, 32),
                ("io_pins", 2, 107)
            ]
        );
        assert_eq!(s[0].label, "logic cells");

        // The UltraPlus's single-port RAMs, after the RAM blocks; an FPGA
        // without them has no such kind.
        let with_spram = |available| {
            let u = usage(&[
                ("ICESTORM_LC", 27, 5280),
                ("ICESTORM_RAM", 0, 30),
                ("ICESTORM_SPRAM", available, available),
            ]);
            let s = summarize(Toolchain::Ice40, &u);
            s.iter().map(|r| r.kind.clone()).collect::<Vec<_>>()
        };
        assert_eq!(with_spram(4), ["logic_cells", "ram_blocks", "spram_blocks"]);
        assert_eq!(with_spram(0), ["logic_cells", "ram_blocks"]);

        // Xilinx RAM blocks count 36 Kbit blocks (two 18 Kbit ones are one);
        // a kind the FPGA lacks (available 0) is left out.
        let xilinx = usage(&[
            ("SLICE_LUTX", 56, 20800),
            ("RAMB36E1", 1, 50),
            ("RAMB18E1", 2, 100),
            ("DSP48E1", 0, 0),
        ]);
        let s = summarize(Toolchain::Openxc7, &xilinx);
        let kinds: Vec<_> = s
            .iter()
            .map(|r| (r.kind.as_str(), r.used, r.available))
            .collect();
        assert_eq!(kinds, [("luts", 56, 20800), ("ram_blocks", 2, 50)]);
        // Two toolchain names for one kind are added up.
        let gowin = usage(&[("LUT4", 9, 8640), ("rPLL", 1, 2), ("PLLVR", 0, 0)]);
        let s = summarize(Toolchain::Gowin, &gowin);
        assert_eq!(
            (s[1].kind.as_str(), s[1].used, s[1].available),
            ("plls", 1, 2)
        );
    }

    #[test]
    fn gowin_multipliers_count_18x18_ones() {
        let count = |m9, m18, m36, alu| {
            let u = usage(&[
                ("LUT4", 9, 8640),
                ("MULT9X9", m9, 40),
                ("MULT18X18", m18, 20),
                ("MULT36X36", m36, 5),
                ("MULTADDALU18X18", alu, 10),
            ]);
            let s = summarize(Toolchain::Gowin, &u);
            assert_eq!(s[1].kind, "multipliers");
            (s[1].used, s[1].available, s[1].percent)
        };
        assert_eq!(count(0, 0, 0, 0), (0, 20, Some(0.0)));
        // Two 9x9 are one 18x18, and one alone is rounded up.
        assert_eq!(count(1, 0, 0, 0), (1, 20, Some(5.0)));
        assert_eq!(count(2, 1, 0, 0), (2, 20, Some(10.0)));
        assert_eq!(count(0, 0, 1, 1), (6, 20, Some(30.0)));
        // Each size alone can fill the FPGA.
        assert_eq!(count(40, 0, 0, 0), (20, 20, Some(100.0)));
        assert_eq!(count(0, 0, 5, 0), (20, 20, Some(100.0)));
        // More than it has: no share.
        assert_eq!(count(0, 20, 1, 0), (24, 20, None));
    }

    #[test]
    fn shares_are_checked_like_apios() {
        let r = resources(
            Toolchain::Ice40,
            &usage(&[
                ("SB_IO", 3, 39),
                ("ICESTORM_LC", 27, 5280),
                ("odd", 5, 0),
                ("over", 9, 4),
                ("ICESTORM_PLL", 0, 1),
            ]),
        );
        let rows: Vec<_> = r.iter().map(|x| (x.name.as_str(), x.percent)).collect();
        // By name, ignoring case; no share when nothing is available or
        // more is used than available.
        assert_eq!(
            rows,
            [
                ("ICESTORM_LC", Some(0.5)),
                ("ICESTORM_PLL", Some(0.0)),
                ("odd", None),
                ("over", None),
                ("SB_IO", Some(7.7))
            ]
        );
        assert_eq!(
            r[0].description.as_deref(),
            Some("Logic cell: a 4-input LUT, a flip-flop and carry logic")
        );
        assert_eq!(r[2].description, None);
        // A kind with an invalid count has no share.
        let s = summarize(Toolchain::Ice40, &usage(&[("ICESTORM_LC", 9000, 7680)]));
        assert_eq!((s[0].used, s[0].percent), (9000, None));
    }

    #[test]
    fn the_report_for_people() {
        let summary = summarize(
            Toolchain::Ice40,
            &usage(&[
                ("ICESTORM_LC", 27, 7680),
                ("ICESTORM_RAM", 0, 32),
                ("SB_IO", 2, 107),
            ]),
        );
        let design = DesignClocks {
            reported: vec![clock("sys_clk", 194.36), clock("fast", 88.0)],
            others: Vec::new(),
        };
        let (clocks, _) = summarize_clocks(&design, &BTreeMap::new(), &|_| None, false);
        assert_eq!(
            report(&summary, &clocks, ClockCheck::Off, &[]),
            "The design uses 27 of 7680 logic cells (1%).\n\
             The design uses 2 of 107 I/O pins (2%).\n\
             Clock sys_clk: max 194.4 MHz.\n\
             Clock fast: max 88.0 MHz."
        );
        assert_eq!(report_summary(&summary), "Uses 1% of logic cells.");
        // Invalid numbers: no share; nothing at all: empty.
        let bad = summarize(Toolchain::Ice40, &usage(&[("ICESTORM_LC", 9000, 7680)]));
        assert_eq!(
            report(&bad, &[], ClockCheck::Off, &[]),
            "The design uses 9000 of 7680 logic cells."
        );
        assert_eq!(report_summary(&bad), "Uses 9000 logic cells.");
        assert_eq!(report_summary(&[]), "");
        // Whole percent, rounded up: something used is never "0%", and
        // "100%" only when all are used.
        let d = |u, a| display_percent(u, a);
        assert_eq!(d(0, 65200).as_deref(), Some("0%"));
        assert_eq!(d(1, 65200).as_deref(), Some("1%"));
        assert_eq!(d(100, 1000).as_deref(), Some("10%"));
        assert_eq!(d(101, 1000).as_deref(), Some("11%"));
        assert_eq!(d(999, 1000).as_deref(), Some("99%"));
        assert_eq!(d(1000, 1000).as_deref(), Some("100%"));
        assert_eq!(d(5, 0), None);
        assert_eq!(d(9, 8), None);
    }
}
