//! The get_artifacts tool (docs/tool-api.md, Tables 82 to 86).

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::EngineTool;
use crate::artifacts::{
    self, Artifact, OperationCommand, OperationInputs, OperationStatus, OperationTool,
};
use crate::errors::ToolError;
use crate::paths;
use crate::state::EngineState;

pub struct GetArtifacts;

impl EngineTool for GetArtifacts {
    const NAME: &'static str = "get_artifacts";
    const DESCRIPTION: &'static str = "Lists the files that build, simulate, test and diagram \
        left in a build folder, and says what each one holds, its format, the program that \
        made it and when: such as the full logs of synthesis and place and route, the timing \
        and resource report, netlists, the bitstream, waveforms and diagrams. For each \
        operation's last run it also gives how it ended, what it worked on and the commands it \
        ran. Use it to find out why a build failed, why a design doesn't fit, is too slow or \
        loses logic, or what a signal did in a simulation, then read, search or parse the files \
        yourself. It needs only the build folder, runs nothing and changes nothing. The files \
        show the design as it was when the operation ran: after changing the sources, run it \
        again. clean_build deletes the files.";
    const READ_ONLY: bool = true;
    type Input = GetArtifactsInput;
    type Output = GetArtifactsOutput;
}

/// Whose files to list.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetArtifactsInput {
    /// The build folder of the operations, as an absolute path. One of its
    /// last two folder names must contain "build".
    pub build_folder: String,
}

/// The operations that ran in the build folder, with their files.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetArtifactsOutput {
    /// The last build, the last simulate or test of each testbench, and the
    /// last diagram of each starting module, the newest first. They may be
    /// of different versions of the design: compare their times.
    pub operations: Vec<Operation>,
}

/// The last run of an operation.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    /// The tool that ran.
    pub tool: OperationTool,
    pub status: OperationStatus,
    /// Why it failed, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When it started, in UTC, such as 2026-12-27T18:04:05Z. A build that
    /// found nothing to do keeps the times and commands of the build that
    /// made its files; they're omitted when an older engine made them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// When it ended, in UTC. Omitted when it's unfinished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The version of Logix Engine that ran it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_version: Option<String>,
    /// What it worked on.
    pub inputs: OperationInputs,
    /// The programs it ran, in order, with their versions.
    pub commands: Vec<OperationCommand>,
    /// The files it left, the most useful first. The engine's own records
    /// aren't listed, nor are files that other programs or people put in the
    /// folder.
    pub files: Vec<Artifact>,
}

pub fn run(
    _state: &EngineState,
    input: GetArtifactsInput,
) -> Result<GetArtifactsOutput, ToolError> {
    paths::check_build_folder(&input.build_folder, paths::home_folder().as_deref(), None)
        .map_err(|e| ToolError::request(format!("build_folder: {e}.")))?;
    let operations: Vec<Operation> = artifacts::list(Path::new(&input.build_folder))
        .into_iter()
        .map(|(r, files)| Operation {
            tool: r.tool,
            status: r.status,
            message: r.message,
            started_at: r.started_ms.map(artifacts::utc),
            finished_at: r.finished_ms.map(artifacts::utc),
            engine_version: r.engine_version,
            inputs: r.inputs,
            commands: r.commands,
            files,
        })
        .collect();
    if operations.is_empty() {
        return Err(ToolError::request(format!(
            "No artifacts are recorded in {}. Give the build_folder of a build, simulate, test or \
             diagram call, or run one first (also when only an older Logix Engine ran there).",
            input.build_folder
        )));
    }
    Ok(GetArtifactsOutput { operations })
}
