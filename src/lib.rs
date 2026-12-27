//! Logix Engine library: everything except the command line, which is in
//! main.rs. See docs/ for what the engine does.

// ToolError is large, but tool errors are rare and returned once per call,
// so boxing it would only add noise.
#![allow(clippy::result_large_err)]

pub mod artifacts;
pub mod board;
pub mod board_pins;
pub mod build;
pub mod catalog;
pub mod commands;
pub mod custom_boards;
pub mod debug;
pub mod devices;
pub mod diagram;
pub mod display_paths;
pub mod driver_texts;
pub mod drivers;
pub mod elevated;
pub mod errors;
pub mod format;
pub mod fpga_pins;
pub mod json_pos;
pub mod launch;
pub mod logging;
pub mod mcp_progress;
pub mod names;
pub mod output_rules;
pub mod packages;
pub mod paths;
pub mod pin_file;
pub mod pin_options;
pub mod program;
pub mod programmers;
pub mod progress;
pub mod resources;
pub mod runner;
pub mod serial;
pub mod server;
pub mod sim;
pub mod state;
pub mod text;
pub mod tools;
pub mod unknown_fields;
pub mod versions;
pub mod viewer;
pub mod wave;
pub mod wizard_code;
pub mod wizards;
pub mod wizards_file;
