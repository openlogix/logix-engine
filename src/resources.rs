//! A board's resources (Logix Catalog's docs/model.md, Resources): what the
//! board wires to FPGA pins, by port name, each of a type with its own
//! fields, such as a clock's pin and frequency or an RGB LED's three colors.
//! For creating designs and pin files for the board, such as a blinky;
//! builds never use them. Resources may share pins (an LED on a PMOD pin);
//! within one resource, pins are unique.

use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog::{Family, Toolchain};

/// A board's resources: port name to resource, by type in `Resource`'s
/// order (clocks first), each type in the board file's order. The order
/// means nothing to tools; it's for people reading a board, the same in
/// every frontend. The name is the port a design uses, a Verilog
/// identifier: one pin gives a plain port, several a vector, bit 0 first.
pub type Resources = IndexMap<String, Resource>;

/// Reads a board's resources and puts them in type order (`in_type_order`),
/// for `#[serde(deserialize_with)]` wherever a board is read.
pub fn deserialize_in_type_order<'de, D>(d: D) -> Result<Resources, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(in_type_order(Resources::deserialize(d)?))
}

/// The resources by type, in the order `Resource` declares its types:
/// clocks, LEDs, RGB LEDs, LED matrices, buttons, switches, UARTs, PMODs,
/// other headers, unclassified pins. A stable sort: each type keeps the
/// board file's order.
pub fn in_type_order(mut resources: Resources) -> Resources {
    resources.sort_by(|_, a, _, b| a.rank().cmp(&b.rank()));
    resources
}

/// The resource type names this engine knows ("clock", "leds" and so on),
/// read from `Resource`'s schema, so a new type needs no change here.
pub fn known_types() -> &'static [String] {
    static TYPES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    TYPES.get_or_init(|| {
        let schema = serde_json::to_value(schemars::schema_for!(Resource)).unwrap_or_default();
        let mut out = Vec::new();
        for branch in schema
            .get("oneOf")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let t = branch.pointer("/properties/type");
            if let Some(c) = t.and_then(|t| t.get("const")).and_then(|c| c.as_str()) {
                out.push(c.to_string());
            }
            for e in t
                .and_then(|t| t.get("enum"))
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
            {
                out.extend(e.as_str().map(String::from));
            }
        }
        out
    })
}

/// Removes from a catalog board's resources (a board file's JSON) those of a
/// type this engine doesn't know, and returns their names. A newer catalog
/// release may add resource types (Logix Catalog only adds), and older
/// engines keep reading it without them. Custom boards don't use it: there,
/// an unknown type is a problem, most likely a typo.
pub fn drop_unknown_types(board: &mut serde_json::Value) -> Vec<String> {
    let Some(resources) = board
        .get_mut("resources")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Vec::new();
    };
    let known = known_types();
    let unknown: Vec<String> = resources
        .iter()
        .filter(|(_, r)| {
            r.get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|t| !known.iter().any(|k| k == t))
        })
        .map(|(name, _)| name.clone())
        .collect();
    for name in &unknown {
        resources.shift_remove(name);
    }
    unknown
}

/// The logic level that turns something on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ActiveLevel {
    High,
    Low,
}

/// An I/O standard, one common name for every FPGA family; pin file writers
/// translate it (IO_TYPE for ECP5 and Gowin, IOSTANDARD for Xilinx). iCE40
/// pin files have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum IoStandard {
    #[serde(rename = "LVCMOS33")]
    Lvcmos33,
    #[serde(rename = "LVCMOS25")]
    Lvcmos25,
    #[serde(rename = "LVCMOS18")]
    Lvcmos18,
    #[serde(rename = "LVCMOS15")]
    Lvcmos15,
    #[serde(rename = "LVCMOS12")]
    Lvcmos12,
    #[serde(rename = "LVTTL")]
    Lvttl,
    #[serde(rename = "LVDS")]
    Lvds,
    #[serde(rename = "SSTL15")]
    Sstl15,
    #[serde(rename = "SSTL135")]
    Sstl135,
}

impl IoStandard {
    /// Whether pin files for the toolchain can name it: none on iCE40;
    /// ECP5 has no LVTTL.
    pub fn fits(self, toolchain: Toolchain) -> bool {
        match toolchain {
            Toolchain::Ice40 => false,
            Toolchain::Ecp5 => self != IoStandard::Lvttl,
            Toolchain::Gowin | Toolchain::Openxc7 => true,
        }
    }

    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

/// Where facts come from: a resource's or a requirement's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    /// hardware (tried on the board), schematic, maker (the maker's docs,
    /// pin files or examples), litex or amaranth (imported from their board
    /// files), or user (reported, not yet checked); strongest first.
    pub kind: SourceKind,
    /// The document, file and commit, or report.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Hardware,
    Schematic,
    Maker,
    Litex,
    Amaranth,
    User,
}

/// What must be done for a board, or a resource, to work: in its
/// `requires`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Requirement {
    /// Pins a design must drive to a level, as a port of its own.
    Drive(Drive),
    /// Something a person must do to the hardware, such as closing a jumper.
    Setup(Setup),
}

/// What a board or a resource requires; empty when nothing.
pub type Requires = Vec<Requirement>;

/// Pins a design must drive to a level: a design for the board (a board's
/// requirement) or one that uses the resource (a resource's) includes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Drive {
    /// The port name, a Verilog identifier, unique on the board among
    /// resources and other drives, such as wifi_gpio0.
    pub name: String,
    /// The FPGA pins, bit 0 first.
    #[schemars(length(min = 1))]
    pub pins: Vec<String>,
    /// The level to drive the pins to: high or low.
    pub level: ActiveLevel,
    /// The pins' I/O standard, when the FPGA family's pin files name one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_standard: Option<IoStandard>,
    /// Why, for people, such as "Keeps the ESP32 from resetting the board."
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Where the facts come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// What it asks, for people, such as "Drive wifi_gpio0 (L2) high:
    /// Keeps the ESP32 from resetting the board." Only in results
    /// (get_catalog): in a board file it's a problem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Something a person must do to the hardware. Generated designs leave out
/// what needs a setup, so they work on the board as shipped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Setup {
    /// What to do, for people, such as "Short jumper JP2".
    pub text: String,
    /// Where the facts come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

/// `ai_hints`, on a board or a resource: lines of text for AI agents, and
/// people, writing designs for the board, never read by tools (Logix
/// Catalog's docs/model.md, AI hints).
pub type AiHints = Vec<String>;

/// The longest line of `ai_hints`, in characters, as Logix Catalog's schema
/// allows.
pub const MAX_AI_HINT_CHARS: usize = 90;

/// Problems in an `ai_hints` list, each as (field path under it, such as
/// "1", or "" for the list, message): the schema's rules, a non-empty list
/// of non-empty single lines of at most `MAX_AI_HINT_CHARS` characters.
pub fn ai_hints_problems(hints: Option<&AiHints>) -> Vec<(String, String)> {
    let Some(hints) = hints else {
        return Vec::new();
    };
    if hints.is_empty() {
        return vec![(
            String::new(),
            "Leave ai_hints out instead of an empty list.".into(),
        )];
    }
    let mut out = Vec::new();
    for (i, h) in hints.iter().enumerate() {
        let text = if h.trim().is_empty() {
            "An empty hint.".to_string()
        } else if h.contains(['\n', '\r']) {
            "A hint is one line: make each line its own hint.".to_string()
        } else if h.chars().count() > MAX_AI_HINT_CHARS {
            format!(
                "A hint is at most {MAX_AI_HINT_CHARS} characters, this one {}: split it.",
                h.chars().count()
            )
        } else {
            continue;
        };
        out.push((i.to_string(), text));
    }
    out
}

/// Defines a resource type's struct: its own fields, then the fields every
/// resource may have.
macro_rules! resource_type {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $field:ident : $ty:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
        pub struct $name {
            $($(#[$fm])* pub $field: $ty,)*
            /// The pins' I/O standard, such as LVCMOS33, when known and
            /// the FPGA family's pin files name one (not iCE40).
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub io_standard: Option<IoStandard>,
            /// Where the facts come from.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub source: Option<Source>,
            /// What must be done for it to work, such as a jumper a clock
            /// needs (a setup) or a pin to drive (a drive). Omitted when
            /// nothing.
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            pub requires: Requires,
            /// Warnings and missing information for users.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub user_notes: Option<String>,
            /// The resource's type for people, such as "Clock", "LEDs" or
            /// "RGB LED" (plural when it has several pins). Only in results
            /// (get_catalog): in a board file it's a problem.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub type_label: Option<String>,
            /// Its pins for people, labeled where a type has several kinds,
            /// such as "R 39, G 40, B 41" or "TX 6, RX 7". Only in results.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub pins_text: Option<String>,
            /// Its notes for people, as one text: the clock's frequency,
            /// the active level, the I/O standard, what it needs ("Needs:
            /// …") and user_notes, such as "12 MHz. Active low". Only in
            /// results; omitted when there are none.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub notes_text: Option<String>,
            /// Hints for AI agents, and people, writing designs that use
            /// this resource: only what its other fields can't express, such
            /// as an LED on the FPGA's RGB LED driver pins. Advice to weigh,
            /// not instructions. Short lines, always last. Omitted when none.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub ai_hints: Option<AiHints>,
        }
    };
}

resource_type!(
    /// An oscillator wired to one FPGA pin.
    Clock {
        /// The FPGA pin, as the board's pin files name it, such as 35.
        pin: String,
        /// The frequency in MHz, such as 12.
        mhz: f64,
    }
);

resource_type!(
    /// One or more of a kind (LEDs, buttons, switches), a pin each, bit 0
    /// first.
    PinsActive {
        /// The FPGA pins, bit 0 first.
        #[schemars(length(min = 1))]
        pins: Vec<String>,
        /// The level that turns them on: high or low. Left out when not
        /// known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<ActiveLevel>,
        /// True when the LEDs are so bright at full drive that they're
        /// hard on the eyes: designs should dim them, such as with PWM at a
        /// low duty. Only on LEDs; left out otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ultra_bright: Option<bool>,
    }
);

resource_type!(
    /// One RGB LED: a pin per color.
    RgbLed {
        red: String,
        green: String,
        blue: String,
        /// The level that turns a color on. Left out when not known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<ActiveLevel>,
        /// True when the LEDs are so bright at full drive that they're
        /// hard on the eyes: designs should dim them, such as with PWM at a
        /// low duty. Only on LEDs; left out otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ultra_bright: Option<bool>,
    }
);

/// A pin per color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Colors {
    pub red: String,
    pub green: String,
    pub blue: String,
}

resource_type!(
    /// RGB LEDs in a matrix: an LED lights when its pin and a color's pin
    /// are both active.
    LedMatrix {
        /// A pin per LED.
        #[schemars(length(min = 1))]
        leds: Vec<String>,
        /// A pin per color, shared by the LEDs.
        colors: Colors,
        /// The level that turns them on. Left out when not known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<ActiveLevel>,
        /// True when the LEDs are so bright at full drive that they're
        /// hard on the eyes: designs should dim them, such as with PWM at a
        /// low duty. Only on LEDs; left out otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ultra_bright: Option<bool>,
    }
);

resource_type!(
    /// A serial port as the FPGA sees it: tx is the FPGA's output.
    Uart {
        tx: String,
        rx: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rts: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cts: Option<String>,
        /// The USB interface that carries this serial port on the board's
        /// USB device (the one its variants' usb filters match), such as 1
        /// for an FTDI chip's second channel, whose first programs the
        /// board: how list_devices finds the board's serial port when the
        /// device has several. Omitted when unknown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usb_interface: Option<u8>,
    }
);

resource_type!(
    /// An SPI flash memory, as the FPGA sees it: the FPGA drives cs, clk
    /// and mosi (the flash's data in, IO0) and reads miso (its data out,
    /// IO1). Usually the flash the FPGA loads its design from.
    SpiFlash {
        cs: String,
        /// Left out when the flash's clock is the FPGA's configuration
        /// clock pin, which a design reaches only through the FPGA's own
        /// primitive (ECP5's USRMCLK, Xilinx 7-series' STARTUPE2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clk: Option<String>,
        mosi: String,
        miso: String,
        /// The flash's write protect, IO2 in quad mode.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wp: Option<String>,
        /// The flash's hold, IO3 in quad mode.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold: Option<String>,
    }
);

resource_type!(
    /// An SD or microSD card slot wired to the FPGA, its lines by their SD
    /// names. A design can use the card in SPI mode, with dat3 as CS, cmd
    /// as the card's data in (MOSI) and dat0 as its data out (MISO), or in
    /// SD mode.
    SdCard {
        clk: String,
        cmd: String,
        dat0: String,
        /// Left out, as dat2, when the board doesn't wire it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dat1: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dat2: Option<String>,
        dat3: String,
        /// The slot's switch that tells whether a card is in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detect: Option<String>,
        /// The level of detect with a card in. Only with detect, and left
        /// out when unknown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detect_active: Option<ActiveLevel>,
    }
);

resource_type!(
    /// A USB port wired straight to FPGA pins, so the design itself speaks
    /// USB (a full-speed device made by a USB core in the design). Not the
    /// USB of a programmer or serial bridge chip on the board, which a
    /// variant's usb filter and a uart describe.
    UsbDirect {
        /// The connector's D+ line.
        dp: String,
        /// The connector's D- line.
        dn: String,
        /// The pin that switches the 1.5 kOhm pull-up on D+, which makes the
        /// computer see a device. Left out when the pull-up is fixed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pull_up: Option<String>,
        /// The level of pull_up that attaches the device: required with
        /// pull_up, and only with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pull_up_active: Option<ActiveLevel>,
    }
);

resource_type!(
    /// A list of pins: for pmod, the 8 signal pins in header order (1 to 4,
    /// then 7 to 10); for unclassified, every FPGA pin the board wires to
    /// something no other resource describes, none when every pin is in
    /// another resource (the board is still complete).
    Pins {
        pins: Vec<String>,
    }
);

/// What a header position is wired to: exactly one of these, written as an
/// object with one key, such as `{"pin": "21"}` or `{"power": "GND"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    /// An FPGA pin.
    Pin(String),
    /// A supply or ground: GND, VIN or a voltage such as 3.3V.
    Power(String),
    /// Anything else on the board, named as its schematic names it.
    Net(String),
    /// Wired to nothing: always true.
    Unconnected(bool),
    /// Not known yet: always true.
    Unknown(bool),
}

impl Position {
    /// The position for people: its pin, supply or net, "–" when wired to
    /// nothing and "?" when unknown.
    fn text(&self) -> &str {
        match self {
            Position::Pin(s) | Position::Power(s) | Position::Net(s) => s,
            Position::Unconnected(_) => "–",
            Position::Unknown(_) => "?",
        }
    }
}

resource_type!(
    /// Any other header: what each position is wired to, by the position's
    /// ID as the board or its schematic marks it, and optionally how the
    /// positions are arranged. Not a design port.
    Header {
        #[schemars(length(min = 1))]
        positions: IndexMap<String, Position>,
        /// The positions as arranged, as rows of IDs: seen from the
        /// component side with the board edge nearest the header at the
        /// bottom, rows from that edge inward, left to right; null for a
        /// gap. Omitted when the IDs make it clear.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<Vec<Vec<Option<String>>>>,
    }
);

/// Compares position IDs in natural order: digit runs as numbers, so 2
/// comes before 10 and 1a before 1b.
fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn chunks(s: &str) -> Vec<(bool, &str)> {
        let mut out = Vec::new();
        let mut start = 0;
        let bytes = s.as_bytes();
        for i in 1..=bytes.len() {
            if i == bytes.len() || bytes[i].is_ascii_digit() != bytes[start].is_ascii_digit() {
                out.push((bytes[start].is_ascii_digit(), &s[start..i]));
                start = i;
            }
        }
        out
    }
    let (ca, cb) = (chunks(a), chunks(b));
    for ((da, a), (db, b)) in ca.iter().zip(&cb) {
        let o = if *da && *db {
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            a.len().cmp(&b.len()).then(a.cmp(b))
        } else {
            a.cmp(b)
        };
        if o.is_ne() {
            return o;
        }
    }
    ca.len().cmp(&cb.len()).then(a.cmp(b))
}

/// What a board wires to FPGA pins, by type. The variants' order is the
/// order of a board's resources (`in_type_order`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Resource {
    /// An oscillator: pin, mhz.
    Clock(Clock),
    /// LEDs: pins, active.
    Leds(PinsActive),
    /// One RGB LED: red, green, blue, active.
    RgbLed(RgbLed),
    /// RGB LEDs in a matrix: leds, colors, active.
    LedMatrix(LedMatrix),
    /// Push buttons: pins, active.
    Buttons(PinsActive),
    /// Switches: pins, active.
    Switches(PinsActive),
    /// A serial port: tx, rx, rts, cts.
    Uart(Uart),
    /// An SPI flash memory: cs, clk, mosi, miso, wp, hold.
    SpiFlash(SpiFlash),
    /// An SD card slot: clk, cmd, dat0 to dat3, detect, detect_active.
    SdCard(SdCard),
    /// A USB port on FPGA pins: dp, dn, pull_up, pull_up_active.
    UsbDirect(UsbDirect),
    /// A PMOD header: its 8 signal pins.
    Pmod(Pins),
    /// Another header: its positions by ID.
    Header(Header),
    /// Every wired pin no other resource describes; a board with one lists
    /// all its wired pins.
    Unclassified(Pins),
}

impl ActiveLevel {
    /// "high" or "low".
    pub fn word(self) -> &'static str {
        match self {
            ActiveLevel::High => "high",
            ActiveLevel::Low => "low",
        }
    }
}

impl Requirement {
    /// What it asks, for people: "Drive wifi_gpio0 (L2) high: Keeps the
    /// ESP32 from resetting the board." for a drive, the setup's own text
    /// for a setup.
    pub fn text_for_people(&self) -> String {
        match self {
            Requirement::Drive(d) => format!(
                "Drive {} ({}) {}{}",
                d.name,
                d.pins.join(", "),
                d.level.word(),
                d.why
                    .as_deref()
                    .map(|w| format!(": {w}"))
                    .unwrap_or_default()
            ),
            Requirement::Setup(s) => s.text.clone(),
        }
    }

    /// The requirement with its text for people, as get_catalog returns it
    /// (a setup's own text is its text already).
    pub fn with_text(&self) -> Requirement {
        match self {
            Requirement::Drive(d) => Requirement::Drive(Drive {
                text: Some(self.text_for_people()),
                ..d.clone()
            }),
            Requirement::Setup(_) => self.clone(),
        }
    }
}

/// A pin list for people: "39, 40, 41".
fn pin_list(pins: &[String]) -> String {
    pins.join(", ")
}

/// Pins labeled by kind, such as "R 39, G 40, B 41", leaving out the ones
/// a resource doesn't have.
fn labeled(pins: &[(&str, Option<&String>)]) -> String {
    pins.iter()
        .filter_map(|(label, pin)| pin.map(|p| format!("{label} {p}")))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Resource {
    /// The resource with its texts for people (type_label, pins_text,
    /// notes_text, and each requirement's text), as get_catalog returns
    /// it: the words frontends showed on their own before (Logix IDE's
    /// Board Explorer; moved here 2026-11-22).
    pub fn with_texts(&self) -> Resource {
        let mut r = self.clone();
        let (type_label, pins_text) = self.type_and_pins();
        let notes = self.notes_text();
        let (t, p, n, requires) = r.texts_mut();
        *t = Some(type_label);
        *p = Some(pins_text);
        *n = (!notes.is_empty()).then_some(notes);
        *requires = requires.iter().map(Requirement::with_text).collect();
        r
    }

    /// The type and the pins for people.
    fn type_and_pins(&self) -> (String, String) {
        let one_or_many =
            |pins: usize, one: &str, many: &str| if pins > 1 { many } else { one }.to_string();
        let list = pin_list;
        match self {
            Resource::Clock(c) => ("Clock".into(), c.pin.clone()),
            Resource::Leds(p) => (one_or_many(p.pins.len(), "LED", "LEDs"), list(&p.pins)),
            Resource::Buttons(p) => (
                one_or_many(p.pins.len(), "Button", "Buttons"),
                list(&p.pins),
            ),
            Resource::Switches(p) => (
                one_or_many(p.pins.len(), "Switch", "Switches"),
                list(&p.pins),
            ),
            Resource::RgbLed(r) => (
                "RGB LED".into(),
                labeled(&[
                    ("R", Some(&r.red)),
                    ("G", Some(&r.green)),
                    ("B", Some(&r.blue)),
                ]),
            ),
            Resource::LedMatrix(m) => {
                let colors = labeled(&[
                    ("R", Some(&m.colors.red)),
                    ("G", Some(&m.colors.green)),
                    ("B", Some(&m.colors.blue)),
                ]);
                ("LED matrix".into(), format!("{}; {colors}", list(&m.leds)))
            }
            Resource::Uart(u) => (
                "UART".into(),
                labeled(&[
                    ("TX", Some(&u.tx)),
                    ("RX", Some(&u.rx)),
                    ("RTS", u.rts.as_ref()),
                    ("CTS", u.cts.as_ref()),
                ]),
            ),
            Resource::SpiFlash(f) => (
                "SPI flash".into(),
                labeled(&[
                    ("CS", Some(&f.cs)),
                    ("CLK", f.clk.as_ref()),
                    ("MOSI", Some(&f.mosi)),
                    ("MISO", Some(&f.miso)),
                    ("WP", f.wp.as_ref()),
                    ("HOLD", f.hold.as_ref()),
                ]),
            ),
            Resource::SdCard(s) => (
                "SD card slot".into(),
                labeled(&[
                    ("CLK", Some(&s.clk)),
                    ("CMD", Some(&s.cmd)),
                    ("DAT0", Some(&s.dat0)),
                    ("DAT1", s.dat1.as_ref()),
                    ("DAT2", s.dat2.as_ref()),
                    ("DAT3", Some(&s.dat3)),
                    ("Detect", s.detect.as_ref()),
                ]),
            ),
            Resource::UsbDirect(u) => (
                "USB port".into(),
                labeled(&[
                    ("D+", Some(&u.dp)),
                    ("D-", Some(&u.dn)),
                    ("Pull-up", u.pull_up.as_ref()),
                ]),
            ),
            Resource::Pmod(p) => ("PMOD".into(), list(&p.pins)),
            Resource::Header(h) => {
                let mut ids: Vec<&String> = h.positions.keys().collect();
                ids.sort_by(|a, b| natural_order(a, b));
                let text = ids
                    .iter()
                    .map(|id| format!("{id}: {}", h.positions[id.as_str()].text()))
                    .collect::<Vec<_>>()
                    .join(", ");
                ("Header".into(), text)
            }
            Resource::Unclassified(p) if p.pins.is_empty() => (
                "Other pins".into(),
                "None: every pin is in another resource".into(),
            ),
            Resource::Unclassified(p) => ("Other pins".into(), list(&p.pins)),
        }
    }

    /// `ultra_bright`, on the types that have it (LEDs, and buttons and
    /// switches, which share LEDs' fields but may not set it).
    pub fn ultra_bright(&self) -> Option<bool> {
        match self {
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => p.ultra_bright,
            Resource::RgbLed(r) => r.ultra_bright,
            Resource::LedMatrix(m) => m.ultra_bright,
            _ => None,
        }
    }

    /// The notes for people: the clock's frequency, the active level, the
    /// I/O standard, what it needs and its user notes, as one text.
    fn notes_text(&self) -> String {
        let (mhz, active, user_notes) = match self {
            Resource::Clock(c) => (Some(c.mhz), None, &c.user_notes),
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => {
                (None, p.active, &p.user_notes)
            }
            Resource::RgbLed(r) => (None, r.active, &r.user_notes),
            Resource::LedMatrix(m) => (None, m.active, &m.user_notes),
            Resource::Uart(u) => (None, None, &u.user_notes),
            Resource::SpiFlash(f) => (None, None, &f.user_notes),
            Resource::SdCard(s) => (None, None, &s.user_notes),
            Resource::UsbDirect(u) => (None, None, &u.user_notes),
            Resource::Pmod(p) | Resource::Unclassified(p) => (None, None, &p.user_notes),
            Resource::Header(h) => (None, None, &h.user_notes),
        };
        let mut parts: Vec<String> = Vec::new();
        parts.extend(mhz.map(|m| format!("{m} MHz")));
        parts.extend(active.map(|a| format!("Active {}", a.word())));
        if let Resource::UsbDirect(UsbDirect {
            pull_up: Some(_),
            pull_up_active: Some(a),
            ..
        }) = self
        {
            parts.push(format!("Pull-up active {}", a.word()));
        }
        if let Resource::SdCard(SdCard {
            detect: Some(_),
            detect_active: Some(a),
            ..
        }) = self
        {
            parts.push(format!("Detect {} with a card in", a.word()));
        }
        if self.ultra_bright() == Some(true) {
            parts.push("Ultra bright".into());
        }
        parts.extend(self.io_standard().map(IoStandard::name));
        parts.extend(
            self.requires()
                .iter()
                .map(|q| format!("Needs: {}", q.text_for_people())),
        );
        parts.extend(user_notes.clone());
        parts.join(". ")
    }

    /// The fields only the engine writes that are set, by name: a board
    /// file can't set them.
    fn engine_fields(&self) -> Vec<&'static str> {
        let mut r = self.clone();
        let (t, p, n, _) = r.texts_mut();
        [("type_label", t), ("pins_text", p), ("notes_text", n)]
            .into_iter()
            .filter(|(_, v)| v.is_some())
            .map(|(name, _)| name)
            .collect()
    }

    /// The fields for people and the requirements, to fill them in.
    #[allow(clippy::type_complexity)]
    fn texts_mut(
        &mut self,
    ) -> (
        &mut Option<String>,
        &mut Option<String>,
        &mut Option<String>,
        &mut Requires,
    ) {
        macro_rules! fields {
            ($r:expr) => {
                (
                    &mut $r.type_label,
                    &mut $r.pins_text,
                    &mut $r.notes_text,
                    &mut $r.requires,
                )
            };
        }
        match self {
            Resource::Clock(c) => fields!(c),
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => fields!(p),
            Resource::RgbLed(r) => fields!(r),
            Resource::LedMatrix(m) => fields!(m),
            Resource::Uart(u) => fields!(u),
            Resource::SpiFlash(f) => fields!(f),
            Resource::SdCard(s) => fields!(s),
            Resource::UsbDirect(u) => fields!(u),
            Resource::Pmod(p) | Resource::Unclassified(p) => fields!(p),
            Resource::Header(h) => fields!(h),
        }
    }

    /// Its type's place in a board's resources: the order the enum declares.
    fn rank(&self) -> u8 {
        match self {
            Resource::Clock(_) => 0,
            Resource::Leds(_) => 1,
            Resource::RgbLed(_) => 2,
            Resource::LedMatrix(_) => 3,
            Resource::Buttons(_) => 4,
            Resource::Switches(_) => 5,
            Resource::Uart(_) => 6,
            Resource::SpiFlash(_) => 7,
            Resource::SdCard(_) => 8,
            Resource::UsbDirect(_) => 9,
            Resource::Pmod(_) => 10,
            Resource::Header(_) => 11,
            Resource::Unclassified(_) => 12,
        }
    }

    /// Its pins as (field, pin), in order, nulls left out.
    pub fn pins(&self) -> Vec<(String, &str)> {
        fn list<'a>(name: &str, ps: &'a [String]) -> Vec<(String, &'a str)> {
            ps.iter()
                .enumerate()
                .map(|(i, p)| (format!("{name}/{i}"), p.as_str()))
                .collect()
        }
        match self {
            Resource::Clock(c) => vec![("pin".into(), c.pin.as_str())],
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => {
                list("pins", &p.pins)
            }
            Resource::RgbLed(r) => vec![
                ("red".into(), r.red.as_str()),
                ("green".into(), r.green.as_str()),
                ("blue".into(), r.blue.as_str()),
            ],
            Resource::LedMatrix(m) => {
                let mut out = list("leds", &m.leds);
                out.push(("colors/red".into(), m.colors.red.as_str()));
                out.push(("colors/green".into(), m.colors.green.as_str()));
                out.push(("colors/blue".into(), m.colors.blue.as_str()));
                out
            }
            Resource::Uart(u) => {
                let mut out = vec![("tx".into(), u.tx.as_str()), ("rx".into(), u.rx.as_str())];
                for (n, p) in [("rts", &u.rts), ("cts", &u.cts)] {
                    if let Some(p) = p {
                        out.push((n.into(), p.as_str()));
                    }
                }
                out
            }
            Resource::SpiFlash(f) => [
                ("cs", Some(&f.cs)),
                ("clk", f.clk.as_ref()),
                ("mosi", Some(&f.mosi)),
                ("miso", Some(&f.miso)),
                ("wp", f.wp.as_ref()),
                ("hold", f.hold.as_ref()),
            ]
            .into_iter()
            .filter_map(|(n, p)| p.map(|p| (n.into(), p.as_str())))
            .collect(),
            Resource::SdCard(s) => [
                ("clk", Some(&s.clk)),
                ("cmd", Some(&s.cmd)),
                ("dat0", Some(&s.dat0)),
                ("dat1", s.dat1.as_ref()),
                ("dat2", s.dat2.as_ref()),
                ("dat3", Some(&s.dat3)),
                ("detect", s.detect.as_ref()),
            ]
            .into_iter()
            .filter_map(|(n, p)| p.map(|p| (n.into(), p.as_str())))
            .collect(),
            Resource::UsbDirect(u) => [
                ("dp", Some(&u.dp)),
                ("dn", Some(&u.dn)),
                ("pull_up", u.pull_up.as_ref()),
            ]
            .into_iter()
            .filter_map(|(n, p)| p.map(|p| (n.into(), p.as_str())))
            .collect(),
            Resource::Pmod(p) | Resource::Unclassified(p) => list("pins", &p.pins),
            Resource::Header(h) => h
                .positions
                .iter()
                .filter_map(|(id, p)| match p {
                    Position::Pin(p) => Some((format!("positions/{id}/pin"), p.as_str())),
                    _ => None,
                })
                .collect(),
        }
    }

    pub fn io_standard(&self) -> Option<IoStandard> {
        match self {
            Resource::Clock(c) => c.io_standard,
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => p.io_standard,
            Resource::RgbLed(r) => r.io_standard,
            Resource::LedMatrix(m) => m.io_standard,
            Resource::Uart(u) => u.io_standard,
            Resource::SpiFlash(f) => f.io_standard,
            Resource::SdCard(s) => s.io_standard,
            Resource::UsbDirect(u) => u.io_standard,
            Resource::Pmod(p) | Resource::Unclassified(p) => p.io_standard,
            Resource::Header(h) => h.io_standard,
        }
    }

    /// What must be done for it to work.
    pub fn requires(&self) -> &Requires {
        match self {
            Resource::Clock(c) => &c.requires,
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => &p.requires,
            Resource::RgbLed(r) => &r.requires,
            Resource::LedMatrix(m) => &m.requires,
            Resource::Uart(u) => &u.requires,
            Resource::SpiFlash(f) => &f.requires,
            Resource::SdCard(s) => &s.requires,
            Resource::UsbDirect(u) => &u.requires,
            Resource::Pmod(p) | Resource::Unclassified(p) => &p.requires,
            Resource::Header(h) => &h.requires,
        }
    }

    /// Its hints for whoever writes designs.
    pub fn ai_hints(&self) -> Option<&AiHints> {
        match self {
            Resource::Clock(c) => c.ai_hints.as_ref(),
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p) => p.ai_hints.as_ref(),
            Resource::RgbLed(r) => r.ai_hints.as_ref(),
            Resource::LedMatrix(m) => m.ai_hints.as_ref(),
            Resource::Uart(u) => u.ai_hints.as_ref(),
            Resource::SpiFlash(f) => f.ai_hints.as_ref(),
            Resource::SdCard(s) => s.ai_hints.as_ref(),
            Resource::UsbDirect(u) => u.ai_hints.as_ref(),
            Resource::Pmod(p) | Resource::Unclassified(p) => p.ai_hints.as_ref(),
            Resource::Header(h) => h.ai_hints.as_ref(),
        }
    }

    /// How many LEDs it is: a resource of LEDs counts each, an RGB LED one.
    pub fn led_count(&self) -> usize {
        match self {
            Resource::Leds(p) => p.pins.len(),
            Resource::RgbLed(_) => 1,
            Resource::LedMatrix(m) => m.leds.len(),
            _ => 0,
        }
    }

    /// A clock's frequency in MHz.
    pub fn clock_mhz(&self) -> Option<f64> {
        match self {
            Resource::Clock(c) => Some(c.mhz),
            _ => None,
        }
    }
}

/// A Verilog identifier: a letter or underscore, then letters, digits and
/// underscores.
fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A board's resource problems, each as (resource name, field path under it
/// such as "pins/1", or "" for the name itself, message), for the catalog's
/// checks and custom boards' diagnostics. `family` is the board's FPGA family,
/// when known.
/// The problem with a field only the engine writes (the words for people
/// get_catalog adds), when a board file sets it.
const ENGINE_FIELD: &str = "The engine writes this field in get_catalog's results: leave it out.";

pub fn problems(resources: &Resources, family: Option<Family>) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut names: std::collections::BTreeSet<String> = resources.keys().cloned().collect();
    for (name, r) in resources {
        let mut add = |field: &str, text: String| out.push((name.clone(), field.to_string(), text));
        if !is_identifier(name) {
            add(
                "",
                format!(
                    "{name:?} isn't a port name: use letters, digits and underscores, starting with a letter."
                ),
            );
        }
        let pins = r.pins();
        let mut seen = std::collections::BTreeSet::new();
        for (i, (field, p)) in pins.iter().enumerate() {
            if !is_pin(p) {
                add(field, format!("{p:?} isn't a pin name."));
            } else if !seen.insert(*p) && pins[..i].iter().filter(|(_, q)| q == p).count() == 1 {
                let n = repeats(pins.iter().map(|(_, q)| *q), p);
                add(field, format!("Pin {p} is in this resource {n}."));
            }
        }
        for (field, text) in requirement_problems(r.requires(), family, &mut names) {
            add(&format!("requires/{field}"), text);
        }
        for field in r.engine_fields() {
            add(field, ENGINE_FIELD.into());
        }
        match r {
            Resource::Clock(c) if !(c.mhz > 0.0 && c.mhz.is_finite()) => {
                add("mhz", format!("{} isn't a frequency in MHz.", c.mhz));
            }
            Resource::Pmod(p) if p.pins.len() != 8 => {
                add(
                    "pins",
                    "A PMOD lists its 8 signal pins: 1 to 4, then 7 to 10.".into(),
                );
            }
            Resource::Leds(p) | Resource::Buttons(p) | Resource::Switches(p)
                if p.pins.is_empty() =>
            {
                add("pins", "At least one pin.".into());
            }
            Resource::Header(h) => {
                for (field, text) in header_problems(h) {
                    add(&field, text);
                }
            }
            Resource::SdCard(s) if s.detect.is_none() && s.detect_active.is_some() => {
                add(
                    "detect_active",
                    "Only with detect: leave it out, or add detect.".into(),
                );
            }
            Resource::UsbDirect(u) => match (&u.pull_up, u.pull_up_active) {
                (Some(_), None) => add(
                    "pull_up_active",
                    "Say which level of pull_up attaches the device: high or low.".into(),
                ),
                (None, Some(_)) => add(
                    "pull_up_active",
                    "Only with pull_up: leave it out, or add pull_up.".into(),
                ),
                _ => {}
            },
            _ => {}
        }
        match (r, r.ultra_bright()) {
            (Resource::Buttons(_) | Resource::Switches(_), Some(_)) => {
                add(
                    "ultra_bright",
                    "Only LEDs are ultra bright: leave it out.".into(),
                );
            }
            (_, Some(false)) => {
                add(
                    "ultra_bright",
                    "Leave ultra_bright out instead of false.".into(),
                );
            }
            _ => {}
        }
        if let Some(text) = io_standard_problem(r.io_standard(), family) {
            add("io_standard", text);
        }
        for (field, text) in ai_hints_problems(r.ai_hints()) {
            add(format!("ai_hints/{field}").trim_end_matches('/'), text);
        }
    }
    out
}

/// A board's own `requires` problems, each as (field path under it, such
/// as "0/name", message). Drive names must differ from the resources' names
/// and their drives' names too.
pub fn board_requires_problems(
    requires: &Requires,
    resources: &Resources,
    family: Option<Family>,
) -> Vec<(String, String)> {
    let mut names: std::collections::BTreeSet<String> = resources.keys().cloned().collect();
    for r in resources.values() {
        for q in r.requires() {
            if let Requirement::Drive(d) = q {
                names.insert(d.name.clone());
            }
        }
    }
    requirement_problems(requires, family, &mut names)
}

/// Problems in a list of requirements, each as (field path under it, such
/// as "0/pins/1", message); `names` holds the port names taken so far and
/// gets each drive's.
fn requirement_problems(
    requires: &Requires,
    family: Option<Family>,
    names: &mut std::collections::BTreeSet<String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (i, q) in requires.iter().enumerate() {
        let mut add = |field: &str, text: String| out.push((format!("{i}/{field}"), text));
        match q {
            Requirement::Drive(d) => {
                if !is_identifier(&d.name) {
                    add(
                        "name",
                        format!(
                            "{:?} isn't a port name: use letters, digits and underscores, starting with a letter.",
                            d.name
                        ),
                    );
                } else if !names.insert(d.name.clone()) {
                    add(
                        "name",
                        format!("Another resource or drive is named {}.", d.name),
                    );
                }
                if d.pins.is_empty() {
                    add("pins", "At least one pin.".into());
                }
                let mut seen = std::collections::BTreeSet::new();
                for (j, p) in d.pins.iter().enumerate() {
                    if !is_pin(p) {
                        add(&format!("pins/{j}"), format!("{p:?} isn't a pin name."));
                    } else if !seen.insert(p) && d.pins[..j].iter().filter(|q| *q == p).count() == 1
                    {
                        let n = repeats(d.pins.iter().map(String::as_str), p);
                        add(
                            &format!("pins/{j}"),
                            format!("Pin {p} is in this drive {n}."),
                        );
                    }
                }
                if let Some(text) = io_standard_problem(d.io_standard, family) {
                    add("io_standard", text);
                }
                if d.text.is_some() {
                    add("text", ENGINE_FIELD.into());
                }
                if d.why.as_deref().is_some_and(|w| w.trim().is_empty()) {
                    add("why", "Say why, or leave it out.".into());
                }
            }
            Requirement::Setup(s) => {
                if s.text.trim().is_empty() {
                    add("text", "Say what to do.".into());
                }
            }
        }
    }
    out
}

/// A pin name: not empty, without spaces, quotes or semicolons.
/// A header's problems the types can't catch, as (field, message): IDs,
/// supplies, nets, the always-true forms and the grid.
fn header_problems(h: &Header) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if h.positions.is_empty() {
        out.push(("positions".into(), "At least one position.".into()));
    }
    for (id, p) in &h.positions {
        let at = format!("positions/{id}");
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            out.push((
                at.clone(),
                format!("{id:?} isn't a position ID: use letters, digits, - and _."),
            ));
        }
        match p {
            Position::Power(v) if !is_power(v) => out.push((
                format!("{at}/power"),
                format!("{v:?} isn't GND, VIN or a voltage such as 3.3V."),
            )),
            Position::Net(n) if n.trim().is_empty() || n.trim() != n => out.push((
                format!("{at}/net"),
                "A net is named, with no spaces around it.".into(),
            )),
            Position::Unconnected(false) => {
                out.push((format!("{at}/unconnected"), "Only true.".into()))
            }
            Position::Unknown(false) => out.push((format!("{at}/unknown"), "Only true.".into())),
            _ => {}
        }
    }
    if let Some(grid) = &h.grid {
        let ids: Vec<&str> = grid
            .iter()
            .flatten()
            .flatten()
            .map(String::as_str)
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        for (k, id) in ids.iter().enumerate() {
            if !seen.insert(*id) {
                if ids[..k].iter().filter(|q| *q == id).count() == 1 {
                    let n = repeats(ids.iter().copied(), id);
                    out.push(("grid".into(), format!("Position {id} is in the grid {n}.")));
                }
            } else if !h.positions.contains_key(*id) {
                out.push(("grid".into(), format!("Position {id} isn't in positions.")));
            }
        }
        for id in h.positions.keys() {
            if !seen.contains(id.as_str()) {
                out.push(("grid".into(), format!("Position {id} isn't in the grid.")));
            }
        }
        if grid.is_empty()
            || grid
                .iter()
                .any(|row| row.len() != grid[0].len() || row.is_empty())
        {
            out.push((
                "grid".into(),
                "Its rows are of one length, at least one position each.".into(),
            ));
        }
    }
    out
}

/// A supply's name: GND, VIN or a voltage such as 3.3V or 5V.
fn is_power(v: &str) -> bool {
    if v == "GND" || v == "VIN" {
        return true;
    }
    let Some(n) = v.strip_suffix('V') else {
        return false;
    };
    let (whole, frac) = n.split_once('.').unwrap_or((n, "0"));
    !whole.is_empty()
        && !frac.is_empty()
        && whole.chars().all(|c| c.is_ascii_digit())
        && frac.chars().all(|c| c.is_ascii_digit())
}

/// How many times `item` is in `all`, for people: "twice", "3 times".
/// A repeated pin or position is reported once, at its second place,
/// with its count, so a pin in six places doesn't read "twice" five times.
fn repeats<'a>(all: impl Iterator<Item = &'a str>, item: &str) -> String {
    match all.filter(|x| *x == item).count() {
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

fn is_pin(p: &str) -> bool {
    !p.is_empty() && !p.chars().any(|c| c.is_whitespace() || c == '"' || c == ';')
}

/// The problem with an I/O standard the FPGA family's pin files can't name.
fn io_standard_problem(std: Option<IoStandard>, family: Option<Family>) -> Option<String> {
    let (std, family) = (std?, family?);
    (!std.fits(family.toolchain())).then(|| {
        format!(
            "{} isn't an I/O standard for {}{}.",
            std.name(),
            family.full_label(),
            if family.toolchain() == Toolchain::Ice40 {
                ": its pin files have none"
            } else {
                ""
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_types_are_every_type() {
        assert_eq!(
            known_types(),
            [
                "clock",
                "leds",
                "rgb_led",
                "led_matrix",
                "buttons",
                "switches",
                "uart",
                "spi_flash",
                "sd_card",
                "usb_direct",
                "pmod",
                "header",
                "unclassified"
            ]
        );
    }

    #[test]
    fn sd_card() {
        let r = res(serde_json::json!({
            "sd": {"type": "sd_card", "clk": "36", "cmd": "37", "dat0": "39", "dat3": "38"},
            "sd2": {"type": "sd_card", "clk": "1", "cmd": "2", "dat0": "3", "dat1": "4", "dat2": "5",
                    "dat3": "6", "detect": "7", "detect_active": "low"}
        }));
        assert!(problems(&r, Some(Family::Ice40)).is_empty());
        let texts = |name: &str| (r[name].type_and_pins(), r[name].notes_text());
        assert_eq!(
            texts("sd"),
            (
                (
                    "SD card slot".to_string(),
                    "CLK 36, CMD 37, DAT0 39, DAT3 38".to_string()
                ),
                String::new()
            )
        );
        assert_eq!(texts("sd2").1, "Detect low with a card in");
        let bad = res(serde_json::json!({
            "a": {"type": "sd_card", "clk": "1", "cmd": "2", "dat0": "3", "dat3": "4", "detect_active": "low"}
        }));
        let p = problems(&bad, Some(Family::Ice40));
        assert_eq!(p.len(), 1, "{p:?}");
    }

    #[test]
    fn usb_direct() {
        let t = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let r = res(serde_json::json!({
            "usb": {"type": "usb_direct", "dp": "42", "dn": "38", "pull_up": "43", "pull_up_active": "high"},
            "usb2": {"type": "usb_direct", "dp": "1", "dn": "2"}
        }));
        assert!(problems(&r, Some(Family::Ice40)).is_empty());
        let usb = r["usb"].with_texts();
        let v = serde_json::to_value(&usb).unwrap();
        assert_eq!(v["type_label"], "USB port");
        assert_eq!(v["pins_text"], "D+ 42, D- 38, Pull-up 43");
        assert_eq!(v["notes_text"], "Pull-up active high");
        assert_eq!(
            r["usb"].pins(),
            [
                ("dp".to_string(), "42"),
                ("dn".to_string(), "38"),
                ("pull_up".to_string(), "43")
            ]
        );
        // pull_up_active goes with pull_up, and only with it.
        let r = res(serde_json::json!({
            "a": {"type": "usb_direct", "dp": "1", "dn": "2", "pull_up": "3"},
            "b": {"type": "usb_direct", "dp": "4", "dn": "5", "pull_up_active": "low"}
        }));
        assert_eq!(
            problems(&r, Some(Family::Ice40)),
            [
                t(
                    "a",
                    "pull_up_active",
                    "Say which level of pull_up attaches the device: high or low."
                ),
                t(
                    "b",
                    "pull_up_active",
                    "Only with pull_up: leave it out, or add pull_up."
                ),
            ]
        );
    }

    #[test]
    fn an_empty_unclassified_says_every_pin_is_elsewhere() {
        let r = res(serde_json::json!({
            "led": {"type": "leds", "pins": ["1"]},
            "other": {"type": "unclassified", "pins": []}
        }));
        assert!(problems(&r, Some(Family::Ice40)).is_empty());
        let v = serde_json::to_value(r["other"].with_texts()).unwrap();
        assert_eq!(v["pins_text"], "None: every pin is in another resource");
        // Other lists still need a pin.
        let r = res(serde_json::json!({"led": {"type": "leds", "pins": []}}));
        assert_eq!(problems(&r, Some(Family::Ice40)).len(), 1);
    }

    #[test]
    fn unknown_types_are_dropped() {
        let mut board = serde_json::json!({"resources": {
            "clk": {"type": "clock", "pin": "35", "mhz": 12},
            "lcd": {"type": "lcd", "pins": ["16"]},
            "led": {"type": "leds", "pins": ["1"]}
        }});
        assert_eq!(drop_unknown_types(&mut board), ["lcd"]);
        let r: Resources = serde_json::from_value(board["resources"].clone()).unwrap();
        assert_eq!(r.keys().collect::<Vec<_>>(), ["clk", "led"]);
        // A board without resources is left as it is.
        assert!(drop_unknown_types(&mut serde_json::json!({})).is_empty());
    }

    #[test]
    fn in_type_order_is_stable() {
        // A board file's own order: an LED, a PMOD, a clock, another LED.
        let r: Resources = serde_json::from_str(
            r#"{
                "led_a": {"type": "leds", "pins": ["1"]},
                "pmod": {"type": "pmod", "pins": ["2", "3", "4", "5", "6", "7", "8", "9"]},
                "clk": {"type": "clock", "pin": "10", "mhz": 12},
                "led_b": {"type": "leds", "pins": ["11"]}
            }"#,
        )
        .unwrap();
        let names: Vec<_> = in_type_order(r).into_keys().collect();
        assert_eq!(names, ["clk", "led_a", "led_b", "pmod"]);
    }

    fn res(v: serde_json::Value) -> Resources {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn types_read_and_write_as_in_the_catalog() {
        let text = serde_json::json!({
            "clk": {"type": "clock", "pin": "35", "mhz": 12.5},
            "leds": {"type": "leds", "pins": ["11", "37"], "active": "low"},
            "rgb": {"type": "rgb_led", "red": "41", "green": "39", "blue": "40"},
            "m": {"type": "led_matrix", "leds": ["C13"], "colors": {"red": "T1", "green": "U1", "blue": "R1"},
                  "io_standard": "LVCMOS33", "source": {"kind": "schematic", "ref": "sheet 5"}},
            "uart": {"type": "uart", "tx": "9", "rx": "6"},
            "p": {"type": "pmod", "pins": ["1", "2", "3", "4", "5", "6", "7", "8"]},
            "h": {"type": "header", "positions": {"1": {"pin": "12"}, "2": {"power": "GND"}, "3": {"net": "S1"},
                  "4": {"unconnected": true}, "5": {"unknown": true}}, "grid": [["1", "2", "3"], ["5", "4", null]]},
            "osc": {"type": "clock", "pin": "20", "mhz": 12.5, "requires": [
                {"type": "setup", "text": "Short jumper R16.", "source": {"kind": "maker"}},
                {"type": "drive", "name": "osc_en", "pins": ["21"], "level": "high", "why": "Turns the oscillator on."}
            ]}
        });
        let r = res(text.clone());
        assert_eq!(serde_json::to_value(&r).unwrap(), text);
        // The file's order is kept.
        assert_eq!(r.keys().next().map(String::as_str), Some("clk"));
        assert_eq!(
            r["m"].led_count() + r["leds"].led_count() + r["rgb"].led_count(),
            4
        );
        assert_eq!(r["clk"].clock_mhz(), Some(12.5));
        // Unknown fields are ignored (a newer catalog may add some:
        // unknown_fields finds them); unknown types and bad values are
        // errors.
        let newer = serde_json::json!({"b": {"type": "leds", "pins": ["1"], "color": "red"}});
        assert!(serde_json::from_value::<Resources>(newer).is_ok());
        for bad in [
            serde_json::json!({"b": {"type": "lamp", "pins": ["1"]}}),
            serde_json::json!({"b": {"type": "clock", "pin": "1"}}),
            serde_json::json!({"b": {"type": "clock", "pin": "1", "mhz": 1, "requires": [{"type": "wire"}]}}),
        ] {
            assert!(
                serde_json::from_value::<Resources>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn ai_hints_follow_the_schema_rules() {
        let check = |h: &[&str]| {
            let h: AiHints = h.iter().map(|s| s.to_string()).collect();
            ai_hints_problems(Some(&h))
        };
        assert!(ai_hints_problems(None).is_empty());
        assert!(check(&["A hint.", &"x".repeat(MAX_AI_HINT_CHARS)]).is_empty());
        assert_eq!(check(&[])[0].0, "");
        let got: Vec<_> = check(&["ok", " ", "two\nlines", &"é".repeat(91)])
            .into_iter()
            .map(|(f, _)| f)
            .collect();
        assert_eq!(got, ["1", "2", "3"]);
    }

    #[test]
    fn problems_are_found() {
        let t = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let r = res(serde_json::json!({
            "2clk": {"type": "clock", "pin": "35", "mhz": 0},
            "leds": {"type": "leds", "pins": ["1", "1"]},
            "p": {"type": "pmod", "pins": ["1"], "io_standard": "LVCMOS33"}
        }));
        assert_eq!(
            problems(&r, Some(Family::Ice40)),
            [
                t(
                    "2clk",
                    "",
                    "\"2clk\" isn't a port name: use letters, digits and underscores, starting with a letter."
                ),
                t("2clk", "mhz", "0 isn't a frequency in MHz."),
                t("leds", "pins/1", "Pin 1 is in this resource twice."),
                t(
                    "p",
                    "pins",
                    "A PMOD lists its 8 signal pins: 1 to 4, then 7 to 10."
                ),
                t(
                    "p",
                    "io_standard",
                    "LVCMOS33 isn't an I/O standard for Lattice iCE40: its pin files have none."
                ),
            ]
        );
        // ultra_bright: only on LEDs, and only true.
        let r = res(serde_json::json!({
            "btn": {"type": "buttons", "pins": ["1"], "ultra_bright": true},
            "led": {"type": "leds", "pins": ["2"], "ultra_bright": false},
            "rgb": {"type": "rgb_led", "red": "3", "green": "4", "blue": "5", "ultra_bright": true}
        }));
        assert_eq!(
            problems(&r, Some(Family::Ice40)),
            [
                t(
                    "btn",
                    "ultra_bright",
                    "Only LEDs are ultra bright: leave it out."
                ),
                t(
                    "led",
                    "ultra_bright",
                    "Leave ultra_bright out instead of false."
                ),
            ]
        );
        assert_eq!(r["rgb"].notes_text(), "Ultra bright");
        // Requirements: a resource's, then the board's, names unique across
        // resources and drives.
        let r = res(serde_json::json!({
            "clk": {"type": "clock", "pin": "35", "mhz": 12, "requires": [
                {"type": "setup", "text": " "},
                {"type": "drive", "name": "en", "pins": ["2", "2", "a b"], "level": "high", "io_standard": "LVCMOS33"}
            ]},
            "led": {"type": "leds", "pins": ["1"], "requires": [
                {"type": "drive", "name": "en", "pins": ["3"], "level": "low", "why": ""}
            ]}
        }));
        assert_eq!(
            problems(&r, Some(Family::Ice40)),
            [
                t("clk", "requires/0/text", "Say what to do."),
                t("clk", "requires/1/pins/1", "Pin 2 is in this drive twice."),
                t("clk", "requires/1/pins/2", "\"a b\" isn't a pin name."),
                t(
                    "clk",
                    "requires/1/io_standard",
                    "LVCMOS33 isn't an I/O standard for Lattice iCE40: its pin files have none."
                ),
                t(
                    "led",
                    "requires/0/name",
                    "Another resource or drive is named en."
                ),
                t("led", "requires/0/why", "Say why, or leave it out."),
            ]
        );
        let board: Requires = serde_json::from_value(serde_json::json!([
            {"type": "drive", "name": "en", "pins": ["4"], "level": "high"},
            {"type": "drive", "name": "clk", "pins": ["5"], "level": "high"},
            {"type": "drive", "name": "gpio0", "pins": [], "level": "high"}
        ]))
        .unwrap();
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            board_requires_problems(&board, &r, Some(Family::Ice40)),
            [
                s("0/name", "Another resource or drive is named en."),
                s("1/name", "Another resource or drive is named clk."),
                s("2/pins", "At least one pin."),
            ]
        );
        // Resources may share pins.
        let shared = res(serde_json::json!({
            "led": {"type": "leds", "pins": ["1"]},
            "p": {"type": "pmod", "pins": ["1", "2", "3", "4", "5", "6", "7", "8"]}
        }));
        assert!(problems(&shared, Some(Family::Ice40)).is_empty());
    }

    #[test]
    fn a_repeated_pin_is_reported_once_with_its_count() {
        let r = res(serde_json::json!({
            "p": {"type": "pmod", "pins": ["4", "4", "2", "4", "3", "4", "2", "1"]}
        }));
        let found: Vec<(String, String)> = problems(&r, None)
            .into_iter()
            .map(|(_, f, m)| (f, m))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "pins/1".to_string(),
                    "Pin 4 is in this resource 4 times.".to_string()
                ),
                (
                    "pins/6".to_string(),
                    "Pin 2 is in this resource twice.".to_string()
                ),
            ]
        );
    }

    #[test]
    fn header_positions_and_grid_are_checked() {
        let r = res(serde_json::json!({
            "h": {"type": "header", "positions": {
                "1": {"pin": "12"}, "2": {"pin": "12"}, "3": {"power": "3V3"}, "4": {"net": " S1"},
                "5": {"unconnected": false}, "6 a": {"unknown": true}},
                "grid": [["1", "2", "3"], ["4", "5", "9", "1"]]}
        }));
        let found: Vec<(String, String)> = problems(&r, None)
            .into_iter()
            .map(|(_, f, m)| (f, m))
            .collect();
        for want in [
            ("positions/2/pin", "Pin 12 is in this resource twice."),
            (
                "positions/3/power",
                "\"3V3\" isn't GND, VIN or a voltage such as 3.3V.",
            ),
            (
                "positions/4/net",
                "A net is named, with no spaces around it.",
            ),
            ("positions/5/unconnected", "Only true."),
            (
                "positions/6 a",
                "\"6 a\" isn't a position ID: use letters, digits, - and _.",
            ),
            ("grid", "Position 1 is in the grid twice."),
            ("grid", "Position 9 isn't in positions."),
            ("grid", "Position 6 a isn't in the grid."),
            (
                "grid",
                "Its rows are of one length, at least one position each.",
            ),
        ] {
            assert!(
                found.contains(&(want.0.into(), want.1.into())),
                "{want:?} in {found:?}"
            );
        }
        // Two keys, or a null, aren't a position.
        for bad in [
            serde_json::json!({"h": {"type": "header", "positions": {"1": {"pin": "1", "power": "GND"}}}}),
            serde_json::json!({"h": {"type": "header", "positions": {"1": null}}}),
            serde_json::json!({"h": {"type": "header", "pins": ["1"]}}),
        ] {
            assert!(
                serde_json::from_value::<Resources>(bad.clone()).is_err(),
                "{bad}"
            );
        }
        assert!(
            is_power("5V")
                && is_power("1.8V")
                && is_power("GND")
                && !is_power("V")
                && !is_power("3.V")
        );
        let mut ids = vec!["10", "2", "1b", "1a", "A10", "A2"];
        ids.sort_by(|a, b| natural_order(a, b));
        assert_eq!(ids, ["1a", "1b", "2", "10", "A2", "A10"]);
    }
}
