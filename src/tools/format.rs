//! The format tool (docs/tool-api.md, "format tool").

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::build::{check_source_file, check_source_folder};
use super::{Call, EngineTool};
use crate::errors::{Diagnostic, ToolError};
use crate::format::{self, EXTENSIONS, FileResult, FileStatus, FormatRequest};
use crate::state::EngineState;

pub struct Format;

impl EngineTool for Format {
    const NAME: &'static str = "format";
    const DESCRIPTION: &'static str = "Formats Verilog and SystemVerilog files in place with \
        Verible's formatter. List the files to format (.v, .sv, .vh or \
        .svh); the engine doesn't search for them. Formatting changes only layout, never \
        meaning. Each file is rewritten only when its layout changes; files lists each one \
        as formatted, unchanged or failed. A file Verible can't parse, such as one with a \
        syntax error, is left unchanged: passed is false and diagnostics gives the error \
        at file and line. That is a result, not an error. Code between // verilog_format: \
        off and // verilog_format: on comments is left as is. The first call may download \
        the Verible package first.";
    const READ_ONLY: bool = false;
    const OPEN_WORLD: bool = true;
    type Input = FormatInput;
    type Output = FormatOutput;
}

/// What to format.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormatInput {
    /// The folder with the files, as an absolute path.
    pub source_folder: String,
    /// The files to format (.v, .sv, .vh or .svh), relative to the source
    /// folder, with / as the separator, such as ["main.v", "rtl/defs.vh"].
    /// Each is rewritten in place. A file may be listed only once.
    #[schemars(length(min = 1))]
    pub source_files: Vec<String>,
    /// The spaces a block is indented by, 1 to 16. Omitted means 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 16))]
    pub indentation: Option<u32>,
    /// The longest a line may be, 40 to 1000: longer ones are wrapped where
    /// possible, and short ones may be joined up to it. Omitted means 100.
    /// The code Wizards make has lines of up to 80.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 40, max = 1000))]
    pub line_length: Option<u32>,
    /// Extra options for Verible's formatter, for what indentation and
    /// line_length don't cover, each as --name or
    /// --name=value, such as ["--port_declarations_alignment=align"]. They
    /// win over the two fields.
    /// Defaults to none, which gives Verible's default style.
    #[serde(default)]
    pub verible_options: Vec<String>,
    /// Let the formatter print more detail, shown in the live output and
    /// the logs. It doesn't change the result. Defaults to false.
    #[serde(default)]
    pub verbose: bool,
    /// How to name paths in what people read (diagnostics, messages,
    /// testbench output, live tool output, diagram labels): files named as
    /// a whole, then folders whose files keep their path below the folder
    /// under the folder's new name ("" gives names relative to it); the
    /// first match in each list wins. Paths are compared by real location.
    /// Never applied to command lines or fields that are paths. Omitted
    /// means paths read as the request gave them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_paths: Option<crate::display_paths::DisplayPaths>,
}

/// What format did.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormatOutput {
    /// True when every file is formatted now, whether it was rewritten or
    /// already formatted.
    pub passed: bool,
    /// Each file, in the request's order, with what happened to it.
    pub files: Vec<FileResult>,
    /// Why files failed, such as syntax errors at file, line and column.
    pub diagnostics: Vec<Diagnostic>,
    /// The files this call read and checked, named as the request names
    /// files: the listed files, formatted or not. A host
    /// replaces these files' earlier problems with this result's; other
    /// files keep theirs.
    pub checked_files: Vec<String>,
    /// The programs this call ran, in order, each with the exact command and
    /// a shell line that runs it again without the engine, such as for a bug
    /// report to the tool's developers.
    pub commands: Vec<crate::commands::CommandRecord>,
}

/// Checks the request and turns it into a FormatRequest.
pub fn check(input: FormatInput) -> Result<FormatRequest, ToolError> {
    let req = |m: String| ToolError::request(m);
    let src = check_source_folder(&input.source_folder)?;
    if input.source_files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    let mut seen = BTreeSet::new();
    for f in &input.source_files {
        check_source_file(&src, "source_files", f)?;
        if !EXTENSIONS.iter().any(|e| f.ends_with(e)) {
            return Err(req(format!(
                "source_files: {f:?} isn't a Verilog or SystemVerilog file. Its name must \
                 end in {}.",
                EXTENSIONS.join(", ")
            )));
        }
        if f.starts_with('-') {
            return Err(req(format!(
                "source_files: {f:?} starts with '-', which the formatter reads as an option."
            )));
        }
        if !seen.insert(f) {
            return Err(req(format!(
                "source_files: {f:?} is listed more than once."
            )));
        }
    }
    for o in &input.verible_options {
        format::check_option(o).map_err(|e| req(format!("verible_options: {e}.")))?;
    }
    for (name, value, range) in [
        ("indentation", input.indentation, 1..=16),
        ("line_length", input.line_length, 40..=1000),
    ] {
        if let Some(v) = value.filter(|v| !range.contains(v)) {
            return Err(req(format!(
                "{name} is {v}: it must be from {} to {}.",
                range.start(),
                range.end()
            )));
        }
    }
    let mut options = format::style_options(input.indentation, input.line_length);
    options.extend(input.verible_options);
    Ok(FormatRequest {
        source_folder: src,
        files: input.source_files,
        options,
        verbose: input.verbose,
    })
}

pub async fn run(
    state: &EngineState,
    input: FormatInput,
    call: &Call,
) -> Result<FormatOutput, ToolError> {
    let req = check(input)?;
    let checked = req.files.clone();
    let r = format::format(state, req, call).await?;
    Ok(FormatOutput {
        checked_files: checked,
        commands: call.commands.take(),
        passed: r.files.iter().all(|f| f.status != FileStatus::Failed),
        files: r.files,
        diagnostics: r.diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::Category;
    use serde_json::json;
    use std::path::Path;

    fn input(src: &Path, extra: serde_json::Value) -> FormatInput {
        let mut v = json!({
            "source_folder": src,
            "source_files": ["main.v"],
        });
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    fn project() -> (tempfile::TempDir, std::path::PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let src = dunce::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir_all(src.join("rtl")).unwrap();
        for f in [
            "main.v",
            "rtl/defs.vh",
            "top.sv",
            "inc.svh",
            "main.pcf",
            "-x.v",
        ] {
            std::fs::write(src.join(f), "").unwrap();
        }
        (tmp, src)
    }

    #[test]
    fn a_good_request() {
        let (_tmp, src) = project();
        let req = check(input(
            &src,
            json!({
                "source_files": ["main.v", "rtl/defs.vh", "top.sv", "inc.svh"],
                "verible_options": ["--column_limit=80"],
            }),
        ))
        .unwrap();
        assert_eq!(req.source_folder, src);
        assert_eq!(req.files.len(), 4);
        assert_eq!(req.options, ["--column_limit=80"]);
        // The style's own fields, then the raw options, which win.
        let req = check(input(
            &src,
            json!({"indentation": 8, "line_length": 80, "verible_options": ["--wrap_spaces=4"]}),
        ))
        .unwrap();
        assert_eq!(
            req.options,
            [
                "--indentation_spaces=8",
                "--wrap_spaces=8",
                "--column_limit=80",
                "--wrap_spaces=4"
            ]
        );
    }

    #[test]
    fn request_errors() {
        let (_tmp, src) = project();
        for (extra, needle) in [
            (json!({"source_files": []}), "source_files is empty"),
            (json!({"source_files": ["nope.v"]}), "can't be found"),
            (json!({"source_files": ["../x.v"]}), "source_files"),
            (json!({"source_files": ["main.pcf"]}), "isn't a Verilog"),
            (json!({"source_files": ["-x.v"]}), "starts with '-'"),
            (
                json!({"source_files": ["main.v", "main.v"]}),
                "listed more than once",
            ),
            (json!({"verible_options": ["other.v"]}), "verible_options"),
            (json!({"verible_options": ["--inplace"]}), "isn't allowed"),
            (json!({"source_folder": "rel"}), "source_folder"),
            (json!({"indentation": 0}), "must be from 1 to 16"),
            (json!({"line_length": 20}), "must be from 40 to 1000"),
        ] {
            let err = check(input(&src, extra.clone())).unwrap_err();
            assert_eq!(err.category, Category::Request, "{extra}");
            assert!(err.message.contains(needle), "{extra}: {}", err.message);
        }
    }
}
