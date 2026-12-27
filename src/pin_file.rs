//! A pin (constraint) file's text, read and edited for a host's pin form
//! (`edit_constraint_file`, docs/tool-api.md): which pin each port is on
//! and its settings (I/O standard, pull resistor, drive strength, clock
//! speed and, on Gowin, the global clock line and the bank's supply), in
//! the format of the board's FPGA family (.pcf, .lpf, .cst or .xdc).
//!
//! The rule: an edit changes only what it's asked to. Every value is known
//! by its place in the text, edits replace those places, and everything
//! else (comments, layout, line ends, statements this doesn't read) stays
//! as written. What it can't read as one port's, such as a property set on
//! several ports at once, is listed (`others`) and never touched.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog::Toolchain;
use crate::pin_options::{PinOption, file_options, option_of, port_options};

/// A setting of a port in a pin file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    /// The I/O standard, mostly the pin's voltage, such as LVCMOS33.
    IoStandard,
    /// The pull resistor: up, down, keeper or none, and on iCE40 UltraPlus
    /// also up_10k, up_6.8k and up_3.3k, stronger pull-ups than up.
    Pull,
    /// The drive strength in mA.
    DriveMa,
    /// The speed of the clock on the port, in MHz.
    ClockMhz,
    /// Gowin's CLOCK_LOC: the clock line the port's signal takes, such as
    /// BUFG.
    GlobalClock,
    /// Gowin's BANK_VCCIO: the supply voltage of the pin's bank, such as
    /// 3.3.
    BankVoltage,
    /// How fast an output changes. This and the next ones are options:
    /// get_board_pins lists each with its values.
    SlewRate,
    /// Whether an output only pulls low, for lines several chips share,
    /// such as I2C's.
    OpenDrain,
    /// Whether an input ignores small changes.
    Hysteresis,
    /// Whether the pin's voltage is limited to its bank's supply.
    Clamp,
    /// How strong the pull resistors of the pin's bank are.
    PullStrength,
    /// The resistor that ends an input's wire.
    Termination,
    /// The resistor between a differential input's two pins.
    DiffResistor,
    /// How fast the FPGA loads its design, in MHz. This and the next ones
    /// are the whole design's (ECP5's SYSCONFIG), not a port's.
    ConfigClockMhz,
    /// The supply of the pins the FPGA loads its design through.
    ConfigVoltage,
    /// Whether the FPGA keeps the pins to its flash after it starts.
    MasterSpiPort,
    /// Whether it keeps its SPI programming pins.
    SlaveSpiPort,
    /// Whether it keeps its parallel programming pins.
    SlaveParallelPort,
    /// Whether its configuration can be accessed while the design runs.
    BackgroundReconfig,
    /// Whether the outputs hold their values while it loads a design.
    Transfr,
    /// Whether the design waits for the DONE pin.
    DoneEx,
}

/// One value of a port, and where it is in the text.
#[derive(Debug, Clone)]
struct Field {
    setting: Setting,
    value: String,
    /// The value itself.
    span: Range<usize>,
    /// The value with its name, to take out.
    token: Range<usize>,
}

/// One statement about one port.
#[derive(Debug, Clone)]
struct Statement {
    port: String,
    range: Range<usize>,
    /// The pin, for the statement that places the port.
    pin: Option<(String, Range<usize>)>,
    fields: Vec<Field>,
    /// A .pcf line's -pullup_resistor options, each with its value: how
    /// strong the pull-up is (iCE40 UltraPlus).
    strengths: Vec<Field>,
    /// What it says that isn't read, as written.
    unread: Vec<String>,
    /// Where another setting can be added.
    add_at: Option<usize>,
}

impl Statement {
    /// Whether it only gives a clock's speed.
    fn only_clock(&self) -> bool {
        self.pin.is_none()
            && !self.fields.is_empty()
            && self.fields.iter().all(|f| f.setting == Setting::ClockMhz)
    }

    /// Whether it says nothing (more).
    fn is_empty(&self) -> bool {
        self.pin.is_none()
            && self.fields.is_empty()
            && self.strengths.is_empty()
            && self.unread.is_empty()
    }
}

/// A line of the file that isn't one port's pin or setting.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct OtherLine {
    /// The line, from 1.
    pub line: usize,
    /// Its text, without its comment.
    pub text: String,
}

/// A port as the file has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    pub port: String,
    /// The line of the first statement that places it, or of its first
    /// statement.
    pub line: usize,
    pub pin: Option<String>,
    /// How many statements place it: more than one is a mistake.
    pub placed: usize,
    pub io_standard: Option<String>,
    pub pull: Option<String>,
    pub drive_ma: Option<u32>,
    pub clock_mhz: Option<f64>,
    pub global_clock: Option<String>,
    pub bank_voltage: Option<String>,
    /// Its other settings (pin_options), by name.
    pub options: BTreeMap<&'static str, &'static str>,
    pub unread: Vec<String>,
}

/// A pin file's text and what it says.
pub struct PinFile {
    toolchain: Toolchain,
    text: String,
    statements: Vec<Statement>,
    others: Vec<OtherLine>,
}

type Token = Range<usize>;

/// The port of a statement about the whole design (SYSCONFIG): no port has
/// an empty name.
const WHOLE_DESIGN: &str = "";

/// The text with its comments blanked, byte for byte, so places stay true.
fn without_comments(toolchain: Toolchain, text: &str) -> String {
    let marks: &[&str] = match toolchain {
        Toolchain::Ecp5 => &["#", "//"],
        Toolchain::Gowin => &["//"],
        Toolchain::Ice40 | Toolchain::Openxc7 => &["#"],
    };
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let end = line.trim_end_matches(['\n', '\r']).len();
        let cut = marks
            .iter()
            .filter_map(|m| line[..end].find(m))
            .min()
            .unwrap_or(end);
        out.push_str(&line[..cut]);
        out.extend(std::iter::repeat_n(' ', end - cut));
        out.push_str(&line[end..]);
    }
    out
}

/// The words of `code[range]`: runs without spaces, where a quoted name, a
/// {…} group and a […] group each stay whole.
fn words(code: &str, range: Range<usize>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut start = None;
    let mut depth = 0usize;
    let mut quoted = false;
    for (i, c) in code[range.clone()].char_indices() {
        let i = range.start + i;
        if c.is_whitespace() && depth == 0 && !quoted {
            if let Some(s) = start.take() {
                out.push(s..i);
            }
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '{' | '[' if !quoted => depth += 1,
            '}' | ']' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
        start.get_or_insert(i);
    }
    if let Some(s) = start {
        out.push(s..range.end);
    }
    out
}

/// A token without the quotes around it.
fn unquoted(code: &str, t: &Token) -> Token {
    let s = &code[t.clone()];
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        t.start + 1..t.end - 1
    } else {
        t.clone()
    }
}

/// The inside of a {…} or […] group, or the token itself.
fn inside(code: &str, t: &Token, open: char, close: char) -> Token {
    let s = &code[t.clone()];
    if s.len() >= 2 && s.starts_with(open) && s.ends_with(close) {
        t.start + 1..t.end - 1
    } else {
        t.clone()
    }
}

/// `up`, `down`, `keeper` or `none` for a format's own word.
fn pull_name(value: &str) -> Option<&'static str> {
    Some(match value.to_ascii_uppercase().as_str() {
        "UP" | "PULLUP" | "YES" => "up",
        "DOWN" | "PULLDOWN" => "down",
        "KEEPER" => "keeper",
        "NONE" | "NO" | "PULLNONE" => "none",
        _ => return None,
    })
}

/// A number of MHz for people and files: at most three decimals, no
/// trailing zeros.
pub fn mhz_text(mhz: f64) -> String {
    let s = format!("{mhz:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The speed of a clock's period in ns, in MHz: the roundest one that is
/// written as this period, so 20.833 is 48 MHz, not 48.001.
fn speed_of(period: f64) -> f64 {
    let mhz = 1000.0 / period;
    [1.0, 10.0, 100.0]
        .iter()
        .map(|d| (mhz * d).round() / d)
        .find(|m| *m > 0.0 && (1000.0 / m - period).abs() <= 0.000_501)
        .unwrap_or_else(|| round3(mhz))
}

/// An option's setting and value, from its name and value in the file.
fn read_option(options: &[PinOption], key: &str, value: &str) -> Option<(Setting, String)> {
    let o = options.iter().find(|o| o.keys.contains(&key))?;
    Some((o.setting, o.read(value)?.to_string()))
}

/// A KEY=VALUE word's setting, in a .lpf (its keys in capitals only) or a
/// .cst.
fn assignment(toolchain: Toolchain, code: &str, t: &Token) -> Option<Field> {
    let gowin = toolchain == Toolchain::Gowin;
    let s = &code[t.clone()];
    let eq = s.find('=')?;
    let raw = &s[eq + 1..];
    let key = if gowin {
        s[..eq].to_ascii_uppercase()
    } else {
        s[..eq].to_string()
    };
    let (setting, value) = match key.as_str() {
        "IO_TYPE" => (Setting::IoStandard, raw.to_ascii_uppercase()),
        "PULLMODE" => (Setting::Pull, pull_name(raw)?.to_string()),
        "PULL_MODE" if gowin => (Setting::Pull, pull_name(raw)?.to_string()),
        "DRIVE" => (Setting::DriveMa, raw.parse::<u32>().ok()?.to_string()),
        "BANK_VCCIO" if gowin => (Setting::BankVoltage, raw.to_string()),
        key if gowin => read_option(port_options(toolchain), key, &raw.to_ascii_uppercase())?,
        key => read_option(port_options(toolchain), key, raw)?,
    };
    Some(Field {
        setting,
        value,
        span: t.start + eq + 1..t.end,
        token: t.clone(),
    })
}

/// An XDC property's setting. nextpnr knows the names in capitals only.
fn property(code: &str, key: &Token, value: &Token) -> Option<Field> {
    let span = unquoted(code, &inside(code, value, '{', '}'));
    let token = key.start..value.end;
    let raw = code[span.clone()].trim();
    let (setting, value) = match &code[key.clone()] {
        "IOSTANDARD" => (Setting::IoStandard, raw.to_ascii_uppercase()),
        "PULLTYPE" => (Setting::Pull, pull_name(raw)?.to_string()),
        "DRIVE" => (Setting::DriveMa, raw.parse::<u32>().ok()?.to_string()),
        key => read_option(port_options(Toolchain::Openxc7), key, raw)?,
    };
    Some(Field {
        setting,
        value,
        span,
        token,
    })
}

/// The one port a [get_ports …] word names.
fn get_ports(code: &str, t: &Token) -> Option<String> {
    let inner = inside(code, t, '[', ']');
    if inner == *t {
        return None;
    }
    let parts = words(code, inner);
    let [name, list] = parts.as_slice() else {
        return None;
    };
    if &code[name.clone()] != "get_ports" {
        return None;
    }
    let names = words(code, inside(code, list, '{', '}'));
    let [one] = names.as_slice() else {
        return None;
    };
    let port = code[unquoted(code, &inside(code, one, '{', '}'))].trim();
    (!port.is_empty() && !port.contains(['*', '?', ' '])).then(|| port.to_string())
}

fn blank(port: &str, range: Range<usize>) -> Statement {
    Statement {
        port: port.to_string(),
        range,
        pin: None,
        fields: Vec::new(),
        strengths: Vec::new(),
        unread: Vec::new(),
        add_at: None,
    }
}

/// The pull-up strengths of the iCE40 UltraPlus: the pull's value here,
/// -pullup_resistor's, and the text for people. The first is the FPGA's
/// own, when none is set.
pub const PULL_UPS: [(&str, &str, &str); 4] = [
    ("up", "100K", "100 kΩ"),
    ("up_10k", "10K", "10 kΩ"),
    ("up_6.8k", "6P8K", "6.8 kΩ"),
    ("up_3.3k", "3P3K", "3.3 kΩ"),
];

/// A .pcf line: set_io [options] port pin. Read as nextpnr reads it
/// (ice40/pcf.cc).
fn pcf_statement(code: &str, range: Range<usize>) -> Option<Statement> {
    let w = words(code, range.clone());
    let word = |i: usize| w.get(i).map(|t: &Token| &code[t.clone()]);
    if word(0) == Some("set_frequency") {
        let mhz: f64 = word(2)?.parse().ok()?;
        let mut s = setting_statement(
            word(1)?,
            range,
            Setting::ClockMhz,
            w[2].clone(),
            mhz.to_string(),
        );
        if let Some(rest) = w.get(3) {
            s.unread
                .push(code[rest.start..w[w.len() - 1].end].to_string());
        }
        return Some(s);
    }
    if word(0) != Some("set_io") {
        return None;
    }
    let mut i = 1;
    let mut fields = Vec::new();
    let mut strengths = Vec::new();
    let mut unread = Vec::new();
    while let Some(option) = word(i).filter(|o| o.starts_with('-')) {
        let left = w.len() - i;
        let flag = matches!(option, "-nowarn" | "--warn-no-port");
        // An option nextpnr doesn't have may or may not have a value: the
        // last two words are the port and its pin.
        if flag || (left == 3 && !matches!(option, "-pullup" | "-pullup_resistor")) {
            unread.push(option.to_string());
            i += 1;
            continue;
        }
        let value = word(i + 1)?;
        let field = |value: &str| Field {
            setting: Setting::Pull,
            value: value.to_string(),
            span: w[i + 1].clone(),
            token: w[i].start..w[i + 1].end,
        };
        let strength = PULL_UPS.iter().find(|p| p.1 == value);
        match (option, value, strength) {
            ("-pullup", "yes" | "1", _) => fields.push(field("up")),
            ("-pullup", "no" | "0", _) => fields.push(field("none")),
            ("-pullup_resistor", _, Some((pull, _, _))) => strengths.push(field(pull)),
            _ => unread.push(format!("{option} {value}")),
        }
        i += 2;
    }
    // nextpnr ignores what comes after the pin, with a warning.
    if let Some(rest) = w.get(i + 2) {
        unread.push(code[rest.start..w[w.len() - 1].end].to_string());
    }
    Some(Statement {
        pin: Some((word(i + 1)?.to_string(), w[i + 1].clone())),
        fields,
        strengths,
        unread,
        add_at: Some(w[0].end),
        ..blank(word(i)?, range)
    })
}

/// Whether an XDC property puts a port on a pin.
fn is_pin(property: &str) -> bool {
    matches!(property, "PACKAGE_PIN" | "LOC")
}

/// A .xdc line: set_property or create_clock on one port. Read as
/// nextpnr-xilinx reads it (xilinx/xdc.cc).
fn xdc_statement(code: &str, range: Range<usize>) -> Option<Statement> {
    // A ; may end the line.
    let trimmed = code[range.clone()].trim_end().trim_end_matches(';');
    let end = range.start + trimmed.len();
    let w = words(code, range.start..end);
    let word = |i: usize| w.get(i).map(|t: &Token| &code[t.clone()]);
    match (word(0)?, word(1)?) {
        ("set_property", "-dict") => {
            let [_, _, dict, ports] = w.as_slice() else {
                return None;
            };
            let mut s = blank(&get_ports(code, ports)?, range);
            let pairs = words(code, unquoted(code, &inside(code, dict, '{', '}')));
            if !pairs.len().is_multiple_of(2) {
                return None;
            }
            for pair in pairs.chunks(2) {
                if is_pin(&code[pair[0].clone()]) {
                    s.pin = Some((code[pair[1].clone()].to_string(), pair[1].clone()));
                } else if let Some(f) = property(code, &pair[0], &pair[1]) {
                    s.fields.push(f);
                } else {
                    s.unread.push(code[pair[0].start..pair[1].end].to_string());
                }
            }
            s.add_at = pairs.last().map(|p| p.end);
            Some(s)
        }
        ("set_property", key) => {
            let [_, name, value, ports] = w.as_slice() else {
                return None;
            };
            let mut s = blank(&get_ports(code, ports)?, range);
            if is_pin(key) {
                s.pin = Some((code[value.clone()].to_string(), value.clone()));
            } else {
                match property(code, name, value) {
                    Some(f) => s.fields.push(f),
                    None => s.unread.push(code[name.start..value.end].to_string()),
                }
            }
            Some(s)
        }
        ("create_clock", _) => {
            let port = get_ports(code, w.last()?)?;
            let at = w.iter().position(|t| &code[t.clone()] == "-period")?;
            let value = w.get(at + 1)?;
            let period: f64 = code[value.clone()].parse().ok()?;
            if period <= 0.0 {
                return None;
            }
            let mut s = blank(&port, range);
            s.fields.push(Field {
                setting: Setting::ClockMhz,
                value: speed_of(period).to_string(),
                span: value.clone(),
                token: w[at].start..value.end,
            });
            Some(s)
        }
        _ => None,
    }
}

/// A statement that only sets one of a port's settings.
fn setting_statement(
    port: &str,
    range: Range<usize>,
    setting: Setting,
    value: Token,
    text: String,
) -> Statement {
    let mut s = blank(port, range);
    s.fields.push(Field {
        setting,
        value: text,
        span: value.clone(),
        token: value,
    });
    s
}

/// A statement of KEY=VALUE words.
fn assignments(
    toolchain: Toolchain,
    code: &str,
    port: &str,
    range: Range<usize>,
    list: &[Token],
) -> Statement {
    let mut s = blank(port, range);
    for t in list {
        match assignment(toolchain, code, t) {
            Some(f) => s.fields.push(f),
            None => s.unread.push(code[t.clone()].to_string()),
        }
    }
    s.add_at = list.last().map(|t| t.end);
    s
}

/// A .lpf statement, `range` with its ;. Read as nextpnr reads it
/// (ecp5/lpf.cc): its words in capitals only, others are ignored.
fn lpf_statement(code: &str, range: Range<usize>) -> Option<Statement> {
    let w = words(code, range.start..range.end - 1);
    let word = |i: usize| w.get(i).map(|t: &Token| &code[t.clone()]);
    let name = |i: usize| w.get(i).map(|t: &Token| &code[unquoted(code, t)]);
    match (word(0)?, word(1)?) {
        ("SYSCONFIG", _) => {
            let mut s = blank(WHOLE_DESIGN, range);
            for t in &w[1..] {
                let (key, value) = code[t.clone()].split_once('=')?;
                match read_option(file_options(Toolchain::Ecp5), key, value) {
                    Some((setting, v)) => s.fields.push(Field {
                        setting,
                        value: v,
                        span: t.start + key.len() + 1..t.end,
                        token: t.clone(),
                    }),
                    None => s.unread.push(code[t.clone()].to_string()),
                }
            }
            s.add_at = w.last().map(|t| t.end);
            Some(s)
        }
        ("LOCATE", "COMP") if word(3) == Some("SITE") && w.len() == 5 => {
            let mut s = blank(name(2)?, range);
            s.pin = Some((name(4)?.to_string(), unquoted(code, &w[4])));
            Some(s)
        }
        ("IOBUF", "PORT") if w.len() >= 3 => {
            let mut s = assignments(Toolchain::Ecp5, code, name(2)?, range, &w[3..]);
            s.add_at = w.last().map(|t| t.end);
            Some(s)
        }
        // More words, such as PAR_ADJ 10, are ignored.
        // A port's net has its name, so NET is the same.
        ("FREQUENCY", "PORT" | "NET") if w.len() >= 5 => {
            let unit = match word(4)?.to_ascii_uppercase().as_str() {
                "MHZ" => 1.0,
                "KHZ" => 1e-3,
                "HZ" => 1e-6,
                _ => return None,
            };
            let mhz: f64 = word(3)?.parse::<f64>().ok()? * unit;
            let mut s = setting_statement(
                name(2)?,
                range,
                Setting::ClockMhz,
                w[3].start..w[4].end,
                mhz.to_string(),
            );
            if let Some(rest) = w.get(5) {
                s.unread
                    .push(code[rest.start..w[w.len() - 1].end].to_string());
            }
            Some(s)
        }
        _ => None,
    }
}

/// A .cst line, and where its statement ends. Read as nextpnr reads it
/// (himbaechel/uarch/gowin/cst.cc): one statement a line, from the line's
/// start, with the port in quotes; what comes after its ; is ignored.
fn cst_statement(code: &str, line: Range<usize>) -> Option<Statement> {
    static PIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"^IO_LOC +"([^"]+)" +(([^ ,;]+)(, *[^ ;]+)?) *;"#).expect("a regex")
    });
    static PORT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^IO_PORT +"([^"]+)" +([^;]+);"#).expect("a regex"));
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"^CLOCK_LOC +"([^"]+)" +(BUF[GS](?:\[[0-7]\])?)([^;]*);"#).expect("a regex")
    });
    let text = &code[line.clone()];
    let at = |m: regex::Match| line.start + m.start()..line.start + m.end();
    if let Some(c) = PIN.captures(text) {
        let mut s = blank(&c[1], at(c.get(0)?));
        // A differential pair names both pins: IO_LOC "x" 10,11;
        if c.get(4).is_some() {
            s.unread.push(c[2].to_string());
        }
        s.pin = Some((c[3].to_string(), at(c.get(2)?)));
        Some(s)
    } else if let Some(c) = PORT.captures(text) {
        let list = words(code, at(c.get(2)?));
        Some(assignments(
            Toolchain::Gowin,
            code,
            &c[1],
            at(c.get(0)?),
            &list,
        ))
    } else if let Some(c) = CLOCK.captures(text) {
        let mut s = setting_statement(
            &c[1],
            at(c.get(0)?),
            Setting::GlobalClock,
            at(c.get(2)?),
            c[2].to_string(),
        );
        if !c[3].trim().is_empty() {
            s.unread.push(c[3].trim().to_string());
        }
        Some(s)
    } else {
        None
    }
}

impl PinFile {
    pub fn read(toolchain: Toolchain, text: &str) -> PinFile {
        let code = without_comments(toolchain, text);
        let mut statements = Vec::new();
        let mut others = Vec::new();
        let mut take = |range: Range<usize>, statement: Option<Statement>| {
            // From its first word.
            let lead = code[range.clone()].len() - code[range.clone()].trim_start().len();
            let range = range.start + lead..range.end;
            match statement {
                Some(s) => statements.push(Statement { range, ..s }),
                None => others.push(OtherLine {
                    line: line_at(text, range.start),
                    text: code[range].split_whitespace().collect::<Vec<_>>().join(" "),
                }),
            }
        };
        match toolchain {
            Toolchain::Ecp5 => {
                let mut at = 0;
                for part in code.split_inclusive(';') {
                    let range = at..at + part.trim_end().len();
                    at += part.len();
                    if part.trim().is_empty() {
                        continue;
                    }
                    let s = part
                        .ends_with(';')
                        .then(|| lpf_statement(&code, range.clone()))
                        .flatten();
                    take(range, s);
                }
            }
            _ => {
                let mut at = 0;
                for line in code.split_inclusive('\n') {
                    let range = at..at + line.trim_end().len();
                    at += line.len();
                    if range.is_empty() {
                        continue;
                    }
                    let s = match toolchain {
                        Toolchain::Ice40 => pcf_statement(&code, range.clone()),
                        Toolchain::Gowin => cst_statement(&code, range.clone()),
                        _ => xdc_statement(&code, range.clone()),
                    };
                    let end = s.as_ref().map_or(range.end, |s| s.range.end);
                    take(range.start..end, s);
                    if !code[end..range.end].trim().is_empty() {
                        take(end..range.end, None);
                    }
                }
            }
        }
        // A clock's line may name a net inside the design, such as a PLL's
        // output (.pcf and .lpf): it's a port's only with another line of
        // the port.
        let mut other = |s: &Statement, text_of: String| {
            others.push(OtherLine {
                line: line_at(text, s.range.start),
                text: text_of,
            })
        };
        let named: Vec<String> = statements
            .iter()
            .filter(|s: &&Statement| !s.only_clock())
            .map(|s| s.port.clone())
            .collect();
        statements.retain(|s| {
            let mut words = code[s.range.clone()].split_whitespace();
            let names_net = match toolchain {
                Toolchain::Ice40 => true,
                Toolchain::Ecp5 => words.nth(1) == Some("NET"),
                _ => false,
            };
            let port = !(names_net && s.only_clock()) || named.contains(&s.port);
            if !port {
                let words = code[s.range.clone()].split_whitespace();
                other(s, words.collect::<Vec<_>>().join(" "));
            }
            port
        });
        for s in statements.iter().filter(|s| s.port == WHOLE_DESIGN) {
            if !s.unread.is_empty() {
                other(s, format!("SYSCONFIG {}", s.unread.join(" ")));
            }
        }
        others.sort_by_key(|o| o.line);
        PinFile {
            toolchain,
            text: text.to_string(),
            statements,
            others,
        }
    }

    pub fn toolchain(&self) -> Toolchain {
        self.toolchain
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The lines that aren't one port's pin or setting.
    pub fn others(&self) -> &[OtherLine] {
        &self.others
    }

    /// Every port the file names, in the order of their first statements.
    pub fn ports(&self) -> Vec<Placed> {
        let mut out: Vec<Placed> = Vec::new();
        for s in self.statements.iter().filter(|s| s.port != WHOLE_DESIGN) {
            let line = line_at(&self.text, s.range.start);
            let at = match out.iter().position(|p| p.port == s.port) {
                Some(at) => at,
                None => {
                    out.push(Placed {
                        port: s.port.clone(),
                        line,
                        ..Default::default()
                    });
                    out.len() - 1
                }
            };
            let p = &mut out[at];
            if let Some((pin, _)) = &s.pin {
                // Of several, the build takes the last (iCE40's fails).
                if p.placed == 0 || self.toolchain != Toolchain::Ice40 {
                    p.pin = Some(pin.clone());
                    p.line = line;
                }
                p.placed += 1;
            }
            for f in &s.fields {
                let v = Some(f.value.clone());
                match f.setting {
                    Setting::IoStandard => p.io_standard = v,
                    Setting::Pull => p.pull = v,
                    Setting::DriveMa => p.drive_ma = f.value.parse().ok(),
                    Setting::ClockMhz => p.clock_mhz = f.value.parse().ok(),
                    Setting::GlobalClock => p.global_clock = v,
                    Setting::BankVoltage => p.bank_voltage = v,
                    _ => p.options.extend(self.option_value(f)),
                }
            }
            // The strength is only the pull-up's: without one it does
            // nothing.
            if let Some(strength) = s.strengths.last() {
                if p.pull.as_deref() == Some("up") {
                    p.pull = Some(strength.value.clone());
                } else {
                    p.unread.push(self.text[strength.token.clone()].into());
                }
            }
            p.unread.extend(s.unread.iter().cloned());
        }
        out
    }

    /// An option's name and value.
    fn option_value(&self, f: &Field) -> Option<(&'static str, &'static str)> {
        let o = option_of(self.toolchain, f.setting)?;
        Some((o.name, o.values.iter().find(|v| v.0 == f.value)?.0))
    }

    /// The whole design's settings, by name.
    pub fn options(&self) -> BTreeMap<&'static str, &'static str> {
        self.statements
            .iter()
            .filter(|s| s.port == WHOLE_DESIGN)
            .flat_map(|s| &s.fields)
            .filter_map(|f| self.option_value(f))
            .collect()
    }

    /// Sets one of the whole design's settings, or takes it out.
    pub fn set_option(&mut self, setting: Setting, value: Option<&str>) -> Result<(), String> {
        self.set_one(WHOLE_DESIGN, setting, value)
    }

    pub fn port(&self, port: &str) -> Option<Placed> {
        self.ports().into_iter().find(|p| p.port == port)
    }

    /// Makes the edits (places in the text and their new texts) and reads
    /// the file again.
    fn apply(&mut self, mut edits: Vec<(Range<usize>, String)>) {
        edits.sort_by_key(|(r, _)| std::cmp::Reverse((r.start, r.end)));
        let mut text = std::mem::take(&mut self.text);
        for (range, new) in edits {
            text.replace_range(range, &new);
        }
        *self = PinFile::read(self.toolchain, &text);
    }

    /// The file's line end.
    fn newline(&self) -> &'static str {
        if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// What to take out to remove a statement: its whole lines, or only
    /// itself when something else is on them.
    fn removal(&self, s: &Statement) -> Range<usize> {
        let start = self.text[..s.range.start].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[s.range.end..]
            .find('\n')
            .map_or(self.text.len(), |i| s.range.end + i + 1);
        let shared = self
            .statements
            .iter()
            .any(|o| o.range != s.range && o.range.start < end && o.range.end > start)
            || !self.text[start..s.range.start].trim().is_empty();
        if shared {
            let spaces = self.text[s.range.end..].len()
                - self.text[s.range.end..].trim_start_matches(' ').len();
            s.range.start..s.range.end + spaces
        } else {
            start..end
        }
    }

    /// The edit that adds a line after the line `at` is on.
    fn line_after(&self, at: usize, line: &str) -> (Range<usize>, String) {
        let nl = self.newline();
        match self.text[at..].find('\n') {
            Some(i) => (at + i + 1..at + i + 1, format!("{line}{nl}")),
            None => (self.text.len()..self.text.len(), format!("{nl}{line}{nl}")),
        }
    }

    /// Takes the port out of the file, with its settings.
    pub fn remove(&mut self, port: &str) {
        // One at a time: two on a line change each other's removal.
        while let Some(s) = self.statements.iter().find(|s| s.port == port) {
            let range = self.removal(s);
            self.apply(vec![(range, String::new())]);
        }
    }

    /// Puts the port on a pin, in its statement or a new one.
    pub fn place(&mut self, port: &str, pin: &str) {
        let mut placing = self
            .statements
            .iter()
            .filter(|s| s.port == port && s.pin.is_some());
        if let Some(first) = placing.next() {
            let (old, span) = first.pin.clone().unwrap_or_default();
            // More statements placing it are the mistake a new pin ends.
            let mut edits: Vec<_> = placing
                .filter_map(|s| {
                    let (was, at) = s.pin.clone()?;
                    if s.fields.is_empty() {
                        Some((self.removal(s), String::new()))
                    } else {
                        (was != pin).then(|| (at, pin.to_string()))
                    }
                })
                .collect();
            if old != pin {
                edits.push((span, pin.to_string()));
            }
            self.apply(edits);
            return;
        }
        let line = self.placement(port, pin);
        // With the port's own settings, then the bus's bits before it.
        let own = self.statements.iter().find(|s| s.port == port);
        let near = own.or_else(|| self.near(port));
        let edit = match near {
            Some(s) => {
                let at = self
                    .statements
                    .iter()
                    .filter(|o| o.port == s.port)
                    .map(|o| o.range.end)
                    .max()
                    .unwrap_or(s.range.end);
                self.line_after(at, &line)
            }
            None => self.at_end(&line),
        };
        self.apply(vec![edit]);
    }

    /// The edit that adds a line at the end, after an empty one.
    fn at_end(&self, line: &str) -> (Range<usize>, String) {
        let nl = self.newline();
        let kept = self.text.trim_end().len();
        let gap = if kept == 0 {
            String::new()
        } else {
            nl.repeat(2)
        };
        (kept..self.text.len(), format!("{gap}{line}{nl}"))
    }

    /// The bit of the port's bus to put it after: the nearest lower one in
    /// the file, else the last.
    fn near(&self, port: &str) -> Option<&Statement> {
        let (bus, index) = bit_of(port)?;
        let mut bits = self
            .statements
            .iter()
            .filter_map(|s| bit_of(&s.port).filter(|b| b.0 == bus).map(|b| (b.1, s)));
        bits.clone()
            .filter(|(i, _)| *i < index)
            .max_by_key(|(i, _)| *i)
            .or_else(|| bits.next_back())
            .map(|(_, s)| s)
    }

    /// The statement that puts a port on a pin, written as the file's are.
    fn placement(&self, port: &str, pin: &str) -> String {
        match self.toolchain {
            Toolchain::Ice40 => format!("set_io {port} {pin}"),
            Toolchain::Ecp5 => format!("LOCATE COMP \"{port}\" SITE \"{pin}\";"),
            Toolchain::Gowin => format!("IO_LOC \"{port}\" {pin};"),
            Toolchain::Openxc7 => {
                let last = self.statements.iter().rfind(|s| s.pin.is_some());
                let last = last.map_or("", |s| &self.text[s.range.clone()]);
                if last.is_empty() || last.contains("-dict") {
                    let space = if last.contains("{ PACKAGE_PIN") {
                        " "
                    } else {
                        ""
                    };
                    format!(
                        "set_property -dict {{{space}PACKAGE_PIN {pin}{space}}} [get_ports {{{port}}}]"
                    )
                } else {
                    format!("set_property PACKAGE_PIN {pin} [get_ports {{{port}}}]")
                }
            }
        }
    }

    /// Sets one of a port's settings; None takes it out. The port must be
    /// in the file, and the setting one its format has (`Err` says so).
    pub fn set(&mut self, port: &str, setting: Setting, value: Option<&str>) -> Result<(), String> {
        if self.toolchain == Toolchain::Ice40 && setting == Setting::Pull {
            let now = self.port(port).and_then(|p| p.pull);
            if now.is_some() && now.as_deref() == value {
                return Ok(());
            }
            let strength = PULL_UPS.iter().find(|p| Some(p.0) == value);
            self.set_one(port, setting, strength.map(|_| "up").or(value))?;
            self.set_strength(port, strength.map(|p| p.1));
            return Ok(());
        }
        self.set_one(port, setting, value)
    }

    /// Sets how strong a .pcf port's pull-up is, by -pullup_resistor's
    /// value. The FPGA's own strength needs no option.
    fn set_strength(&mut self, port: &str, strength: Option<&str>) {
        let strength = strength.filter(|s| *s != PULL_UPS[0].1);
        while let Some(f) = self
            .statements
            .iter()
            .filter(|s| s.port == port)
            .find_map(|s| s.strengths.first())
        {
            // With the space before it.
            let start = self.text[..f.token.start].trim_end().len();
            let range = start..f.token.end;
            self.apply(vec![(range, String::new())]);
        }
        let pull = self
            .statements
            .iter()
            .filter(|s| s.port == port)
            .flat_map(|s| &s.fields)
            .rfind(|f| f.setting == Setting::Pull);
        if let (Some(strength), Some(pull)) = (strength, pull) {
            let at = pull.token.end;
            self.apply(vec![(at..at, format!(" -pullup_resistor {strength}"))]);
        }
    }

    fn set_one(&mut self, port: &str, setting: Setting, value: Option<&str>) -> Result<(), String> {
        let written = value.map(|v| self.written(setting, v)).transpose()?;
        if !self.has(setting) {
            return Err(format!(
                "This board's pin file has no {} setting.",
                setting_name(setting)
            ));
        }
        let Some(last) = self.statements.iter().rfind(|s| s.port == port) else {
            if port == WHOLE_DESIGN {
                if let (Some(new), Some(o)) = (written, option_of(self.toolchain, setting)) {
                    let edit = self.at_end(&format!("SYSCONFIG {}={new};", o.keys[0]));
                    self.apply(vec![edit]);
                }
                return Ok(());
            }
            return Err(format!(
                "The pin file doesn't name {port}: set its pin first."
            ));
        };
        let found: Vec<(&Statement, &Field)> = self
            .statements
            .iter()
            .filter(|s| s.port == port)
            .flat_map(|s| s.fields.iter().map(move |f| (s, f)))
            .filter(|(_, f)| f.setting == setting)
            .collect();
        match written {
            Some(new) if !found.is_empty() => {
                // The same value written another way stays as it is.
                let same = |f: &Field| match setting {
                    Setting::ClockMhz => {
                        f.value.parse::<f64>().ok() == value.and_then(|v| v.parse().ok())
                    }
                    _ => Some(f.value.as_str()) == value,
                };
                let edits = found
                    .iter()
                    .filter(|(_, f)| !same(f))
                    .map(|(_, f)| (f.span.clone(), new.clone()))
                    .collect();
                self.apply(edits);
            }
            Some(new) => {
                let edit = self.addition(port, setting, &new, last);
                self.apply(vec![edit]);
            }
            None => {
                while let Some((s, f)) = self.statements.iter().find_map(|s| {
                    let f = s.fields.iter().find(|f| f.setting == setting)?;
                    (s.port == port).then_some((s, f))
                }) {
                    let mut rest = s.clone();
                    rest.fields.retain(|x| x.token != f.token);
                    let whole = matches!(setting, Setting::ClockMhz | Setting::GlobalClock);
                    let range = if whole || rest.is_empty() {
                        self.removal(s)
                    } else {
                        // With the space before it, or after it when it's
                        // the first in its braces.
                        let before = self.text[..f.token.start].trim_end().len();
                        if before < f.token.start {
                            before..f.token.end
                        } else {
                            let after = &self.text[f.token.end..];
                            f.token.start..f.token.end + after.len() - after.trim_start().len()
                        }
                    };
                    self.apply(vec![(range, String::new())]);
                }
            }
        }
        Ok(())
    }

    /// Whether the file's format has the setting.
    fn has(&self, setting: Setting) -> bool {
        settings_of(self.toolchain).contains(&setting)
            || option_of(self.toolchain, setting).is_some()
    }

    /// The edit that adds a setting the port doesn't have.
    fn addition(
        &self,
        port: &str,
        setting: Setting,
        new: &str,
        last: &Statement,
    ) -> (Range<usize>, String) {
        let key = match (self.toolchain, setting) {
            (Toolchain::Openxc7, Setting::IoStandard) => "IOSTANDARD",
            (Toolchain::Openxc7, Setting::Pull) => "PULLTYPE",
            (Toolchain::Ecp5, Setting::Pull) => "PULLMODE",
            (_, Setting::IoStandard) => "IO_TYPE",
            (_, Setting::Pull) => "PULL_MODE",
            (_, Setting::BankVoltage) => "BANK_VCCIO",
            (_, Setting::DriveMa) => "DRIVE",
            _ => option_of(self.toolchain, setting).map_or("", |o| o.keys[0]),
        };
        let own = || self.statements.iter().filter(|s| s.port == port);
        let line = match (self.toolchain, setting) {
            (Toolchain::Ice40, Setting::ClockMhz) => format!("set_frequency {port} {new}"),
            (Toolchain::Ice40, _) => {
                let at = own().find_map(|s| s.add_at).unwrap_or(last.range.end);
                return (at..at, format!(" -pullup {new}"));
            }
            (Toolchain::Openxc7, Setting::ClockMhz) => {
                format!("create_clock -period {new} [get_ports {{{port}}}]")
            }
            (Toolchain::Ecp5, Setting::ClockMhz) => format!("FREQUENCY PORT \"{port}\" {new};"),
            (_, Setting::GlobalClock) => format!("CLOCK_LOC \"{port}\" {new};"),
            (Toolchain::Openxc7, _) => {
                if let Some(at) = own().find_map(|s| s.add_at) {
                    return (at..at, format!(" {key} {new}"));
                }
                format!("set_property {key} {new} [get_ports {{{port}}}]")
            }
            _ => {
                if let Some(at) = own().find_map(|s| s.add_at) {
                    return (at..at, format!(" {key}={new}"));
                }
                let words = if self.toolchain == Toolchain::Ecp5 {
                    "IOBUF PORT"
                } else {
                    "IO_PORT"
                };
                format!("{words} \"{port}\" {key}={new};")
            }
        };
        // Right after the pin, but a clock line after all the port's.
        let at = match setting {
            Setting::ClockMhz | Setting::GlobalClock => last.range.end,
            _ => own().find(|s| s.pin.is_some()).unwrap_or(last).range.end,
        };
        self.line_after(at, &line)
    }

    /// A value as the format writes it, checked.
    fn written(&self, setting: Setting, value: &str) -> Result<String, String> {
        let word = !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'));
        let bad = |what: &str| Err(format!("{value:?} isn't {what}."));
        if !word {
            return bad("a value a pin file can have");
        }
        Ok(match setting {
            Setting::IoStandard | Setting::GlobalClock => value.to_ascii_uppercase(),
            Setting::BankVoltage => match value.parse::<f64>() {
                Ok(v) if v > 0.0 && v < 5.0 => value.to_string(),
                _ => return bad("a voltage, such as 3.3"),
            },
            Setting::DriveMa => match value.parse::<u32>() {
                Ok(ma) if ma > 0 => ma.to_string(),
                _ => return bad("a drive strength in mA, such as 8"),
            },
            Setting::ClockMhz => match value.parse::<f64>() {
                Ok(mhz) if mhz.is_finite() && (0.001..=1000.0).contains(&mhz) => {
                    match self.toolchain {
                        Toolchain::Openxc7 => format!("{:.3}", 1000.0 / mhz),
                        Toolchain::Ice40 => mhz_text(mhz),
                        _ => format!("{} MHZ", mhz_text(mhz)),
                    }
                }
                _ => return bad("a clock speed in MHz, such as 100"),
            },
            Setting::Pull => {
                let Some(pull) = pull_name(value) else {
                    return bad("a pull resistor: up, down or none");
                };
                match (self.toolchain, pull) {
                    (Toolchain::Ice40, "up") => "yes".into(),
                    (Toolchain::Ice40, "none") => "no".into(),
                    (Toolchain::Ice40, _) => return bad("a pull resistor iCE40 has: up or none"),
                    (Toolchain::Openxc7, "up") => "PULLUP".into(),
                    (Toolchain::Openxc7, "down") => "PULLDOWN".into(),
                    (Toolchain::Ecp5, "keeper") => {
                        return bad("a pull resistor ECP5 has: up, down or none");
                    }
                    (_, p) => p.to_ascii_uppercase(),
                }
            }
            _ => match option_of(self.toolchain, setting).map(|o| (o, o.write(value))) {
                Some((_, Some(v))) => v.into(),
                Some((o, None)) => {
                    let values: Vec<&str> = o.values.iter().map(|v| v.0).collect();
                    return bad(&format!("one of its values: {}", values.join(", ")));
                }
                // set_one says it has none.
                None => value.into(),
            },
        })
    }
}

/// The settings a toolchain's pin files have, besides the options.
pub fn settings_of(toolchain: Toolchain) -> &'static [Setting] {
    use Setting::*;
    match toolchain {
        Toolchain::Ice40 => &[ClockMhz, Pull],
        Toolchain::Ecp5 | Toolchain::Openxc7 => &[ClockMhz, IoStandard, Pull, DriveMa],
        Toolchain::Gowin => &[IoStandard, Pull, DriveMa, GlobalClock, BankVoltage],
    }
}

/// The options' names in a sentence.
const OPTION_NAMES: &[(Setting, &str)] = &[
    (Setting::SlewRate, "slew rate"),
    (Setting::OpenDrain, "open drain"),
    (Setting::Hysteresis, "hysteresis"),
    (Setting::Clamp, "clamp"),
    (Setting::PullStrength, "pull strength"),
    (Setting::Termination, "termination"),
    (Setting::DiffResistor, "differential resistor"),
];

/// A setting's name in a sentence.
fn setting_name(setting: Setting) -> &'static str {
    match setting {
        Setting::IoStandard => "voltage",
        Setting::Pull => "pull resistor",
        Setting::DriveMa => "drive strength",
        Setting::ClockMhz => "clock speed",
        Setting::GlobalClock => "global clock line",
        Setting::BankVoltage => "group supply",
        _ => OPTION_NAMES
            .iter()
            .find(|n| n.0 == setting)
            .map_or("such", |n| n.1),
    }
}

/// A bus bit's bus and index: ("led", 3) for led[3].
fn bit_of(port: &str) -> Option<(&str, u32)> {
    let (bus, rest) = port.split_once('[')?;
    Some((bus, rest.strip_suffix(']')?.parse().ok()?))
}

/// The line a place is on, from 1.
fn line_at(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use Toolchain::*;

    /// The text after some edits.
    fn edited(t: Toolchain, text: &str, f: impl FnOnce(&mut PinFile)) -> String {
        let mut file = PinFile::read(t, text);
        f(&mut file);
        file.text().to_string()
    }

    #[test]
    fn reads_each_format() {
        let p = PinFile::read(
            Ice40,
            "# x\nset_io -nowarn -pullup yes b 18 # c\nset_io clk 35\nset_frequency clk 12\n",
        );
        let b = p.port("b").unwrap();
        assert_eq!(
            (b.pin.as_deref(), b.pull.as_deref(), b.line),
            (Some("18"), Some("up"), 2)
        );
        assert_eq!(b.unread, ["-nowarn"]);
        assert_eq!(p.port("clk").unwrap().clock_mhz, Some(12.0));
        assert!(p.others().is_empty());

        let p = PinFile::read(
            Ecp5,
            "LOCATE COMP \"clk\"\n  SITE \"P3\"; // c\nIOBUF PORT \"clk\" PULLMODE=NONE IO_TYPE=LVDS SLEWRATE=FAST DIFFDRIVE=3.5;\nFREQUENCY PORT \"clk\" 100.0 MHZ;\nSYSCONFIG COMPRESS_CONFIG=ON;\n",
        );
        let c = p.port("clk").unwrap();
        assert_eq!(
            (
                c.pin.as_deref(),
                c.io_standard.as_deref(),
                c.pull.as_deref(),
                c.clock_mhz
            ),
            (Some("P3"), Some("LVDS"), Some("none"), Some(100.0))
        );
        assert_eq!(c.options["slew_rate"], "fast");
        assert_eq!(c.unread, ["DIFFDRIVE=3.5"]);
        assert_eq!(p.others()[0].line, 5);

        let p = PinFile::read(
            Gowin,
            "IO_LOC \"clk\" 52;\nIO_PORT \"clk\" PULL_MODE=UP IO_TYPE=LVCMOS33 BANK_VCCIO=3.3;\nCLOCK_LOC \"clk\" BUFG;\nIO_LOC \"d\" 10,11;\n",
        );
        let c = p.port("clk").unwrap();
        assert_eq!(
            (c.bank_voltage.as_deref(), c.global_clock.as_deref()),
            (Some("3.3"), Some("BUFG"))
        );
        assert_eq!(p.port("d").unwrap().pin.as_deref(), Some("10"));

        let p = PinFile::read(
            Openxc7,
            "set_property -dict { PACKAGE_PIN W5 IOSTANDARD LVCMOS33 SLEW FAST KEEP TRUE } [get_ports { clk }]; # c\ncreate_clock -add -name c -period 10.000 [get_ports clk]\nset_property PACKAGE_PIN E3 [get_ports led[0]]\nset_property IOSTANDARD LVCMOS18 [get_ports {led[0]}]\nset_property IOSTANDARD LVCMOS33 [get_ports {a b}]\n",
        );
        let c = p.port("clk").unwrap();
        assert_eq!((c.pin.as_deref(), c.clock_mhz), (Some("W5"), Some(100.0)));
        assert_eq!(c.options["slew_rate"], "fast");
        assert_eq!(c.unread, ["KEEP TRUE"]);
        let l = p.port("led[0]").unwrap();
        assert_eq!(
            (l.pin.as_deref(), l.io_standard.as_deref()),
            (Some("E3"), Some("LVCMOS18"))
        );
        assert_eq!(p.others()[0].line, 5);
    }

    // What nextpnr ignores isn't shown as the port's: these lines do nothing
    // in the build.
    #[test]
    fn lines_the_build_ignores_are_other_lines() {
        for (t, text) in [
            (Ecp5, "locate comp \"a\" site \"A1\";\n"),
            (Ecp5, "LOCATE COMP \"a\" SITE \"A1\" x;\n"),
            (Ecp5, "IOBUF NET \"a\" DRIVE=4;\n"),
            (Gowin, "IO_LOC a 1;\n"),
            (Gowin, "io_loc \"a\" 1;\n"),
            (Gowin, "IO_LOC \"a\"\n"),
            (Gowin, " IO_LOC \"a\" 1;\n"),
            (Openxc7, "set_property package_pin W5 [get_ports a] x\n"),
        ] {
            let f = PinFile::read(t, text);
            assert!(f.ports().is_empty(), "{text}");
            assert_eq!(f.others().len(), 1, "{text}");
        }
        let f = PinFile::read(Ecp5, "IOBUF PORT a io_type=LVCMOS33 DRIVE=4;\n");
        assert_eq!(f.port("a").unwrap().unread, ["io_type=LVCMOS33"]);
        let f = PinFile::read(Openxc7, "set_property iostandard X [get_ports a]\n");
        assert_eq!(f.port("a").unwrap().io_standard, None);
        // One .cst statement a line; the rest of the line isn't read.
        let f = PinFile::read(Gowin, "IO_LOC \"a\" 1; IO_LOC \"b\" 2;\n");
        assert_eq!(f.ports().len(), 1);
        assert_eq!(f.others()[0].text, "IO_LOC \"b\" 2;");
    }

    #[test]
    fn of_two_pins_the_one_the_build_uses_is_shown() {
        let ecp5 = "LOCATE COMP a SITE A1;\nLOCATE COMP a SITE B2;\n";
        let mut f = PinFile::read(Ecp5, ecp5);
        assert_eq!(f.port("a").unwrap().pin.as_deref(), Some("B2"));
        f.place("a", "C3");
        assert_eq!(f.text(), "LOCATE COMP a SITE C3;\n");
        let f = PinFile::read(Ice40, "set_io a 1\nset_io a 2\n");
        assert_eq!(f.port("a").unwrap().pin.as_deref(), Some("1"));
        // A .xdc's LOC is PACKAGE_PIN's other name.
        let f = PinFile::read(Openxc7, "set_property LOC W5 [get_ports a]\n");
        assert_eq!(f.port("a").unwrap().pin.as_deref(), Some("W5"));
    }

    // As nextpnr reads them.
    #[test]
    fn reads_every_pcf_option() {
        let p = PinFile::read(
            Ice40,
            "set_io -pullup 1 a 2\nset_io -pullup 0 b 3\nset_io --warn-no-port c 4\nset_io -pullup yes -pullup_resistor 3P3K d 6\nset_io -pullup yes -nowarn -pullup_resistor 100K e 9\nset_io -pullup_resistor 10K f 10\nset_io g 11 -pullup yes\nset_io -other h 12\nset_io -other x i 13\n",
        );
        let is = |port: &str, pin: &str, pull: Option<&str>, unread: &[&str]| {
            let x = p.port(port).unwrap();
            assert_eq!(
                (x.pin.as_deref(), x.pull.as_deref()),
                (Some(pin), pull),
                "{port}"
            );
            assert_eq!(x.unread, unread, "{port}");
        };
        is("a", "2", Some("up"), &[]);
        is("b", "3", Some("none"), &[]);
        is("c", "4", None, &["--warn-no-port"]);
        is("d", "6", Some("up_3.3k"), &[]);
        is("e", "9", Some("up"), &["-nowarn"]);
        is("f", "10", None, &["-pullup_resistor 10K"]);
        is("g", "11", None, &["-pullup yes"]);
        is("h", "12", None, &["-other"]);
        is("i", "13", None, &["-other x"]);
        assert!(p.others().is_empty());
    }

    #[test]
    fn a_pull_up_has_a_strength_on_ice40() {
        let set = |text: &str, value: Option<&str>| {
            edited(Ice40, text, |f| f.set("a", Pull, value).unwrap())
        };
        use Setting::Pull;
        let plain = "set_io a 2 # x\n";
        let strong = "set_io -pullup yes -pullup_resistor 10K a 2 # x\n";
        assert_eq!(set(plain, Some("up_10k")), strong);
        assert_eq!(
            set(strong, Some("up_6.8k")),
            "set_io -pullup yes -pullup_resistor 6P8K a 2 # x\n"
        );
        assert_eq!(set(strong, Some("up")), "set_io -pullup yes a 2 # x\n");
        assert_eq!(set(strong, Some("none")), "set_io -pullup no a 2 # x\n");
        assert_eq!(set(strong, None), plain);
        // The same value stays as written.
        for same in [
            "set_io -pullup 1 a 2\n",
            "set_io -pullup_resistor 100K -pullup yes a 2\n",
        ] {
            assert_eq!(set(same, Some("up")), same);
        }
        assert_eq!(
            set("set_io -pullup 1 a 2\n", Some("none")),
            "set_io -pullup no a 2\n"
        );
        // A new pin goes where the old one was.
        assert_eq!(
            edited(Ice40, "set_io --warn-no-port a 2\n", |f| f.place("a", "3")),
            "set_io --warn-no-port a 3\n"
        );
    }

    #[test]
    fn a_new_pin_changes_only_the_pin() {
        assert_eq!(
            edited(Ice40, "set_io  -pullup yes b\t18  # my note\r\n", |f| f
                .place("b", "20")),
            "set_io  -pullup yes b\t20  # my note\r\n"
        );
        assert_eq!(
            edited(Gowin, "IO_LOC \"b\" 3; // x", |f| f.place("b", "4")),
            "IO_LOC \"b\" 4; // x"
        );
        assert_eq!(
            edited(
                Openxc7,
                "set_property -dict {PACKAGE_PIN F14 IOSTANDARD LVCMOS33} [get_ports {c}]\n",
                |f| f.place("c", "R2")
            ),
            "set_property -dict {PACKAGE_PIN R2 IOSTANDARD LVCMOS33} [get_ports {c}]\n"
        );
        // The second of two lines goes.
        assert_eq!(
            edited(Ice40, "set_io a 1\nset_io a 2\n", |f| f.place("a", "3")),
            "set_io a 3\n"
        );
    }

    #[test]
    fn a_new_port_goes_with_its_bus_or_at_the_end() {
        let text = "set_io led[0] 1\nset_io led[2] 3\n\n# end\n\n\n";
        assert_eq!(
            edited(Ice40, text, |f| f.place("led[1]", "2")),
            "set_io led[0] 1\nset_io led[1] 2\nset_io led[2] 3\n\n# end\n\n\n"
        );
        assert_eq!(
            edited(Ice40, text, |f| f.place("x", "9")),
            "set_io led[0] 1\nset_io led[2] 3\n\n# end\n\nset_io x 9\n"
        );
        assert_eq!(
            edited(Ecp5, "", |f| f.place("x", "A2")),
            "LOCATE COMP \"x\" SITE \"A2\";\n"
        );
        assert_eq!(
            edited(Ice40, "set_io led[0] 1", |f| f.place("led[1]", "2")),
            "set_io led[0] 1\nset_io led[1] 2\n"
        );
        assert_eq!(
            edited(
                Openxc7,
                "set_property -dict { PACKAGE_PIN A1 } [get_ports {a}]\r\n",
                |f| f.place("b", "A2")
            ),
            "set_property -dict { PACKAGE_PIN A1 } [get_ports {a}]\r\n\r\nset_property -dict { PACKAGE_PIN A2 } [get_ports {b}]\r\n"
        );
        assert_eq!(
            edited(
                Openxc7,
                "set_property PACKAGE_PIN A1 [get_ports a]\n",
                |f| f.place("b", "A2")
            ),
            "set_property PACKAGE_PIN A1 [get_ports a]\n\nset_property PACKAGE_PIN A2 [get_ports {b}]\n"
        );
    }

    #[test]
    fn removing_a_port_takes_all_its_statements() {
        assert_eq!(
            edited(
                Gowin,
                "// k\nIO_LOC \"a\" 1; // x\nIO_PORT \"a\" IO_TYPE=LVCMOS33;\nCLOCK_LOC \"a\" BUFG;\nIO_LOC \"b\" 2;\n",
                |f| f.remove("a")
            ),
            "// k\nIO_LOC \"b\" 2;\n"
        );
        assert_eq!(
            edited(
                Ecp5,
                "LOCATE COMP a SITE A1; LOCATE COMP b SITE A2; # k\n",
                |f| f.remove("a")
            ),
            "LOCATE COMP b SITE A2; # k\n"
        );
        assert_eq!(
            edited(
                Ecp5,
                "LOCATE COMP a SITE A1; LOCATE COMP b SITE A2; # k\n",
                |f| f.remove("b")
            ),
            "LOCATE COMP a SITE A1; # k\n"
        );
    }

    #[test]
    fn settings_are_added_changed_and_taken_out() {
        use Setting::*;
        // (format, text, setting, value, text after)
        let cases: &[(Toolchain, &str, Setting, Option<&str>, &str)] = &[
            (
                Ice40,
                "set_io a 1\n",
                Pull,
                Some("up"),
                "set_io -pullup yes a 1\n",
            ),
            (
                Ice40,
                "set_io -pullup yes a 1\n",
                Pull,
                None,
                "set_io a 1\n",
            ),
            (
                Ecp5,
                "LOCATE COMP \"a\" SITE \"A1\";\n",
                IoStandard,
                Some("LVCMOS33"),
                "LOCATE COMP \"a\" SITE \"A1\";\nIOBUF PORT \"a\" IO_TYPE=LVCMOS33;\n",
            ),
            (
                Ecp5,
                "LOCATE COMP \"a\" SITE \"A1\";\nIOBUF PORT \"a\" IO_TYPE=LVCMOS33;\n",
                ClockMhz,
                Some("12.5"),
                "LOCATE COMP \"a\" SITE \"A1\";\nIOBUF PORT \"a\" IO_TYPE=LVCMOS33;\nFREQUENCY PORT \"a\" 12.5 MHZ;\n",
            ),
            (
                Ecp5,
                "LOCATE COMP a SITE A1;\nFREQUENCY PORT a 100.0 MHZ;\n",
                ClockMhz,
                Some("100"),
                "LOCATE COMP a SITE A1;\nFREQUENCY PORT a 100.0 MHZ;\n",
            ),
            (
                Ecp5,
                "LOCATE COMP a SITE A1;\nFREQUENCY PORT a 100.0 MHZ;\n",
                ClockMhz,
                None,
                "LOCATE COMP a SITE A1;\n",
            ),
            (
                Ecp5,
                "IOBUF PORT a IO_TYPE=LVCMOS33 DRIVE=4;\n",
                Pull,
                Some("down"),
                "IOBUF PORT a IO_TYPE=LVCMOS33 DRIVE=4 PULLMODE=DOWN;\n",
            ),
            (
                Ecp5,
                "IOBUF PORT a IO_TYPE=LVCMOS33 DRIVE=4;\n",
                IoStandard,
                None,
                "IOBUF PORT a DRIVE=4;\n",
            ),
            (
                Gowin,
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8; // k\n",
                DriveMa,
                None,
                "IO_LOC \"a\" 1;\n",
            ),
            (
                Gowin,
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8;\n",
                BankVoltage,
                Some("3.3"),
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8 BANK_VCCIO=3.3;\n",
            ),
            (
                Gowin,
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8;\n",
                GlobalClock,
                Some("BUFG"),
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8;\nCLOCK_LOC \"a\" BUFG;\n",
            ),
            (
                Gowin,
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8;\n",
                OpenDrain,
                Some("on"),
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" DRIVE=8 OPEN_DRAIN=ON;\n",
            ),
            (
                Gowin,
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" SLEW_RATE=SLOW;\n",
                SlewRate,
                Some("fast"),
                "IO_LOC \"a\" 1;\nIO_PORT \"a\" SLEW_RATE=FAST;\n",
            ),
            (
                Ecp5,
                "IOBUF PORT a DRIVE=4;\n",
                SlewRate,
                Some("fast"),
                "IOBUF PORT a DRIVE=4 SLEWRATE=FAST;\n",
            ),
            (
                Ecp5,
                "IOBUF PORT a DRIVE=4;\n",
                OpenDrain,
                Some("on"),
                "IOBUF PORT a DRIVE=4 OPENDRAIN=ON;\n",
            ),
            (
                Ecp5,
                "FREQUENCY PORT a 100 MHZ PAR_ADJ 10;\n",
                ClockMhz,
                Some("50"),
                "FREQUENCY PORT a 50 MHZ PAR_ADJ 10;\n",
            ),
            (
                Openxc7,
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\n",
                SlewRate,
                Some("fast"),
                "set_property -dict {PACKAGE_PIN W5 SLEW FAST} [get_ports {a}]\n",
            ),
            (
                Openxc7,
                "set_property -dict { PACKAGE_PIN W5 } [get_ports { a }]\n",
                Pull,
                Some("up"),
                "set_property -dict { PACKAGE_PIN W5 PULLTYPE PULLUP } [get_ports { a }]\n",
            ),
            (
                Openxc7,
                "set_property -dict {IOSTANDARD LVCMOS33 PACKAGE_PIN W5} [get_ports {a}]\n",
                IoStandard,
                None,
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\n",
            ),
            (
                Openxc7,
                "set_property PACKAGE_PIN W5 [get_ports a]\n",
                IoStandard,
                Some("LVCMOS33"),
                "set_property PACKAGE_PIN W5 [get_ports a]\nset_property IOSTANDARD LVCMOS33 [get_ports {a}]\n",
            ),
            (
                Openxc7,
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\n",
                ClockMhz,
                Some("12"),
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\ncreate_clock -period 83.333 [get_ports {a}]\n",
            ),
            (
                Openxc7,
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\ncreate_clock -period 83.33 -name x [get_ports a]\n",
                ClockMhz,
                Some("100"),
                "set_property -dict {PACKAGE_PIN W5} [get_ports {a}]\ncreate_clock -period 10.000 -name x [get_ports a]\n",
            ),
        ];
        for (t, text, setting, value, after) in cases {
            assert_eq!(
                &edited(*t, text, |f| f.set("a", *setting, *value).unwrap()),
                after
            );
        }
    }

    #[test]
    fn what_a_format_cant_say_is_refused() {
        let mut f = PinFile::read(Ice40, "set_io a 1\n");
        assert!(f.set("a", Setting::DriveMa, Some("8")).is_err());
        assert!(f.set("a", Setting::Pull, Some("down")).is_err());
        assert!(f.set("a", Setting::SlewRate, Some("fast")).is_err());
        assert!(f.set("b", Setting::Pull, Some("up")).is_err());
        let mut f = PinFile::read(Gowin, "IO_LOC \"a\" 1;\n");
        for (s, v) in [
            (Setting::DriveMa, "x"),
            (Setting::BankVoltage, "33"),
            (Setting::IoStandard, "A;B"),
            (Setting::Pull, "x"),
            (Setting::SlewRate, "x"),
            (Setting::OpenDrain, "x"),
        ] {
            assert!(f.set("a", s, Some(v)).is_err(), "{v}");
        }
        assert_eq!(f.text(), "IO_LOC \"a\" 1;\n");
    }

    #[test]
    fn options_are_read_set_and_taken_out() {
        let mut f = PinFile::read(
            Toolchain::Ecp5,
            "LOCATE COMP \"a\" SITE \"B2\";\nIOBUF PORT \"a\" IO_TYPE=LVCMOS33 HYSTERESIS=OFF DIFFDRIVE=3.5;\n",
        );
        let a = f.port("a").unwrap();
        assert_eq!(a.options["hysteresis"], "off");
        assert_eq!(a.unread, ["DIFFDRIVE=3.5"]);
        f.set("a", Setting::Hysteresis, None).unwrap();
        f.set("a", Setting::OpenDrain, Some("on")).unwrap();
        assert_eq!(
            f.text(),
            "LOCATE COMP \"a\" SITE \"B2\";\nIOBUF PORT \"a\" IO_TYPE=LVCMOS33 DIFFDRIVE=3.5 OPENDRAIN=ON;\n"
        );
        assert!(f.set("a", Setting::Hysteresis, Some("high")).is_err());

        let mut f = PinFile::read(Toolchain::Gowin, "IO_LOC \"a\" 5;\n");
        f.set("a", Setting::Clamp, Some("off")).unwrap();
        f.set("a", Setting::Hysteresis, Some("h2l")).unwrap();
        assert_eq!(
            f.text(),
            "IO_LOC \"a\" 5;\nIO_PORT \"a\" PCI_CLAMP=OFF HYSTERESIS=H2L;\n"
        );
        f.set("a", Setting::Clamp, None).unwrap();
        f.set("a", Setting::Hysteresis, None).unwrap();
        assert_eq!(f.text(), "IO_LOC \"a\" 5;\n");

        let mut f = PinFile::read(
            Toolchain::Openxc7,
            "set_property -dict {PACKAGE_PIN K5 IOSTANDARD SSTL135} [get_ports {a}]\n",
        );
        f.set("a", Setting::Termination, Some("50")).unwrap();
        assert_eq!(
            f.text(),
            "set_property -dict {PACKAGE_PIN K5 IOSTANDARD SSTL135 IN_TERM UNTUNED_SPLIT_50} [get_ports {a}]\n"
        );
    }

    #[test]
    fn the_whole_designs_settings_are_ecp5s_sysconfig() {
        let mut f = PinFile::read(
            Toolchain::Ecp5,
            "LOCATE COMP \"a\" SITE \"B2\";\nSYSCONFIG MCCLK_FREQ=62.0 COMPRESS_CONFIG=ON;\n",
        );
        assert_eq!(f.options()["config_clock_mhz"], "62");
        // It isn't a port, and what isn't a setting is still listed.
        assert_eq!(f.ports().len(), 1);
        assert_eq!(f.others().len(), 1);
        assert_eq!(f.others()[0].text, "SYSCONFIG COMPRESS_CONFIG=ON");
        f.set_option(Setting::ConfigClockMhz, Some("38.8")).unwrap();
        f.set_option(Setting::MasterSpiPort, Some("on")).unwrap();
        assert!(
            f.text().ends_with(
                "SYSCONFIG MCCLK_FREQ=38.8 COMPRESS_CONFIG=ON MASTER_SPI_PORT=ENABLE;\n"
            )
        );

        let first = "LOCATE COMP \"a\" SITE \"B2\";\n";
        let mut f = PinFile::read(Toolchain::Ecp5, first);
        f.set_option(Setting::Transfr, None).unwrap();
        assert_eq!(f.text(), first);
        f.set_option(Setting::Transfr, Some("on")).unwrap();
        assert_eq!(f.text(), format!("{first}\nSYSCONFIG TRANSFR=ON;\n"));
        f.set_option(Setting::Transfr, None).unwrap();
        assert!(f.options().is_empty() && !f.text().contains("SYSCONFIG"));
    }

    #[test]
    fn an_ice40_clock_has_a_speed() {
        let mut f = PinFile::read(
            Toolchain::Ice40,
            "set_frequency clk 12\nset_io clk 35\nset_frequency pll_clk 48\n",
        );
        assert_eq!(f.port("clk").unwrap().clock_mhz, Some(12.0));
        // The PLL's clock is inside the design, not a port.
        assert_eq!(f.ports().len(), 1);
        assert_eq!(f.others()[0].text, "set_frequency pll_clk 48");
        assert_eq!(f.others()[0].line, 3);
        f.set("clk", Setting::ClockMhz, Some("24")).unwrap();
        assert!(f.text().starts_with("set_frequency clk 24\n"));
        f.set("clk", Setting::ClockMhz, None).unwrap();
        assert_eq!(f.text(), "set_io clk 35\nset_frequency pll_clk 48\n");
        f.set("clk", Setting::ClockMhz, Some("12")).unwrap();
        assert_eq!(
            f.text(),
            "set_io clk 35\nset_frequency clk 12\nset_frequency pll_clk 48\n"
        );
    }
}
