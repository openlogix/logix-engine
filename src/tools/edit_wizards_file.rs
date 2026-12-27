//! The edit_wizards_file tool (docs/tool-api.md, Wizards): lists and edits
//! a project's Wizards file, one Verilog file with every Wizard module of a
//! project (crate::wizards_file). It takes the file's text and gives the
//! new text back: no board, no files.

use schemars::JsonSchema;
use serde::Deserialize;

use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::state::EngineState;
use crate::wizards_file::{self, Edited, Operation};

pub struct EditWizardsFile;

impl EngineTool for EditWizardsFile {
    const NAME: &'static str = "edit_wizards_file";
    const DESCRIPTION: &'static str = "Lists and edits a project's Wizards file: one \
        SystemVerilog file (such as wizards.sv) holding the project's Wizard modules, each the \
        marked block run_wizard makes. The file builds as it is. A module can be off: \
        it stays in the file, with its values, between an `ifdef on a macro nothing \
        defines and an `endif, so it isn't built; at most one module of a name is on, \
        so a user can keep two PLLs, say, and switch between them. Give the file's text \
        (empty for a new file) and the operation's name alone, such as \"add\", with what \
        it needs in the fields next to it: list; add (block: run_wizard's text, added on); replace (index, block: run_wizard's text, such as the module's \
        Wizard run again with new values); set_on (index, on); duplicate (index: a \
        copy, off, right after it); delete (index). Turning a module on turns off the \
        others of its name (turned_off). It returns the new text, for the host to \
        write, and the modules: each one's index, on, module name, Wizard and values \
        (find_wizard_code's fields), group, values and a summary for people, and its \
        ports. Its instantiation comes from run_wizard with the module's values. It \
        writes no files.";
    const READ_ONLY: bool = true;
    type Input = EditWizardsFileInput;
    type Output = Edited;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditWizardsFileInput {
    /// The Wizards file's text: empty for a new file.
    pub text: String,
    /// What to do: list, add, replace, set_on, duplicate or delete.
    // Without a type next to its $ref, small models send an object as text
    // (found with clean agents, 2026-12-27).
    #[schemars(extend("type" = "string"))]
    pub operation: Operation,
    /// The module to change, by its index in the latest list (from 0):
    /// for replace, set_on, duplicate and delete.
    #[serde(default)]
    pub index: Option<usize>,
    /// For set_on: true to turn the module on (turning off the others of
    /// its name), false to turn it off.
    #[serde(default)]
    pub on: Option<bool>,
    /// For add and replace: run_wizard's text, exactly one marked block.
    #[serde(default)]
    pub block: Option<String>,
}

pub async fn run(
    _state: &EngineState,
    input: EditWizardsFileInput,
    _call: &Call,
) -> Result<Edited, ToolError> {
    // The catalog names the Wizards and labels their values, when it's
    // there; without it the list has only what the file says.
    let loaded = crate::catalog::source().and_then(|s| crate::wizards::load(&s.folder).ok());
    wizards_file::edit(
        &input.text,
        input.operation,
        input.index,
        input.on,
        input.block.as_deref(),
        loaded.as_ref(),
    )
}
