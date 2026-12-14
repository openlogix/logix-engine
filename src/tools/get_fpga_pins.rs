//! The get_fpga_pins tool (docs/tool-api.md): a catalog FPGA's package
//! pins, so a host can offer them where people type pins and check them
//! (such as the debugger's TX and RX pins in Logix IDE's net picker).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::fpga_pins::{self, FpgaPin};
use crate::state::EngineState;

pub struct GetFpgaPins;

impl EngineTool for GetFpgaPins {
    const NAME: &'static str = "get_fpga_pins";
    const DESCRIPTION: &'static str = "Lists an FPGA's package pins: the names a board's pin \
        fields (pin, pins, tx, rx, header positions) may use, as board files and constraint \
        files name them, such as 35 or B2. Only pins the FPGA's I/O can use are listed, in \
        natural order (A2 before A10), each with its function where the FPGA tools' device \
        database gives one (iCE40, Gowin and Xilinx). It reads the databases the place and route \
        tools check pins against, from logix-core, which it downloads first if needed. Takes \
        a catalog FPGA's ID (fpga_id, as get_catalog and board files give it).";
    const READ_ONLY: bool = true;
    type Input = GetFpgaPinsInput;
    type Output = GetFpgaPinsOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetFpgaPinsInput {
    /// The FPGA's ID in the catalog, such as ice40up5k-sg48, as a board's
    /// fpga_id.
    pub fpga_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetFpgaPinsOutput {
    /// The FPGA's ID, as given.
    pub fpga_id: String,
    /// The vendor's part number, such as ICE40UP5K-SG48.
    pub part_number: String,
    /// The package pins, in natural order.
    pub pins: Vec<FpgaPin>,
}

pub async fn run(
    state: &EngineState,
    input: GetFpgaPinsInput,
    call: &Call,
) -> Result<GetFpgaPinsOutput, ToolError> {
    state.ensure_packages(call).await?;
    let fpga = crate::catalog::get()
        .fpgas
        .get(&input.fpga_id)
        .cloned()
        .ok_or_else(|| {
            ToolError::request(format!(
                "{:?} isn't an FPGA in the catalog. Use get_catalog to list them.",
                input.fpga_id
            ))
        })?;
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
    // Unpacking a Gowin database takes a moment: off the async threads.
    let pins =
        tokio::task::spawn_blocking(move || fpga_pins::read(&core, &fpga).map(|p| (fpga, p)))
            .await
            .map_err(|e| ToolError::engine(format!("get_fpga_pins failed: {e}")))?;
    let (fpga, pins) = pins?;
    Ok(GetFpgaPinsOutput {
        fpga_id: input.fpga_id,
        part_number: fpga.part_number,
        pins,
    })
}
