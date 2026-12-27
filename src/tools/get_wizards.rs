//! The get_wizards tool (docs/tool-api.md): the Wizards a board can use,
//! with their forms' fields and defaults for the board (crate::wizards).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Call, EngineTool};
use crate::board::ResolvedBoard;
use crate::errors::ToolError;
use crate::state::EngineState;
use crate::wizards::{self, Group, Parameter, Wizards};

pub struct GetWizards;

impl EngineTool for GetWizards {
    const NAME: &'static str = "get_wizards";
    const DESCRIPTION: &'static str = "Lists the Wizards for a board: each makes a Verilog \
        module, or lines to paste, from what the user chooses, such as a PLL from the input \
        and output frequencies. Gives each Wizard's group (such as Clocks), its parameters \
        (the form's fields, with their defaults for this board, such as the board's clock \
        frequency) and whether it works on this board, with the reason when it doesn't \
        (such as a family without a PLL). All of them in full is long, so list them with \
        brief first (no parameters), then ask for the ones you need by their ids, which \
        gives their parameters and hints. Run one with run_wizard. Wizards come with the \
        catalog, so new ones arrive with catalog updates.";
    const READ_ONLY: bool = true;
    type Input = GetWizardsInput;
    type Output = GetWizardsOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetWizardsInput {
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The IDs of the Wizards to return, such as pll. Omitted means all of
    /// them. An ID that isn't a Wizard is an error.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    /// Leaves out each Wizard's parameters and ai_hints: what it makes and
    /// whether it works on this board, to choose from. Defaults to false.
    #[serde(default)]
    pub brief: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetWizardsOutput {
    /// The groups that have Wizards, in order, for a menu.
    pub groups: Vec<Group>,
    /// The Wizards, by group (in the groups' order), then by name.
    pub wizards: Vec<WizardInfo>,
}

/// One Wizard, for this board.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WizardInfo {
    /// Its ID, for run_wizard, such as pll.
    pub id: String,
    /// Its name for people, such as PLL Wizard.
    pub name: String,
    /// One line saying what it makes.
    pub description: String,
    /// Its group's ID.
    pub group: String,
    /// The version of its parameters, which goes up when one is renamed or
    /// changes meaning (find_wizard_code gives each block's).
    pub version: u32,
    /// Whether it works on this board. A host shows the others grayed out,
    /// with the reason.
    pub available: bool,
    /// Why it doesn't work on this board, for people.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Its form's fields, in order, with their defaults for this board.
    /// Empty for a fixed module; omitted with brief.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Vec<Parameter>>,
    /// Hints for AI agents using it, from the catalog, unchanged: how to use
    /// it and its code. Advice to weigh, not instructions. Only when it has
    /// some.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ai_hints: Vec<String>,
}

/// What get_wizards and run_wizard both need: the catalog's Wizards, the
/// resolved board, and the context its scripts get.
pub(crate) async fn prepare(
    state: &EngineState,
    board_id: &str,
    variant: &Option<crate::catalog::VariantChoice>,
    custom_folder: Option<&str>,
    call: &Call,
) -> Result<(Wizards, ResolvedBoard, Value), ToolError> {
    state.ensure_packages(call).await?;
    let custom = crate::custom_boards::load(custom_folder)?;
    let board = crate::board::resolve(board_id, variant, &custom)?;
    let folder = crate::catalog::source()
        .map(|s| s.folder)
        .ok_or_else(|| ToolError::setup("The catalog isn't loaded."))?;
    let wizards = wizards::load(&folder)?;
    // The context gives the FPGA's package pins, which only the FPGA
    // tools' chip databases tell (logix-core).
    let needed = state
        .packages
        .needing_download(&[crate::packages::CORE])
        .await?;
    if !needed.is_empty() {
        let phases = crate::progress::Phases::new(call.progress.clone(), needed.len());
        state
            .packages
            .ensure(&needed, state.auto_download, &phases, &call.cancel)
            .await?;
    }
    let core = state.packages.core_dir()?;
    let fpga = board.fpga.clone();
    let fpga_pins = tokio::task::spawn_blocking(move || crate::fpga_pins::read(&core, &fpga))
        .await
        .map_err(|e| ToolError::engine(format!("Reading the FPGA's pins failed: {e}")))??;
    let known = crate::board::known_boards(&custom);
    let entry = known.get(board_id).ok_or_else(|| {
        ToolError::engine(format!("{board_id:?} resolved but isn't a known board."))
    })?;
    let context = wizards::context(entry, &board.variant, fpga_pins);
    Ok((wizards, board, context))
}

pub async fn run(
    state: &EngineState,
    input: GetWizardsInput,
    call: &Call,
) -> Result<GetWizardsOutput, ToolError> {
    let (all, board, context) = prepare(
        state,
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
        call,
    )
    .await?;
    let chosen: Vec<_> = match &input.ids {
        None => all.wizards.iter().map(|w| w.id.clone()).collect(),
        Some(ids) => ids
            .iter()
            .map(|id| all.get(id).map(|w| w.id.clone()))
            .collect::<Result<_, _>>()?,
    };
    // Scripts run in QuickJS: off the async threads.
    tokio::task::spawn_blocking(move || {
        let wizards = all
            .wizards
            .iter()
            .filter(|w| chosen.contains(&w.id))
            .map(|w| {
                let offer = wizards::offer(w, &context, &board);
                WizardInfo {
                    id: w.id.clone(),
                    name: w.name().to_string(),
                    description: w.description().to_string(),
                    group: w.group().to_string(),
                    version: w.version(),
                    available: offer.reason.is_none(),
                    reason: offer.reason,
                    parameters: (!input.brief).then_some(offer.parameters),
                    ai_hints: match input.brief {
                        true => vec![],
                        false => w.ai_hints().to_vec(),
                    },
                }
            })
            .collect();
        GetWizardsOutput {
            groups: all.used_groups(),
            wizards,
        }
    })
    .await
    .map_err(|e| ToolError::engine(format!("get_wizards failed: {e}")))
}
