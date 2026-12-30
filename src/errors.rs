//! The error model from docs/tool-api.md ("Results and errors"). A tool that
//! can't do its job returns a `ToolError`, sent to the host as the structured
//! content of an MCP tool result marked as an error.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Whose problem the error is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// A problem in the user's design files, such as a syntax error.
    Design,
    /// Something missing or wrong on the computer, such as a package that
    /// isn't downloaded or a board that isn't connected.
    Setup,
    /// The host sent an invalid request, such as an unknown board or a
    /// missing field. Fix the request and retry.
    Request,
    /// A packaged tool crashed or misbehaved.
    Tool,
    /// A bug in the engine itself.
    Engine,
    /// The host cancelled the operation.
    Cancelled,
}

/// A problem reported by a tool, at a file and line when known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Diagnostic {
    /// File, relative to the source folder, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Line number, starting at 1, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub line: Option<u32>,
    /// Column number, starting at 1, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub column: Option<u32>,
    pub severity: Severity,
    /// The problem, in words.
    pub text: String,
    /// Name of the tool that reported it, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// For a testbench failure, the simulation time it happened at, in
    /// nanoseconds, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ns: Option<f64>,
}

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A fix the host can offer the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionCode {
    /// Required packages are missing or broken and weren't downloaded
    /// automatically, because auto-download is off or the download failed.
    /// The host calls check_updates with cached_config_ok (the code keeps the
    /// name of the deprecated download_packages tool).
    DownloadPackages,
    /// No matching board is connected.
    ConnectBoard,
    /// A device was found but cannot be opened.
    FixDevicePermissions,
    /// A driver required by the board is missing (Windows): install_driver
    /// installs it, after asking the user.
    InstallDrivers,
    /// Other connected devices have the board's USB IDs, and the board's
    /// programmer can't tell them apart. Disconnect them and retry.
    DisconnectDevices,
    /// install_driver (Windows): other connected devices have the same USB
    /// IDs and would get the driver too. Ask the user (the error's
    /// data.consent), then unplug them, or retry with allow_same_ids.
    ConfirmSameIds,
    /// debug build: the design has ports on the debugger's UART pins
    /// (data.ports names them). The host asks the user to remove them, or to
    /// choose another UART for the debugger (uplink's tx and rx), such as a
    /// USB serial adapter's.
    ChooseDebugUart,
    /// debug build: one of the debug file's settings is wrong, such as an
    /// uplink whose tx and rx are the same pin, a clock that isn't in the
    /// design or a net the debugger can't watch or drive. data.setting says
    /// which: "uplink" (the UART and baud), "clock" (the clock and its
    /// frequency) or "nets" (the nets to watch and drive). The host lets the
    /// user fix it there. Errors in the design itself have no action.
    FixDebugFile,
    /// build with check_clocks: a clock is too slow, needs a target speed,
    /// or isn't in the design. data.build holds the build's result, whose
    /// clocks_summary and unused_clocks say which.
    FixClocks,
    /// build with warnings_as_errors: the build has warnings, which are in
    /// diagnostics. data.build holds the build's result.
    FixWarnings,
}

/// A suggested action, with a code for the host and a description for people.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Action {
    pub code: ActionCode,
    /// The suggested action, in words. It may be for an AI agent, such as
    /// which tool to call.
    pub description: String,
    /// The suggested action for a host to show to a person, after the
    /// error's message: it names no tools or fields.
    #[serde(default)]
    pub for_people: String,
}

impl Action {
    /// An action whose description suits people too.
    pub fn new(code: ActionCode, description: impl Into<String>) -> Self {
        let description = description.into();
        Action {
            code,
            for_people: description.clone(),
            description,
        }
    }

    /// Other words for people, when the description is for an AI agent.
    pub fn for_people(mut self, text: impl Into<String>) -> Self {
        self.for_people = text.into();
        self
    }
}

/// Why a tool could not do its job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolError {
    pub category: Category,
    /// Short message for end users.
    pub message: String,
    /// Troubleshooting details, such as tool output. May span several lines.
    #[serde(default)]
    pub details: String,
    /// Problems with file and line, mainly for design errors.
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
    /// A suggested action, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    /// Extra data, such as candidate devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Map<String, serde_json::Value>>,
}

impl ToolError {
    pub fn new(category: Category, message: impl Into<String>) -> Self {
        ToolError {
            category,
            message: message.into(),
            details: String::new(),
            diagnostics: Vec::new(),
            action: None,
            data: None,
        }
    }

    pub fn request(message: impl Into<String>) -> Self {
        Self::new(Category::Request, message)
    }

    pub fn engine(message: impl Into<String>) -> Self {
        Self::new(Category::Engine, message)
    }

    pub fn setup(message: impl Into<String>) -> Self {
        Self::new(Category::Setup, message)
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(Category::Cancelled, message)
    }

    pub fn with_action(mut self, code: ActionCode, description: impl Into<String>) -> Self {
        self.action = Some(Action::new(code, description));
        self
    }

    /// Other words for people for the error's action, when its description
    /// is for an AI agent.
    pub fn for_people(mut self, text: impl Into<String>) -> Self {
        self.action = self.action.map(|a| a.for_people(text));
        self
    }

    /// Adds `key` to the error's data, extra facts for the host.
    pub fn with_data(mut self, key: &str, value: impl Serialize) -> Self {
        let value = serde_json::to_value(value).unwrap_or(serde_json::Value::Null);
        self.data
            .get_or_insert_with(serde_json::Map::new)
            .insert(key.to_string(), value);
        self
    }

    /// Marks the error as caused by a damaged package (`name`, such as
    /// logix-core): the download_packages action, and data.package naming
    /// it, so a host can name the package without reading the text.
    pub fn with_damaged_package(self, name: &str) -> Self {
        self.with_action(
            ActionCode::DownloadPackages,
            format!("Download the {name} package again, which may be damaged."),
        )
        .for_people(format!(
            "The {name} package may be damaged. Do the same again, and it's downloaded again."
        ))
        .with_data("package", name)
    }

    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = crate::text::to_multiline_text(&details.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_with_the_documented_field_names() {
        let mut err = ToolError::new(Category::Setup, "No Alhambra II is connected.");
        err.action = Some(Action::new(
            ActionCode::ConnectBoard,
            "Connect the Alhambra II by USB, then retry.",
        ));
        assert_eq!(
            serde_json::to_value(&err).unwrap(),
            json!({
                "category": "setup",
                "message": "No Alhambra II is connected.",
                "details": "",
                "diagnostics": [],
                "action": {
                    "code": "connect_board",
                    "description": "Connect the Alhambra II by USB, then retry.",
                    "for_people": "Connect the Alhambra II by USB, then retry."
                }
            })
        );
    }

    #[test]
    fn all_categories_and_action_codes_use_the_documented_names() {
        let names: Vec<_> = [
            Category::Design,
            Category::Setup,
            Category::Request,
            Category::Tool,
            Category::Engine,
            Category::Cancelled,
        ]
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
        assert_eq!(
            names,
            json!(["design", "setup", "request", "tool", "engine", "cancelled"])
                .as_array()
                .unwrap()
                .clone()
        );
        let codes: Vec<_> = [
            ActionCode::DownloadPackages,
            ActionCode::ConnectBoard,
            ActionCode::FixDevicePermissions,
            ActionCode::InstallDrivers,
            ActionCode::DisconnectDevices,
            ActionCode::ConfirmSameIds,
        ]
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
        assert_eq!(
            codes,
            json!([
                "download_packages",
                "connect_board",
                "fix_device_permissions",
                "install_drivers",
                "disconnect_devices",
                "confirm_same_ids"
            ])
            .as_array()
            .unwrap()
            .clone()
        );
    }

    #[test]
    fn details_are_normalized_to_multiline_text() {
        let err = ToolError::engine("x").with_details("a\r\nb\x1b[31mc\x1b[0m\n");
        assert_eq!(err.details, "a\nbc");
    }

    #[test]
    fn a_damaged_package_is_named_in_data() {
        let v =
            serde_json::to_value(ToolError::setup("x").with_damaged_package("logix-core")).unwrap();
        assert_eq!(v["action"]["code"], "download_packages");
        assert_eq!(v["data"]["package"], "logix-core");
    }
}
