//! The get_board_file tool (docs/tool-api.md): a board's complete board
//! file, as Logix Catalog's format has it, so a host can save it as a board
//! of its own (such as Logix IDE's Save as New Board) or share it (a
//! catalog contribution, a problem report).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::EngineTool;
use crate::catalog::{self, BoardDefinition};
use crate::errors::ToolError;
use crate::state::EngineState;

pub struct GetBoardFile;

impl EngineTool for GetBoardFile {
    const NAME: &'static str = "get_board_file";
    const DESCRIPTION: &'static str = "Returns a board's complete board file, in Logix \
        Catalog's format (logix-board-v1), as the engine uses it: a catalog board's, or a \
        board of the request's custom_boards_folder, with a custom board built on a catalog \
        board (base) merged into one board that stands alone, without base. Unlike \
        get_catalog, it gives the file's own fields only (each variant's usb filter included, \
        none of the engine's words for people), so it can be saved as a new board file, such \
        as boards/my-board.json in a custom boards folder (with a new name), or shared.";
    const READ_ONLY: bool = true;
    type Input = GetBoardFileInput;
    type Output = GetBoardFileOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetBoardFileInput {
    /// The board's ID: a catalog board's, such as icesugar-1-5, or one of
    /// custom_boards_folder's.
    pub board: String,
    /// The host's own boards, as get_catalog takes them: the absolute path
    /// of a folder of board files. One with a catalog board's ID replaces
    /// that board. Omitted means none.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// How to name paths in what people read (diagnostics), as get_catalog
    /// takes it. Omitted means paths read as the request gave them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_paths: Option<crate::display_paths::DisplayPaths>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetBoardFileOutput {
    /// The board's ID, as given.
    pub board: String,
    /// The board file, a JSON object: $schema first, then name, fpga_id,
    /// variants (each with its usb filter), requires, resources and
    /// ai_hints, the empty ones left out. Never base: a custom board built
    /// on a catalog board comes merged. Fields only maintainers read
    /// (maintainer_notes) and the engine's words for people are left out.
    pub file: serde_json::Map<String, serde_json::Value>,
}

pub fn run(
    _state: &EngineState,
    input: GetBoardFileInput,
) -> Result<GetBoardFileOutput, ToolError> {
    answer(input)
}

fn answer(input: GetBoardFileInput) -> Result<GetBoardFileOutput, ToolError> {
    let custom = crate::custom_boards::load(input.custom_boards_folder.as_deref())?;
    let known = crate::board::known_boards(&custom);
    let b = known.get(input.board.as_str()).ok_or_else(|| {
        ToolError::request(format!(
            "{:?} isn't a board in the catalog or the custom boards folder. Use get_catalog to list them.",
            input.board
        ))
    })?;
    let def = BoardDefinition {
        name: b.description.to_string(),
        fpga_id: b.fpga_id.to_string(),
        dimensions: Vec::new(),
        variants: b.variants.to_vec(),
        requires: b.requires.clone(),
        resources: b.resources.clone(),
        ai_hints: b.ai_hints.cloned(),
    };
    let serde_json::Value::Object(fields) = serde_json::to_value(&def)
        .map_err(|e| ToolError::engine(format!("get_board_file failed: {e}")))?
    else {
        return Err(ToolError::engine("get_board_file failed: not an object."));
    };
    let mut file = serde_json::Map::new();
    file.insert("$schema".into(), catalog::BOARDS_SCHEMA.into());
    file.extend(fields);
    Ok(GetBoardFileOutput {
        board: input.board,
        file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(board: &str, folder: Option<&std::path::Path>) -> GetBoardFileInput {
        GetBoardFileInput {
            board: board.into(),
            custom_boards_folder: folder.map(|f| f.to_string_lossy().into_owned()),
            display_paths: None,
        }
    }

    #[test]
    fn a_catalog_board_comes_as_its_file() {
        let out = answer(input("icesugar-1-5", None)).unwrap();
        let keys: Vec<&str> = out.file.keys().map(String::as_str).collect();
        assert_eq!(keys[..3], ["$schema", "name", "fpga_id"]);
        assert!(!out.file.contains_key("dimensions"));
        assert!(!out.file.contains_key("base"));
        let v = &out.file["variants"][0];
        assert!(v["usb"]["vid"].is_string(), "{v}");
        assert!(v.get("label").is_none() && v.get("maintainer_notes").is_none());
        let res = out.file["resources"].as_object().unwrap();
        assert!(
            res.values()
                .all(|r| r.get("type_label").is_none() && r.get("pins_text").is_none())
        );
        // It reads back as a board of its own, the same board.
        let mut f = out.file.clone();
        f.remove("$schema");
        let back: BoardDefinition = serde_json::from_value(f.into()).unwrap();
        let cat = &catalog::get().boards["icesugar-1-5"];
        assert_eq!(back.resources, cat.resources);
        assert_eq!(back.variants.len(), cat.variants.len());
    }

    #[test]
    fn a_board_with_a_base_comes_merged_and_stands_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("my-board.json"),
            r#"{"base": "icesugar-1-5", "name": "My board",
                "resources": {"extra_led": {"type": "leds", "pins": ["2"], "active": "high"}}}"#,
        )
        .unwrap();
        let out = answer(input("my-board", Some(dir.path()))).unwrap();
        assert!(!out.file.contains_key("base"));
        assert_eq!(out.file["name"], "My board");
        let cat = &catalog::get().boards["icesugar-1-5"];
        assert_eq!(out.file["fpga_id"], cat.fpga_id.as_str());
        let res = out.file["resources"].as_object().unwrap();
        assert!(res.contains_key("extra_led"));
        for name in cat.resources.keys() {
            assert!(res.contains_key(name), "{name}");
        }
    }

    #[test]
    fn an_unknown_board_is_a_request_error() {
        let e = answer(input("no-such-board", None)).unwrap_err();
        assert!(e.message.contains("no-such-board"), "{}", e.message);
    }
}
