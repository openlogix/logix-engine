//! The MCP server: one session over stdin/stdout, with the engine's tools.

use std::borrow::Cow;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use crate::mcp_progress::{McpNotifier, OUTPUT_METHOD};
use crate::progress::{NoOutput, NoProgress};
use crate::state::{self, EngineState};
use crate::tools;

pub struct EngineServer {
    state: EngineState,
}

impl EngineServer {
    pub fn new(state: EngineState) -> Self {
        EngineServer { state }
    }
}

/// The server instructions, sent to every client at `initialize`. The
/// default project model in it is only a suggestion for AI sessions with no
/// other requirements, not a standard for frontends and hosts; the engine
/// needs no project file in any format. Full text: docs/tool-api.md,
/// Default project model.
const INSTRUCTIONS: &str = "Logix Engine builds and tests FPGA designs and programs FPGA boards, using open source \
    tools that it downloads into its own folder and runs itself. Getting them can take minutes, \
    the first time and when newer releases come out, so make it a step of its own: before the \
    first other call in a session, call check_updates with cached_config_ok and check_only, \
    which is quick and downloads nothing. When its to_download and updates are empty, go on \
    without mentioning it; otherwise download them as a step of its own in your plan, telling \
    the user how much (its summary says), by calling check_updates with cached_config_ok, \
    then show its summary lines. Every request is self-contained: it names its own \
    board, source folder, source files and build folder, as absolute paths. Errors come back as \
    data with a category (design, setup, request, tool, engine or cancelled), a message and, \
    when there is one, a suggested action. Before writing a design for a board, read the \
    board in get_catalog: its resources (clock, LEDs, buttons and their pins), what designs \
    must drive (requires) and its ai_hints. Before writing a block a Wizard makes, such as \
    a PLL for another clock frequency, call get_wizards for the board: a Wizard's code fits \
    the FPGA's limits, so use run_wizard (read the Wizard's ai_hints) rather than writing the \
    cell by hand, and keep its code in the project's Wizards file with edit_wizards_file \
    (update_wizard_code tells which code a newer catalog would make differently; update it \
    only when the user asks). To rename a signal, port, parameter or module, find its uses \
    with find_name_uses rather than by a text search. To choose pins and write the pin \
    file, get_board_pins names the board's pins, list_ports gives the design's ports, and \
    edit_constraint_file edits the file's text, with the board's voltages and clock speeds, \
    and tells what's missing or wrong. To use another FPGA primitive (a cell, such as a block RAM or an LED \
    driver), read its ports and parameters in the library files \
    get_catalog's families give for its family (libraries); they're read only, and never \
    look for them in the engine folder. In testbenches, report each failed check with $error, giving the expected and actual \
    values, and keep going; use $fatal only when going on makes no sense, since it stops the \
    run there and simulate's waveform ends with it. test stops each testbench at its first \
    failure, while simulate runs to the end and opens the viewer at the first failure. End \
    with $finish, and call $dumpvars(0, <testbench module>) but never $dumpfile, as \
    https://www.openlogix.org/logix-engine/tool-api/#writing-testbenches \
    says. To show a build's resource use to people, prefer \
    build's report and report_summary text, and each resource's display_percent, over \
    numbers of your own: display_percent is \"0%\" only when none is used and \"100%\" only \
    when all are used, and anything else is rounded up. Set build's check_clocks to have it \
    fail when a clock of the design is slower than it needs to be, and clocks to give a \
    clock its target speed when the engine doesn't know it. To find out why a build failed, \
    why a design doesn't fit, is too slow or loses logic, or what a signal did in a \
    simulation, call get_artifacts with the build folder: it lists the files builds, \
    simulations, tests and diagrams left there, such as full logs, reports, netlists and \
    waveforms, with what each holds, its format and when it was made. Read and parse those \
    files freely, but lint, simulate, build and program with these tools rather than by \
    running yosys, nextpnr or other FPGA tools yourself, and tell the user when something you \
    need is missing. On Windows and Linux, a \
    board whose list_devices driver isn't ready needs it first: ask the user before calling \
    install_driver. On Windows it installs WinUSB (Windows then asks whether Logix Engine \
    may make changes, and other connected devices with the same USB IDs get it too); on \
    Linux it adds a udev rule for the board's USB IDs (the desktop asks for the user's \
    password; without one, such as over SSH, the error's details have the commands for the \
    user to run). uninstall_driver undoes it. \
    To watch or drive a design's nets while it runs on the board: list_nets lists them; \
    write a debug file (debug.toml) naming the clock, the uplink (such as the board's UART) \
    and the nets to watch and drive; build with debug_file, then program_board; open_debug \
    with the board's device (for an uplink on header pins it guesses a USB serial \
    adapter's port, port_guessed: set_debug_port changes it); read_debug and write_debug \
    read and drive the nets, open_debug_panel shows them to the person at the screen, \
    debug_state lists open sessions, edit_debug_file writes or edits a debug file's \
    text, check_debug_file checks it (with the design's fields, against the design), \
    and close_debug \
    ends the session, as https://www.openlogix.org/logix-engine/tool-api/#debugging-a-design-on-the-board \
    says, with the debug file's format in https://www.openlogix.org/logix-engine/debugger/. \
    Before debugging, read the guide for AI agents (what to watch first, how to narrow a bug \
    down, when to ask the person), https://www.openlogix.org/logix-engine/debugging-with-ai/. \
    The engine needs no project file. If your session \
    has no other requirements and the project has no layout of its own, a suggested default \
    project model is: one folder with logix.json (board, board_variant, top_module), \
    main.v, a pinout constraint file, <name>_tb.v testbenches and a _build build folder, as \
    https://www.openlogix.org/logix-engine/tool-api/#default-project-model \
    describes. A project that already has a layout of its own, such as a frontend's, keeps it: \
    follow its rules, which its AGENTS.md or CLAUDE.md may give, and don't add logix.json. Open \
    Logix frontends, such as IDEs, may have their own project model; for those, read \
    https://www.openlogix.org/llms.txt, or, if it isn't there, https://www.openlogix.org. When you set up Logix Engine for a host or an AI agent, keep it in that host's own \
    folder in ~/.logix, as every Open Logix program does: the engine program in \
    ~/.logix/<host>/engine-program and its engine folder (--engine-folder, where it \
    downloads the FPGA tools and keeps its logs) in ~/.logix/<host>/engine-data, such as \
    ~/.logix/antigravity/engine-data; never share one engine folder between hosts. Full reference, including how to launch the engine and \
    write your own client: tool API https://www.openlogix.org/logix-engine/tool-api/, \
    command line https://www.openlogix.org/logix-engine/command-line/.";

impl ServerHandler for EngineServer {
    fn get_info(&self) -> ServerConfig {
        let mut implementation = Implementation::new("logix-engine", state::ENGINE_VERSION);
        implementation.title = Some("Logix Engine".into());
        implementation.website_url = Some("https://www.openlogix.org/engine/".into());
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(implementation)
            .with_instructions(INSTRUCTIONS)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(state::PROTOCOL_VERSIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(tools::all_definitions()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        // Returning None makes rmcp skip its own validation; the engine
        // validates inputs itself, so bad input is a request error the
        // caller can read, not a protocol error.
        let _ = name;
        None
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        log::info!("Tool call: {name}");
        let token = context
            .meta
            .get_progress_token()
            .or_else(|| request.meta.as_ref().and_then(|m| m.get_progress_token()));
        // Live tool output only when the request asks for it.
        let wants_output = [Some(&context.meta), request.meta.as_ref()]
            .into_iter()
            .flatten()
            .any(|m| m.0.0.get(OUTPUT_METHOD) == Some(&serde_json::Value::Bool(true)));
        let notifier = (token.is_some() || wants_output).then(|| {
            Arc::new(McpNotifier::new(
                context.peer.clone(),
                token,
                wants_output.then(|| context.id.clone()),
            ))
        });
        let call = match &notifier {
            Some(n) => tools::Call {
                display: Default::default(),
                progress: n.clone(),
                output: n.clone(),
                cancel: context.ct.clone(),
                commands: Default::default(),
            },
            None => tools::Call {
                display: Default::default(),
                progress: Arc::new(NoProgress),
                output: Arc::new(NoOutput),
                cancel: context.ct.clone(),
                commands: Default::default(),
            },
        };
        let result = tools::call(&self.state, &name, request.arguments, &call).await;
        if let Some(n) = notifier {
            n.finish().await;
        }
        match result {
            Some(result) => Ok(result.into()),
            None => Err(McpError::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::INSTRUCTIONS;

    /// Every docs link in the instructions points to a page, and heading, of this repo's docs site
    /// (built from `docs/` by MkDocs: `docs/<page>.md` is served at `<prefix><page>/`).
    #[test]
    fn instructions_link_to_existing_docs() {
        let prefix = "https://www.openlogix.org/logix-engine/";
        let links: Vec<&str> = INSTRUCTIONS
            .split_whitespace()
            .filter_map(|word| word.trim_end_matches([',', '.']).strip_prefix(prefix))
            .collect();
        assert_eq!(
            links,
            [
                "tool-api/#writing-testbenches",
                "tool-api/#debugging-a-design-on-the-board",
                "debugger/",
                "debugging-with-ai/",
                "tool-api/#default-project-model",
                "tool-api/",
                "command-line/"
            ]
        );
        for link in links {
            let (page, anchor) = link.split_once('#').unwrap_or((link, ""));
            let page = page
                .strip_suffix('/')
                .expect("a docs site page ends with /");
            let file = format!("docs/{page}.md");
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(&file);
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{file} doesn't exist"));
            if !anchor.is_empty() {
                // MkDocs' anchor for a heading: lowercase, spaces to dashes.
                let found = text.lines().any(|line| {
                    line.strip_prefix("## ")
                        .is_some_and(|h| h.to_lowercase().replace(' ', "-") == anchor)
                });
                assert!(found, "{file} has no heading for #{anchor}");
            }
        }
    }
}
