//! The get_board_pins tool (docs/tool-api.md): a board's pins as people
//! know them, for choosing a port's pin (crate::board_pins).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, EngineTool};
use crate::board::ResolvedBoard;
use crate::board_pins::{self, BoardPins};
use crate::errors::ToolError;
use crate::state::EngineState;

pub struct GetBoardPins;

impl EngineTool for GetBoardPins {
    const NAME: &'static str = "get_board_pins";
    const DESCRIPTION: &'static str = "Gives a board's FPGA pins as people know them, to \
        choose a design's pins from: in groups, in the order to offer them (clocks, LEDs, \
        buttons, the serial port, PMODs and headers laid out as on the board, then the \
        FPGA's other pins), each pin with what the board wires it to (\"LED 0\", \"PMOD 1, \
        pin 3\"), the I/O standard to use there, the board clock's speed and a warning when \
        something else uses it, such as the flash memory. settings gives what the board's \
        pin file can say about a port besides its pin (voltage, pull resistor, drive \
        strength, clock speed), with the values to offer. edit_constraint_file writes the \
        choices.";
    const READ_ONLY: bool = true;
    type Input = GetBoardPinsInput;
    type Output = GetBoardPinsOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetBoardPinsInput {
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetBoardPinsOutput {
    #[serde(flatten)]
    pub board_pins: BoardPins,
}

pub async fn run(
    state: &EngineState,
    input: GetBoardPinsInput,
    call: &Call,
) -> Result<GetBoardPinsOutput, ToolError> {
    let (_, board_pins) = read(
        state,
        call,
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
    )
    .await?;
    Ok(GetBoardPinsOutput { board_pins })
}

/// The board and its pins, downloading the FPGA tools' databases first if
/// needed.
pub(crate) async fn read(
    state: &EngineState,
    call: &Call,
    board: &str,
    variant: &Option<crate::catalog::VariantChoice>,
    custom_boards_folder: Option<&str>,
) -> Result<(ResolvedBoard, BoardPins), ToolError> {
    state.ensure_packages(call).await?;
    let custom = crate::custom_boards::load(custom_boards_folder)?;
    let board = crate::board::resolve(board, variant, &custom)?;
    let core = state.packages.core_dir()?;
    // Unpacking a Gowin database takes a moment: off the async threads.
    super::blocking(move || {
        let pins = board_pins::read(&core, &board)?;
        Ok((board, pins))
    })
    .await
}
