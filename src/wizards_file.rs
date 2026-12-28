//! A project's Wizards file (docs/tool-api.md, Wizards, edit_wizards_file):
//! one SystemVerilog file holding a project's Wizard modules, each as the
//! marked block run_wizard makes (wizard_code). It's valid SystemVerilog
//! that builds as it is. A module can be off: its block is then between an
//! `` `ifdef `` on a macro nothing defines and an `` `endif ``, so it stays
//! in the file, with its values, but isn't built. That lets a user keep
//! several modules of the same name (two PLLs, say) and switch between them:
//! at most one module of a name is on, so turning one on turns the others
//! off.
//!
//! The engine writes no files: edit takes the file's text and gives the new
//! text back, and the host writes it where its project model says.
//!
//! ```text
//! `ifdef OPEN_LOGIX_WIZARD_OFF  // Off: this module isn't built.
//! // ---- Begin Open Logix Wizard ----
//! ...
//! // ---- End Open Logix Wizard (#3f9a) ----
//! `endif  // OPEN_LOGIX_WIZARD_OFF
//! ```

use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::errors::ToolError;
use crate::wizard_code::{self, WizardCode};
use crate::wizards::Wizards;

/// The macro an off module's `` `ifdef `` names: nothing defines it.
pub const OFF_MACRO: &str = "OPEN_LOGIX_WIZARD_OFF";
/// The line before an off module's begin line.
const OFF_BEGIN: &str = "`ifdef OPEN_LOGIX_WIZARD_OFF  // Off: this module isn't built.";
/// The line after an off module's end line.
const OFF_END: &str = "`endif  // OPEN_LOGIX_WIZARD_OFF";
/// The lines a new file starts with.
const HEADER: &str = "// This project's Wizard modules, each made by its Wizard (Open Logix Wizards).\n\
// To change a module, open it in its Wizard; a module that is off isn't built.\n";

static OFF_BEGIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*`ifdef\s+OPEN_LOGIX_WIZARD_OFF\b").unwrap());
static OFF_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*`endif\b").unwrap());
static MODULE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*module\s+([A-Za-z_][A-Za-z0-9_$]*)").unwrap());
static PORT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*(input|output|inout)\b\s*(?:wire|reg|logic)?\s*(?:signed\s*)?(\[[^\]]*\])?\s*([A-Za-z_][A-Za-z0-9_$]*)",
    )
    .unwrap()
});

/// What to do to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// Only list its modules; the text comes back unchanged.
    List,
    /// Add block (run_wizard's text) at the end, on: other modules of its
    /// name are turned off.
    Add,
    /// Replace the module at index with block (run_wizard's text, such as
    /// the same Wizard run again with new values). It stays on or off; if
    /// it's on and its name changes, other modules of the new name are
    /// turned off.
    Replace,
    /// Turn the module at index on (on: true; other modules of its name are
    /// turned off) or off (on: false).
    SetOn,
    /// Copy the module at index right after it, off, so the user can change
    /// the copy and switch between the two.
    Duplicate,
    /// Delete the module at index.
    Delete,
}

/// One of the file's modules.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Module {
    /// Its place in the file, counted from 0: the index the next edit
    /// takes. Every edit can change the indexes, so use the latest list.
    pub index: usize,
    /// False when it's off: in the file but not built.
    pub on: bool,
    /// The Verilog module its code makes, such as pll: its module_name
    /// value, or the code's module line.
    pub module_name: String,
    /// The Wizard and its values: find_wizard_code's fields for the block
    /// (first_line and last_line are its begin and end lines, without the
    /// lines that turn it off). Edit it with run_wizard and the replace
    /// operation.
    pub code: WizardCode,
    /// The Wizard's group, such as clocks (get_wizards' groups); empty
    /// when the catalog has no such Wizard.
    pub group: String,
    /// Its values for people, in the Wizard's order: each parameter's
    /// label and its value as text, with its unit or choice label.
    pub values: Vec<ModuleValue>,
    /// Its values in one short line, as the Wizard's summary says, such
    /// as "12 MHz → 48 MHz, SB_PLL40_PAD, Pass through";
    /// for a Wizard without one, every value but the module's name, each
    /// with its label, such as "Width: 8, Depth: 16".
    pub summary: String,
    /// The module's ports, read from its code.
    pub ports: Vec<Port>,
}

/// One of a module's values, for people.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ModuleValue {
    /// The parameter's ID, such as output_mhz.
    pub id: String,
    /// Its label, such as Output frequency (the ID when the catalog has
    /// no such parameter).
    pub label: String,
    /// The value as text, such as 48 MHz or the choice's label.
    pub text: String,
}

/// One port of a module.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Port {
    /// Its name.
    pub name: String,
    /// input, output or inout.
    pub direction: String,
    /// Its width in bits, from its range (1 without one, 0 when the range
    /// isn't plain numbers).
    pub width: u32,
    /// Its range as written, such as [7:0]; empty without one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub range: String,
    /// The comment after it, such as "1 while pressed"; empty without one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// The result of an edit.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Edited {
    /// The file's new text (the same text for list).
    pub text: String,
    /// Its modules, in the file's order.
    pub modules: Vec<Module>,
    /// The modules the edit turned off because another one of their name
    /// was turned on, by their new index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turned_off: Vec<usize>,
}

/// A block in the file, as lines: its begin and end lines (0-based,
/// both included), and the lines that turn it off when it's off.
#[derive(Debug, Clone)]
struct Span {
    code: WizardCode,
    /// The first line that belongs to it: its `ifdef line when off.
    start: usize,
    /// The last line that belongs to it: its `endif line when off.
    end: usize,
    on: bool,
}

/// Splits text into lines without their line ends.
fn lines_of(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.trim_end_matches('\n')
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect()
}

fn spans(lines: &[String]) -> Vec<Span> {
    let text = lines.join("\n");
    wizard_code::find(&text)
        .into_iter()
        .map(|code| {
            let begin = code.first_line - 1;
            let last = code.last_line - 1;
            let off = begin > 0
                && last + 1 < lines.len()
                && OFF_BEGIN_RE.is_match(&lines[begin - 1])
                && OFF_END_RE.is_match(&lines[last + 1]);
            Span {
                start: if off { begin - 1 } else { begin },
                end: if off { last + 1 } else { last },
                on: !off,
                code,
            }
        })
        .collect()
}

/// The block's own lines (begin to end), from a file's lines.
fn block_lines(lines: &[String], s: &Span) -> Vec<String> {
    lines[s.code.first_line - 1..s.code.last_line].to_vec()
}

/// A block's lines as they go in the file: wrapped when off.
fn placed(block: Vec<String>, on: bool) -> Vec<String> {
    if on {
        return block;
    }
    let mut out = vec![OFF_BEGIN.to_string()];
    out.extend(block);
    out.push(OFF_END.to_string());
    out
}

/// The module name of a block: its module_name value, or its code's first
/// module line.
fn module_name(lines: &[String], code: &WizardCode) -> String {
    if let Some(n) = code.parameters.get("module_name").and_then(Value::as_str)
        && !n.is_empty()
    {
        return n.to_string();
    }
    lines[code.first_line - 1..code.last_line]
        .iter()
        .find_map(|l| MODULE_RE.captures(l).map(|c| c[1].to_string()))
        .unwrap_or_default()
}

/// The ports of the first module in a block's lines (ANSI style, one port
/// per line, as Wizards write them).
fn ports(block: &[String]) -> Vec<Port> {
    let Some(start) = block.iter().position(|l| MODULE_RE.is_match(l)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for l in &block[start..] {
        let (code, comment) = match l.find("//") {
            Some(i) => (&l[..i], l[i + 2..].trim().to_string()),
            None => (l.as_str(), String::new()),
        };
        let code_after_module = MODULE_RE.replace(code, "");
        let code_after_module = code_after_module
            .trim_start()
            .trim_start_matches(['(', ' ']);
        if let Some(c) = PORT_RE.captures(code_after_module) {
            let range = c.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
            out.push(Port {
                name: c[3].to_string(),
                direction: c[1].to_string(),
                width: width(&range),
                range: range.replace(' ', ""),
                comment,
            });
        }
        if code.contains(");") {
            break;
        }
    }
    out
}

/// The width of a range such as [7:0] (1 for none, 0 when not numbers).
fn width(range: &str) -> u32 {
    if range.is_empty() {
        return 1;
    }
    let inner = range.trim_matches(['[', ']']);
    let mut parts = inner.split(':').map(|p| p.trim().parse::<i64>());
    match (parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b))) => u32::try_from((a - b).abs() + 1).unwrap_or(0),
        _ => 0,
    }
}

/// A value as text for people: a choice's label, a number with its unit.
fn value_text(
    p: Option<&crate::wizards::Parameter>,
    v: &Value,
    values: &Map<String, Value>,
) -> String {
    let raw = match v {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        other => other.to_string(),
    };
    let Some(p) = p else { return raw };
    if let Some(c) = p
        .choices
        .iter()
        .find(|c| Some(c.value.as_str()) == v.as_str())
    {
        return c.label.clone();
    }
    match p.unit_for(values) {
        Some(u) if v.is_number() => format!("{raw} {u}"),
        _ => raw,
    }
}

/// A module's values in one line: the Wizard's summary parts, each with
/// its {id}s replaced by those values' text, leaving out a part with a
/// value the module hasn't; without parts, every value but the module's
/// name, with its label.
fn summary(parts: &[String], values: &[ModuleValue]) -> String {
    if parts.is_empty() {
        return values
            .iter()
            .filter(|v| v.id != "module_name")
            .map(|v| format!("{}: {}", v.label, v.text))
            .collect::<Vec<_>>()
            .join(", ");
    }
    parts
        .iter()
        .filter_map(|part| {
            let mut out = String::new();
            let mut rest = part.as_str();
            while let Some(open) = rest.find('{') {
                let close = rest[open..].find('}')? + open;
                let id = &rest[open + 1..close];
                out.push_str(&rest[..open]);
                out.push_str(&values.iter().find(|v| v.id == id)?.text);
                rest = &rest[close + 1..];
            }
            out.push_str(rest);
            Some(out)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Folds each number's mode (a parameter with mode_for) into the number's
/// text, leaving the mode out: a module parameter shows its name, WIDTH,
/// with its default, "WIDTH (8 bits)", or alone when required, and an input
/// port shows as "port" (the marks have no number for those two).
fn fold_modes(
    w: &crate::wizards::Wizard,
    given: &serde_json::Map<String, Value>,
    values: &mut Vec<ModuleValue>,
) {
    for mode in w.parameters().iter().filter(|p| p.mode_for.is_some()) {
        let number = mode.mode_for.clone().unwrap_or_default();
        let name = number.to_uppercase();
        match given.get(&mode.id).and_then(Value::as_str) {
            Some("optional") => {
                if let Some(v) = values.iter_mut().find(|v| v.id == number) {
                    v.text = format!("{name} ({})", v.text);
                }
            }
            Some(kind @ ("required" | "port")) => {
                values.retain(|v| v.id != number);
                let label = w
                    .parameters()
                    .iter()
                    .find(|p| p.id == number)
                    .map_or_else(|| number.clone(), |p| p.label.clone());
                let at = values
                    .iter()
                    .position(|v| v.id == mode.id)
                    .unwrap_or(values.len());
                values.insert(
                    at,
                    ModuleValue {
                        id: number.clone(),
                        label,
                        text: if kind == "port" {
                            kind.to_string()
                        } else {
                            name
                        },
                    },
                );
            }
            _ => {}
        }
        values.retain(|v| v.id != mode.id);
    }
}

fn describe(lines: &[String], spans: &[Span], wizards: Option<&Wizards>) -> Vec<Module> {
    spans
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let mut code = s.code.clone();
            let wizard = wizards.and_then(|w| w.get(&code.wizard).ok());
            if let Some(w) = wizard {
                code.name = w.name().to_string();
            }
            let parameter =
                |id: &str| wizard.and_then(|w| w.parameters().iter().find(|p| p.id == id));
            let mut values: Vec<ModuleValue> = code
                .parameters
                .iter()
                .map(|(id, v)| {
                    let p = parameter(id);
                    ModuleValue {
                        id: id.clone(),
                        label: p.map(|p| p.label.clone()).unwrap_or_else(|| id.clone()),
                        text: value_text(p, v, &code.parameters),
                    }
                })
                .collect();
            // In the Wizard's order, whatever order the block keeps them in
            // (code made before a Wizard moved a parameter); values the
            // Wizard no longer has come last, as the block has them.
            if let Some(w) = wizard {
                let place = |id: &str| {
                    w.parameters()
                        .iter()
                        .position(|p| p.id == id)
                        .unwrap_or(usize::MAX)
                };
                values.sort_by_key(|v| place(&v.id));
                fold_modes(w, &code.parameters, &mut values);
            }
            let summary = summary(wizard.map(|w| w.summary()).unwrap_or_default(), &values);
            Module {
                index,
                on: s.on,
                module_name: module_name(lines, &code),
                group: wizard.map(|w| w.group().to_string()).unwrap_or_default(),
                values,
                summary,
                ports: ports(&block_lines(lines, s)),
                code,
            }
        })
        .collect()
}

/// The one marked block in `block` (run_wizard's text), as lines.
fn one_block(block: Option<&str>) -> Result<Vec<String>, ToolError> {
    let text = block
        .ok_or_else(|| ToolError::request("This operation needs block: run_wizard's text."))?;
    let lines = lines_of(text);
    let found = wizard_code::find(&lines.join("\n"));
    match found.as_slice() {
        [one] if one.problem.is_none() => Ok(lines[one.first_line - 1..one.last_line].to_vec()),
        [one] => Err(ToolError::request(format!(
            "block's Wizard code can't be read: {}",
            one.problem.clone().unwrap_or_default()
        ))),
        [] => Err(ToolError::request(
            "block has no Wizard code: give run_wizard's text, with its begin and end lines.",
        )),
        _ => Err(ToolError::request(format!(
            "block has {} Wizard code blocks; give exactly one.",
            found.len()
        ))),
    }
}

/// Edits a Wizards file's text. `wizards` (the catalog's) names the
/// Wizards and labels their values; without it, the list has only what the
/// file says.
pub fn edit(
    text: &str,
    operation: Operation,
    index: Option<usize>,
    on: Option<bool>,
    block: Option<&str>,
    wizards: Option<&Wizards>,
) -> Result<Edited, ToolError> {
    let mut lines = lines_of(text);
    let current = spans(&lines);
    let at = |what: &str| -> Result<usize, ToolError> {
        let i = index.ok_or_else(|| ToolError::request(format!("{what} needs index.")))?;
        if i >= current.len() {
            return Err(ToolError::request(format!(
                "index {i} is past the file's modules ({} of them, from 0).",
                current.len()
            )));
        }
        Ok(i)
    };
    // The module to keep on after the edit, by its new index, when the
    // edit turns one on.
    let mut keep_on: Option<usize> = None;
    match operation {
        Operation::List => {}
        Operation::Add => {
            let new = one_block(block)?;
            if lines.is_empty() {
                lines.extend(lines_of(HEADER));
            }
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.extend(new);
            keep_on = Some(current.len());
        }
        Operation::Replace => {
            let i = at("replace")?;
            let new = one_block(block)?;
            let s = &current[i];
            let mut placed = placed(new, s.on);
            let tail = lines.split_off(s.end + 1);
            lines.truncate(s.start);
            lines.append(&mut placed);
            lines.extend(tail);
            if s.on {
                keep_on = Some(i);
            }
        }
        Operation::SetOn => {
            let i = at("set_on")?;
            let want = on.ok_or_else(|| ToolError::request("set_on needs on: true or false."))?;
            let s = &current[i];
            if s.on != want {
                let mut placed = placed(block_lines(&lines, s), want);
                let tail = lines.split_off(s.end + 1);
                lines.truncate(s.start);
                lines.append(&mut placed);
                lines.extend(tail);
            }
            if want {
                keep_on = Some(i);
            }
        }
        Operation::Duplicate => {
            let i = at("duplicate")?;
            let s = &current[i];
            let mut copy = vec![String::new()];
            copy.extend(placed(block_lines(&lines, s), false));
            let tail = lines.split_off(s.end + 1);
            lines.append(&mut copy);
            lines.extend(tail);
        }
        Operation::Delete => {
            let i = at("delete")?;
            let s = &current[i];
            let mut start = s.start;
            // One blank line before it goes with it.
            if start > 0 && lines[start - 1].trim().is_empty() {
                start -= 1;
            }
            let tail = lines.split_off(s.end + 1);
            lines.truncate(start);
            lines.extend(tail);
        }
    }
    let mut turned_off = Vec::new();
    if let Some(k) = keep_on {
        let now = spans(&lines);
        let name = module_name(&lines, &now[k].code);
        // From the last, so earlier spans' lines stay where they are.
        for (j, s) in now.iter().enumerate().rev() {
            if j != k && s.on && !name.is_empty() && module_name(&lines, &s.code) == name {
                let mut placed = placed(block_lines(&lines, s), false);
                let tail = lines.split_off(s.end + 1);
                lines.truncate(s.start);
                lines.append(&mut placed);
                lines.extend(tail);
                turned_off.push(j);
            }
        }
        turned_off.reverse();
    }
    let text = if lines.is_empty() {
        String::new()
    } else {
        lines.join("\n") + "\n"
    };
    let modules = describe(&lines, &spans(&lines), wizards);
    Ok(Edited {
        text,
        modules,
        turned_off,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A marked block such as run_wizard makes, for a module.
    fn block(module: &str, mhz: u32) -> String {
        let code = format!(
            "module {module} (\n    input  wire clk_in,   // 12 MHz\n    output wire [1:0] clk_out,  // {mhz} MHz\n    output wire locked\n);\n  assign clk_out = {{clk_in, clk_in}};\n  assign locked = 1'b1;\nendmodule\n"
        );
        let values =
            serde_json::json!({ "input_mhz": 12, "output_mhz": mhz, "module_name": module });
        let wizards = crate::wizards::load(&crate::catalog::test_copy_folder()).unwrap();
        let pll = wizards.get("pll").unwrap();
        wizard_code::wrap(pll, values.as_object().unwrap(), &code)
    }

    fn add(text: &str, b: &str) -> Edited {
        edit(text, Operation::Add, None, None, Some(b), None).unwrap()
    }

    #[test]
    fn add_to_an_empty_file_starts_it_with_its_header() {
        let e = add("", &block("pll", 48));
        assert!(e.text.starts_with("// This project's Wizard modules"));
        assert_eq!(e.modules.len(), 1);
        assert!(e.modules[0].on);
        assert_eq!(e.modules[0].module_name, "pll");
        assert_eq!(e.modules[0].code.wizard, "pll");
        assert!(!e.modules[0].code.edited);
    }

    #[test]
    fn add_turns_off_the_other_module_of_its_name() {
        let one = add("", &block("pll", 48));
        let two = add(&one.text, &block("pll", 24));
        assert_eq!(two.turned_off, vec![0]);
        assert!(!two.modules[0].on);
        assert!(two.modules[1].on);
        assert!(two.text.contains(OFF_BEGIN));
        // The off module's block is unchanged: not edited.
        assert!(!two.modules[0].code.edited);
        let three = add(&two.text, &block("other", 10));
        assert!(three.turned_off.is_empty());
        assert!(three.modules[1].on && three.modules[2].on);
    }

    #[test]
    fn set_on_switches_between_modules_of_a_name() {
        let two = add(&add("", &block("pll", 48)).text, &block("pll", 24));
        let e = edit(&two.text, Operation::SetOn, Some(0), Some(true), None, None).unwrap();
        assert_eq!(e.turned_off, vec![1]);
        assert!(e.modules[0].on && !e.modules[1].on);
        // Off, then on again: back to the same text.
        let off = edit(&e.text, Operation::SetOn, Some(0), Some(false), None, None).unwrap();
        assert!(!off.modules[0].on && !off.modules[1].on);
        let on = edit(&off.text, Operation::SetOn, Some(0), Some(true), None, None).unwrap();
        assert_eq!(on.text, e.text);
    }

    #[test]
    fn duplicate_copies_it_off_after_it() {
        let one = add(&add("", &block("pll", 48)).text, &block("other", 10));
        let e = edit(&one.text, Operation::Duplicate, Some(0), None, None, None).unwrap();
        let names: Vec<_> = e
            .modules
            .iter()
            .map(|m| (m.module_name.as_str(), m.on))
            .collect();
        assert_eq!(names, vec![("pll", true), ("pll", false), ("other", true)]);
        assert_eq!(e.modules[1].code.parameters, e.modules[0].code.parameters);
    }

    #[test]
    fn delete_and_replace() {
        let two = add(&add("", &block("pll", 48)).text, &block("other", 10));
        let e = edit(&two.text, Operation::Delete, Some(0), None, None, None).unwrap();
        assert_eq!(e.modules.len(), 1);
        assert_eq!(e.modules[0].module_name, "other");
        assert!(!e.text.contains("\n\n\n"));
        let r = edit(
            &e.text,
            Operation::Replace,
            Some(0),
            None,
            Some(&block("other", 20)),
            None,
        )
        .unwrap();
        assert_eq!(r.modules[0].code.parameters["output_mhz"], 20);
        assert!(r.modules[0].on);
        // A replaced off module stays off.
        let off = edit(&r.text, Operation::SetOn, Some(0), Some(false), None, None).unwrap();
        let r2 = edit(
            &off.text,
            Operation::Replace,
            Some(0),
            None,
            Some(&block("other", 30)),
            None,
        )
        .unwrap();
        assert!(!r2.modules[0].on);
        let empty = edit(&r2.text, Operation::Delete, Some(0), None, None, None).unwrap();
        assert!(empty.modules.is_empty());
    }

    #[test]
    fn ports_values_and_summary() {
        let wizards = crate::wizards::load(&crate::catalog::test_copy_folder()).unwrap();
        let one = add("", &block("pll", 48));
        let e = edit(&one.text, Operation::List, None, None, None, Some(&wizards)).unwrap();
        assert_eq!(e.text, one.text);
        let m = &e.modules[0];
        assert_eq!(m.group, "clocks");
        let ports: Vec<_> = m
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.direction.as_str(), p.width))
            .collect();
        assert_eq!(
            ports,
            vec![
                ("clk_in", "input", 1),
                ("clk_out", "output", 2),
                ("locked", "output", 1)
            ]
        );
        assert_eq!(m.ports[0].comment, "12 MHz");
        // The values in the Wizard's order (Module name first), though the
        // block keeps module_name last.
        let ids: Vec<_> = m.values.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, vec!["module_name", "input_mhz", "output_mhz"]);
        // The PLL Wizard's summary parts: the PLL cell and the simulation
        // part are left out, since the block has no such values.
        assert_eq!(m.summary, "12 MHz → 48 MHz");
    }

    /// A FIFO whose width and depth are module parameters: their modes
    /// are folded into the numbers' text, "WIDTH (8 bits)" for an optional
    /// one, "DEPTH" for a required one and "port" for an input port, and
    /// left out of the values.
    #[test]
    fn modes_fold_into_their_numbers() {
        let wizards = crate::wizards::load(&crate::catalog::test_copy_folder()).unwrap();
        let fifo = wizards.get("fifo").unwrap();
        let custom = crate::custom_boards::load(None).unwrap();
        let ice = crate::board::resolve("icesugar-1-5", &None, &custom).unwrap();
        let known = crate::board::known_boards(&custom);
        let ctx = crate::wizards::context(&known["icesugar-1-5"], &ice.variant, vec![]);
        let text = |modes: [&str; 2]| {
            let given = std::collections::BTreeMap::from([
                ("width_mode".to_string(), serde_json::json!(modes[0])),
                ("depth_mode".to_string(), serde_json::json!(modes[1])),
            ]);
            crate::wizards::run(fifo, &ctx, &ice, &given).unwrap().text
        };
        let listed = |t: &str| {
            let e = edit("", Operation::Add, None, None, Some(t), Some(&wizards)).unwrap();
            let m = e.modules[0].clone();
            let values: Vec<_> = m
                .values
                .iter()
                .map(|v| (v.id.clone(), v.text.clone()))
                .collect();
            (values, m.summary)
        };
        let (values, summary) = listed(&text(["optional", "required"]));
        assert!(
            !values.iter().any(|(id, _)| id.ends_with("_mode")),
            "{values:?}"
        );
        assert!(
            values.contains(&("width".into(), "WIDTH (8 bits)".into())),
            "{values:?}"
        );
        assert!(
            values.contains(&("depth".into(), "DEPTH".into())),
            "{values:?}"
        );
        assert_eq!(summary, "DEPTH of WIDTH (8 bits)");
        // A number that's an input port, which only some Wizards offer (such
        // as the Random Number Wizard's seed): the block's mode says so.
        let port = text(["optional", "required"])
            .replace(r#""depth_mode": "required""#, r#""depth_mode": "port""#);
        let (values, summary) = listed(&port);
        assert!(
            !values.iter().any(|(id, _)| id.ends_with("_mode")),
            "{values:?}"
        );
        assert!(
            values.contains(&("depth".into(), "port".into())),
            "{values:?}"
        );
        assert_eq!(summary, "port of WIDTH (8 bits)");
        let (values, summary) = listed(&text(["hard_coded", "hard_coded"]));
        assert!(
            !values.iter().any(|(id, _)| id.ends_with("_mode")),
            "{values:?}"
        );
        assert_eq!(summary, "16 words of 8 bits");
    }

    /// The PLL Wizard's own code on the iCESugar, as run_wizard makes it:
    /// its ports and values as the docs' example gives them, and its own
    /// `ifdef SYNTHESIZE nested in an off module's lines.
    #[test]
    fn the_pll_wizards_code() {
        let wizards = crate::wizards::load(&crate::catalog::test_copy_folder()).unwrap();
        let pll = wizards.get("pll").unwrap();
        let custom = crate::custom_boards::load(None).unwrap();
        let ice = crate::board::resolve("icesugar-1-5", &None, &custom).unwrap();
        let known = crate::board::known_boards(&custom);
        let pins = vec![crate::fpga_pins::FpgaPin {
            pin: "35".to_string(),
            function: Some("GBIN/PLL_PAD".to_string()),
        }];
        let ctx = crate::wizards::context(&known["icesugar-1-5"], &ice.variant, pins);
        let out = crate::wizards::run(pll, &ctx, &ice, &Default::default()).unwrap();
        let one = edit(
            "",
            Operation::Add,
            None,
            None,
            Some(&out.text),
            Some(&wizards),
        )
        .unwrap();
        let m = &one.modules[0];
        assert_eq!(m.code.name, "PLL Wizard");
        assert_eq!(m.module_name, "pll");
        assert!(
            m.summary
                .starts_with("12 MHz → 48 MHz, SB_PLL40_PAD, Pass through"),
            "{}",
            m.summary
        );
        let ports: Vec<_> = m
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.comment.as_str()))
            .collect();
        assert_eq!(
            ports,
            vec![
                ("clk_in", "12 MHz"),
                ("clk_out", "48 MHz"),
                ("locked", "1 once clk_out is steady")
            ]
        );
        let two = edit(&one.text, Operation::Duplicate, Some(0), None, None, None).unwrap();
        assert!(!two.modules[1].on && !two.modules[1].code.edited);
        let back = edit(&two.text, Operation::Delete, Some(1), None, None, None).unwrap();
        assert_eq!(back.text, one.text);
    }

    #[test]
    fn bad_requests_are_errors() {
        let one = add("", &block("pll", 48));
        assert!(edit(&one.text, Operation::Delete, Some(3), None, None, None).is_err());
        assert!(edit(&one.text, Operation::Delete, None, None, None, None).is_err());
        assert!(
            edit(
                &one.text,
                Operation::Add,
                None,
                None,
                Some("module x; endmodule"),
                None
            )
            .is_err()
        );
        let both = format!("{}{}", block("a", 1), block("b", 2));
        assert!(edit("", Operation::Add, None, None, Some(&both), None).is_err());
        assert!(edit(&one.text, Operation::SetOn, Some(0), None, None, None).is_err());
    }

    #[test]
    fn the_file_builds_with_off_modules_left_out() {
        // An off block's code sits between `ifdef and `endif on a macro
        // nothing defines, and its own `ifdef lines nest inside.
        let two = add(&add("", &block("pll", 48)).text, &block("pll", 24));
        let lines = lines_of(&two.text);
        let mut depth = 0i32;
        let mut modules = 0;
        let mut skipping = Vec::new();
        for l in &lines {
            let t = l.trim_start();
            if t.starts_with("`ifdef") || t.starts_with("`ifndef") {
                depth += 1;
                skipping.push(t.contains(OFF_MACRO));
            } else if t.starts_with("`endif") {
                depth -= 1;
                skipping.pop();
            } else if t.starts_with("module ") && !skipping.iter().any(|s| *s) {
                modules += 1;
            }
        }
        assert_eq!(depth, 0);
        assert_eq!(modules, 1);
    }
}
