//! The find_name_uses tool (docs/tool-api.md): where a name of a design is
//! used, for renaming it (crate::names). It reads files and writes none.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::build::{check_source_file, check_source_folder};
use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::names::{NameKind, NameUse, Names, OtherFiles, Query, Source, Wanted};
use crate::state::EngineState;

pub struct FindNameUses;

impl EngineTool for FindNameUses {
    const NAME: &'static str = "find_name_uses";
    const DESCRIPTION: &'static str = "Finds every use of a name of a design, for renaming it: \
        a signal, port, parameter, module, instance, function or named block. Give the \
        project's Verilog files, testbenches included, and the place of any use of the name \
        (file, line, column), or port for a port of the top module by its name. It follows the name's meaning, not its text: another module's \
        signal of the same name isn't a use, while a port's uses include the connections to \
        it (.clk(...)) and testbench paths (dut.count). With constraint_file, debug_file and \
        view_files, the uses in those files are found too. To rename, replace the name at \
        each use; new_name checks the new one first (problem). A name whose uses can't all \
        be told, such as one a macro's text uses, is a request error with the reason, so a \
        rename is never half done. It writes no files.";
    const READ_ONLY: bool = true;
    type Input = FindNameUsesInput;
    type Output = FindNameUsesOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindNameUsesInput {
    /// The folder with the files, as an absolute path.
    pub source_folder: String,
    /// All the project's Verilog and SystemVerilog files, testbenches
    /// included, relative to the source folder, with / as the separator,
    /// such as ["main.v", "rtl/uart.v", "main_tb.v"]. A use in a file left
    /// out isn't found. Files they include are read too.
    #[schemars(length(min = 1))]
    pub source_files: Vec<String>,
    /// The file with the place, one of the files given. Give file, line and
    /// column, or port.
    #[serde(default)]
    pub file: Option<String>,
    /// The place's line, from 1.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub line: Option<u32>,
    /// The place's column, from 1, in characters: anywhere in the name, or
    /// right after it.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub column: Option<u32>,
    /// Instead of a place: a port of the top module, by its name without a
    /// range, such as led. It needs top_module.
    #[serde(default)]
    pub port: Option<String>,
    /// The new name, to check it: problem says why it can't be used.
    #[serde(default)]
    pub new_name: Option<String>,
    /// The design's top module: its ports are the names in constraint_file,
    /// and its own name can't be changed.
    #[serde(default)]
    pub top_module: Option<String>,
    /// The pin file (.pcf, .lpf, .cst or .xdc), relative to the source
    /// folder. It needs top_module.
    #[serde(default)]
    pub constraint_file: Option<String>,
    /// The debugger's file (debug.toml), relative to the source folder.
    #[serde(default)]
    pub debug_file: Option<String>,
    /// The testbenches' waveform views (.view), relative to the source
    /// folder.
    #[serde(default)]
    pub view_files: Vec<String>,
    /// Nets the host keeps by their paths from the top module, as the clocks
    /// in clocks_summary are named, such as ["clk", "div1.tick"]: with
    /// new_name, nets says what each becomes. It needs top_module.
    #[serde(default)]
    pub nets: Vec<String>,
    /// The project's Wizards file, one of source_files: the names in its
    /// modules are refused, since a Wizard makes them (run_wizard).
    #[serde(default)]
    pub wizards_file: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindNameUsesOutput {
    /// The name at the place given.
    pub name: String,
    /// What it names.
    pub kind: NameKind,
    /// The module it's in. Absent for a module's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// Every use, its declaration included, by file in the request's order,
    /// then by place.
    pub uses: Vec<NameUse>,
    /// How many comments of the Verilog files mention the name. They aren't
    /// uses: a rename leaves them.
    pub comments: u32,
    /// With new_name: why it can't be the new name, for people, such as
    /// that the module already uses it. Absent when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// With new_name and the request's nets: each net's path after the
    /// rename, in the request's order. One the name isn't in stays as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nets: Vec<String>,
}

pub async fn run(
    _state: &EngineState,
    input: FindNameUsesInput,
    _call: &Call,
) -> Result<FindNameUsesOutput, ToolError> {
    super::blocking(move || find(input)).await
}

/// One of the request's files. `field` is the input that names it.
fn read_source(folder: &Path, field: &str, f: &String) -> Result<Source, ToolError> {
    check_source_file(folder, field, f)?;
    // As every tool reads them: bytes that aren't UTF-8, such as in a
    // comment, don't matter.
    let bytes = std::fs::read(folder.join(f))
        .map_err(|e| ToolError::request(format!("Can't read {f}: {e}")))?;
    Ok(Source {
        name: f.clone(),
        text: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// The request's source_files and the files they include.
pub(super) fn read_sources(folder: &Path, files: &[String]) -> Result<Vec<Source>, ToolError> {
    if files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    for f in files {
        check_source_file(folder, "source_files", f)?;
    }
    super::checked_files(folder, files, &[])
        .iter()
        .map(|f| read_source(folder, "source_files", f))
        .collect()
}

fn find(input: FindNameUsesInput) -> Result<FindNameUsesOutput, ToolError> {
    let folder = check_source_folder(&input.source_folder)?;
    if input.source_files.is_empty() {
        return Err(ToolError::request("source_files is empty."));
    }
    let wanted = match (&input.file, input.line, input.column, &input.port) {
        (Some(_), Some(0), Some(_), None) | (Some(_), Some(_), Some(0), None) => {
            return Err(ToolError::request("line and column start at 1."));
        }
        (Some(file), Some(line), Some(column), None) => Wanted::At { file, line, column },
        (None, None, None, Some(port)) => Wanted::Port(port),
        _ => {
            return Err(ToolError::request(
                "Give the name's place (file, line and column) or port.",
            ));
        }
    };
    let sources = read_sources(&folder, &input.source_files)?;
    let read = |field: &str, f: &String| read_source(&folder, field, f);
    let optional = |field, f: &Option<String>| f.as_ref().map(|f| read(field, f)).transpose();
    let others = OtherFiles {
        constraint: optional("constraint_file", &input.constraint_file)?,
        debug: optional("debug_file", &input.debug_file)?,
        views: input
            .view_files
            .iter()
            .map(|f| read("view_files", f))
            .collect::<Result<_, _>>()?,
        nets: input.nets,
    };
    let names = Names::read(&sources, &others, input.top_module.as_deref());
    let found = names
        .find(&Query {
            wanted,
            top_module: input.top_module.as_deref(),
            wizards_file: input.wizards_file.as_deref(),
        })
        .map_err(ToolError::request)?;
    let problem = input
        .new_name
        .as_deref()
        .and_then(|n| names.new_name_problem(&found, n));
    let nets = input
        .new_name
        .as_deref()
        .map_or_else(Vec::new, |n| names.renamed_nets(&found, n));
    Ok(FindNameUsesOutput {
        name: found.name,
        kind: found.kind,
        module: found.module,
        uses: found.uses,
        comments: found.comments,
        problem,
        nets,
    })
}
