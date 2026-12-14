//! The run_wizard tool (docs/tool-api.md): runs a Wizard for a board and
//! returns its Verilog (crate::wizards). It writes no files.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::state::EngineState;
use crate::wizards::{self, Output};

pub struct RunWizard;

impl EngineTool for RunWizard {
    const NAME: &'static str = "run_wizard";
    const DESCRIPTION: &'static str = "Runs a Wizard (get_wizards) for a board and returns \
        the Verilog it makes: text, either lines to paste into a module or, with file, a \
        whole file such as pll.v, then instantiation (how to use that file's module), what \
        it worked out (results, such as the frequency a PLL really makes and its error) and \
        warnings for the user. Parameters left out take their defaults for the board, as \
        get_wizards gives them. It writes no files: the caller puts the text where it \
        belongs. The text is between marker lines that hold the values it was made with, \
        so find_wizard_code can open it in its Wizard again: keep them. A parameter that doesn't fit, or a Wizard that can't make what was asked \
        (a frequency the PLL can't reach), is a request error saying why.";
    const READ_ONLY: bool = true;
    type Input = RunWizardInput;
    type Output = Output;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunWizardInput {
    /// The Wizard's ID, as get_wizards gives it, such as pll.
    pub wizard: String,
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The parameters' values, by ID, such as {"output_mhz": 48}. Those left
    /// out take their defaults for the board.
    #[serde(default)]
    pub parameters: BTreeMap<String, Value>,
}

pub async fn run(
    state: &EngineState,
    input: RunWizardInput,
    call: &Call,
) -> Result<Output, ToolError> {
    let (all, board, context) = super::get_wizards::prepare(
        state,
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
        call,
    )
    .await?;
    let wizard = all.get(&input.wizard)?.clone();
    tokio::task::spawn_blocking(move || wizards::run(&wizard, &context, &board, &input.parameters))
        .await
        .map_err(|e| ToolError::engine(format!("run_wizard failed: {e}")))?
}
