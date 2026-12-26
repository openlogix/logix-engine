//! get_fpga_pins with the real logix-core: every catalog FPGA has pins,
//! every pin a catalog board names is among its FPGA's, and a board's
//! unclassified resource (Other pins) lists exactly its FPGA's pins that no
//! other resource lists. It shares the build
//! tests' engine folder, target/tmp/test-engine, so logix-core is downloaded
//! once.

#![allow(clippy::result_large_err)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use logix_engine::errors::Category;
use logix_engine::packages::PackageManager;
use logix_engine::packages::{manifest, remote_config};
use logix_engine::progress::{NoProgress, Phases};
use logix_engine::state::{self, EngineState};
use logix_engine::tools::{Call, edit_constraint_file, get_board_pins, get_fpga_pins, list_ports};
use serde_json::Value;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

fn engine_folder() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-engine")
}

/// An engine state with logix-core downloaded (as tests/build.rs).
async fn engine() -> EngineState {
    static READY: OnceCell<()> = OnceCell::const_new();
    let folder = engine_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let folder = dunce::canonicalize(folder).unwrap();
    let mut packages = PackageManager::with_remote_config(
        &folder,
        remote_config::repo_file_source(),
        true,
        &state::platform(),
        manifest::GITHUB,
    );
    if let Some(dev_core) =
        std::env::var_os(logix_engine::packages::DEV_CORE_VAR).filter(|v| !v.is_empty())
    {
        let core_dir =
            logix_engine::packages::check_dev_core_folder(Path::new(&dev_core), &state::platform())
                .expect("valid LOGIX_DEV_ENGINE_CORE_FOLDER");
        packages = packages.with_dev_core(core_dir);
    }
    // Every test's package manager reads the remote config (core_dir needs
    // it), and the first one downloads logix-core for all of them.
    let missing = packages.needing_download(&["logix-core"]).await.unwrap();
    READY
        .get_or_init(|| async {
            let phases = Phases::new(Arc::new(NoProgress), missing.len());
            packages
                .ensure(&missing, true, &phases, &CancellationToken::new())
                .await
                .expect("download logix-core for the pin tests");
        })
        .await;
    logix_engine::catalog::use_test_copy();
    EngineState {
        engine_folder: folder.display().to_string(),
        engine_folder_resolved: folder.clone(),
        auto_download: true,
        command_line: vec![],
        log_file: folder.join("logs/test.log"),
        packages,
    }
}

fn call() -> Call {
    Call::new(Arc::new(NoProgress), CancellationToken::new())
}

/// The pins of requires' pins lists.
fn requires_pins(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                match (k.as_str(), v) {
                    ("pins", Value::Array(a)) => {
                        out.extend(a.iter().filter_map(|p| p.as_str().map(String::from)))
                    }
                    _ => requires_pins(v, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| requires_pins(v, out)),
        _ => {}
    }
}

#[tokio::test]
async fn every_fpga_and_board_pin() {
    let state = engine().await;
    state.ensure_packages(&call()).await.unwrap();
    let catalog = logix_engine::catalog::get();
    let core = state.packages.core_dir().unwrap();
    let mut problems = vec![];
    let mut lists = std::collections::HashMap::new();
    for (id, fpga) in &catalog.fpgas {
        match logix_engine::fpga_pins::read(&core, fpga) {
            Ok(pins) => {
                assert!(!pins.is_empty(), "{id}");
                lists.insert(
                    id.clone(),
                    pins.into_iter().map(|p| p.pin).collect::<BTreeSet<_>>(),
                );
            }
            Err(e) => problems.push(format!("{id}: {}", e.message)),
        }
    }
    for (id, board) in &catalog.boards {
        let Some(list) = lists.get(&board.fpga_id) else {
            continue;
        };
        let mut pins: BTreeSet<String> = board
            .resources
            .values()
            .flat_map(|r| r.pins())
            .map(|(_, p)| p.to_string())
            .collect();
        requires_pins(&serde_json::to_value(&board.requires).unwrap(), &mut pins);
        assert!(!pins.is_empty(), "{id} names no pins");
        let missing: Vec<_> = pins.difference(list).collect();
        if !missing.is_empty() {
            problems.push(format!(
                "{id} ({}): not FPGA pins: {missing:?}",
                board.fpga_id
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A board's unclassified resource (such as the iCESugar v1.5's `other`)
/// lists exactly the FPGA's pins that no other resource lists (the user's
/// rule, 2026-12-07). Logix Catalog's checker, which sees only the board
/// file, refuses a pin another resource lists; this finds the missing ones.
#[tokio::test]
async fn unclassified_is_every_pin_no_other_resource_lists() {
    use logix_engine::resources::Resource;
    let state = engine().await;
    state.ensure_packages(&call()).await.unwrap();
    let catalog = logix_engine::catalog::get();
    let core = state.packages.core_dir().unwrap();
    let mut problems = vec![];
    let mut checked = 0;
    for (id, board) in &catalog.boards {
        let is_other = |r: &Resource| matches!(r, Resource::Unclassified(_));
        if !board.resources.values().any(is_other) {
            continue;
        }
        let all: BTreeSet<String> =
            logix_engine::fpga_pins::read(&core, &catalog.fpgas[&board.fpga_id])
                .unwrap()
                .into_iter()
                .map(|p| p.pin)
                .collect();
        let listed: BTreeSet<String> = board
            .resources
            .values()
            .filter(|r| !is_other(r))
            .flat_map(|r| r.pins())
            .map(|(_, p)| p.to_string())
            .collect();
        let expected: BTreeSet<String> = all.difference(&listed).cloned().collect();
        let has: BTreeSet<String> = board
            .resources
            .values()
            .filter(|r| is_other(r))
            .flat_map(|r| r.pins())
            .map(|(_, p)| p.to_string())
            .collect();
        checked += 1;
        let missing: Vec<_> = expected.difference(&has).collect();
        let extra: Vec<_> = has.difference(&expected).collect();
        if !missing.is_empty() || !extra.is_empty() {
            problems.push(format!(
                "{id}: other pins missing {missing:?}, listed elsewhere or not FPGA pins {extra:?}"
            ));
        }
    }
    assert!(checked > 0, "no board has an unclassified resource");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[tokio::test]
async fn the_tool() {
    let state = engine().await;
    let out = get_fpga_pins::run(
        &state,
        get_fpga_pins::GetFpgaPinsInput {
            fpga_id: "ice40up5k-sg48".into(),
        },
        &call(),
    )
    .await
    .unwrap();
    assert_eq!(out.part_number, "ICE40UP5K-SG48");
    let names: Vec<_> = out.pins.iter().map(|p| p.pin.as_str()).collect();
    assert!(names.contains(&"35") && names.contains(&"2"), "{names:?}");
    // Natural order: 2 before 10.
    let two = names.iter().position(|p| *p == "2").unwrap();
    let ten = names.iter().position(|p| *p == "10").unwrap();
    assert!(two < ten);

    let err = get_fpga_pins::run(
        &state,
        get_fpga_pins::GetFpgaPinsInput {
            fpga_id: "no-such-fpga".into(),
        },
        &call(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.category, Category::Request, "{err:?}");
}

/// What a host's pin form does, on a board of each toolchain: list the
/// ports, put them on the board's clock and first LED, and read the file
/// back without a problem.
#[tokio::test]
async fn the_pin_form_on_every_toolchain() {
    let state = engine().await;
    let src = tempfile::tempdir().unwrap();
    std::fs::write(
        src.path().join("main.v"),
        "module main(input clk, output reg led, inout [2:1] io);\n\
         initial led = 0;\n  always @(posedge clk) led <= ~led;\nendmodule\n",
    )
    .unwrap();
    let folder = dunce::canonicalize(src.path()).unwrap();
    for (board, clock_speed) in [
        ("icebreaker", false),
        ("ulx3s-12f", true),
        ("sipeed-tang-nano-9k", false),
        ("basys3", true),
    ] {
        let input = serde_json::from_value(serde_json::json!({"board": board})).unwrap();
        let pins = get_board_pins::run(&state, input, &call())
            .await
            .unwrap()
            .board_pins;
        let group = |title: &str| {
            let g = pins.groups.iter().find(|g| g.title == title);
            g.unwrap_or_else(|| panic!("{board}: no {title}")).pins[0]
                .pin
                .clone()
        };
        let input = serde_json::from_value(serde_json::json!({
            "board": board, "top_module": "main", "source_folder": folder,
            "source_files": ["main.v"],
        }))
        .unwrap();
        let ports = list_ports::run(&state, input, &call()).await.unwrap().ports;
        assert_eq!(ports[2].bits, ["io[1]", "io[2]"], "{board}");
        assert!(ports[0].clock && !ports[1].clock, "{board}");
        let input = serde_json::from_value(serde_json::json!({
            "board": board, "ports": ports,
            "operations": [
                {"op": "set_pin", "port": "clk", "pin": group("Clocks")},
                {"op": "set_pin", "port": "led", "pin": group("LEDs")},
            ],
        }))
        .unwrap();
        let out = edit_constraint_file::run(&state, input, &call())
            .await
            .unwrap();
        assert_eq!(out.missing, ["io[1]", "io[2]"], "{board}");
        for e in &out.entries {
            let bad = |p: &&edit_constraint_file::PinProblem| {
                p.level != edit_constraint_file::ProblemLevel::Info
            };
            assert_eq!(e.problems.iter().find(bad), None, "{board}: {}", out.text);
        }
        assert_eq!(out.entries[0].clock_mhz.is_some(), clock_speed, "{board}");
    }
}

/// Every catalog board's pins can be read, and none that its resources
/// name is missing a place.
#[tokio::test]
async fn every_board_has_named_pins() {
    let state = engine().await;
    state.ensure_packages(&call()).await.unwrap();
    let core = state.packages.core_dir().unwrap();
    let custom = logix_engine::custom_boards::load(None).unwrap();
    let mut problems = Vec::new();
    for id in logix_engine::catalog::get().boards.keys() {
        let resolved = logix_engine::board::resolve(id, &None, &custom).unwrap();
        match logix_engine::board_pins::read(&core, &resolved) {
            Ok(p) if p.pins.iter().any(|p| !p.places.is_empty()) => {}
            Ok(_) => problems.push(format!("{id}: no named pins")),
            Err(e) => problems.push(format!("{id}: {}", e.message)),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
