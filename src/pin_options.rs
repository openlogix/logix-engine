//! The settings of a pin file that need nothing of their own from a host:
//! each has a name, a few values to choose from and a default. One table
//! per format, so a setting is added here only; hosts show what the tables
//! give (`get_board_pins`' `settings.options` and `file_options`).
//!
//! Only settings that change the bitstream are here (checked with a build
//! of each value, 2026-12-26). nextpnr also takes some that do nothing, such
//! as ECP5's DIFFDRIVE and DONE_PULL or Gowin's SINGLERESISTOR and VREF:
//! those stay in the text, listed as unread.

use crate::board_pins::is_plain;
use crate::catalog::{Family, Toolchain};
use crate::pin_file::Setting;

/// Which ports have a use for a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Inputs,
    Outputs,
    All,
}

/// A setting and its values.
#[derive(Debug)]
pub struct PinOption {
    pub setting: Setting,
    /// Its name in the API, the setting's own.
    pub name: &'static str,
    /// For people.
    pub text: &'static str,
    /// What it does, for people, in a sentence.
    pub about: &'static str,
    /// Its names in the pin file, the one to write first.
    pub keys: &'static [&'static str],
    /// The values: in the API, in the pin file, for people.
    pub values: &'static [(&'static str, &'static str, &'static str)],
    /// The value it has when the file doesn't set it, when known.
    pub default: Option<&'static str>,
    pub used_by: Use,
}

const OFF_ON: &[(&str, &str, &str)] = &[("off", "OFF", "Off"), ("on", "ON", "On")];
const PORT: &[(&str, &str, &str)] = &[("off", "DISABLE", "Off"), ("on", "ENABLE", "On")];
const SLEW: &[(&str, &str, &str)] = &[("slow", "SLOW", "Slow"), ("fast", "FAST", "Fast")];

const SLEW_RATE: PinOption = PinOption {
    setting: Setting::SlewRate,
    name: "slew_rate",
    text: "Slew rate",
    about: "How fast the output changes. Slow makes less noise, fast is for fast signals.",
    keys: &["SLEWRATE"],
    values: SLEW,
    default: Some("slow"),
    used_by: Use::Outputs,
};

const OPEN_DRAIN: PinOption = PinOption {
    setting: Setting::OpenDrain,
    name: "open_drain",
    text: "Open drain",
    about: "The output only pulls low, for lines several chips share, such as I2C's.",
    keys: &["OPENDRAIN"],
    values: OFF_ON,
    default: Some("off"),
    used_by: Use::Outputs,
};

const HYSTERESIS: PinOption = PinOption {
    setting: Setting::Hysteresis,
    name: "hysteresis",
    text: "Hysteresis",
    about: "Keeps a slow or noisy input from switching back and forth.",
    keys: &["HYSTERESIS"],
    values: OFF_ON,
    default: Some("on"),
    used_by: Use::Inputs,
};

const CLAMP: PinOption = PinOption {
    setting: Setting::Clamp,
    name: "clamp",
    text: "Clamp",
    about: "Limits the pin's voltage to the supply of its group.",
    keys: &["CLAMP"],
    values: OFF_ON,
    default: Some("on"),
    used_by: Use::All,
};

static ECP5: &[PinOption] = &[
    SLEW_RATE,
    OPEN_DRAIN,
    HYSTERESIS,
    CLAMP,
    PinOption {
        setting: Setting::Termination,
        name: "termination",
        text: "Termination",
        about: "A resistor in the FPGA that ends a fast signal's wire.",
        keys: &["TERMINATION"],
        values: &[
            ("off", "OFF", "Off"),
            ("50", "50", "50 Ω"),
            ("75", "75", "75 Ω"),
            ("150", "150", "150 Ω"),
        ],
        default: Some("off"),
        used_by: Use::Inputs,
    },
    PinOption {
        setting: Setting::DiffResistor,
        name: "diff_resistor",
        text: "Resistor of the pair",
        about: "A resistor in the FPGA between the two pins of a differential input.",
        keys: &["DIFFRESISTOR"],
        values: &[("off", "OFF", "Off"), ("100", "100", "100 Ω")],
        default: Some("off"),
        used_by: Use::Inputs,
    },
];

static GOWIN: &[PinOption] = &[
    PinOption {
        keys: &["SLEW_RATE", "SLEWRATE"],
        default: Some("fast"),
        ..SLEW_RATE
    },
    PinOption {
        keys: &["OPEN_DRAIN", "OPENDRAIN"],
        ..OPEN_DRAIN
    },
    PinOption {
        values: &[
            ("off", "NONE", "Off"),
            ("h2l", "H2L", "When falling"),
            ("l2h", "L2H", "When rising"),
            ("high", "HIGH", "Both"),
        ],
        default: Some("off"),
        ..HYSTERESIS
    },
    PinOption {
        keys: &["PCI_CLAMP", "CLAMP"],
        // Its outputs always have the same one.
        used_by: Use::Inputs,
        ..CLAMP
    },
    PinOption {
        setting: Setting::PullStrength,
        name: "pull_strength",
        text: "Pull strength",
        about: "How strong the pull resistors of the pin's whole group are.",
        keys: &["PULL_STRENGTH"],
        values: &[
            ("weak", "WEAK", "Weak"),
            ("medium", "MEDIUM", "Medium"),
            ("strong", "STRONG", "Strong"),
        ],
        default: Some("medium"),
        used_by: Use::Inputs,
    },
    PinOption {
        setting: Setting::DiffResistor,
        name: "diff_resistor",
        text: "Resistor of the pair",
        about: "A resistor in the FPGA between the two pins of a differential input.",
        // The build ignores DIFF_RESISTOR and values in ohms.
        keys: &["DIFFRESISTOR"],
        values: OFF_ON,
        default: Some("off"),
        used_by: Use::Inputs,
    },
];

static XILINX: &[PinOption] = &[
    PinOption {
        keys: &["SLEW"],
        ..SLEW_RATE
    },
    PinOption {
        setting: Setting::Termination,
        name: "termination",
        text: "Termination",
        about: "A resistor in the FPGA that ends a fast signal's wire.",
        keys: &["IN_TERM"],
        values: &[
            ("off", "NONE", "Off"),
            ("40", "UNTUNED_SPLIT_40", "40 Ω"),
            ("50", "UNTUNED_SPLIT_50", "50 Ω"),
            ("60", "UNTUNED_SPLIT_60", "60 Ω"),
        ],
        default: Some("off"),
        used_by: Use::Inputs,
    },
];

/// The settings of a port in a toolchain's pin files.
pub fn port_options(toolchain: Toolchain) -> &'static [PinOption] {
    match toolchain {
        Toolchain::Ice40 => &[],
        Toolchain::Ecp5 => ECP5,
        Toolchain::Gowin => GOWIN,
        Toolchain::Openxc7 => XILINX,
    }
}

const fn sysconfig(
    setting: Setting,
    name: &'static str,
    text: &'static str,
    about: &'static str,
    keys: &'static [&'static str],
    values: &'static [(&'static str, &'static str, &'static str)],
    default: Option<&'static str>,
) -> PinOption {
    PinOption {
        setting,
        name,
        text,
        about,
        keys,
        values,
        default,
        used_by: Use::Inputs,
    }
}

/// ECP5's SYSCONFIG settings.
static ECP5_FILE: &[PinOption] = &[
    sysconfig(
        Setting::ConfigClockMhz,
        "config_clock_mhz",
        "Loading speed",
        "How fast the FPGA reads the design from the board's flash when it starts.",
        &["MCCLK_FREQ"],
        &[
            ("2.4", "2.4", "2.4 MHz"),
            ("4.8", "4.8", "4.8 MHz"),
            ("9.7", "9.7", "9.7 MHz"),
            ("19.4", "19.4", "19.4 MHz"),
            ("38.8", "38.8", "38.8 MHz"),
            ("62", "62", "62 MHz"),
        ],
        Some("2.4"),
    ),
    sysconfig(
        Setting::ConfigVoltage,
        "config_voltage",
        "Loading pins' voltage",
        "The supply of the pins the FPGA loads its design through (bank 8).",
        &["CONFIG_IOVOLTAGE"],
        &[
            ("3.3", "3.3", "3.3 V"),
            ("2.5", "2.5", "2.5 V"),
            ("1.8", "1.8", "1.8 V"),
            ("1.5", "1.5", "1.5 V"),
        ],
        None,
    ),
    sysconfig(
        Setting::MasterSpiPort,
        "master_spi_port",
        "Keep the flash's pins",
        "The pins to the board's flash stay the FPGA's own after it starts, not the design's.",
        &["MASTER_SPI_PORT"],
        PORT,
        Some("off"),
    ),
    sysconfig(
        Setting::SlaveSpiPort,
        "slave_spi_port",
        "Keep the SPI programming pins",
        "Another chip can still program the FPGA over SPI while the design runs.",
        &["SLAVE_SPI_PORT"],
        PORT,
        Some("off"),
    ),
    sysconfig(
        Setting::SlaveParallelPort,
        "slave_parallel_port",
        "Keep the parallel programming pins",
        "Another chip can still program the FPGA over its parallel port while the design runs.",
        &["SLAVE_PARALLEL_PORT"],
        PORT,
        Some("off"),
    ),
    sysconfig(
        Setting::BackgroundReconfig,
        "background_reconfig",
        "Background programming",
        "The FPGA's configuration can be read and written while the design runs.",
        &["BACKGROUND_RECONFIG"],
        OFF_ON,
        Some("off"),
    ),
    sysconfig(
        Setting::Transfr,
        "transfr",
        "Hold the pins while reloading",
        "The outputs keep their values while the FPGA loads another design (TransFR).",
        &["TRANSFR"],
        OFF_ON,
        Some("off"),
    ),
    sysconfig(
        Setting::DoneEx,
        "done_ex",
        "Wait for the DONE pin",
        "The design starts only once the DONE pin is high, so other chips can hold it back.",
        &["DONE_EX"],
        OFF_ON,
        Some("off"),
    ),
];

/// The settings of the whole design in a toolchain's pin files.
pub fn file_options(toolchain: Toolchain) -> &'static [PinOption] {
    match toolchain {
        Toolchain::Ecp5 => ECP5_FILE,
        _ => &[],
    }
}

/// A setting's row of the tables.
pub fn option_of(toolchain: Toolchain, setting: Setting) -> Option<&'static PinOption> {
    port_options(toolchain)
        .iter()
        .chain(file_options(toolchain))
        .find(|o| o.setting == setting)
}

impl PinOption {
    /// Whether a family has it, of those with the same pin files.
    pub fn in_family(&self, family: Family) -> bool {
        match self.setting {
            Setting::PullStrength => family == Family::Gw5a,
            // Setting them on a GW5A changes nothing in the bitstream.
            Setting::Hysteresis | Setting::Clamp => family != Family::Gw5a,
            _ => true,
        }
    }

    /// The API's value for one in the pin file.
    pub fn read(&self, written: &str) -> Option<&'static str> {
        // 62.0 is 62.
        let plain = written.strip_suffix(".0").unwrap_or(written);
        self.values
            .iter()
            .find(|v| v.1 == written || v.1 == plain)
            .map(|v| v.0)
    }

    /// The pin file's value for one of the API's.
    pub fn write(&self, value: &str) -> Option<&'static str> {
        self.values.iter().find(|v| v.0 == value).map(|v| v.1)
    }

    /// A value's text for people.
    pub fn value_text(&self, value: &str) -> Option<&'static str> {
        self.values.iter().find(|v| v.0 == value).map(|v| v.2)
    }

    /// Why a port can't have the setting: its pin or its I/O standard
    /// doesn't have it, and the build ignores it or fails.
    pub fn refused(
        &self,
        toolchain: Toolchain,
        bank: Option<&str>,
        standard: Option<&str>,
    ) -> Option<&'static str> {
        // An ECP5's banks: 0 and 1 at its top, 4 and 8 at its bottom.
        let edge = bank.map(|b| matches!(b, "0" | "1" | "4" | "8"));
        let standard = standard.unwrap_or("LVCMOS33");
        let plain = is_plain(standard);
        match (toolchain, self.setting) {
            (Toolchain::Ecp5, Setting::Clamp) if edge == Some(false) => {
                Some("Only the pins at the top and bottom of the FPGA have a clamp setting.")
            }
            (Toolchain::Ecp5, Setting::Termination | Setting::DiffResistor)
                if edge == Some(true) =>
            {
                Some("Only the pins at the left and right of the FPGA have this resistor.")
            }
            (Toolchain::Ecp5, Setting::Termination)
                if !["18", "15", "135"].iter().any(|v| standard.contains(v)) =>
            {
                Some("Termination needs a voltage of 1.8, 1.5 or 1.35 V.")
            }
            (_, Setting::DiffResistor) if plain => {
                Some("Only a differential input, such as LVDS, has this resistor.")
            }
            (Toolchain::Openxc7, Setting::Termination) if !standard.contains("SSTL") => {
                Some("Only an SSTL input has a termination.")
            }
            (_, Setting::Hysteresis) if !plain && !standard.starts_with("LVTTL") => {
                Some("Only a plain input has hysteresis, not a differential or SSTL one.")
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Toolchain::*;

    #[test]
    fn the_tables_are_consistent() {
        for t in [Ice40, Ecp5, Gowin, Openxc7] {
            for o in port_options(t).iter().chain(file_options(t)) {
                // The name is the setting's own.
                assert_eq!(serde_json::to_value(o.setting).unwrap(), o.name);
                assert!(!o.keys.is_empty() && o.about.ends_with('.'), "{}", o.name);
                assert!(o.default.is_none_or(|d| o.write(d).is_some()), "{}", o.name);
                for v in o.values {
                    assert_eq!(o.read(v.1), Some(v.0));
                    assert_eq!(o.write(v.0), Some(v.1));
                }
            }
        }
        assert_eq!(
            option_of(Ecp5, Setting::ConfigClockMhz)
                .unwrap()
                .read("62.0"),
            Some("62")
        );
    }

    #[test]
    fn a_gw5a_has_its_own() {
        let has = |family, name: &str| {
            let mut all = port_options(Gowin).iter();
            all.find(|o| o.name == name).unwrap().in_family(family)
        };
        assert!(has(Family::Gw5a, "pull_strength") && !has(Family::Gw1n, "pull_strength"));
        assert!(!has(Family::Gw5a, "hysteresis") && has(Family::Gw2a, "hysteresis"));
        assert!(has(Family::Gw5a, "diff_resistor") && has(Family::Gw1n, "slew_rate"));
    }

    // The build crashes on these.
    #[test]
    fn ecp5_settings_are_where_the_fpga_has_them() {
        let refused = |s, bank, io| option_of(Ecp5, s).unwrap().refused(Ecp5, Some(bank), io);
        assert!(refused(Setting::Clamp, "7", None).is_some());
        assert!(refused(Setting::Clamp, "0", None).is_none());
        assert!(refused(Setting::Termination, "0", Some("LVCMOS18")).is_some());
        assert!(refused(Setting::Termination, "7", Some("LVCMOS33")).is_some());
        assert!(refused(Setting::Termination, "7", Some("SSTL135_I")).is_none());
        assert!(refused(Setting::DiffResistor, "7", Some("LVDS")).is_none());
        assert!(refused(Setting::DiffResistor, "7", None).is_some());
    }
}
