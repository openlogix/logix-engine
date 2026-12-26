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

use std::ops::Range;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog::Toolchain;

/// A setting of a port in a pin file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    /// The I/O standard, mostly the pin's voltage, such as LVCMOS33.
    IoStandard,
    /// The pull resistor: up, down, keeper or none.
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
    /// What it says that isn't read, as written.
    unread: Vec<String>,
    /// Where another setting can be added.
    add_at: Option<usize>,
}

impl Statement {
    /// Whether it says nothing (more).
    fn is_empty(&self) -> bool {
        self.pin.is_none() && self.fields.is_empty() && self.unread.is_empty()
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

/// A KEY=VALUE word's setting, in a .lpf or .cst.
fn assignment(code: &str, t: &Token) -> Option<Field> {
    let s = &code[t.clone()];
    let eq = s.find('=')?;
    let raw = &s[eq + 1..];
    let (setting, value) = match s[..eq].to_ascii_uppercase().as_str() {
        "IO_TYPE" => (Setting::IoStandard, raw.to_ascii_uppercase()),
        "PULLMODE" | "PULL_MODE" => (Setting::Pull, pull_name(raw)?.to_string()),
        "DRIVE" => (Setting::DriveMa, raw.parse::<u32>().ok()?.to_string()),
        "BANK_VCCIO" => (Setting::BankVoltage, raw.to_string()),
        _ => return None,
    };
    Some(Field {
        setting,
        value,
        span: t.start + eq + 1..t.end,
        token: t.clone(),
    })
}

/// An XDC property's setting.
fn property(code: &str, key: &Token, value: &Token) -> Option<Field> {
    let span = unquoted(code, &inside(code, value, '{', '}'));
    let token = key.start..value.end;
    let raw = code[span.clone()].trim();
    let (setting, value) = match code[key.clone()].to_ascii_uppercase().as_str() {
        "IOSTANDARD" => (Setting::IoStandard, raw.to_ascii_uppercase()),
        "PULLTYPE" => (Setting::Pull, pull_name(raw)?.to_string()),
        "DRIVE" => (Setting::DriveMa, raw.parse::<u32>().ok()?.to_string()),
        _ => return None,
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
        unread: Vec::new(),
        add_at: None,
    }
}

/// A .pcf line: set_io [options] port pin.
fn pcf_statement(code: &str, range: Range<usize>) -> Option<Statement> {
    let w = words(code, range.clone());
    let word = |i: usize| w.get(i).map(|t: &Token| &code[t.clone()]);
    if word(0) != Some("set_io") {
        return None;
    }
    let mut i = 1;
    let mut fields = Vec::new();
    let mut unread = Vec::new();
    while let Some(option) = word(i).filter(|o| o.starts_with('-')) {
        // Every option but -nowarn has a value.
        if option == "-nowarn" {
            unread.push(option.to_string());
            i += 1;
            continue;
        }
        let value = word(i + 1)?;
        match pull_name(value).filter(|_| option == "-pullup") {
            Some(pull) => fields.push(Field {
                setting: Setting::Pull,
                value: pull.to_string(),
                span: w[i + 1].clone(),
                token: w[i].start..w[i + 1].end,
            }),
            None => unread.push(format!("{option} {value}")),
        }
        i += 2;
    }
    if w.len() != i + 2 {
        return None;
    }
    Some(Statement {
        pin: Some((word(i + 1)?.to_string(), w[i + 1].clone())),
        fields,
        unread,
        add_at: Some(w[0].end),
        ..blank(word(i)?, range)
    })
}

/// A .xdc line: set_property or create_clock on one port.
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
            let pairs = words(code, inside(code, dict, '{', '}'));
            if !pairs.len().is_multiple_of(2) {
                return None;
            }
            for pair in pairs.chunks(2) {
                if code[pair[0].clone()].eq_ignore_ascii_case("PACKAGE_PIN") {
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
            if key.eq_ignore_ascii_case("PACKAGE_PIN") {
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

/// A .lpf or .cst statement, `range` with its ;.
fn semicolon_statement(toolchain: Toolchain, code: &str, range: Range<usize>) -> Option<Statement> {
    let w = words(code, range.start..range.end - 1);
    let upper = |i: usize| {
        w.get(i)
            .map(|t: &Token| code[t.clone()].to_ascii_uppercase())
    };
    let name = |i: usize| {
        w.get(i)
            .map(|t: &Token| code[unquoted(code, t)].to_string())
    };
    let is = |i: usize, s: &str| upper(i).as_deref() == Some(s);
    let settings = |port: String, from: usize| {
        let mut s = blank(&port, range.clone());
        for t in &w[from..] {
            match assignment(code, t) {
                Some(f) => s.fields.push(f),
                None => s.unread.push(code[t.clone()].to_string()),
            }
        }
        s.add_at = w.last().map(|t| t.end);
        s
    };
    let clock = |port: String, value: Range<usize>, setting, text: String| {
        let mut s = blank(&port, range.clone());
        s.fields.push(Field {
            setting,
            value: text,
            span: value.clone(),
            token: value,
        });
        s
    };
    match toolchain {
        Toolchain::Ecp5 if is(0, "LOCATE") && is(1, "COMP") && is(3, "SITE") && w.len() == 5 => {
            let mut s = blank(&name(2)?, range.clone());
            s.pin = Some((name(4)?, unquoted(code, &w[4])));
            Some(s)
        }
        Toolchain::Ecp5 if is(0, "IOBUF") && is(1, "PORT") && w.len() >= 3 => {
            Some(settings(name(2)?, 3))
        }
        Toolchain::Ecp5 if is(0, "FREQUENCY") && is(1, "PORT") && w.len() == 5 => {
            let unit = match upper(4)?.as_str() {
                "MHZ" => 1.0,
                "KHZ" => 1e-3,
                "HZ" => 1e-6,
                _ => return None,
            };
            let mhz: f64 = name(3)?.parse::<f64>().ok()? * unit;
            Some(clock(
                name(2)?,
                w[3].start..w[4].end,
                Setting::ClockMhz,
                mhz.to_string(),
            ))
        }
        Toolchain::Gowin if is(0, "IO_LOC") && w.len() >= 3 => {
            // A differential pair names both pins: IO_LOC "x" 10,11;
            let mut s = blank(&name(1)?, range.clone());
            let both = w[2].start..w.last()?.end;
            let pin = code[both.clone()].split(',').next()?.trim().to_string();
            if pin.contains(' ') {
                return None;
            }
            if code[both.clone()].contains(',') {
                s.unread.push(code[both.clone()].to_string());
            }
            s.pin = Some((pin, both));
            Some(s)
        }
        Toolchain::Gowin if is(0, "IO_PORT") && w.len() >= 2 => Some(settings(name(1)?, 2)),
        Toolchain::Gowin if is(0, "CLOCK_LOC") && w.len() == 3 => Some(clock(
            name(1)?,
            w[2].clone(),
            Setting::GlobalClock,
            name(2)?,
        )),
        _ => None,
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
            Toolchain::Ice40 | Toolchain::Openxc7 => {
                let mut at = 0;
                for line in code.split_inclusive('\n') {
                    let range = at..at + line.trim_end().len();
                    at += line.len();
                    if range.is_empty() {
                        continue;
                    }
                    let s = if toolchain == Toolchain::Ice40 {
                        pcf_statement(&code, range.clone())
                    } else {
                        xdc_statement(&code, range.clone())
                    };
                    take(range, s);
                }
            }
            Toolchain::Ecp5 | Toolchain::Gowin => {
                let mut at = 0;
                for part in code.split_inclusive(';') {
                    let range = at..at + part.trim_end().len();
                    at += part.len();
                    if part.trim().is_empty() {
                        continue;
                    }
                    let s = part
                        .ends_with(';')
                        .then(|| semicolon_statement(toolchain, &code, range.clone()))
                        .flatten();
                    take(range, s);
                }
            }
        }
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
        for s in &self.statements {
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
                if p.placed == 0 {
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
                }
            }
            p.unread.extend(s.unread.iter().cloned());
        }
        out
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
                .filter(|s| s.fields.is_empty())
                .map(|s| (self.removal(s), String::new()))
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
            None => {
                let nl = self.newline();
                let kept = self.text.trim_end().len();
                let gap = if kept == 0 {
                    String::new()
                } else {
                    nl.repeat(2)
                };
                (kept..self.text.len(), format!("{gap}{line}{nl}"))
            }
        };
        self.apply(vec![edit]);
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
        let written = value.map(|v| self.written(setting, v)).transpose()?;
        if !self.has(setting) {
            return Err(format!(
                "This board's pin file has no {} setting.",
                setting_name(setting)
            ));
        }
        let Some(last) = self.statements.iter().rfind(|s| s.port == port) else {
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
                    let range = if rest.is_empty() {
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
            _ => "DRIVE",
        };
        let own = || self.statements.iter().filter(|s| s.port == port);
        let line = match (self.toolchain, setting) {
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
                    if self.toolchain == Toolchain::Openxc7 {
                        format!("{:.3}", 1000.0 / mhz)
                    } else {
                        format!("{} MHZ", mhz_text(mhz))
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
                    (_, p) => p.to_ascii_uppercase(),
                }
            }
        })
    }
}

/// The settings a toolchain's pin files have.
pub fn settings_of(toolchain: Toolchain) -> &'static [Setting] {
    use Setting::*;
    match toolchain {
        Toolchain::Ice40 => &[Pull],
        Toolchain::Ecp5 | Toolchain::Openxc7 => &[ClockMhz, IoStandard, Pull, DriveMa],
        Toolchain::Gowin => &[IoStandard, Pull, DriveMa, GlobalClock, BankVoltage],
    }
}

/// A setting's name in a sentence.
fn setting_name(setting: Setting) -> &'static str {
    match setting {
        Setting::IoStandard => "voltage",
        Setting::Pull => "pull resistor",
        Setting::DriveMa => "drive strength",
        Setting::ClockMhz => "clock speed",
        Setting::GlobalClock => "global clock line",
        Setting::BankVoltage => "group supply",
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
        assert_eq!(
            p.others(),
            [OtherLine {
                line: 4,
                text: "set_frequency clk 12".into()
            }]
        );

        let p = PinFile::read(
            Ecp5,
            "locate comp \"clk\"\n  site \"P3\"; // c\nIOBUF PORT \"clk\" PULLMODE=NONE IO_TYPE=LVDS SLEWRATE=FAST;\nFREQUENCY PORT \"clk\" 100.0 MHZ;\nSYSCONFIG COMPRESS_CONFIG=ON;\n",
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
        assert_eq!(c.unread, ["SLEWRATE=FAST"]);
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
            "set_property -dict { PACKAGE_PIN W5 IOSTANDARD LVCMOS33 SLEW FAST } [get_ports { clk }]; # c\ncreate_clock -add -name c -period 10.000 [get_ports clk]\nset_property PACKAGE_PIN E3 [get_ports led[0]]\nset_property IOSTANDARD LVCMOS18 [get_ports {led[0]}]\nset_property IOSTANDARD LVCMOS33 [get_ports {a b}]\n",
        );
        let c = p.port("clk").unwrap();
        assert_eq!((c.pin.as_deref(), c.clock_mhz), (Some("W5"), Some(100.0)));
        assert_eq!(c.unread, ["SLEW FAST"]);
        let l = p.port("led[0]").unwrap();
        assert_eq!(
            (l.pin.as_deref(), l.io_standard.as_deref()),
            (Some("E3"), Some("LVCMOS18"))
        );
        assert_eq!(p.others()[0].line, 5);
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
                "IO_LOC a 1;\nIO_PORT a DRIVE=8; // k\n",
                DriveMa,
                None,
                "IO_LOC a 1;\n",
            ),
            (
                Gowin,
                "IO_LOC a 1;\nIO_PORT a DRIVE=8;\n",
                BankVoltage,
                Some("3.3"),
                "IO_LOC a 1;\nIO_PORT a DRIVE=8 BANK_VCCIO=3.3;\n",
            ),
            (
                Gowin,
                "IO_LOC a 1;\nIO_PORT a DRIVE=8;\n",
                GlobalClock,
                Some("BUFG"),
                "IO_LOC a 1;\nIO_PORT a DRIVE=8;\nCLOCK_LOC \"a\" BUFG;\n",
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
        assert!(f.set("b", Setting::Pull, Some("up")).is_err());
        let mut f = PinFile::read(Gowin, "IO_LOC a 1;\n");
        for (s, v) in [
            (Setting::DriveMa, "x"),
            (Setting::BankVoltage, "33"),
            (Setting::IoStandard, "A;B"),
            (Setting::Pull, "x"),
        ] {
            assert!(f.set("a", s, Some(v)).is_err(), "{v}");
        }
        assert_eq!(f.text(), "IO_LOC a 1;\n");
    }
}
