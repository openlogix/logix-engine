//! edit_debug_file: reads and edits a debug file's text (debug.toml,
//! docs/debugger.md), the way edit_wizards_file edits a Wizards file. A host
//! (Logix IDE's net picker and its Debugger window, a script, an AI agent)
//! gives the text and what to change, and gets the new text back, comments,
//! layout and settings it didn't touch kept (toml_edit), with what the file
//! now says. It writes no files and needs no design or board:
//! check_debug_file with the design checks the choices against it, and
//! list_nets gives what to choose from.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};

use crate::errors::{ActionCode, Category, ToolError};
use crate::tools::EngineTool;

use super::check::{clean, salvage};
use super::config::{self, RowColor, ValueFormat};

/// The first line of a new debug file, so editors (Taplo, Even Better TOML)
/// check it against its schema.
pub const SCHEMA_LINE: &str = "#:schema https://www.openlogix.org/schemas/logix-debug-v1.json\n";

pub struct EditDebugFile;

impl EngineTool for EditDebugFile {
    const NAME: &'static str = "edit_debug_file";
    const DESCRIPTION: &'static str = "Reads and edits a debug file's text (debug.toml, \
        schemas/logix-debug-v1.json), keeping its comments, layout and the settings the \
        operations don't touch. Give the text (absent or empty for a new file, which starts \
        with the #:schema line) and operations, applied in order, each an object with its \
        op: set_clock (clock: a top-level port such as clk, or an internal net's path from \
        the top module; empty removes it); set_clock_mhz (mhz, absent to remove it: needed \
        for an internal clock or a clock pin the board doesn't describe); set_uplink \
        (resource: the board's UART by its resource name, or tx and rx: FPGA pins, such as a \
        USB serial adapter's; neither for the board's first UART; baud, absent for the \
        default, 115200); set_watch and set_drive (nets: the paths to watch or drive: \
        entries of other nets go, those already there keep their name, format, color and \
        comments, new ones are added; entries naming a list of nets stay); set_test_points \
        (test_points: [{net, pins}], one pin per bit, the most significant first, \"\" for a \
        bit left off; the same rules); drop_net_lists (net_lists: [{section, nets}]: the \
        entries naming exactly these lists go); set_layout (layout: the debug panel's \
        saveDebugLayout payload, passed through as it is: watch and drive names in the \
        panel's order, refresh_ms, window_s, formats and colors); set_panel (refresh_ms, \
        window_s: the panel's read rate and chart span; absent ones are removed). It first \
        takes out what check_debug_file's cleaned does (lines that aren't TOML, settings \
        the engine refuses), said in removed; a text with nothing readable is refused, so \
        a host never overwrites it unasked. It returns the new text, for the host to \
        write, changed, problem (why a debug build would still refuse it, without the \
        design, as check_debug_file says) and what the file says: clock, clock_mhz, \
        uplink, the watched, driven and test point nets, the net lists, panel and \
        has_nets. Without operations it only reads the file. It writes no files.";
    const READ_ONLY: bool = true;
    type Input = EditDebugFileInput;
    type Output = EditDebugFileOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditDebugFileInput {
    /// The debug file's text; absent or empty for a new file.
    #[serde(default)]
    pub text: Option<String>,
    /// What to change, applied in order; none to only read the file.
    #[serde(default)]
    pub operations: Vec<Operation>,
}

/// One change to the debug file.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Sets the debugger's clock: a port of the top module by its name
    /// (clk), or an internal net by its path from the top module
    /// (main.u_pll.clk_out). Empty removes it.
    SetClock { clock: String },
    /// Sets the clock's frequency in MHz (above 0, at most 1000), written
    /// as an integer when it's whole; absent removes it, so a board clock
    /// pin's frequency comes from the board.
    SetClockMhz {
        #[serde(default)]
        mhz: Option<f64>,
    },
    /// Sets the uplink, the debugger's UART to the computer: resource (the
    /// board's UART by its resource name, from list_nets' uarts), or tx and
    /// rx (FPGA pins), or neither for the board's first UART; and baud
    /// (absent for the default, 115200). It replaces all four, keeping the
    /// uplink's other keys and comments.
    SetUplink {
        #[serde(default)]
        resource: Option<String>,
        #[serde(default)]
        tx: Option<String>,
        #[serde(default)]
        rx: Option<String>,
        #[serde(default)]
        baud: Option<u32>,
    },
    /// Sets the watched nets, by path. Entries of a net not given go, those
    /// of a net given keep their name, format, color and comments, and a
    /// new net gets an entry at the end. Entries naming a list of nets stay
    /// (drop_net_lists takes them out).
    SetWatch { nets: Vec<String> },
    /// Sets the driven nets, by path, as set_watch does the watched ones.
    SetDrive { nets: Vec<String> },
    /// Sets the test points, as set_watch does the watched nets: an entry
    /// kept keeps its name, io_standard and comments and gets its pins.
    SetTestPoints { test_points: Vec<TestPointPins> },
    /// Takes out the entries naming exactly these lists of nets.
    DropNetLists { net_lists: Vec<NetList> },
    /// Writes the debug panel's layout: its saveDebugLayout payload,
    /// passed through as it is.
    SetLayout { layout: Layout },
    /// Sets [panel]: the panel's read rate and chart span. Absent ones are
    /// removed, and [panel] goes when it's empty.
    SetPanel {
        #[serde(default)]
        refresh_ms: Option<u32>,
        #[serde(default)]
        window_s: Option<u32>,
    },
}

/// A test point: one net and its FPGA pins.
#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestPointPins {
    /// The net's path, such as main.state.
    pub net: String,
    /// Its pins, one per bit, the most significant first; "" for a bit
    /// left off. Empty when the file gives none yet.
    pub pins: Vec<String>,
}

/// The sections of a debug file that name nets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Watch,
    Drive,
    TestPoint,
}

impl Section {
    pub fn key(self) -> &'static str {
        match self {
            Section::Watch => "watch",
            Section::Drive => "drive",
            Section::TestPoint => "test_point",
        }
    }
}

/// An entry naming a list of nets (net = ["main.a", "main.b"]), which
/// shows as one value.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NetList {
    /// Its section: watch, drive or test_point.
    pub section: Section,
    /// Its nets, in order.
    pub nets: Vec<String>,
}

/// The debug panel's layout, as its saveDebugLayout gives it.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct Layout {
    /// The watch rows by name (an entry's name, else its net), in the
    /// panel's order. Entries not listed keep their order after them.
    #[serde(default)]
    pub watch: Vec<String>,
    /// The drive rows by name, in the panel's order.
    #[serde(default)]
    pub drive: Vec<String>,
    /// The read rate, in milliseconds between reads; absent leaves it.
    #[serde(default, alias = "refreshMs")]
    pub refresh_ms: Option<u32>,
    /// The chart's span, in seconds; absent leaves it.
    #[serde(default, alias = "windowS")]
    pub window_s: Option<u32>,
    /// The listed rows' formats by name. Given, a listed row not in it
    /// loses its format (the default); absent, formats stay.
    #[serde(default)]
    pub formats: Option<BTreeMap<String, ValueFormat>>,
    /// The listed rows' colors by name, as formats.
    #[serde(default)]
    pub colors: Option<BTreeMap<String, RowColor>>,
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct EditDebugFileOutput {
    /// The new text, for the host to write; empty for a new file nothing
    /// was written to.
    pub text: String,
    /// Whether text differs from the text given.
    pub changed: bool,
    /// What was taken out of the text given before the operations (lines
    /// that aren't TOML, settings the engine refuses), for people, as
    /// check_debug_file's removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Why a debug build would refuse text, in one line, without the
    /// design (check_debug_file with the design says more); omitted when
    /// it's fine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// What the file says.
    #[serde(flatten)]
    pub contents: Contents,
}

/// What a debug file says, as a net picker shows it.
#[derive(Debug, Default, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Contents {
    /// The clock; omitted when there's none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<String>,
    /// The clock's frequency in MHz; omitted when there's none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_mhz: Option<f64>,
    /// The uplink's UART and baud rate.
    pub uplink: UplinkChoice,
    /// The watched nets, by path (entries of one net, in order).
    pub watch: Vec<String>,
    /// The driven nets, by path (entries of one net, in order).
    pub drive: Vec<String>,
    /// The test points (entries of one net, in order).
    pub test_points: Vec<TestPointPins>,
    /// The entries naming a list of nets.
    pub net_lists: Vec<NetList>,
    /// [panel]'s settings.
    pub panel: PanelChoice,
    /// Whether any entry names nets, net lists included.
    pub has_nets: bool,
}

/// The uplink's settings; all omitted for the board's first UART at the
/// default baud rate.
#[derive(Debug, Default, Clone, PartialEq, Serialize, JsonSchema)]
pub struct UplinkChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baud: Option<u32>,
}

/// [panel]'s settings; omitted ones aren't in the file.
#[derive(Debug, Default, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PanelChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_s: Option<u32>,
}

pub fn run(input: EditDebugFileInput) -> Result<EditDebugFileOutput, ToolError> {
    edit(input.text.as_deref(), &input.operations)
}

/// The text with the operations applied.
pub fn edit(
    text: Option<&str>,
    operations: &[Operation],
) -> Result<EditDebugFileOutput, ToolError> {
    let given = text.unwrap_or("");
    let fresh = given.trim().is_empty();
    let (mut doc, mut removed) = if fresh {
        (DocumentMut::new(), Vec::new())
    } else {
        match given.parse::<DocumentMut>() {
            Ok(doc) => (doc, Vec::new()),
            Err(e) => salvage(given).ok_or_else(|| {
                ToolError::new(
                    Category::Design,
                    format!(
                        "The debug file isn't valid TOML, and too little of it reads to edit it: {}",
                        e.message().trim_end_matches('.')
                    ),
                )
                .with_action(
                    ActionCode::FixDebugFile,
                    "Fix the file by hand, or give an empty text to start a new one in its place.",
                )
                .for_people("Fix the file by hand, or start a new one in its place.")
                .with_data("setting", "file")
            })?,
        }
    };
    removed.extend(clean(&mut doc));
    for (i, op) in operations.iter().enumerate() {
        apply(&mut doc, op).map_err(|why| {
            ToolError::request(format!("operations[{i}] ({}): {why}", op_name(op)))
        })?;
    }
    let body = doc.to_string();
    // A new file starts with the schema line (as a document's only line,
    // toml_edit would keep it after the values).
    let new_text = if fresh {
        if body.trim().is_empty() {
            String::new()
        } else {
            format!("{SCHEMA_LINE}{body}")
        }
    } else {
        body
    };
    let problem = (!new_text.trim().is_empty())
        .then(|| config::parse(&new_text).err())
        .flatten();
    Ok(EditDebugFileOutput {
        changed: new_text != given,
        contents: contents(&doc),
        text: new_text,
        removed,
        problem,
    })
}

fn op_name(op: &Operation) -> &'static str {
    match op {
        Operation::SetClock { .. } => "set_clock",
        Operation::SetClockMhz { .. } => "set_clock_mhz",
        Operation::SetUplink { .. } => "set_uplink",
        Operation::SetWatch { .. } => "set_watch",
        Operation::SetDrive { .. } => "set_drive",
        Operation::SetTestPoints { .. } => "set_test_points",
        Operation::DropNetLists { .. } => "drop_net_lists",
        Operation::SetLayout { .. } => "set_layout",
        Operation::SetPanel { .. } => "set_panel",
    }
}

/// A non-empty, trimmed text, or None.
fn given(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn check_paths(nets: &[String]) -> Result<(), String> {
    match nets.iter().find(|n| n.trim().is_empty()) {
        Some(_) => Err("a net's path is empty.".into()),
        None => Ok(()),
    }
}

fn apply(doc: &mut DocumentMut, op: &Operation) -> Result<(), String> {
    match op {
        Operation::SetClock { clock } => {
            let clock = clock.trim();
            if clock.is_empty() {
                doc.remove("clock");
            } else {
                doc["clock"] = value(clock);
            }
        }
        Operation::SetClockMhz { mhz } => match mhz {
            Some(mhz) => {
                if !(*mhz > 0.0 && *mhz <= 1000.0) {
                    return Err(format!(
                        "{mhz} isn't a clock frequency: give the MHz, above 0 and at most 1000."
                    ));
                }
                // Whole numbers as integers (12, not 12.0), as people write them.
                doc["clock_mhz"] = if mhz.fract() == 0.0 {
                    value(*mhz as i64)
                } else {
                    value(*mhz)
                };
            }
            None => {
                doc.remove("clock_mhz");
            }
        },
        Operation::SetUplink {
            resource,
            tx,
            rx,
            baud,
        } => {
            let (resource, tx, rx) = (given(resource), given(tx), given(rx));
            let pins = match (tx, rx) {
                (Some(tx), Some(rx)) => Some((tx, rx)),
                (None, None) => None,
                _ => return Err("give both tx and rx, or neither.".into()),
            };
            if resource.is_some() && pins.is_some() {
                return Err("give resource, or tx and rx, not both.".into());
            }
            if let Some((tx, rx)) = pins
                && tx == rx
            {
                return Err("tx and rx are the same pin.".into());
            }
            if *baud == Some(0) {
                return Err("baud must be above 0.".into());
            }
            set_uplink(doc, resource, pins, *baud);
        }
        Operation::SetWatch { nets } => {
            check_paths(nets)?;
            set_nets(doc, "watch", nets);
        }
        Operation::SetDrive { nets } => {
            check_paths(nets)?;
            set_nets(doc, "drive", nets);
        }
        Operation::SetTestPoints { test_points } => {
            for tp in test_points {
                check_paths(std::slice::from_ref(&tp.net))?;
                if tp.pins.iter().all(|p| p.trim().is_empty()) {
                    return Err(format!("test point {} has no pins.", tp.net));
                }
            }
            set_test_points(doc, test_points);
        }
        Operation::DropNetLists { net_lists } => drop_net_lists(doc, net_lists),
        Operation::SetLayout { layout } => set_layout(doc, layout)?,
        Operation::SetPanel {
            refresh_ms,
            window_s,
        } => {
            for (key, v) in [("refresh_ms", refresh_ms), ("window_s", window_s)] {
                if *v == Some(0) {
                    return Err(format!("{key} must be above 0."));
                }
            }
            set_panel(doc, "refresh_ms", *refresh_ms, true);
            set_panel(doc, "window_s", *window_s, true);
        }
    }
    Ok(())
}

/// Writes the uplink's UART and baud rate into the file's uplink, inline or
/// a table, keeping its other keys and comments; a new inline one when
/// there's none.
fn set_uplink(
    doc: &mut DocumentMut,
    resource: Option<&str>,
    pins: Option<(&str, &str)>,
    baud: Option<u32>,
) {
    if !doc.get("uplink").is_some_and(Item::is_table_like) {
        let mut up = InlineTable::new();
        up.insert("kind", "uart".into());
        doc["uplink"] = value(up);
    }
    let Some(up) = doc["uplink"].as_table_like_mut() else {
        return;
    };
    if up.get("kind").and_then(Item::as_str) != Some("uart") {
        up.insert("kind", value("uart"));
    }
    let mut set = |key: &str, v: Option<&str>| match v {
        Some(v) => {
            if up.get(key).and_then(Item::as_str) != Some(v) {
                up.insert(key, value(v));
            }
        }
        None => {
            up.remove(key);
        }
    };
    set("resource", resource);
    set("tx", pins.map(|p| p.0));
    set("rx", pins.map(|p| p.1));
    match baud {
        Some(b) => {
            if up.get("baud").and_then(Item::as_integer) != Some(i64::from(b)) {
                up.insert("baud", value(i64::from(b)));
            }
        }
        None => {
            up.remove("baud");
        }
    }
}

/// Sets or removes one of [panel]'s keys; `remove` says whether None
/// removes it (set_panel) or leaves it (set_layout). [panel] goes when
/// it's left empty.
fn set_panel(doc: &mut DocumentMut, key: &str, v: Option<u32>, remove: bool) {
    match v {
        Some(v) => {
            if !doc.get("panel").is_some_and(Item::is_table_like) {
                doc["panel"] = Item::Table(Table::new());
            }
            if let Some(panel) = doc["panel"].as_table_like_mut()
                && panel.get(key).and_then(Item::as_integer) != Some(i64::from(v))
            {
                panel.insert(key, value(i64::from(v)));
            }
        }
        None if remove => {
            if let Some(panel) = doc.get_mut("panel").and_then(Item::as_table_like_mut) {
                panel.remove(key);
                if panel.is_empty() {
                    doc.remove("panel");
                }
            }
        }
        None => {}
    }
}

/// An entry's net: one net, or a list of them.
enum Net {
    One(String),
    List(Vec<String>),
}

fn net_of(t: &Table) -> Option<Net> {
    let net = t.get("net")?;
    if let Some(one) = net.as_str() {
        return Some(Net::One(one.to_string()));
    }
    let arr = net.as_array()?;
    let nets: Vec<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    (nets.len() == arr.len() && !nets.is_empty()).then_some(Net::List(nets))
}

/// A test point's pins: one pin, or a list, most significant bit first.
fn pins_of(pin: &Item) -> Vec<String> {
    match pin.as_str() {
        Some(one) => vec![one.to_string()],
        None => pin
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Removes the entries naming one of these net lists.
fn drop_net_lists(doc: &mut DocumentMut, lists: &[NetList]) {
    for section in [Section::Watch, Section::Drive, Section::TestPoint] {
        let key = section.key();
        let Some(arr) = doc.get(key).and_then(Item::as_array_of_tables) else {
            continue;
        };
        let mut kept = ArrayOfTables::new();
        let mut dropped = false;
        for t in arr.iter() {
            let drop = matches!(net_of(t), Some(Net::List(nets))
                if lists.iter().any(|l| l.section == section && l.nets == nets));
            if drop {
                dropped = true;
            } else {
                kept.push(t.clone());
            }
        }
        if !dropped {
            continue;
        }
        if kept.is_empty() {
            doc.remove(key);
        } else {
            doc[key] = Item::ArrayOfTables(kept);
        }
    }
}

/// Keeps the entries whose net is still chosen (and those with a net
/// list), then adds an entry per new net.
fn set_nets(doc: &mut DocumentMut, key: &str, chosen: &[String]) {
    let mut kept = ArrayOfTables::new();
    let mut have: Vec<String> = Vec::new();
    let mut same = true;
    if let Some(arr) = doc.get(key).and_then(Item::as_array_of_tables) {
        for t in arr.iter() {
            match t.get("net").and_then(Item::as_str) {
                Some(n) if chosen.iter().any(|c| c.trim() == n) => {
                    have.push(n.to_string());
                    kept.push(t.clone());
                }
                Some(_) => same = false,
                None => kept.push(t.clone()),
            }
        }
    }
    for net in chosen {
        let net = net.trim();
        if !have.iter().any(|h| h == net) {
            let mut t = Table::new();
            t["net"] = value(net);
            kept.push(t);
            have.push(net.to_string());
            same = false;
        }
    }
    if same {
        return;
    }
    if kept.is_empty() {
        doc.remove(key);
    } else {
        doc[key] = Item::ArrayOfTables(kept);
    }
}

/// A test point's pins as TOML: a string for one, a list for several.
fn pin_value(pins: &[String]) -> Item {
    if let [one] = pins {
        value(one.trim())
    } else {
        let mut a = toml_edit::Array::new();
        for p in pins {
            a.push(p.trim());
        }
        value(a)
    }
}

/// set_nets for [[test_point]]: an entry whose net is still a test point
/// keeps its other keys (name, io_standard, comments) and gets its pins;
/// an entry with a net list stays as it is.
fn set_test_points(doc: &mut DocumentMut, chosen: &[TestPointPins]) {
    let mut kept = ArrayOfTables::new();
    let mut have: Vec<&str> = Vec::new();
    if let Some(arr) = doc.get("test_point").and_then(Item::as_array_of_tables) {
        for t in arr.iter() {
            match t.get("net").and_then(Item::as_str) {
                Some(n) => {
                    if let Some(tp) = chosen.iter().find(|c| c.net.trim() == n) {
                        let mut t = t.clone();
                        let pins = t.get("pin").map(pins_of);
                        let wanted: Vec<String> =
                            tp.pins.iter().map(|p| p.trim().to_string()).collect();
                        if pins.as_ref() != Some(&wanted) {
                            t["pin"] = pin_value(&tp.pins);
                        }
                        have.push(tp.net.trim());
                        kept.push(t);
                    }
                }
                None => kept.push(t.clone()),
            }
        }
    }
    for tp in chosen {
        if !have.contains(&tp.net.trim()) {
            let mut t = Table::new();
            t["net"] = value(tp.net.trim());
            t["pin"] = pin_value(&tp.pins);
            kept.push(t);
            have.push(tp.net.trim());
        }
    }
    let before = doc
        .get("test_point")
        .map(|i| i.to_string())
        .unwrap_or_default();
    let after = Item::ArrayOfTables(kept.clone()).to_string();
    if before == after && doc.get("test_point").is_some() == !kept.is_empty() {
        return;
    }
    if kept.is_empty() {
        doc.remove("test_point");
    } else {
        doc["test_point"] = Item::ArrayOfTables(kept);
    }
}

/// The debug panel's layout written in: the [[watch]] and [[drive]]
/// entries in the panel's order (by their name, else their net; entries it
/// didn't list keep their order after the listed ones), each kept as it is,
/// and [panel]'s refresh_ms and window_s. With formats or colors (the
/// panel's rows by name, each with its format or color), each listed entry
/// gets that value and the other entries the panel lists lose theirs (the
/// panel lists every row whose value isn't the default); without them,
/// formats and colors stay as they are.
fn set_layout(doc: &mut DocumentMut, layout: &Layout) -> Result<(), String> {
    for (key, v) in [
        ("refresh_ms", layout.refresh_ms),
        ("window_s", layout.window_s),
    ] {
        if v == Some(0) {
            return Err(format!("layout.{key} must be above 0."));
        }
    }
    reorder(doc, "watch", &layout.watch);
    reorder(doc, "drive", &layout.drive);
    let formats = layout.formats.as_ref().map(|m| {
        m.iter()
            .map(|(k, v)| (k.clone(), v.as_str().to_string()))
            .collect::<BTreeMap<_, _>>()
    });
    let colors = layout.colors.as_ref().map(|m| {
        m.iter()
            .map(|(k, v)| (k.clone(), v.as_str().to_string()))
            .collect::<BTreeMap<_, _>>()
    });
    for (key, shown) in [("watch", &layout.watch), ("drive", &layout.drive)] {
        for (field, values) in [("format", &formats), ("color", &colors)] {
            if let Some(values) = values {
                set_field(doc, key, shown, field, values);
            }
        }
    }
    set_panel(doc, "refresh_ms", layout.refresh_ms, false);
    set_panel(doc, "window_s", layout.window_s, false);
    Ok(())
}

/// The name the panel shows an entry by: its name, else its net.
fn entry_name(t: &Table) -> Option<&str> {
    t.get("name")
        .and_then(Item::as_str)
        .or_else(|| t.get("net").and_then(Item::as_str))
}

/// Sets `field` on the entries of `key` the panel shows (by name, in
/// `shown`) to their value in `values`, removing it from those without one.
fn set_field(
    doc: &mut DocumentMut,
    key: &str,
    shown: &[String],
    field: &str,
    values: &BTreeMap<String, String>,
) {
    let Some(arr) = doc.get_mut(key).and_then(Item::as_array_of_tables_mut) else {
        return;
    };
    for t in arr.iter_mut() {
        let Some(name) = entry_name(t).map(str::to_string) else {
            continue;
        };
        if !shown.contains(&name) {
            continue;
        }
        match values.get(&name) {
            Some(v) if t.get(field).and_then(Item::as_str) != Some(v.as_str()) => {
                t[field] = value(v.as_str());
            }
            Some(_) => {}
            None => {
                t.remove(field);
            }
        }
    }
}

/// Puts the entries of `key` in the order of `names`.
fn reorder(doc: &mut DocumentMut, key: &str, names: &[String]) {
    let Some(arr) = doc.get(key).and_then(Item::as_array_of_tables) else {
        return;
    };
    let tables: Vec<Table> = arr.iter().cloned().collect();
    let rank = |t: &Table| {
        entry_name(t)
            .and_then(|n| names.iter().position(|x| x == n))
            .unwrap_or(names.len())
    };
    let mut order: Vec<usize> = (0..tables.len()).collect();
    // Stable: unlisted entries keep their order, after the listed ones.
    order.sort_by_key(|&i| rank(&tables[i]));
    if order.iter().enumerate().all(|(i, &j)| i == j) {
        return;
    }
    // toml_edit writes tables by their place in the document, so the
    // entries trade places: each takes the place of the one it replaces.
    let places: Vec<Option<isize>> = tables.iter().map(Table::position).collect();
    let mut out = ArrayOfTables::new();
    for (place, i) in places.into_iter().zip(order) {
        let mut t = tables[i].clone();
        t.set_position(place);
        out.push(t);
    }
    doc[key] = Item::ArrayOfTables(out);
}

/// What the (cleaned) document says.
fn contents(doc: &DocumentMut) -> Contents {
    let mut net_lists = Vec::new();
    let mut entries = 0;
    let mut nets = |section: Section, net_lists: &mut Vec<NetList>| -> Vec<(String, &Table)> {
        let Some(arr) = doc.get(section.key()).and_then(Item::as_array_of_tables) else {
            return Vec::new();
        };
        entries += arr.len();
        let mut single = Vec::new();
        for t in arr.iter() {
            match net_of(t) {
                Some(Net::One(n)) => single.push((n, t)),
                Some(Net::List(nets)) => net_lists.push(NetList { section, nets }),
                None => {}
            }
        }
        single
    };
    let watch = nets(Section::Watch, &mut net_lists)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let drive = nets(Section::Drive, &mut net_lists)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let test_points = nets(Section::TestPoint, &mut net_lists)
        .into_iter()
        .map(|(net, t)| TestPointPins {
            net,
            pins: t.get("pin").map(pins_of).unwrap_or_default(),
        })
        .collect();
    let text_of = |item: Option<&Item>, key: &str| {
        item.and_then(|i| i.get(key))
            .and_then(Item::as_str)
            .map(str::to_string)
    };
    let number = |item: Option<&Item>, key: &str| {
        item.and_then(|i| i.get(key))
            .and_then(Item::as_integer)
            .and_then(|n| u32::try_from(n).ok())
    };
    let uplink = doc.get("uplink");
    let panel = doc.get("panel");
    Contents {
        clock: text_of(Some(doc.as_item()), "clock"),
        clock_mhz: doc
            .get("clock_mhz")
            .and_then(|i| i.as_float().or_else(|| i.as_integer().map(|n| n as f64))),
        uplink: UplinkChoice {
            resource: text_of(uplink, "resource"),
            tx: text_of(uplink, "tx"),
            rx: text_of(uplink, "rx"),
            baud: number(uplink, "baud"),
        },
        watch,
        drive,
        test_points,
        net_lists,
        panel: PanelChoice {
            refresh_ms: number(panel, "refresh_ms"),
            window_s: number(panel, "window_s"),
        },
        has_nets: entries > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn ops(json: serde_json::Value) -> Vec<Operation> {
        serde_json::from_value(json).unwrap()
    }

    fn run(text: Option<&str>, json: serde_json::Value) -> EditDebugFileOutput {
        edit(text, &ops(json)).unwrap()
    }

    fn uart(resource: &str) -> serde_json::Value {
        serde_json::json!({"op": "set_uplink", "resource": resource, "baud": 115200})
    }

    #[test]
    fn a_new_file_has_the_schema_line_and_the_uart() {
        let out = run(
            None,
            serde_json::json!([
                {"op": "set_clock", "clock": "clk"},
                uart("uart"),
                {"op": "set_watch", "nets": ["main.count"]},
                {"op": "set_drive", "nets": ["main.led"]},
            ]),
        );
        assert!(out.text.starts_with(SCHEMA_LINE), "{}", out.text);
        assert!(
            out.text
                .contains("uplink = { kind = \"uart\", resource = \"uart\", baud = 115200 }"),
            "{}",
            out.text
        );
        assert!(out.changed && out.problem.is_none(), "{:?}", out.problem);
        let c = &out.contents;
        assert_eq!(c.clock.as_deref(), Some("clk"));
        assert_eq!(c.watch, s(&["main.count"]));
        assert_eq!(c.drive, s(&["main.led"]));
        assert_eq!(c.uplink.resource.as_deref(), Some("uart"));
        assert_eq!(c.uplink.baud, Some(115200));
        assert!(c.has_nets);
    }

    #[test]
    fn no_text_and_no_operations_is_an_empty_file() {
        let out = run(None, serde_json::json!([]));
        assert_eq!(out.text, "");
        assert!(!out.changed && out.problem.is_none());
        assert_eq!(out.contents, Contents::default());
        let out = run(Some("  \n"), serde_json::json!([]));
        assert!(out.changed && out.text.is_empty());
    }

    #[test]
    fn without_operations_it_reads_the_file() {
        let text = "clock = \"clk\"\nclock_mhz = 12\nuplink = { kind = \"uart\", tx = \"1\", rx = \"2\" }\n\n[[watch]]\nnet = \"main.a\"\n\n[[test_point]]\nnet = \"main.b\"\npin = [\"3\", \"\"]\n\n[panel]\nrefresh_ms = 100\n";
        let out = run(Some(text), serde_json::json!([]));
        assert_eq!(out.text, text);
        assert!(!out.changed && out.problem.is_none(), "{:?}", out.problem);
        let c = out.contents;
        assert_eq!(c.clock_mhz, Some(12.0));
        assert_eq!(c.uplink.tx.as_deref(), Some("1"));
        assert_eq!(c.uplink.rx.as_deref(), Some("2"));
        assert_eq!(
            c.test_points,
            vec![TestPointPins {
                net: "main.b".into(),
                pins: s(&["3", ""])
            }]
        );
        assert_eq!(c.panel.refresh_ms, Some(100));
        assert_eq!(c.panel.window_s, None);
    }

    #[test]
    fn without_a_uart_or_pins_the_engine_picks_the_first_uart() {
        let old = "clock = \"clk\"\nuplink = { kind = \"uart\", resource = \"uart\" }\n";
        let out = run(
            Some(old),
            serde_json::json!([{"op": "set_uplink", "baud": 115200}]),
        );
        assert!(
            out.text
                .contains("uplink = { kind = \"uart\", baud = 115200 }"),
            "{}",
            out.text
        );
        assert_eq!(out.contents.uplink.resource, None);
    }

    #[test]
    fn comments_and_other_settings_stay() {
        let old = "# My debug setup\nclock = \"clk\"\nuplink = { kind = \"uart\", resource = \"uart2\" }\n\n\
                   [[watch]]\n# the counter\nname = \"counter\"\nnet = \"main.count\"\nformat = \"dec\"\n\n\
                   [[watch]]\nnet = \"main.old\"\n\n[[watch]]\nname = \"bus\"\nnet = [\"main.a\", \"main.b\"]\n";
        let out = run(
            Some(old),
            serde_json::json!([
                {"op": "set_uplink", "resource": "uart2"},
                {"op": "set_watch", "nets": ["main.count", "main.new"]},
            ]),
        );
        let text = &out.text;
        assert!(text.contains("# My debug setup"));
        assert!(text.contains("# the counter"));
        assert!(text.contains("format = \"dec\""));
        assert!(
            text.contains("uplink = { kind = \"uart\", resource = \"uart2\" }"),
            "{text}"
        );
        assert!(!text.contains("main.old"));
        assert!(
            text.contains("[\"main.a\", \"main.b\"]"),
            "a net list stays"
        );
        assert!(!text.contains("[[drive]]"));
        assert_eq!(out.contents.watch, s(&["main.count", "main.new"]));
        assert_eq!(
            out.contents.net_lists,
            vec![NetList {
                section: Section::Watch,
                nets: s(&["main.a", "main.b"])
            }]
        );
    }

    #[test]
    fn the_settings_round_trip() {
        let out = run(
            None,
            serde_json::json!([
                {"op": "set_clock", "clock": "main.u_pll.clk_out"},
                {"op": "set_clock_mhz", "mhz": 48.0},
                {"op": "set_uplink", "tx": "31", "rx": "32", "baud": 1_000_000},
                {"op": "set_watch", "nets": ["main.x"]},
            ]),
        );
        assert!(out.text.contains("clock_mhz = 48\n"), "{}", out.text);
        assert!(
            out.text
                .contains("uplink = { kind = \"uart\", tx = \"31\", rx = \"32\", baud = 1000000 }"),
            "{}",
            out.text
        );
        assert_eq!(out.contents.clock_mhz, Some(48.0));
        // Back to the board's UART and clock pin, at the default rate.
        let back = run(
            Some(&out.text),
            serde_json::json!([
                {"op": "set_clock", "clock": "clk"},
                {"op": "set_clock_mhz"},
                {"op": "set_uplink", "resource": "uart"},
            ]),
        );
        assert!(
            !back.text.contains("clock_mhz")
                && !back.text.contains("tx")
                && !back.text.contains("baud"),
            "{}",
            back.text
        );
        assert_eq!(
            back.contents.uplink,
            UplinkChoice {
                resource: Some("uart".into()),
                ..UplinkChoice::default()
            }
        );
        // A fraction stays one, and an empty clock goes.
        let odd = run(
            Some(&back.text),
            serde_json::json!([
                {"op": "set_clock_mhz", "mhz": 25.175},
                {"op": "set_clock", "clock": ""},
            ]),
        );
        assert_eq!(odd.contents.clock_mhz, Some(25.175));
        assert_eq!(odd.contents.clock, None);
        assert!(odd.problem.unwrap().contains("clock"));
    }

    #[test]
    fn an_uplink_table_keeps_its_comments() {
        let old =
            "clock = \"clk\"\n\n[uplink]\n# the adapter\nkind = \"uart\"\ntx = \"1\"\nrx = \"2\"\n";
        let out = run(
            Some(old),
            serde_json::json!([{"op": "set_uplink", "tx": "3", "rx": "4", "baud": 115200}]),
        );
        assert!(
            out.text.contains(
                "[uplink]\n# the adapter\nkind = \"uart\"\ntx = \"3\"\nrx = \"4\"\nbaud = 115200\n"
            ),
            "{}",
            out.text
        );
    }

    #[test]
    fn bad_operations_are_refused() {
        for (op, why) in [
            (
                serde_json::json!({"op": "set_uplink", "tx": "1"}),
                "both tx and rx",
            ),
            (
                serde_json::json!({"op": "set_uplink", "resource": "u", "tx": "1", "rx": "2"}),
                "not both",
            ),
            (
                serde_json::json!({"op": "set_uplink", "tx": "1", "rx": "1"}),
                "same pin",
            ),
            (
                serde_json::json!({"op": "set_uplink", "baud": 0}),
                "above 0",
            ),
            (
                serde_json::json!({"op": "set_clock_mhz", "mhz": 0}),
                "isn't a clock frequency",
            ),
            (
                serde_json::json!({"op": "set_clock_mhz", "mhz": 2000}),
                "isn't a clock frequency",
            ),
            (
                serde_json::json!({"op": "set_watch", "nets": [" "]}),
                "empty",
            ),
            (
                serde_json::json!({"op": "set_test_points", "test_points": [{"net": "main.a", "pins": [""]}]}),
                "no pins",
            ),
            (
                serde_json::json!({"op": "set_panel", "refresh_ms": 0}),
                "above 0",
            ),
            (
                serde_json::json!({"op": "set_layout", "layout": {"window_s": 0}}),
                "above 0",
            ),
        ] {
            let err = edit(Some("clock = \"clk\"\n"), &ops(serde_json::json!([op]))).unwrap_err();
            assert_eq!(err.category, Category::Request);
            assert!(err.message.contains(why), "{}", err.message);
            assert!(
                err.message.starts_with("operations[0] ("),
                "{}",
                err.message
            );
        }
        // Unknown operations and fields aren't operations.
        assert!(
            serde_json::from_value::<Vec<Operation>>(serde_json::json!([{"op": "set_speed"}]))
                .is_err()
        );
        assert!(
            serde_json::from_value::<Vec<Operation>>(
                serde_json::json!([{"op": "set_clock", "clock": "c", "speed": 1}])
            )
            .is_err()
        );
        // A layout's format or color must be one the panel knows.
        assert!(
            serde_json::from_value::<Vec<Operation>>(serde_json::json!([
                {"op": "set_layout", "layout": {"formats": {"a": "octal"}}}
            ]))
            .is_err()
        );
    }

    fn tp(net: &str, pins: &[&str]) -> serde_json::Value {
        serde_json::json!({"net": net, "pins": pins})
    }

    #[test]
    fn test_points_round_trip() {
        let out = run(
            None,
            serde_json::json!([
                {"op": "set_clock", "clock": "clk"},
                {"op": "set_uplink"},
                {"op": "set_test_points", "test_points": [
                    tp("main.done", &["2"]),
                    tp("main.state", &["44", "45"]),
                    tp("main.count", &["46", ""]),
                ]},
            ]),
        );
        let text = &out.text;
        assert!(
            text.contains("[[test_point]]\nnet = \"main.done\"\npin = \"2\"\n"),
            "one pin is a string: {text}"
        );
        assert!(text.contains("pin = [\"44\", \"45\"]"), "{text}");
        assert!(text.contains("pin = [\"46\", \"\"]"), "{text}");
        assert_eq!(out.contents.test_points.len(), 3);
        assert_eq!(out.contents.test_points[2].pins, s(&["46", ""]));
        assert!(
            out.contents.has_nets,
            "test points alone make a debug build"
        );
        assert!(out.problem.is_none(), "{:?}", out.problem);
    }

    #[test]
    fn test_points_keep_their_other_keys() {
        let old = "clock = \"clk\"\n\n[[test_point]]\n# to the scope\nname = \"done\"\n\
                   net = \"main.done\"\npin = \"2\"\nio_standard = \"LVCMOS33\"\n\n\
                   [[test_point]]\nnet = \"main.old\"\npin = \"3\"\n\n\
                   [[test_point]]\nname = \"pair\"\nnet = [\"main.a\", \"main.b\"]\npin = [\"5\", \"6\"]\n";
        let out = run(
            Some(old),
            serde_json::json!([{"op": "set_test_points", "test_points": [tp("main.done", &["7"])]}]),
        );
        let text = &out.text;
        assert!(text.contains("# to the scope"), "{text}");
        assert!(text.contains("name = \"done\""));
        assert!(text.contains("io_standard = \"LVCMOS33\""));
        assert!(text.contains("pin = \"7\""), "{text}");
        assert!(!text.contains("main.old"));
        assert!(
            text.contains("[\"main.a\", \"main.b\"]"),
            "a net list stays"
        );
        // Unchanged pins are no edit.
        let same = run(
            Some(old),
            serde_json::json!([{"op": "set_test_points", "test_points": [
                tp("main.done", &["2"]), tp("main.old", &["3"])
            ]}]),
        );
        assert_eq!(same.text, old);
        assert!(!same.changed);
        // No test points: the key goes.
        let none = run(
            Some("clock = \"clk\"\n\n[[test_point]]\nnet = \"main.x\"\npin = \"1\"\n"),
            serde_json::json!([{"op": "set_test_points", "test_points": []}]),
        );
        assert!(!none.text.contains("test_point"), "{}", none.text);
    }

    #[test]
    fn unchanged_nets_are_no_edit() {
        let old = "clock = \"clk\"\n\n[[watch]]\n# keep\nnet = \"main.a\"\n";
        let out = run(
            Some(old),
            serde_json::json!([
                {"op": "set_clock", "clock": "clk"},
                {"op": "set_watch", "nets": ["main.a"]},
                {"op": "set_drive", "nets": []},
            ]),
        );
        assert_eq!(out.text, old);
        assert!(!out.changed);
    }

    #[test]
    fn text_that_isnt_toml_is_salvaged_or_refused() {
        let out = run(
            Some("clock = \"clk\"\nspeed =\n\n[[watch]]\nnet = \"main.a\"\nshade = 1\n"),
            serde_json::json!([]),
        );
        assert_eq!(
            out.removed,
            [
                "line 2, `speed =`, which isn't valid TOML",
                "the unknown setting `shade` of [[watch]] main.a",
            ]
        );
        assert!(out.changed);
        assert_eq!(out.text, "clock = \"clk\"\n\n[[watch]]\nnet = \"main.a\"\n");
        // Nothing readable: refused, so the host doesn't overwrite it.
        let err = edit(Some("clock = "), &[]).unwrap_err();
        assert_eq!(err.category, Category::Design);
        assert_eq!(err.action.unwrap().code, ActionCode::FixDebugFile);
    }

    #[test]
    fn inline_entries_become_tables() {
        let out = run(
            Some("clock = \"clk\"\nwatch = [{ net = \"main.a\" }]\n"),
            serde_json::json!([{"op": "set_watch", "nets": ["main.a", "main.b"]}]),
        );
        assert!(out.removed.is_empty(), "{:?}", out.removed);
        assert_eq!(out.contents.watch, s(&["main.a", "main.b"]));
        assert!(out.text.contains("[[watch]]"), "{}", out.text);
    }

    #[test]
    fn net_lists_are_reported_and_can_be_dropped() {
        let old = "clock = \"clk\"\n\n[[watch]]\nname = \"bus\"\nnet = [\"main.a\", \"main.b\"]\n\n\
                   [[drive]]\nnet = [\"main.c\", \"main.d\"]\nname = \"cd\"\n\n\
                   [[test_point]]\nnet = [\"main.e\", \"main.f\"]\npin = [\"1\", \"2\"]\n";
        let out = run(Some(old), serde_json::json!([]));
        let list = |section: Section, nets: &[&str]| NetList {
            section,
            nets: s(nets),
        };
        assert_eq!(
            out.contents.net_lists,
            vec![
                list(Section::Watch, &["main.a", "main.b"]),
                list(Section::Drive, &["main.c", "main.d"]),
                list(Section::TestPoint, &["main.e", "main.f"]),
            ]
        );
        assert!(out.contents.has_nets && out.removed.is_empty());
        let out = run(
            Some(old),
            serde_json::json!([{"op": "drop_net_lists", "net_lists": [
                {"section": "watch", "nets": ["main.a", "main.b"]},
                {"section": "test_point", "nets": ["main.e", "main.f"]},
            ]}]),
        );
        assert!(
            !out.text.contains("[[watch]]") && !out.text.contains("[[test_point]]"),
            "{}",
            out.text
        );
        assert_eq!(
            out.contents.net_lists,
            vec![list(Section::Drive, &["main.c", "main.d"])]
        );
    }

    const LAID_OUT: &str = r#"#:schema https://www.openlogix.org/schemas/logix-debug-v1.json
clock = "main.clk"

# The counter.
[[watch]]
net = "main.count"
format = "hex"

[[watch]]
name = "LED"
net = "main.led"

[[watch]]
net = "main.btn"

[[drive]]
net = "main.a"

[[drive]]
net = "main.b"
"#;

    fn layout(json: serde_json::Value) -> EditDebugFileOutput {
        run(
            Some(LAID_OUT),
            serde_json::json!([{"op": "set_layout", "layout": json}]),
        )
    }

    #[test]
    fn the_layout_reorders_the_entries_as_they_are() {
        let out = layout(
            serde_json::json!({"watch": ["LED", "main.count"], "drive": ["main.b", "main.a"]}),
        );
        assert_eq!(
            out.contents.watch,
            s(&["main.led", "main.count", "main.btn"])
        );
        assert_eq!(out.contents.drive, s(&["main.b", "main.a"]));
        assert!(
            out.text
                .contains("# The counter.\n[[watch]]\nnet = \"main.count\"\nformat = \"hex\"")
        );
        assert!(!out.text.contains("[panel]"));
    }

    #[test]
    fn the_layout_sets_the_rate_and_span() {
        // As the panel sends it, camelCase aliases taken too.
        let out = layout(serde_json::json!({"refreshMs": 500, "window_s": 30}));
        assert!(
            out.text
                .contains("[panel]\nrefresh_ms = 500\nwindow_s = 30\n"),
            "{}",
            out.text
        );
        assert_eq!(
            out.contents.watch,
            s(&["main.count", "main.led", "main.btn"])
        );
        let again = run(
            Some(&out.text),
            serde_json::json!([{"op": "set_layout", "layout": {"refresh_ms": 500, "window_s": 30}}]),
        );
        assert!(!again.changed);
        let rate = run(
            Some(&out.text),
            serde_json::json!([{"op": "set_layout", "layout": {"refresh_ms": 250}}]),
        );
        assert!(
            rate.text.contains("refresh_ms = 250\nwindow_s = 30"),
            "{}",
            rate.text
        );
        // set_panel replaces both, and removes [panel] when empty.
        let panel = run(
            Some(&rate.text),
            serde_json::json!([{"op": "set_panel", "window_s": 60}]),
        );
        assert!(
            panel.text.contains("[panel]\nwindow_s = 60\n") && !panel.text.contains("refresh_ms"),
            "{}",
            panel.text
        );
        let gone = run(Some(&panel.text), serde_json::json!([{"op": "set_panel"}]));
        assert!(!gone.text.contains("[panel]"), "{}", gone.text);
        assert_eq!(gone.contents.panel, PanelChoice::default());
    }

    #[test]
    fn an_unchanged_layout_is_no_edit() {
        let out = layout(
            serde_json::json!({"watch": ["main.count", "LED", "main.btn"], "drive": ["main.a"]}),
        );
        assert!(!out.changed);
        assert_eq!(out.text, LAID_OUT);
    }

    #[test]
    fn the_layout_sets_formats_and_colors() {
        let payload = serde_json::json!({
            "watch": ["main.count", "LED", "main.btn"],
            "drive": ["main.a"],
            "formats": {"LED": "bin", "main.a": "dec"},
            "colors": {"LED": "magenta"},
        });
        let out = layout(payload.clone());
        let text = &out.text;
        assert!(
            text.contains("# The counter.\n[[watch]]\nnet = \"main.count\"\n\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "name = \"LED\"\nnet = \"main.led\"\nformat = \"bin\"\ncolor = \"magenta\""
            ),
            "{text}"
        );
        assert!(
            text.contains("[[drive]]\nnet = \"main.a\"\nformat = \"dec\""),
            "{text}"
        );
        assert!(text.contains("[[drive]]\nnet = \"main.b\"\n"), "{text}");
        let again = run(
            Some(text),
            serde_json::json!([{"op": "set_layout", "layout": payload}]),
        );
        assert!(!again.changed);
        let bare = run(
            Some(text),
            serde_json::json!([{"op": "set_layout", "layout": {"watch": ["main.count", "LED", "main.btn"], "drive": ["main.a"]}}]),
        );
        assert!(!bare.changed);
    }
}
