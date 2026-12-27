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
const INSTRUCTIONS: &str = "Logix Engine builds, simulates and tests FPGA designs, and programs and debugs FPGA \
    boards, with open source tools that it downloads and runs itself. Use its tools for this \
    rather than running yosys, nextpnr or other FPGA tools yourself, and tell the user when \
    something you need is missing. Each tool's description has its details.\n\
    FIRST: before the first other call in a session, call check_updates with \
    cached_config_ok and check_only (quick, downloads nothing). When its to_download and \
    updates are empty, go on without mentioning it. Otherwise make the download a step of \
    its own in your plan, since it can take minutes: tell the user how much (its summary \
    says), call check_updates with cached_config_ok, and show its summary lines.\n\
    REQUESTS are self-contained: each names its board, source folder, source files and build \
    folder, as absolute paths. The engine needs no project file. Errors have a category \
    (design, setup, request, tool, engine or cancelled), a message and, when there is one, a \
    suggested action.\n\
    DESIGN: before writing a design for a board, read the board in get_catalog (find its ID \
    with boards.brief): its resources (clock, LEDs, buttons and their pins), what designs \
    must drive (requires) and its ai_hints. A board that isn't there needs a board file: \
    get_catalog's description has an example. Wizards make tested modules for common blocks, \
    such as a PLL, clock divider, debouncer, PWM, UART, SPI, I2C, FIFO or RAM. When a design \
    needs one, look in get_wizards for the board (brief, then the one you need by its ID) \
    and use run_wizard rather than writing it by hand; keep its code in the project's \
    Wizards file with edit_wizards_file, and update it (update_wizard_code) only when the \
    user asks. For another FPGA primitive, read its ports in the library files that \
    get_catalog's families give. For pins, use get_board_pins, list_ports and \
    edit_constraint_file. To rename something, use find_name_uses rather than a text search.\n\
    TEST: in testbenches, report each failed check with $error, with the expected and actual \
    values, and keep going; end with $finish; call $dumpvars(0, <testbench module>), never \
    $dumpfile. test checks testbenches; simulate also opens the waveform for the user.\n\
    BUILD: set check_clocks to fail a build whose clock is too slow. Show people its report \
    and display_percent rather than numbers of your own. To find out why a build failed, why \
    a design doesn't fit, is too slow or loses logic, or what a signal did in a simulation, \
    call get_artifacts with the build folder: it names the full logs, reports, netlists and \
    waveforms, for you to read and parse freely.\n\
    BOARD: list_devices finds connected boards, and program_board programs one. On Windows \
    and Linux, ask the user before install_driver.\n\
    DEBUG a design while it runs on the board: read \
    https://www.openlogix.org/logix-engine/debugging-with-ai/ first. Then list_nets, a debug \
    file (edit_debug_file, check_debug_file), build with debug_file, program_board, \
    open_debug, read_debug and write_debug, open_debug_panel for the user, and close_debug.\n\
    SCRIPT for the user to run without you: it starts the engine and calls its tools over MCP \
    (stdin and stdout, a JSON message per line; get_engine_info gives its program and \
    arguments). It never runs the FPGA tools in the engine's \
    folder, which move and change with updates.\n\
    PROJECT: one that has a layout of its own, such as a frontend's, keeps it: follow its \
    AGENTS.md or CLAUDE.md. Open Logix frontends, such as IDEs, may have their own project \
    model: read https://www.openlogix.org/llms.txt, or, if it isn't there, \
    https://www.openlogix.org. Otherwise, a suggested default is one folder with logix.json, \
    such as {\"board\": \"icesugar-1-5\", \"top_module\": \"main\"}, main.v, a constraint \
    file, <name>_tb.v testbenches and a _build build folder.\n\
    REFERENCE: https://www.openlogix.org/logix-engine/tool-api/ and, to set the engine up \
    for a host (each in its own ~/.logix folder), \
    https://www.openlogix.org/logix-engine/command-line/.";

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

    /// Claude Code shows an agent only this many characters of a server's
    /// instructions, and of a tool's description, and cuts the rest without
    /// a word (found with clean agents, 2026-12-27: a third of the
    /// instructions never reached them).
    const SHOWN: usize = 4096;

    #[test]
    fn agents_see_the_whole_instructions_and_descriptions() {
        assert!(INSTRUCTIONS.len() <= SHOWN, "{}", INSTRUCTIONS.len());
        for tool in crate::tools::all_definitions() {
            let length = tool.description.as_deref().unwrap_or_default().len();
            assert!(length <= SHOWN, "{}: {length}", tool.name);
        }
    }

    /// Every docs link in the instructions points to a page, and heading, of this repo's docs site
    /// (built from `docs/` by MkDocs: `docs/<page>.md` is served at `<prefix><page>/`).
    #[test]
    fn instructions_link_to_existing_docs() {
        let prefix = "https://www.openlogix.org/logix-engine/";
        let links: Vec<&str> = INSTRUCTIONS
            .split_whitespace()
            .filter_map(|word| word.trim_end_matches([',', '.']).strip_prefix(prefix))
            .collect();
        assert_eq!(links, ["debugging-with-ai/", "tool-api/", "command-line/"]);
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
