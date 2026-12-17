//! A Wizard's code, marked so it can be opened in its Wizard again
//! (docs/tool-api.md, Wizards): run_wizard puts the code a Wizard makes
//! between a begin line and an end line, with the Wizard's ID, the version
//! of its parameters and their values as JSON in comments after the begin
//! line, and a checksum of the code on the end line. find_wizard_code reads
//! them back from a file's text, so a frontend can fill the Wizard's form
//! with the values the code was made with, tell code changed by hand, and
//! replace the lines in place. Every Wizard makes Verilog, so the markers
//! are `//` comments. The marker lines are the same for every Wizard (the
//! values name it), and are found by their words alone: dashes, spaces and
//! capitals don't matter, and an end line without a readable checksum still
//! ends the block, as code changed by hand.
//!
//! ```text
//! // ---- Begin Open Logix Wizard ----
//! // To change this code, open it in its Wizard again, with the values below.
//! // {
//! //   "wizard": "pll",
//! //   "version": 1,
//! //   "parameters": {
//! //     "input_mhz": 12
//! //   }
//! // }
//! (the code)
//! // ---- End Open Logix Wizard (#3f9a) ----
//! ```

use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::wizards::Wizard;

/// The line after the begin line, for people who open the file.
const HINT: &str = "// To change this code, open it in its Wizard again, with the values below.";

/// The begin line run_wizard writes; BEGIN finds it.
const BEGIN_LINE: &str = "// ---- Begin Open Logix Wizard ----";
/// The end line run_wizard writes, before its checksum; END finds it.
const END_LINE: &str = "// ---- End Open Logix Wizard";

static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(\s*)//[\s-]*begin\s+open\s+logix\s+wizard[\s-]*$").unwrap()
});
/// An end line, and its checksum when it has one it can read.
static END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*//[\s-]*end\s+open\s+logix\s+wizard\b(?:.*?\(#([0-9a-f]{4})\))?.*$")
        .unwrap()
});

/// What a block is called before its Wizard is known (find_wizard_code
/// names it from the catalog).
const SOME_WIZARD: &str = "Wizard";

/// The checksum of a block's code: the first 4 hex digits of the SHA-256
/// of its Verilog tokens joined by single spaces (`tokens`), so a
/// formatter (spacing, line breaks, indenting) and comments don't count as
/// changes, but a change to the code does.
fn checksum<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let code: Vec<&str> = lines.into_iter().collect();
    let digest = Sha256::digest(tokens(&code.join("\n")).join(" ").as_bytes());
    format!("{:02x}{:02x}", digest[0], digest[1])
}

/// Verilog code's tokens, without its comments and spacing: each string
/// literal whole, each run of identifier and number characters (`8'd0`,
/// `$display`, `` `define ``'s name), and every other character on its own,
/// so `a<=b` and `a <= b` give the same tokens.
fn tokens(code: &str) -> Vec<String> {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '\'');
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' && chars[i] != '\n' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(chars.len());
            out.push(chars[start..i].iter().collect());
        } else if word(c) {
            let start = i;
            while i < chars.len() && word(chars[i]) {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            out.push(c.to_string());
            i += 1;
        }
    }
    out
}

/// `text` (a Wizard's code) between the markers, with the Wizard's ID, its
/// version and every parameter's value (`parameters`, in the form's order).
pub fn wrap(wizard: &Wizard, parameters: &Map<String, Value>, text: &str) -> String {
    let values = json!({
        "wizard": wizard.id,
        "version": wizard.version(),
        "parameters": parameters,
    });
    let pretty = serde_json::to_string_pretty(&values).unwrap_or_default();
    let code: Vec<&str> = text
        .trim_end_matches(['\n', '\r'])
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut out = Vec::new();
    out.push(BEGIN_LINE.to_string());
    out.push(HINT.to_string());
    out.extend(pretty.lines().map(|l| format!("// {l}")));
    out.extend(code.iter().map(|l| l.to_string()));
    out.push(format!(
        "{END_LINE} (#{}) ----",
        checksum(code.iter().copied())
    ));
    out.join("\n") + "\n"
}

/// One Wizard's code found in a text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WizardCode {
    /// The Wizard's ID, such as pll: run_wizard's wizard. Empty when its
    /// values can't be read (problem).
    pub wizard: String,
    /// The Wizard's name for people, such as PLL Wizard: the catalog's
    /// name for its ID, or "Wizard" when the catalog has none.
    pub name: String,
    /// The version of the Wizard's parameters the code was made with
    /// (get_wizards gives the current one).
    pub version: u32,
    /// The parameters' values the code was made with, by ID, for
    /// run_wizard.
    pub parameters: Map<String, Value>,
    /// Its begin line, counted from 1.
    pub first_line: usize,
    /// Its end line, counted from 1: replace first_line to last_line,
    /// both included, with run_wizard's text to make it again.
    pub last_line: usize,
    /// The spaces or tabs before the begin line: put them before each
    /// line of the new text so it lines up as the old one did.
    pub indent: String,
    /// True when the code was changed after the Wizard made it (its
    /// checksum doesn't match, or its end line has none it can read):
    /// making it again loses those changes, so ask first.
    pub edited: bool,
    /// Why the block can't be opened in its Wizard, such as values that
    /// aren't JSON or a missing end line. The other fields are then only
    /// what could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The checksum of the code its Wizard made: its end line's, or, when
    /// that has none it can read, the code's as it is now. Two blocks with
    /// the same one hold the same code (update_wizard_code compares them).
    #[serde(skip)]
    #[schemars(skip)]
    pub made: String,
    /// The block's code without its marks: the lines between the values
    /// and the end line, so the module and its own comments (what it does
    /// and how to use it), for a host to show. When its values can't be
    /// read, the lines after the comments that open the block; empty
    /// without an end line.
    pub module_text: String,
}

/// Every Wizard's code in `text`, in order.
pub fn find(text: &str) -> Vec<WizardCode> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(begin) = BEGIN.captures(lines[i]) else {
            i += 1;
            continue;
        };
        let mut block = WizardCode {
            wizard: String::new(),
            name: SOME_WIZARD.to_string(),
            version: 0,
            parameters: Map::new(),
            first_line: i + 1,
            last_line: i + 1,
            indent: begin[1].to_string(),
            edited: false,
            problem: None,
            made: String::new(),
            module_text: String::new(),
        };
        // The end line: the first one after the begin line, unless another
        // begin line comes first.
        let end = (i + 1..lines.len())
            .find(|&j| END.is_match(lines[j]) || BEGIN.is_match(lines[j]))
            .filter(|&j| END.is_match(lines[j]));
        let Some(end) = end else {
            block.problem = Some(format!(
                "This Wizard code has no end line (\"{END_LINE} ----\")."
            ));
            out.push(block);
            i += 1;
            continue;
        };
        block.last_line = end + 1;
        let (values, code_start) = read_values(&lines[i + 1..end]);
        match values {
            Ok(v) => {
                block.wizard = v
                    .get("wizard")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                block.version = v
                    .get("version")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                block.parameters = v
                    .get("parameters")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                if block.wizard.is_empty() || block.version == 0 {
                    block.problem =
                        Some("This Wizard code's values have no \"wizard\" or \"version\".".into());
                }
            }
            Err(e) => block.problem = Some(format!("This Wizard code's values can't be read: {e}")),
        }
        let code_start = if block.problem.is_some() {
            // Values it can't read: every comment line that opens the block.
            lines[i + 1..end]
                .iter()
                .position(|l| !l.trim_start().starts_with("//"))
                .unwrap_or(end - i - 1)
        } else {
            code_start
        };
        let code = &lines[i + 1 + code_start..end];
        block.module_text = code.join("\n");
        let sum = END
            .captures(lines[end])
            .unwrap()
            .get(1)
            .map(|m| m.as_str().to_lowercase());
        let now = checksum(code.iter().copied());
        block.edited = sum.as_ref() != Some(&now);
        block.made = sum.unwrap_or(now);
        out.push(block);
        i = end + 1;
    }
    out
}

/// The JSON object written in comments at the start of `lines` (the lines
/// between the begin and end lines, the hint first), and where the code
/// after it starts.
fn read_values(lines: &[&str]) -> (Result<Map<String, Value>, String>, usize) {
    let comment = |l: &str| {
        let t = l.trim_start().strip_prefix("//")?;
        Some(t.strip_prefix(' ').unwrap_or(t).to_string())
    };
    let Some(start) = lines
        .iter()
        .position(|l| comment(l).is_some_and(|c| c.trim_end() == "{"))
        .filter(|&s| lines[..s].iter().all(|l| comment(l).is_some()))
    else {
        return (
            Err("no values (a \"// {\" line) after its begin line".into()),
            0,
        );
    };
    let mut json = String::new();
    for (k, l) in lines.iter().enumerate().skip(start) {
        let Some(c) = comment(l) else { break };
        json.push_str(&c);
        json.push('\n');
        // The object's closing brace is the only one at its start.
        if c.trim_end() == "}" {
            let read = serde_json::from_str::<Map<String, Value>>(&json).map_err(|e| e.to_string());
            return (read, k + 1);
        }
    }
    (
        Err("its values have no closing \"// }\" line".into()),
        start,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(code: &str) -> String {
        [
            BEGIN_LINE,
            HINT,
            "// {",
            "//   \"wizard\": \"pll\",",
            "//   \"version\": 1,",
            "//   \"parameters\": {",
            "//     \"output_mhz\": 48,",
            "//     \"module_name\": \"pll\"",
            "//   }",
            "// }",
            code,
            &format!("{END_LINE} (#{}) ----", checksum(code.split('\n'))),
        ]
        .join("\n")
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let text = format!("module top;\n{}\nendmodule\n", block("wire a;\nwire b;"));
        let found = find(&text);
        assert_eq!(found.len(), 1);
        let b = &found[0];
        assert_eq!(
            (b.wizard.as_str(), b.name.as_str(), b.version),
            ("pll", "Wizard", 1)
        );
        assert_eq!(b.parameters["output_mhz"], json!(48));
        assert_eq!((b.first_line, b.last_line), (2, 14));
        assert!(!b.edited);
        assert_eq!(b.problem, None);
    }

    #[test]
    fn module_text_is_the_code_without_its_marks() {
        let code = "// What it does.\nmodule m;\nendmodule";
        let found = find(&format!("{}\n", block(code)));
        assert_eq!(found[0].module_text, code);
        // Values it can't read: the comments that open the block go too.
        let broken =
            format!("{BEGIN_LINE}\n// {{ not json\nmodule m;\nendmodule\n{END_LINE} ----\n");
        let found = find(&broken);
        assert!(found[0].problem.is_some());
        assert_eq!(found[0].module_text, "module m;\nendmodule");
        // No end line: nothing.
        assert_eq!(
            find(&format!("{BEGIN_LINE}\nmodule m;\n"))[0].module_text,
            ""
        );
    }

    #[test]
    fn indenting_and_new_values_are_not_edits_but_code_is() {
        let indented: String = block("wire a;\nwire b;")
            .lines()
            .map(|l| format!("    {l}\r\n"))
            .collect();
        let b = &find(&indented)[0];
        assert_eq!(b.indent, "    ");
        assert!(!b.edited);
        let values = block("wire a;").replace("48", "50");
        let b = &find(&values)[0];
        assert_eq!(b.parameters["output_mhz"], json!(50));
        assert!(!b.edited);
        let changed = block("wire a;").replace("wire a;", "wire c;");
        assert!(find(&changed)[0].edited);
    }

    #[test]
    fn formatting_and_comments_are_not_edits() {
        let code = "assign y = (a<=b) ? 8'd0 : x; // pick\nwire [7:0] z;";
        let formatted =
            "  assign y = ( a <= b )\n      ? 8'd0\n      : x;\n\n/* new */ wire [7 : 0] z;  // z";
        assert!(!find(&block(code).replace(code, formatted))[0].edited);
        // Strings keep their spaces; a changed name or number is an edit.
        assert_ne!(tokens("$display(\"a  b\");"), tokens("$display(\"a b\");"));
        for changed in [
            "assign y = (a<=c) ? 8'd0 : x;",
            "assign y = (a<=b) ? 8'd1 : x;",
        ] {
            let edited = block(code).replace("assign y = (a<=b) ? 8'd0 : x;", changed);
            assert!(find(&edited)[0].edited, "{changed}");
        }
    }

    /// The PLL Wizard's code, and what Logix IDE's Format (the engine's
    /// format_files, Verible) makes of it: not an edit.
    #[test]
    fn the_formatters_output_is_not_an_edit() {
        let code = include_str!("testdata/wizard-pll.v").trim_end();
        let formatted = include_str!("testdata/wizard-pll-formatted.v").trim_end();
        assert_ne!(code, formatted);
        assert!(!find(&block(code).replace(code, formatted))[0].edited);
    }

    /// The marker lines are found by their words; an end line without a
    /// checksum it can read ends the block as code changed by hand.
    #[test]
    fn marks_found_by_their_words() {
        let sum = checksum(["wire a;"]);
        let text = block("wire a;")
            .replace(BEGIN_LINE, "  //begin  open logix WIZARD -----")
            .replace(
                &format!("{END_LINE} (#{sum}) ----"),
                &format!("// END Open Logix Wizard (#{}) --", sum.to_uppercase()),
            );
        let b = &find(&text)[0];
        assert_eq!(
            (b.problem.as_deref(), b.edited, b.indent.as_str()),
            (None, false, "  ")
        );
        for end in [
            "// ---- End Open Logix Wizard ----",
            "// End Open Logix Wizard (#zz)",
            "// End Open Logix Wizard (3f9a)",
        ] {
            let text = block("wire a;").replace(&format!("{END_LINE} (#{sum}) ----"), end);
            let b = &find(&text)[0];
            assert_eq!(
                (b.problem.as_deref(), b.edited, b.last_line),
                (None, true, 12),
                "{end}"
            );
        }
        assert!(find("// Begin Open Logix Wizards\n").is_empty());
    }

    #[test]
    fn says_what_is_wrong() {
        let no_end = block("wire a;")
            .lines()
            .take(11)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            find(&no_end)[0]
                .problem
                .as_deref()
                .unwrap()
                .contains("no end line")
        );
        let bad = block("wire a;").replace("\"version\": 1,", "\"version\": 1");
        assert!(
            find(&bad)[0]
                .problem
                .as_deref()
                .unwrap()
                .contains("can't be read")
        );
        assert!(find("module top;\nendmodule\n").is_empty());
    }
}
