//! The find_wizard_code tool (docs/tool-api.md): finds the code Wizards
//! made in a file's text, with the values each was made with
//! (crate::wizard_code), so it can be opened in its Wizard again. It only
//! reads the text it's given: no board, no files.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::state::EngineState;
use crate::wizard_code::{self, WizardCode};

pub struct FindWizardCode;

impl EngineTool for FindWizardCode {
    const NAME: &'static str = "find_wizard_code";
    const DESCRIPTION: &'static str = "Finds the code Wizards made (run_wizard) in a file's \
        text: each block between its \"// ---- Begin Open Logix Wizard ----\" and \
        \"// ---- End Open Logix Wizard (#xxxx) ----\" lines, with the Wizard's ID, the version of its parameters and the values the code \
        was made with, its first and last lines, and whether it was changed by hand since \
        (edited). To change a block: run_wizard with its Wizard and values (changed as \
        wanted), then replace first_line to last_line with the new text; when edited is \
        true, ask the user first, since the changes are lost. A block that can't be read \
        says why (problem). It only reads the text given.";
    const READ_ONLY: bool = true;
    type Input = FindWizardCodeInput;
    type Output = FindWizardCodeOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindWizardCodeInput {
    /// The file's text, such as a Verilog file's.
    pub text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FindWizardCodeOutput {
    /// Every Wizard's code in the text, in order (empty when there's none).
    pub blocks: Vec<WizardCode>,
}

pub async fn run(
    _state: &EngineState,
    input: FindWizardCodeInput,
    _call: &Call,
) -> Result<FindWizardCodeOutput, ToolError> {
    let mut blocks = wizard_code::find(&input.text);
    // Each block's name for people is the catalog's, when the catalog is
    // there and has its Wizard (the marker lines don't name it).
    let loaded = crate::catalog::source().and_then(|s| crate::wizards::load(&s.folder).ok());
    if let Some(all) = loaded {
        for block in &mut blocks {
            if let Ok(wizard) = all.get(&block.wizard) {
                block.name = wizard.name().to_string();
            }
        }
    }
    Ok(FindWizardCodeOutput { blocks })
}
