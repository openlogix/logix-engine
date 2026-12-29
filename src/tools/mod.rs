//! The engine's MCP tools, from docs/tool-api.md. Each tool has an input
//! type and an output type. Their JSON schemas are generated from the Rust
//! types, so the code, the validation and the exported schemas agree.

pub mod build;
pub mod check_updates;
pub mod clean_build;
pub mod clean_logs;
pub mod close_viewers;
pub mod compare_boards;
pub mod diagram;
pub mod download_packages;
pub mod edit_constraint_file;
pub mod edit_wizards_file;
pub mod find_definition;
pub mod find_name_uses;
pub mod find_wizard_code;
pub mod format;
pub mod get_artifacts;
pub mod get_board_pins;
pub mod get_catalog;
pub mod get_engine_info;
pub mod get_fpga_pins;
pub mod get_wizards;
pub mod install_driver;
pub mod lint;
pub mod list_devices;
pub mod list_nets;
pub mod list_ports;
pub mod open_waveform;
pub mod program_board;
pub mod run_wizard;
pub mod serial;
pub mod simulate;
pub mod test;
pub mod uninstall_driver;
pub mod update_wizard_code;

use std::sync::Arc;

use rmcp::model::{CallToolResult, JsonObject, Tool, ToolAnnotations};
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;

use tokio_util::sync::CancellationToken;

use crate::errors::ToolError;
use crate::progress::{OutputSink, ProgressSink};
use crate::state::EngineState;

/// What a tool call gets besides its input: where to send progress, and a
/// token that is cancelled when the host cancels the call.
pub struct Call {
    pub progress: Arc<dyn ProgressSink>,
    /// Live tool output, line by line.
    pub output: Arc<dyn OutputSink>,
    pub cancel: CancellationToken,
    /// The programs the call ran, for the result's commands list.
    pub commands: Arc<crate::commands::CommandLog>,
    /// How the request names paths for people (`display_paths`). The live
    /// output and the result are named by it already; a tool uses it only
    /// for text it writes elsewhere, such as the diagram's labels.
    pub display: Arc<crate::display_paths::Display>,
}

impl Call {
    /// The same call with another progress sink, for a step of it with
    /// phases of its own.
    pub fn with_progress(&self, progress: Arc<dyn ProgressSink>) -> Call {
        Call {
            progress,
            output: self.output.clone(),
            cancel: self.cancel.clone(),
            commands: self.commands.clone(),
            display: self.display.clone(),
        }
    }

    /// A call with the given progress sink and no live output.
    pub fn new(progress: Arc<dyn ProgressSink>, cancel: CancellationToken) -> Self {
        Call {
            progress,
            output: Arc::new(crate::progress::NoOutput),
            cancel,
            commands: Default::default(),
            display: Default::default(),
        }
    }
}

/// The files a call read and checked, for its checked_files: the listed
/// files, then the files they include (the engine's own include search),
/// then `extra`, such as the constraint file. Named as the request names
/// files: relative to the source folder `src`.
pub fn checked_files(src: &std::path::Path, listed: &[String], extra: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let includes = crate::build::find_includes(src, listed).unwrap_or_default();
    for f in listed
        .iter()
        .cloned()
        .chain(includes)
        .chain(extra.iter().map(|e| e.to_string()))
    {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// A design error with the files the call checked in data.checked_files,
/// as a result has them, so a host replaces those files' old problems
/// when a check fails too.
pub fn with_checked<O>(result: Result<O, ToolError>, files: &[String]) -> Result<O, ToolError> {
    result.map_err(|mut e| {
        if e.category == crate::errors::Category::Design {
            e.data
                .get_or_insert_with(Default::default)
                .insert("checked_files".into(), serde_json::json!(files));
        }
        e
    })
}

/// A tool's name, description and types.
pub trait EngineTool {
    const NAME: &'static str;
    /// What the tool does, for hosts and AI agents that learn the tools from
    /// their descriptions alone.
    const DESCRIPTION: &'static str;
    /// True if the tool changes nothing, on disk or on a board.
    const READ_ONLY: bool;
    /// True if the tool may use the network, such as to download packages.
    const OPEN_WORLD: bool = false;
    type Input: DeserializeOwned + JsonSchema;
    type Output: Serialize + JsonSchema;
}

/// The JSON schema of a type, as an MCP schema object.
pub fn schema_of<T: JsonSchema>() -> JsonObject {
    let mut value = serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default();
    remove_number_formats(&mut value);
    match value {
        serde_json::Value::Object(map) => map,
        _ => unreachable!("a derived schema is a JSON object"),
    }
}

/// Removes the number formats schemars adds, such as "uint32" and "double".
/// They aren't standard JSON Schema formats, so clients warn about them, and
/// the ranges are already given by minimum and maximum.
fn remove_number_formats(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let numeric = map.get("format").and_then(|f| f.as_str()).is_some_and(|f| {
                f.starts_with("int") || f.starts_with("uint") || f == "float" || f == "double"
            });
            if numeric {
                map.remove("format");
            }
            for v in map.values_mut() {
                remove_number_formats(v);
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(remove_number_formats),
        _ => {}
    }
}

/// The MCP definition of a tool, as `tools/list` returns it.
pub fn definition<T: EngineTool>() -> Tool {
    let mut annotations = ToolAnnotations::default();
    annotations.read_only_hint = Some(T::READ_ONLY);
    annotations.destructive_hint = Some(false);
    annotations.open_world_hint = Some(T::OPEN_WORLD);
    Tool::new(T::NAME, T::DESCRIPTION, Arc::new(schema_of::<T::Input>()))
        .with_raw_output_schema(Arc::new(schema_of::<T::Output>()))
        .with_annotations(annotations)
}

/// All tools, in the order `tools/list` returns them.
/// The tools that use no packages: every other tool makes sure all the
/// packages are ready, and loads the catalog, before it runs
/// (`EngineState::ensure_packages`; the user's decision, 2026-12-09: one
/// rule for every tool, in place of each tool getting only what it used).
/// download_packages and check_updates get the packages themselves (they
/// may use the network even with automatic download off). A test checks
/// that no tool naming a board is here.
const NO_PACKAGES: [&str; 20] = [
    find_definition::FindDefinition::NAME,
    find_name_uses::FindNameUses::NAME,
    get_engine_info::GetEngineInfo::NAME,
    get_artifacts::GetArtifacts::NAME,
    clean_build::CleanBuild::NAME,
    clean_logs::CleanLogs::NAME,
    close_viewers::CloseViewers::NAME,
    serial::OpenSerial::NAME,
    serial::ReadSerial::NAME,
    serial::WriteSerial::NAME,
    serial::CloseSerial::NAME,
    crate::debug::session::DebugOpen::NAME,
    crate::debug::session::DebugRead::NAME,
    crate::debug::session::DebugWrite::NAME,
    crate::debug::session::DebugSetPort::NAME,
    crate::debug::session::DebugClose::NAME,
    crate::debug::panel::DebugPanel::NAME,
    crate::debug::edit::EditDebugFile::NAME,
    download_packages::DownloadPackages::NAME,
    check_updates::CheckUpdates::NAME,
];

pub fn all_definitions() -> Vec<Tool> {
    vec![
        definition::<get_engine_info::GetEngineInfo>(),
        definition::<download_packages::DownloadPackages>(),
        definition::<check_updates::CheckUpdates>(),
        definition::<get_catalog::GetCatalog>(),
        definition::<compare_boards::CompareBoards>(),
        definition::<get_fpga_pins::GetFpgaPins>(),
        definition::<get_board_pins::GetBoardPins>(),
        definition::<list_ports::ListPorts>(),
        definition::<edit_constraint_file::EditConstraintFile>(),
        definition::<get_wizards::GetWizards>(),
        definition::<run_wizard::RunWizard>(),
        definition::<find_wizard_code::FindWizardCode>(),
        definition::<edit_wizards_file::EditWizardsFile>(),
        definition::<update_wizard_code::UpdateWizardCode>(),
        definition::<lint::Lint>(),
        definition::<test::Test>(),
        definition::<simulate::Simulate>(),
        definition::<open_waveform::OpenWaveform>(),
        definition::<format::Format>(),
        definition::<find_name_uses::FindNameUses>(),
        definition::<find_definition::FindDefinition>(),
        definition::<diagram::Diagram>(),
        definition::<close_viewers::CloseViewers>(),
        definition::<build::Build>(),
        definition::<get_artifacts::GetArtifacts>(),
        definition::<clean_build::CleanBuild>(),
        definition::<clean_logs::CleanLogs>(),
        definition::<list_devices::ListDevices>(),
        definition::<program_board::ProgramBoard>(),
        definition::<install_driver::InstallDriver>(),
        definition::<uninstall_driver::UninstallDriver>(),
        definition::<serial::OpenSerial>(),
        definition::<serial::ReadSerial>(),
        definition::<serial::WriteSerial>(),
        definition::<serial::CloseSerial>(),
        definition::<list_nets::ListNets>(),
        definition::<crate::debug::session::DebugOpen>(),
        definition::<crate::debug::session::DebugRead>(),
        definition::<crate::debug::session::DebugWrite>(),
        definition::<crate::debug::session::DebugSetPort>(),
        definition::<crate::debug::session::DebugClose>(),
        definition::<crate::debug::session::DebugState>(),
        definition::<crate::debug::check::CheckDebugFile>(),
        definition::<crate::debug::edit::EditDebugFile>(),
        definition::<crate::debug::panel::DebugPanel>(),
    ]
}

/// Runs a tool's blocking work, such as serial I/O, on a thread of its own.
async fn blocking<O: Send + 'static>(
    f: impl FnOnce() -> Result<O, ToolError> + Send + 'static,
) -> Result<O, ToolError> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(ToolError::engine(format!("The tool's thread failed: {e}"))))
}

/// Parses a tool's arguments. A request that doesn't match the input schema
/// is a request error that names the problem, so the caller can fix it.
pub fn parse_input<T: EngineTool>(arguments: Option<JsonObject>) -> Result<T::Input, ToolError> {
    let value = serde_json::Value::Object(arguments.unwrap_or_default());
    serde_json::from_value(value)
        .map_err(|e| ToolError::request(format!("Invalid input for the {} tool: {e}.", T::NAME)))
}

/// Turns a tool's result into an MCP tool result: the output or the error
/// object as structured content, with the error flag set for errors, and
/// paths named as the request's display paths say.
pub fn to_call_result<O: Serialize>(
    display: &crate::display_paths::Display,
    result: Result<O, ToolError>,
) -> CallToolResult {
    let (mut value, is_error) = match result {
        Ok(output) => match serde_json::to_value(output) {
            Ok(v) => (v, false),
            Err(e) => (
                to_value(&ToolError::engine(format!(
                    "Can't encode the tool output: {e}"
                ))),
                true,
            ),
        },
        Err(err) => (to_value(&err), true),
    };
    display.json(&mut value);
    if is_error {
        log::info!("Tool error: {value}");
        CallToolResult::structured_error(value)
    } else {
        CallToolResult::structured(value)
    }
}

fn to_value(err: &ToolError) -> serde_json::Value {
    serde_json::to_value(err).unwrap_or_else(|_| serde_json::json!({"category": "engine"}))
}

/// Puts the commands a failed call ran into its error's data, as
/// data.commands, so a failure can be reproduced without the engine.
fn with_commands<O>(result: Result<O, ToolError>, call: &Call) -> Result<O, ToolError> {
    result.map_err(|mut err| {
        let commands = call.commands.take();
        if !commands.is_empty() {
            err.data.get_or_insert_with(Default::default).insert(
                "commands".into(),
                serde_json::to_value(commands).unwrap_or_default(),
            );
        }
        err
    })
}

/// Runs a tool by name. Returns None for an unknown tool.
pub async fn call(
    state: &EngineState,
    name: &str,
    arguments: Option<JsonObject>,
    call: &Call,
) -> Option<CallToolResult> {
    use crate::debug::panel::DebugPanel;
    use crate::debug::session::{
        self as debug, DebugClose, DebugOpen, DebugRead, DebugSetPort, DebugState, DebugWrite,
    };
    use build::Build;
    use check_updates::CheckUpdates;
    use clean_build::CleanBuild;
    use clean_logs::CleanLogs;
    use close_viewers::CloseViewers;
    use compare_boards::CompareBoards;
    use diagram::Diagram;
    use download_packages::DownloadPackages;
    use edit_constraint_file::EditConstraintFile;
    use edit_wizards_file::EditWizardsFile;
    use find_definition::FindDefinition;
    use find_name_uses::FindNameUses;
    use find_wizard_code::FindWizardCode;
    use format::Format;
    use get_artifacts::GetArtifacts;
    use get_board_pins::GetBoardPins;
    use get_catalog::GetCatalog;
    use get_engine_info::GetEngineInfo;
    use get_fpga_pins::GetFpgaPins;
    use get_wizards::GetWizards;
    use install_driver::InstallDriver;
    use lint::Lint;
    use list_devices::ListDevices;
    use list_nets::ListNets;
    use list_ports::ListPorts;
    use open_waveform::OpenWaveform;
    use program_board::ProgramBoard;
    use run_wizard::RunWizard;
    use serial::{CloseSerial, OpenSerial, ReadSerial, WriteSerial};
    use simulate::Simulate;
    use test::Test;
    use uninstall_driver::UninstallDriver;
    use update_wizard_code::UpdateWizardCode;
    // Paths named as the request says: in the live output now, in the
    // result below.
    let display = match crate::display_paths::Display::from_arguments(arguments.as_ref()) {
        Ok(d) => Arc::new(d),
        Err(e) => return Some(to_call_result::<()>(&Default::default(), Err(e))),
    };
    let named = Call {
        progress: call.progress.clone(),
        output: Arc::new(crate::display_paths::DisplayOutput {
            inner: call.output.clone(),
            display: display.clone(),
        }),
        cancel: call.cancel.clone(),
        commands: call.commands.clone(),
        display: display.clone(),
    };
    let call = &named;
    let display = &*display;
    // Every tool that uses packages gets them all first, and the catalog
    // loaded. It never switches to newer releases: only check_updates (and
    // download_packages) do, so a host knows what every call runs on.
    if !NO_PACKAGES.contains(&name)
        && all_definitions().iter().any(|t| t.name == name)
        && let Err(e) = state.ensure_packages(call).await
    {
        return Some(to_call_result::<()>(display, with_commands(Err(e), call)));
    }
    let result = match name {
        GetEngineInfo::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<GetEngineInfo>(arguments)
                    .and_then(|i| get_engine_info::run(state, i)),
                call,
            ),
        ),
        GetCatalog::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<GetCatalog>(arguments).and_then(|i| get_catalog::run(state, i)),
                call,
            ),
        ),
        CompareBoards::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<CompareBoards>(arguments).and_then(compare_boards::run),
                call,
            ),
        ),
        Build::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Build>(arguments) {
                    Ok(input) => build::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        Lint::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Lint>(arguments) {
                    Ok(input) => lint::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        Test::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Test>(arguments) {
                    Ok(input) => test::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        Simulate::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Simulate>(arguments) {
                    Ok(input) => simulate::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        Format::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Format>(arguments) {
                    Ok(input) => format::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        Diagram::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<Diagram>(arguments) {
                    Ok(input) => diagram::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        OpenWaveform::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<OpenWaveform>(arguments).and_then(|i| open_waveform::run(state, i)),
                call,
            ),
        ),
        GetArtifacts::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<GetArtifacts>(arguments).and_then(|i| get_artifacts::run(state, i)),
                call,
            ),
        ),
        CleanBuild::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<CleanBuild>(arguments).and_then(|i| clean_build::run(state, i)),
                call,
            ),
        ),
        CleanLogs::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<CleanLogs>(arguments).and_then(|i| clean_logs::run(state, i)),
                call,
            ),
        ),
        CloseViewers::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<CloseViewers>(arguments).and_then(|i| close_viewers::run(state, i)),
                call,
            ),
        ),
        ListDevices::NAME => to_call_result(
            display,
            with_commands(
                parse_input::<ListDevices>(arguments).and_then(|i| list_devices::run(state, i)),
                call,
            ),
        ),
        ProgramBoard::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<ProgramBoard>(arguments) {
                    Ok(input) => program_board::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        InstallDriver::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<InstallDriver>(arguments) {
                    Ok(input) => install_driver::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        UninstallDriver::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<UninstallDriver>(arguments) {
                    Ok(input) => uninstall_driver::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        DownloadPackages::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<DownloadPackages>(arguments) {
                    Ok(input) => download_packages::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        CheckUpdates::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<CheckUpdates>(arguments) {
                    Ok(input) => check_updates::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        OpenSerial::NAME => to_call_result(
            display,
            parse_input::<OpenSerial>(arguments).and_then(serial::open),
        ),
        ReadSerial::NAME => to_call_result(
            display,
            match parse_input::<ReadSerial>(arguments) {
                Ok(input) => serial::read(input).await,
                Err(e) => Err(e),
            },
        ),
        WriteSerial::NAME => to_call_result(
            display,
            parse_input::<WriteSerial>(arguments).and_then(serial::write),
        ),
        CloseSerial::NAME => to_call_result(
            display,
            parse_input::<CloseSerial>(arguments).and_then(serial::close),
        ),
        GetFpgaPins::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<GetFpgaPins>(arguments) {
                    Ok(input) => get_fpga_pins::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        GetBoardPins::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<GetBoardPins>(arguments) {
                    Ok(input) => get_board_pins::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        ListPorts::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<ListPorts>(arguments) {
                    Ok(input) => list_ports::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        EditConstraintFile::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<EditConstraintFile>(arguments) {
                    Ok(input) => edit_constraint_file::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        GetWizards::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<GetWizards>(arguments) {
                    Ok(input) => get_wizards::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        RunWizard::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<RunWizard>(arguments) {
                    Ok(input) => run_wizard::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        EditWizardsFile::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<EditWizardsFile>(arguments) {
                    Ok(input) => edit_wizards_file::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        UpdateWizardCode::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<UpdateWizardCode>(arguments) {
                    Ok(input) => update_wizard_code::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        FindDefinition::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<FindDefinition>(arguments) {
                    Ok(input) => find_definition::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        FindNameUses::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<FindNameUses>(arguments) {
                    Ok(input) => find_name_uses::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        FindWizardCode::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<FindWizardCode>(arguments) {
                    Ok(input) => find_wizard_code::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        ListNets::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<ListNets>(arguments) {
                    Ok(input) => list_nets::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        // The session tools wait on the board's serial port: off the async
        // threads.
        DebugOpen::NAME => to_call_result(
            display,
            match parse_input::<DebugOpen>(arguments) {
                Ok(input) => blocking(move || debug::open(input)).await,
                Err(e) => Err(e),
            },
        ),
        DebugRead::NAME => to_call_result(
            display,
            match parse_input::<DebugRead>(arguments) {
                Ok(input) => blocking(move || debug::read(input)).await,
                Err(e) => Err(e),
            },
        ),
        DebugWrite::NAME => to_call_result(
            display,
            match parse_input::<DebugWrite>(arguments) {
                Ok(input) => blocking(move || debug::write(input)).await,
                Err(e) => Err(e),
            },
        ),
        DebugSetPort::NAME => to_call_result(
            display,
            match parse_input::<DebugSetPort>(arguments) {
                Ok(input) => blocking(move || debug::set_port(input)).await,
                Err(e) => Err(e),
            },
        ),
        DebugState::NAME => to_call_result(
            display,
            match parse_input::<DebugState>(arguments) {
                Ok(input) => blocking(move || debug::state(input)).await,
                Err(e) => Err(e),
            },
        ),
        crate::debug::check::CheckDebugFile::NAME => to_call_result(
            display,
            with_commands(
                match parse_input::<crate::debug::check::CheckDebugFile>(arguments) {
                    Ok(input) => crate::debug::check::run(state, input, call).await,
                    Err(e) => Err(e),
                },
                call,
            ),
        ),
        crate::debug::edit::EditDebugFile::NAME => to_call_result(
            display,
            parse_input::<crate::debug::edit::EditDebugFile>(arguments)
                .and_then(crate::debug::edit::run),
        ),
        DebugClose::NAME => to_call_result(
            display,
            parse_input::<DebugClose>(arguments).and_then(debug::close),
        ),
        DebugPanel::NAME => to_call_result(
            display,
            match parse_input::<DebugPanel>(arguments) {
                Ok(input) => crate::debug::panel::run(input).await,
                Err(e) => Err(e),
            },
        ),
        _ => return None,
    };
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_that_names_a_board_gets_the_packages_first() {
        for tool in all_definitions() {
            let props = tool
                .input_schema
                .get("properties")
                .and_then(|p| p.as_object());
            let names_board =
                props.is_some_and(|p| p.contains_key("board") || p.contains_key("from_board"));
            if names_board {
                assert!(!NO_PACKAGES.contains(&&*tool.name), "{}", tool.name);
            }
        }
        assert!(!NO_PACKAGES.contains(&get_catalog::GetCatalog::NAME));
        for name in NO_PACKAGES {
            assert!(all_definitions().iter().any(|t| t.name == name), "{name}");
        }
    }

    #[test]
    fn every_tool_has_object_schemas_and_a_description() {
        for tool in all_definitions() {
            assert_eq!(
                tool.input_schema.get("type"),
                Some(&"object".into()),
                "{}",
                tool.name
            );
            let out = tool.output_schema.as_ref().expect("output schema");
            assert_eq!(out.get("type"), Some(&"object".into()), "{}", tool.name);
            assert!(tool.description.as_deref().is_some_and(|d| d.len() > 40));
        }
    }

    /// A field left out when it's empty mustn't be required by its tool's
    /// output schema: strict clients, such as Claude Code, refuse the whole
    /// result (found with clean agents, 2026-12-27). schemars takes a field
    /// as optional when it's an Option or has a serde default.
    #[test]
    fn fields_that_may_be_left_out_are_optional_in_the_schemas() {
        fn sources(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    sources(&path, files);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let skip = concat!("skip_serializing", "_if = ");
        let (mut checked, mut wrong) = (0, Vec::new());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for (at, _) in text.match_indices(skip) {
                checked += 1;
                let start = text[..at].rfind("#[serde(").unwrap();
                let end = at + text[at..].find(")]").unwrap();
                // The field: the first line that's no attribute or comment.
                let field = text[end + 2..]
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty() && !l.starts_with("#[") && !l.starts_with("//"))
                    .unwrap();
                if !text[start..end].contains("default") && !field.contains(": Option<") {
                    wrong.push(format!("{}: {field}", file.display()));
                }
            }
        }
        assert!(checked > 100, "{checked}");
        assert!(wrong.is_empty(), "add `default` to serde's: {wrong:#?}");
    }

    /// Small models guess an input's form when its schema names none: they
    /// sent edit_wizards_file's operation, a $ref alone, as an object
    /// (found with clean agents, 2026-12-27).
    #[test]
    fn every_required_input_names_its_type() {
        for tool in all_definitions() {
            let schema = serde_json::Value::Object(tool.input_schema.as_ref().clone());
            let required = schema["required"].as_array().cloned().unwrap_or_default();
            for name in required {
                let input = &schema["properties"][name.as_str().unwrap()];
                assert!(input.get("type").is_some(), "{} {name}: {input}", tool.name);
            }
        }
    }

    #[test]
    fn schemas_use_only_standard_formats() {
        let all = serde_json::to_string(&all_definitions()).unwrap();
        for f in ["uint", "int8", "int16", "int32", "int64", "double", "float"] {
            assert!(!all.contains(&format!("\"format\":\"{f}")), "format {f}");
        }
    }

    #[test]
    fn checked_files_are_the_listed_files_then_their_includes() {
        let tmp = tempfile::tempdir().unwrap();
        let src = dunce::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir(src.join("rtl")).unwrap();
        std::fs::write(src.join("main.v"), "`include \"defs.vh\"\n").unwrap();
        std::fs::write(src.join("rtl/uart.v"), "`include \"uart.vh\"\n").unwrap();
        std::fs::write(src.join("defs.vh"), "").unwrap();
        std::fs::write(src.join("rtl/uart.vh"), "").unwrap();
        let listed = ["main.v".to_string(), "rtl/uart.v".to_string()];
        assert_eq!(
            checked_files(&src, &listed, &["pinout.pcf", "main.v"]),
            [
                "main.v",
                "rtl/uart.v",
                "defs.vh",
                "rtl/uart.vh",
                "pinout.pcf"
            ]
        );
        // A design error carries them; others don't.
        let files = vec!["main.v".to_string()];
        let e = with_checked::<()>(
            Err(ToolError::new(crate::errors::Category::Design, "x")),
            &files,
        )
        .unwrap_err();
        assert_eq!(
            e.data.unwrap()["checked_files"],
            serde_json::json!(["main.v"])
        );
        let e = with_checked::<()>(Err(ToolError::request("x")), &files).unwrap_err();
        assert!(e.data.is_none());
    }

    #[test]
    fn unknown_input_fields_are_request_errors() {
        let mut args = JsonObject::new();
        args.insert("bogus".into(), 1.into());
        let err = parse_input::<get_engine_info::GetEngineInfo>(Some(args)).unwrap_err();
        assert_eq!(err.category, crate::errors::Category::Request);
        assert!(err.message.contains("bogus"), "{}", err.message);
    }
}
