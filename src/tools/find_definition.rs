//! The find_definition tool (docs/tool-api.md): where the name at a place is
//! declared (crate::names). It reads files and writes none.

use schemars::JsonSchema;
use serde::Deserialize;

use super::build::check_source_folder;
use super::find_name_uses::read_sources;
use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::names::{Definition, Names, OtherFiles};
use crate::state::EngineState;

pub struct FindDefinition;

impl EngineTool for FindDefinition {
    const NAME: &'static str = "find_definition";
    const DESCRIPTION: &'static str = "Finds where a name of a design is declared: a signal, \
        port, parameter, module, instance, function or named block. Give the project's \
        Verilog files, testbenches included, and the place of any use of the name (file, \
        line, column); the declaration's text and comment come with it. A connection's port, such as clk in .clk(...), gives the port in its \
        module, and a testbench path, such as count in dut.count, the signal in the design. \
        It works while the code has syntax errors. A name the files don't declare, such as \
        an FPGA primitive's, is a request error. For every use, call find_name_uses. It \
        writes no files.";
    const READ_ONLY: bool = true;
    type Input = FindDefinitionInput;
    type Output = Definition;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindDefinitionInput {
    /// The folder with the files, as an absolute path.
    pub source_folder: String,
    /// All the project's Verilog and SystemVerilog files, testbenches
    /// included, relative to the source folder, with / as the separator,
    /// such as ["main.v", "rtl/uart.v", "main_tb.v"]. Files they include are
    /// read too.
    #[schemars(length(min = 1))]
    pub source_files: Vec<String>,
    /// The file with the place, one of source_files.
    pub file: String,
    /// The place's line, from 1.
    #[schemars(range(min = 1))]
    pub line: u32,
    /// The place's column, from 1, in characters: anywhere in the name, or
    /// right after it.
    #[schemars(range(min = 1))]
    pub column: u32,
}

pub async fn run(
    _state: &EngineState,
    input: FindDefinitionInput,
    _call: &Call,
) -> Result<Definition, ToolError> {
    super::blocking(move || find(input)).await
}

fn find(input: FindDefinitionInput) -> Result<Definition, ToolError> {
    let folder = check_source_folder(&input.source_folder)?;
    if input.line == 0 || input.column == 0 {
        return Err(ToolError::request("line and column start at 1."));
    }
    let sources = read_sources(&folder, &input.source_files)?;
    Names::read(&sources, &OtherFiles::default(), None)
        .definition(&input.file, input.line, input.column)
        .map_err(ToolError::request)
}
