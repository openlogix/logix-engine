//! End-to-end tests: launch the real engine binary as a host would, and talk
//! MCP with it over stdin/stdout.

use std::path::Path;

use rmcp::ServiceExt;
use std::sync::{Arc, Mutex};

use rmcp::ClientHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, JsonObject, NumberOrString, ProgressNotificationParam,
    ProgressToken, RequestMetaObject,
};
use rmcp::service::NotificationContext;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::TokioChildProcess;
use serde_json::{Value, json};
use tokio::process::Command;

const ENGINE: &str = env!("CARGO_BIN_EXE_logix-engine");

/// Starts the engine on the repo's catalog/ copy (LOGIX_DEV_CATALOG_FOLDER),
/// so tools that read boards need no download.
async fn start(engine_folder: &Path, extra: &[&str]) -> RunningService<RoleClient, ()> {
    let mut cmd = Command::new(ENGINE);
    cmd.arg("--engine-folder")
        .arg(engine_folder)
        .args(extra)
        .env_remove(logix_engine::packages::DEV_CORE_VAR)
        // This checkout's config files, as the other tests read them.
        .env(
            logix_engine::packages::remote_config::DEV_REMOTE_CONFIG_VAR,
            logix_engine::packages::remote_config::repo_file_source().location,
        )
        .env(
            logix_engine::catalog::DEV_CATALOG_VAR,
            logix_engine::catalog::test_copy_folder(),
        );
    let transport = TokioChildProcess::new(cmd).expect("launch the engine");
    ().serve(transport).await.expect("start an MCP session")
}

/// The version of a package the manifest pins.
async fn call(client: &RunningService<RoleClient, ()>, name: &str, args: Value) -> CallToolResult {
    let mut params = CallToolRequestParams::new(name.to_string());
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    client.call_tool(params).await.expect("tool call")
}

fn assert_matches_schema(schema: &JsonObject, value: &Value) {
    let schema = Value::Object(schema.clone());
    let validator = jsonschema::validator_for(&schema).expect("valid schema");
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| e.to_string())
        .collect();
    assert!(
        errors.is_empty(),
        "{value} doesn't match its schema: {errors:?}"
    );
}

#[tokio::test]
async fn get_engine_info_reports_the_launch_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let engine_folder = tmp.path().join("engine");
    let client = start(
        &engine_folder,
        &["--no-auto-download", "--log-level", "debug"],
    )
    .await;

    let tools = client.list_all_tools().await.unwrap();
    let tool = tools
        .iter()
        .find(|t| t.name == "get_engine_info")
        .expect("listed");

    let result = call(&client, "get_engine_info", json!({})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let out = result
        .structured_content
        .clone()
        .expect("structured content");
    assert_matches_schema(tool.output_schema.as_ref().unwrap(), &out);

    let folder = engine_folder.to_str().unwrap();
    assert_eq!(out["engine_folder"], folder);
    assert_eq!(out["auto_download"], false);
    assert_eq!(
        out["boards_schema"],
        "https://www.openlogix.org/schemas/logix-board-v1.json"
    );
    // The catalog folder from LOGIX_DEV_CATALOG_FOLDER.
    assert_eq!(out["catalog"], json!({"version": "local", "local": true}));
    // It's a developer setting: listed, and in the report's own section.
    // (Others may be set too, such as CI's LOGIX_ENGINE_CHANNEL.)
    let settings = out["developer_settings"].as_array().expect("listed");
    assert!(
        settings
            .iter()
            .any(|s| s["name"] == "LOGIX_DEV_CATALOG_FOLDER"),
        "{settings:?}"
    );
    let report = out["report"].as_str().unwrap();
    let section = report
        .split("\nDeveloper settings:\n")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .unwrap_or_else(|| panic!("no Developer settings section: {report}"));
    assert!(
        section
            .lines()
            .any(|l| l.starts_with("  LOGIX_DEV_CATALOG_FOLDER = ")),
        "{report}"
    );
    // The version tree: the engine alone, before its remote config is read.
    assert_eq!(out["versions"]["name"], "Logix Engine");
    assert_eq!(out["versions"]["kind"], "program");
    assert!(
        report.contains(&format!(
            "\nVersions:\nLogix Engine {}\n",
            out["engine_version"].as_str().unwrap()
        )),
        "{report}"
    );
    assert!(report.starts_with("Logix Engine "), "{report}");
    assert!(
        report.contains(&format!("Engine folder: {}", engine_folder.display())),
        "{report}"
    );
    assert_eq!(
        std::path::Path::new(out["engine_program"].as_str().unwrap()).file_stem(),
        Some("logix-engine".as_ref())
    );
    assert_eq!(
        out["command_line"],
        json!([
            "--engine-folder",
            folder,
            "--no-auto-download",
            "--log-level",
            "debug"
        ])
    );
    assert_eq!(
        out["protocol_versions"],
        json!(["2026-07-28", "2025-11-25"])
    );
    // A fresh engine folder: no remote config read yet, so no packages.
    assert_eq!(out["packages"], json!([]));
    assert_eq!(
        out["remote_config"],
        json!({
            "config_version": logix_engine::packages::remote_config::CONFIG_VERSION,
            // The tests' sessions read this checkout's config files.
            "source": logix_engine::packages::remote_config::repo_file_source().location,
            "is_override": true,
        })
    );

    // At the top (no --log-folder), the engine's log is engine.log in
    // its own session folder, <engine folder>/logs/<yyyymmdd>-<hhmmss>-<pid>,
    // after a separator line.
    let log_file = std::path::Path::new(out["log_file"].as_str().unwrap());
    assert_eq!(log_file.file_name().unwrap(), "engine.log");
    let session = log_file.parent().unwrap();
    assert_eq!(
        session.parent().unwrap(),
        std::path::Path::new(folder).join("logs")
    );
    assert!(logix_engine::logging::is_session_name(
        &session.file_name().unwrap().to_string_lossy()
    ));
    let log = std::fs::read_to_string(log_file).expect("log file exists");
    assert!(log.starts_with("=== "), "{log}");
    assert!(
        log.lines().next().unwrap().contains("  Logix Engine ")
            && log.lines().next().unwrap().ends_with(" ==="),
        "{log}"
    );
    assert!(log.contains("Tool call: get_engine_info"), "{log}");

    client.cancel().await.unwrap();
}

#[tokio::test]
async fn under_a_host_the_engine_logs_in_its_session_folder_and_cleans_its_logs() {
    let tmp = tempfile::tempdir().unwrap();
    let engine_folder = tmp.path().join("engine");
    let logs = tmp.path().join("logs");
    let session = logs.join("20261115-171205-4412");
    // An old session of the host's, and a file of its own that stays.
    let old = logs.join("20261001-090000-1000");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("my-ide.log"), "old").unwrap();
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 60 * 60);
    std::fs::File::options()
        .write(true)
        .open(old.join("my-ide.log"))
        .unwrap()
        .set_modified(past)
        .unwrap();
    std::fs::File::open(&old)
        .and_then(|d| d.set_modified(past))
        .ok();
    std::fs::write(logs.join("notes.txt"), "mine").unwrap();
    let client = start(
        &engine_folder,
        &[
            "--log-folder",
            session.to_str().unwrap(),
            "--log-name",
            "my-ide.engine",
        ],
    )
    .await;
    let result = call(&client, "get_engine_info", json!({})).await;
    let out = result
        .structured_content
        .clone()
        .expect("structured content");
    assert_eq!(
        std::path::Path::new(out["log_file"].as_str().unwrap()),
        session.join("my-ide.engine.log")
    );
    // Nothing in the engine folder's own logs: the host has them.
    assert!(!engine_folder.join("logs").exists());

    let result = call(
        &client,
        "clean_logs",
        json!({"logs_folder": logs.to_str().unwrap(), "keep": [session.to_str().unwrap()]}),
    )
    .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let out = result
        .structured_content
        .clone()
        .expect("structured content");
    assert_eq!(out["deleted"], json!([old.to_str().unwrap()]));
    assert!(session.join("my-ide.engine.log").exists());
    assert!(logs.join("notes.txt").exists());

    // A folder not named logs is refused.
    let result = call(
        &client,
        "clean_logs",
        json!({"logs_folder": tmp.path().to_str().unwrap()}),
    )
    .await;
    assert_eq!(result.is_error, Some(true));
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn auto_download_is_on_by_default() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let out = call(&client, "get_engine_info", json!({}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(out["auto_download"], true);
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn bad_input_is_a_request_error_the_caller_can_read() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let result = call(&client, "get_engine_info", json!({"bogus": 1})).await;
    assert_eq!(result.is_error, Some(true));
    let err = result.structured_content.unwrap();
    assert_eq!(err["category"], "request");
    assert!(err["message"].as_str().unwrap().contains("bogus"), "{err}");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn find_name_uses_reads_the_project_and_names_what_it_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().canonicalize().unwrap();
    std::fs::write(
        src.join("main.v"),
        "module main(input clk, output led);\n  assign led = clk;\nendmodule\n",
    )
    .unwrap();
    std::fs::write(src.join("pins.pcf"), "set_io clk 35\n").unwrap();
    let engine = tempfile::tempdir().unwrap();
    let client = start(&engine.path().join("engine"), &["--no-auto-download"]).await;
    let ask = |column: u32, new_name: &str| {
        json!({
            "source_folder": src, "source_files": ["main.v"], "file": "main.v",
            "line": 1, "column": column, "new_name": new_name,
            "top_module": "main", "constraint_file": "pins.pcf",
        })
    };
    let result = call(&client, "find_name_uses", ask(19, "led")).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(
        result.structured_content.unwrap(),
        json!({
            "name": "clk", "kind": "port", "module": "main", "comments": 0,
            "uses": [
                {"file": "main.v", "line": 1, "column": 19},
                {"file": "main.v", "line": 2, "column": 16},
                {"file": "pins.pcf", "line": 1, "column": 8},
            ],
            "problem": "The module main already uses the name led.",
        })
    );
    // The clocks a host keeps, after the rename.
    let mut with_nets = ask(19, "osc");
    with_nets["nets"] = json!(["clk", "pll.clk"]);
    let result = call(&client, "find_name_uses", with_nets).await;
    assert_eq!(
        result.structured_content.unwrap()["nets"],
        json!(["osc", "pll.clk"])
    );
    // The same port by its name.
    let by_port = |port: &str| {
        json!({
            "source_folder": src, "source_files": ["main.v"], "port": port,
            "top_module": "main", "constraint_file": "pins.pcf",
        })
    };
    let result = call(&client, "find_name_uses", by_port("clk")).await;
    let found = result.structured_content.unwrap();
    assert_eq!(found["name"], "clk");
    assert_eq!(found["uses"].as_array().unwrap().len(), 3);
    let result = call(&client, "find_name_uses", by_port("sw")).await;
    let error = result.structured_content.unwrap();
    assert_eq!(error["message"], "main has no port named sw.");
    let mut both = by_port("clk");
    both["file"] = json!("main.v");
    let result = call(&client, "find_name_uses", both).await;
    let error = result.structured_content.unwrap();
    assert_eq!(
        error["message"],
        "Give the name's place (file, line and column) or port."
    );
    let result = call(&client, "find_name_uses", ask(8, "top")).await;
    assert_eq!(result.is_error, Some(true));
    let error = result.structured_content.unwrap();
    assert_eq!(error["category"], "request");
    assert_eq!(
        error["message"],
        "Can't rename main: it's the design's top module."
    );
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn find_definition_works_with_syntax_errors() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().canonicalize().unwrap();
    std::fs::write(
        src.join("main.v"),
        "module main(input clk);\n  wire tick = clk;\n  sub s (.x(tick);\n  assign = ;\nendmodule\n",
    )
    .unwrap();
    std::fs::write(
        src.join("sub.v"),
        "module sub(input x);  // Passes x on.\nendmodule\n",
    )
    .unwrap();
    let engine = tempfile::tempdir().unwrap();
    let client = start(&engine.path().join("engine"), &["--no-auto-download"]).await;
    let ask = |line: u32, column: u32| {
        json!({
            "source_folder": src, "source_files": ["main.v", "sub.v"],
            "file": "main.v", "line": line, "column": column,
        })
    };
    let result = call(&client, "find_definition", ask(3, 13)).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(
        result.structured_content.unwrap(),
        json!({
            "name": "tick", "kind": "signal", "module": "main",
            "file": "main.v", "line": 2, "column": 8,
            "declaration": "wire tick = clk",
        })
    );
    let result = call(&client, "find_definition", ask(3, 3)).await;
    assert_eq!(
        result.structured_content.unwrap(),
        json!({
            "name": "sub", "kind": "module", "file": "sub.v", "line": 1, "column": 8,
            "declaration": "module sub(input x)", "comment": "Passes x on.",
        })
    );
    let result = call(&client, "find_definition", ask(5, 11)).await;
    assert_eq!(result.is_error, Some(true));
    let error = result.structured_content.unwrap();
    assert_eq!(error["category"], "request");
    assert_eq!(error["message"], "There's no name there.");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn an_unknown_tool_is_a_protocol_error() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let params = CallToolRequestParams::new("no_such_tool");
    assert!(client.call_tool(params).await.is_err());
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn tools_list_matches_the_published_schemas() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let tools = client.list_all_tools().await.unwrap();
    let listed = serde_json::to_value(&tools).unwrap();
    let published: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/schemas/tools.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        listed, published,
        "run `scripts/update-schemas.sh` and review the change"
    );
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn download_packages_refuses_unknown_packages() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let result = call(&client, "download_packages", json!({"packages": ["nope"]})).await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(result.structured_content.unwrap()["category"], "request");
    client.cancel().await.unwrap();
}

/// A client that records progress notifications.
#[derive(Clone, Default)]
struct ProgressClient(Arc<Mutex<Vec<ProgressNotificationParam>>>);

impl ClientHandler for ProgressClient {
    async fn on_progress(
        &self,
        params: ProgressNotificationParam,
        _context: NotificationContext<RoleClient>,
    ) {
        self.0.lock().unwrap().push(params);
    }
}

/// Downloads the real packages (oss-cad-suite is about 526 MB) through MCP,
/// with progress. Run: cargo test --test mcp -- --ignored
#[tokio::test]
#[ignore]
async fn real_download_packages_with_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(ENGINE);
    cmd.arg("--engine-folder").arg(tmp.path().join("engine"));
    let handler = ProgressClient::default();
    let client = handler
        .clone()
        .serve(TokioChildProcess::new(cmd).unwrap())
        .await
        .unwrap();

    let mut params = CallToolRequestParams::new("download_packages");
    let mut meta = RequestMetaObject::new();
    meta.set_progress_token(ProgressToken(NumberOrString::Number(7)));
    params.meta = Some(meta);
    let result = client.call_tool(params).await.unwrap();
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let out = result.structured_content.unwrap();
    assert_eq!(out["downloaded"], json!(["logix-catalog", "logix-core"]));
    for p in out["packages"].as_array().unwrap() {
        assert_eq!(p["status"], "ready", "{p}");
    }

    let progress = handler.0.lock().unwrap().clone();
    assert!(progress.len() > 10, "{}", progress.len());
    assert_eq!(
        progress[0]
            .message
            .as_deref()
            .map(|m| m.starts_with("Downloading logix-catalog ")),
        Some(true)
    );
    assert!(progress.iter().any(|p| {
        p.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Downloading logix-core "))
    }));
    // One phase per package, 100 each.
    assert!(progress.iter().all(|p| p.total == Some(200.0)));
    assert!(progress.windows(2).all(|w| w[1].progress > w[0].progress));
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn without_its_catalog_package_a_board_tool_is_a_setup_error() {
    // The catalog comes only from the logix-catalog package: with automatic
    // download off and nothing downloaded, tools that read boards say so.
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(ENGINE);
    cmd.arg("--engine-folder")
        .arg(tmp.path().join("engine"))
        .arg("--no-auto-download")
        .env_remove(logix_engine::catalog::DEV_CATALOG_VAR)
        .env_remove(logix_engine::packages::DEV_CORE_VAR);
    let client = ().serve(TokioChildProcess::new(cmd).unwrap()).await.unwrap();
    let r = call(&client, "get_catalog", json!({"boards": ["*"]})).await;
    assert_eq!(r.is_error, Some(true));
    let err = r.structured_content.unwrap();
    assert_eq!(err["category"], "setup", "{err}");
    // Automatic download is off, so it hasn't read its remote config.
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("Can't read the engine's remote config: automatic download is turned off"),
        "{err}"
    );
    let info = call(&client, "get_engine_info", json!({}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(info["packages"], json!([]));
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn get_catalog_returns_the_requested_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    let tools = client.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "get_catalog").unwrap();

    // Nothing asked: empty sections.
    let out = call(&client, "get_catalog", json!({}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(out, json!({"boards": {}, "fpgas": {}, "families": {}}));

    // One board and all FPGAs.
    let result = call(
        &client,
        "get_catalog",
        json!({"boards": {"fetch": true, "ids": ["alhambra-ii"]}, "fpgas": {"fetch": true}}),
    )
    .await;
    let out = result.structured_content.unwrap();
    assert_matches_schema(tool.output_schema.as_ref().unwrap(), &out);
    let boards = out["boards"].as_object().unwrap();
    assert_eq!(boards.len(), 1);
    let alhambra = &boards["alhambra-ii"];
    assert_eq!(alhambra["name"], "Alhambra II");
    assert_eq!(alhambra["fpga_id"], "ice40hx4k-tq144-8k");
    assert_eq!(
        alhambra["variants"][0]["selector"],
        json!({"connection": "usb", "memory": "flash"})
    );
    // USB filters are the engine's own matching data: not returned.
    assert!(alhambra["variants"][0].get("usb").is_none());
    // The standard dimensions, derived and labeled by the engine.
    let dims = &alhambra["dimensions"];
    assert_eq!(dims[0]["id"], "connection");
    assert_eq!(dims[0]["values"][0]["label"], "USB");
    assert_eq!(dims[1]["values"][0]["id"], "flash");
    assert_eq!(out["fpgas"].as_object().unwrap().len(), 532);
    let gowin = &out["fpgas"]["gw1nr-lv9qn88pc6-i5"];
    assert_eq!(gowin["packer_device"], "GW1N-9C");
    assert!(gowin.get("nextpnr_package").is_none(), "{gowin}");
    assert_eq!(out["fpgas"]["lfe5u-25f-6bg256c"]["nextpnr_speed"], "6");
    assert_eq!(out["fpgas"]["ice40hx4k-tq144-8k"]["family"], "ice40");
    assert_eq!(out["fpgas"]["gw1nr-lv9qn88pc6-i5"]["family"], "gw1n");

    // An unknown ID is a request error.
    let result = call(
        &client,
        "get_catalog",
        json!({"boards": {"fetch": true, "ids": ["nope"]}}),
    )
    .await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(result.structured_content.unwrap()["category"], "request");
    client.cancel().await.unwrap();
}

/// A client that records logix/output notifications.
#[derive(Clone, Default)]
struct OutputClient(Arc<Mutex<Vec<Value>>>);

impl ClientHandler for OutputClient {
    async fn on_custom_notification(
        &self,
        notification: rmcp::model::CustomNotification,
        _context: NotificationContext<RoleClient>,
    ) {
        if notification.method == "logix/output" {
            self.0
                .lock()
                .unwrap()
                .push(notification.params.unwrap_or_default());
        }
    }
}

#[tokio::test]
async fn display_paths_name_files_in_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let client = start(&tmp.path().join("engine"), &[]).await;
    // A host's copy of the user's boards folder, in its scratch folder.
    let folder = tmp.path().join("scratch").join("boards");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("b.json"), "{\n  \"name\": 1\n}\n").unwrap();
    let file = folder.join("b.json");
    let error = |r: CallToolResult| {
        assert_eq!(r.is_error, Some(true));
        r.structured_content.unwrap()
    };
    // As the request gave it.
    let e = error(
        call(
            &client,
            "get_catalog",
            json!({"custom_boards_folder": folder}),
        )
        .await,
    );
    assert_eq!(e["diagnostics"][0]["file"], json!(file));
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains(&*file.to_string_lossy())
    );
    // As the host names it.
    let e = error(
        call(
            &client,
            "get_catalog",
            json!({
                "custom_boards_folder": folder,
                "display_paths": {"folders": [{"path": folder, "as": "/home/you/blinky/boards"}]}
            }),
        )
        .await,
    );
    assert_eq!(
        e["diagnostics"][0]["file"],
        "/home/you/blinky/boards/b.json"
    );
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("/home/you/blinky/boards/b.json:2:"),
        "{e}"
    );
    // An entry that isn't absolute is a request error.
    let e = error(
        call(
            &client,
            "get_catalog",
            json!({"display_paths": {"folders": [{"path": "rel", "as": ""}]}}),
        )
        .await,
    );
    assert_eq!(e["category"], "request");
}

#[tokio::test]
async fn build_streams_tool_output_when_asked() {
    // The toolchain from the build tests' shared engine folder.
    let engine = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-engine");
    std::fs::create_dir_all(&engine).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let src = dunce::canonicalize(tmp.path()).unwrap().join("proj");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("main.v"),
        "module main(input CLK, output LED0);\n  assign LED0 = undeclared;\nendmodule\n",
    )
    .unwrap();
    std::fs::write(src.join("pinout.pcf"), "set_io LED0 45\nset_io CLK 49\n").unwrap();

    // The releases the repo's remote config names, as the build tests use.
    let mut cmd = Command::new(ENGINE);
    cmd.arg("--engine-folder")
        .arg(&engine)
        .env_remove(logix_engine::packages::DEV_CORE_VAR)
        .env(
            logix_engine::packages::remote_config::DEV_REMOTE_CONFIG_VAR,
            logix_engine::packages::remote_config::repo_file_source().location,
        );
    let handler = OutputClient::default();
    let client = handler
        .clone()
        .serve(TokioChildProcess::new(cmd).unwrap())
        .await
        .unwrap();

    let args = |folder: &str| {
        json!({
            "board": "alhambra-ii", "top_module": "main", "source_folder": src,
            "source_files": ["main.v"], "constraint_file": "pinout.pcf",
            "build_folder": src.join(folder),
        })
    };
    let request = |folder: &str, live: bool| {
        let mut p = CallToolRequestParams::new("build");
        if let Value::Object(m) = args(folder) {
            p = p.with_arguments(m);
        }
        if live {
            let mut meta = RequestMetaObject::new();
            meta.0.0.insert("logix/output".into(), json!(true));
            p.meta = Some(meta);
        }
        p
    };

    // Without the flag: nothing streamed.
    let r = client.call_tool(request("_build/a", false)).await.unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    assert!(handler.0.lock().unwrap().is_empty());

    // With it: yosys's warning arrives as a warning line, before the result.
    let r = client.call_tool(request("_build/b", true)).await.unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    let lines = handler.0.lock().unwrap().clone();
    let warning = lines
        .iter()
        .find(|l| {
            l["text"]
                .as_str()
                .unwrap_or("")
                .contains("implicitly declared")
        })
        .unwrap_or_else(|| panic!("no warning line in {lines:?}"));
    assert_eq!(warning["tool"], "yosys");
    assert_eq!(warning["kind"], "output");
    assert_eq!(warning["level"], "warning");
    assert_eq!(warning["redraw"], false, "yosys doesn't redraw its lines");
    // The place it names, as diagnostics name files.
    assert_eq!(warning["location"]["file"], "main.v", "{warning:?}");
    assert!(warning["location"]["line"].as_u64().unwrap() > 0);
    // Each tool's block starts with its command line.
    let commands: Vec<&Value> = lines.iter().filter(|l| l["kind"] == "command").collect();
    let tools: Vec<&str> = commands
        .iter()
        .map(|c| c["tool"].as_str().unwrap())
        .collect();
    assert_eq!(tools, ["yosys", "nextpnr-ice40", "icepack"]);
    assert!(commands.iter().all(|c| c.get("location").is_none()));
    assert!(
        commands[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("yosys -q -l "),
        "{:?}",
        commands[0]
    );
    assert_eq!(
        lines[0]["kind"], "command",
        "the command comes before the tool's lines"
    );
    assert!(warning["request_id"].is_number() || warning["request_id"].is_string());
    assert!(
        warning.get("original_text").is_none(),
        "yosys's line as printed"
    );

    // Verbose: nextpnr's lines come without their "Info: " prefix, with the
    // line as printed in original_text (an output rule).
    handler.0.lock().unwrap().clear();
    let mut verbose = request("_build/c", true);
    verbose
        .arguments
        .as_mut()
        .unwrap()
        .insert("verbose".into(), json!(true));
    let r = client.call_tool(verbose).await.unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    let lines = handler.0.lock().unwrap().clone();
    let rewritten = lines
        .iter()
        .find(|l| l["tool"] == "nextpnr-ice40" && l.get("original_text").is_some())
        .unwrap_or_else(|| panic!("no rewritten nextpnr line in {lines:?}"));
    let original = rewritten["original_text"].as_str().unwrap();
    assert_eq!(
        original.strip_prefix("Info: "),
        rewritten["text"].as_str(),
        "{rewritten:?}"
    );
    client.cancel().await.unwrap();
}

#[test]
fn bad_dev_core_folder_stops_before_starting_mcp() {
    let tmp = tempfile::tempdir().unwrap();
    let engine_folder = tmp.path().join("engine");

    let missing = tmp.path().join("does-not-exist");
    let no_meta = tmp.path().join("no-meta");
    std::fs::create_dir(&no_meta).unwrap();
    let wrong_platform = tmp.path().join("wrong-platform");
    std::fs::create_dir(&wrong_platform).unwrap();
    std::fs::write(
        wrong_platform.join(logix_engine::packages::CORE_METADATA),
        json!({
            "format": 1,
            "platform": "other-platform",
            "components": {
                "oss-cad-suite": {
                    "description": "OSS CAD Suite",
                    "folder": "oss-cad-suite",
                    "run": { "path": ["oss-cad-suite/bin"] }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let empty_components = tmp.path().join("empty-components");
    std::fs::create_dir(&empty_components).unwrap();
    std::fs::write(
        empty_components.join(logix_engine::packages::CORE_METADATA),
        json!({
            "format": 1,
            "platform": logix_engine::state::platform(),
            "components": {}
        })
        .to_string(),
    )
    .unwrap();

    for (case, folder, expected) in [
        ("missing", &missing, "no such folder"),
        ("no metadata", &no_meta, "logix-core.json"),
        ("wrong platform", &wrong_platform, "other-platform"),
        ("empty components", &empty_components, "no components"),
    ] {
        let out = std::process::Command::new(ENGINE)
            .arg("--engine-folder")
            .arg(&engine_folder)
            .env_remove(logix_engine::catalog::DEV_CATALOG_VAR)
            .env(logix_engine::packages::DEV_CORE_VAR, folder)
            .output()
            .expect("launch the engine");
        assert!(!out.status.success(), "{case}: expected non-zero exit");
        assert!(out.stdout.is_empty(), "{case}: stdout must stay empty");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(logix_engine::packages::DEV_CORE_VAR) && stderr.contains(expected),
            "{case}: unexpected stderr:\n{stderr}"
        );
    }
}

#[tokio::test]
async fn dev_core_folder_works_offline_and_appears_in_get_engine_info() {
    let tmp = tempfile::tempdir().unwrap();
    let engine_folder = tmp.path().join("engine");
    let core = tmp.path().join("local-core");
    let verible_bin = core.join("verible/bin");
    std::fs::create_dir_all(core.join("oss-cad-suite/bin")).unwrap();
    std::fs::create_dir_all(&verible_bin).unwrap();
    let ls_program = verible_bin.join(format!(
        "verible-verilog-ls{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::write(&ls_program, "").unwrap();
    std::fs::write(
        core.join(logix_engine::packages::CORE_METADATA),
        json!({
            "format": 1,
            "platform": logix_engine::state::platform(),
            "components": {
                "oss-cad-suite": {
                    "description": "YosysHQ OSS CAD Suite",
                    "folder": "oss-cad-suite",
                    "run": { "path": ["oss-cad-suite/bin"] },
                    "source": {
                        "upstream": "https://github.com/YosysHQ/oss-cad-suite-build",
                        "repo": "YosysHQ/oss-cad-suite-build",
                        "release": "2026-11-04"
                    }
                },
                "verible": {
                    "description": "CHIPS Alliance Verible",
                    "folder": "verible",
                    "run": { "path": ["verible/bin"] },
                    "source": {
                        "upstream": "https://github.com/chipsalliance/verible",
                        "repo": "chipsalliance/verible",
                        "release": "v0.0-4051"
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let canonical_core = dunce::canonicalize(&core).unwrap();
    let canonical_ls = canonical_core.join("verible/bin").join(format!(
        "verible-verilog-ls{}",
        std::env::consts::EXE_SUFFIX
    ));

    let mut cmd = Command::new(ENGINE);
    cmd.arg("--engine-folder")
        .arg(&engine_folder)
        .arg("--no-auto-download")
        .env(
            logix_engine::catalog::DEV_CATALOG_VAR,
            logix_engine::catalog::test_copy_folder(),
        )
        .env(logix_engine::packages::DEV_CORE_VAR, &core);
    let client = ().serve(TokioChildProcess::new(cmd).unwrap()).await.unwrap();

    let tools = client.list_all_tools().await.unwrap();
    let tool = tools
        .iter()
        .find(|t| t.name == "get_engine_info")
        .expect("listed");

    let result = call(&client, "get_engine_info", json!({})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let out = result
        .structured_content
        .clone()
        .expect("structured content");
    assert_matches_schema(tool.output_schema.as_ref().unwrap(), &out);

    let settings = out["developer_settings"].as_array().expect("listed");
    assert!(
        settings.iter().any(|s| {
            s["name"] == logix_engine::packages::DEV_CORE_VAR
                && s["value"] == core.display().to_string()
        }),
        "{settings:?}"
    );

    let packages = out["packages"].as_array().expect("packages");
    assert_eq!(packages.len(), 1, "{packages:?}");
    assert_eq!(packages[0]["name"], "logix-core");
    assert_eq!(packages[0]["version"], "local");
    assert_eq!(packages[0]["local"], true);
    assert_eq!(packages[0]["status"], "ready");
    let components = packages[0]["components"].as_array().expect("components");
    assert_eq!(components.len(), 2, "{components:?}");

    assert_eq!(
        out["language_server"],
        json!({
            "command": canonical_ls.display().to_string(),
            "args": ["--ruleset=none", "--lsp_enable_hover=true"],
            "env": {}
        })
    );

    let children = out["versions"]["children"].as_array().expect("children");
    assert_eq!(children.len(), 1, "{children:?}");
    let core_entry = &children[0];
    assert_eq!(core_entry["name"], "logix-core");
    assert_eq!(core_entry["version"], "local folder");
    assert_eq!(core_entry["kind"], "package");
    assert_eq!(
        core_entry["overridden_by"],
        logix_engine::packages::DEV_CORE_VAR
    );
    assert_eq!(
        core_entry["notes"],
        json!(["dev override: LOGIX_DEV_ENGINE_CORE_FOLDER"])
    );
    assert_eq!(
        core_entry["details"],
        json!([
            { "label": "Folder", "value": canonical_core.display().to_string() },
            { "label": "Variable", "value": logix_engine::packages::DEV_CORE_VAR }
        ])
    );
    let third_party = core_entry["children"]
        .as_array()
        .expect("third-party children");
    let third_party_names: Vec<&str> = third_party
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(third_party_names, ["OSS CAD Suite", "Verible"]);

    let report = out["report"].as_str().unwrap();
    assert!(
        report.contains(&format!(
            "  {} = {}",
            logix_engine::packages::DEV_CORE_VAR,
            core.display()
        )),
        "{report}"
    );
    assert!(report.contains("logix-core local folder"), "{report}");
    assert!(
        report.contains("dev override: LOGIX_DEV_ENGINE_CORE_FOLDER"),
        "{report}"
    );
    assert!(report.contains("OSS CAD Suite 2026-11-04"), "{report}");
    assert!(report.contains("Verible v0.0-4051"), "{report}");

    client.cancel().await.unwrap();
}
