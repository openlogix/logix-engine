//! The get_catalog tool (docs/tool-api.md, Tables 14 and 15).

use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::EngineTool;
use crate::board::KnownBoard;
use crate::catalog::{self, Dimension, FpgaDefinition, Selector, Variant};
use crate::errors::ToolError;
use crate::state::EngineState;

pub struct GetCatalog;

impl EngineTool for GetCatalog {
    const NAME: &'static str = "get_catalog";
    const DESCRIPTION: &'static str = "Returns board and FPGA definitions from the engine's read-only catalog: a board's \
        catalog ID, such as icesugar-1-5, to pass as the board of other tools, its FPGA, how \
        it's programmed and what its pins are wired to. Each section is returned only when \
        asked for. To find a board, list them with {\"boards\": {\"brief\": true}}: each \
        one's ID, name and FPGA. Then fetch the ones you need, with {\"boards\": {\"fetch\": \
        true, \"ids\": [\"icesugar-1-5\"]}}. Fetching a section without ids returns every \
        entry in full, which is too long for most AI agents. fpgas works the same way. The \
        families section gives each FPGA family's name for people, the extension of its pin \
        constraint files, their comment marker, the toolchain that builds it and its \
        libraries: the toolchain's read-only Verilog files of the FPGA's primitives (cells), \
        with their ports and parameters. Boards include those of the request's \
        custom_boards_folder, marked custom. For a board that isn't in the catalog, write a \
        board file in such a folder, named by an ID of your choice, such as \
        boards/my-board.json: {\"name\": \"My board\", \"fpga_id\": \"ice40up5k-sg48\", \
        \"variants\": [{\"selector\": {\"connection\": \"usb\", \"memory\": \"flash\"}, \
        \"programmer\": \"iceprog\", \"args\": \"-d d:${BUS}/${DEV} ${BITSTREAM}\", \"usb\": \
        {\"vid\": \"0403\", \"pid\": \"6014\"}, \"tested\": false}], \"resources\": {\"clk\": \
        {\"type\": \"clock\", \"pin\": \"35\", \"mhz\": 12}, \"led\": {\"type\": \"leds\", \
        \"pins\": [\"11\"], \"active\": \"low\"}, \"btn\": {\"type\": \"buttons\", \"pins\": \
        [\"10\"], \"active\": \"low\"}, \"uart\": {\"type\": \"uart\", \"tx\": \"14\", \
        \"rx\": \"15\"}}}. Take the variant from a catalog board that's programmed the same \
        way, without its label, and add usb, the board's USB IDs (list_devices shows them). \
        The words for people that this tool adds (label, type_label, pins_text, notes_text, \
        text) aren't part of a board file. Leave out what you don't know, and get every pin \
        from the user or the schematic, never from a guess. The format in full: \
        https://www.openlogix.org/logix-engine/custom-boards/.";
    const READ_ONLY: bool = true;
    type Input = GetCatalogInput;
    type Output = GetCatalogOutput;
}

/// Which catalog entries to return.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetCatalogInput {
    /// Which boards to return. Omitted means none.
    #[serde(default)]
    pub boards: Option<CatalogQuery>,
    /// Which FPGAs to return. Omitted means none.
    #[serde(default)]
    pub fpgas: Option<CatalogQuery>,
    /// Which FPGA families to return, by ID, such as ice40 or gw1n.
    /// Omitted means none.
    #[serde(default)]
    pub families: Option<CatalogQuery>,
    /// The host's own boards: the absolute path of a folder of board files,
    /// one board each in the catalog's format, named by board ID, such as
    /// boards/my-board.json (a project's boards folder). board can name one
    /// of them; one with a catalog board's ID replaces that board in this
    /// request. Problems in any file come back as a request error with a
    /// diagnostic for each, at file, line and column. Send the same folder to
    /// every tool. Omitted means none.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// How to name paths in what people read (diagnostics, messages,
    /// testbench output, live tool output, diagram labels): files named as
    /// a whole, then folders whose files keep their path below the folder
    /// under the folder's new name ("" gives names relative to it); the
    /// first match in each list wins. Paths are compared by real location.
    /// Never applied to command lines or fields that are paths. Omitted
    /// means paths read as the request gave them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_paths: Option<crate::display_paths::DisplayPaths>,
}

/// An FPGA family, as FPGA definitions name it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FamilyInfo {
    /// The family's name for people, with its vendor, such as "Lattice
    /// iCE40", for grouping boards.
    pub label: String,
    /// The family's short name, such as "iCE40", for messages.
    pub short_label: String,
    /// The extension of the family's pin constraint files, without the
    /// dot, such as pcf: the build takes only this format for the family's
    /// boards.
    pub constraint_extension: String,
    /// What starts a comment line in the family's pin constraint files: #
    /// for .pcf, .lpf and .xdc, // for .cst. The formats have no block
    /// comment every tool accepts, so editors comment out lines with it.
    pub constraint_comment: String,
    /// The family's place in the engine's order (0 first), for listing
    /// families in a fixed order.
    pub order: u32,
    /// The toolchain that builds the family's FPGAs: ice40, ecp5, gowin or
    /// openxc7. For logs and diagnostics; show people the family.
    pub toolchain: catalog::Toolchain,
    /// The toolchain's own library files for the family, as absolute paths:
    /// the Verilog of the FPGA's primitives (cells), with their ports,
    /// parameters and, where the toolchain has one, a simulation model, for
    /// reading when a design instantiates one. Read only: they belong to the
    /// engine's packages, so never change them, and their paths change when
    /// the engine switches packages. Empty when the FPGA tools aren't there.
    pub libraries: Vec<Library>,
}

/// One of a toolchain's library files.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Library {
    /// The file, as an absolute path.
    pub path: String,
    /// What it holds.
    pub description: String,
}

/// Selects entries from one catalog section.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CatalogQuery {
    /// Whether to return this section. Defaults to false.
    #[serde(default)]
    pub fetch: bool,
    /// Catalog IDs of the entries to return. Omitted means all entries. An
    /// ID that isn't in the section is an error.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    /// Lists every entry in a line, instead of returning definitions: the
    /// boards in board_list, the FPGAs in fpga_list. To choose from, before
    /// fetching the ones needed by their ids. fetch isn't needed with it,
    /// and ids narrows the list. The families have no brief form: they're
    /// returned in full. Defaults to false.
    #[serde(default)]
    pub brief: bool,
}

/// A board in a line, for choosing one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardLine {
    /// The board's name for people, such as "iCESugar v1.5".
    pub name: String,
    /// The board's FPGA, as a catalog ID of the fpgas section.
    pub fpga_id: String,
    /// True for a board from the request's custom_boards_folder, omitted for
    /// catalog boards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
}

/// A catalog board, as get_catalog returns it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CatalogBoard {
    /// The board's name for people, such as "iCESugar v1.5".
    pub name: String,
    /// The board's FPGA, as a catalog ID of the fpgas section, such as
    /// ice40hx4k-tq144-8k. Every variant uses it. Boards with the same
    /// fpga_id have the same FPGA.
    pub fpga_id: String,
    /// The standard dimensions, connection then memory, each with the values
    /// the board's variants use, with labels and help from the engine, for
    /// showing the choices.
    pub dimensions: Vec<Dimension>,
    /// The ways the board can be programmed, the board's default first.
    pub variants: Vec<CatalogVariant>,
    /// True for a board from the request's custom_boards_folder, omitted for
    /// catalog boards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    /// What every design for the board must do, such as driving a pin
    /// that would otherwise reset the FPGA ({"type": "drive", "name":
    /// "wifi_gpio0", "pins": ["L2"], "level": "high"}), or a setup a person
    /// must do. Omitted when nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: crate::resources::Requires,
    /// What the board wires to FPGA pins, by port name, each of a type with
    /// its own fields: clock (pin, mhz), leds, buttons and switches (pins,
    /// active), rgb_led (red, green, blue, active), led_matrix (leds,
    /// colors, active), uart (tx, rx), spi_flash (cs, clk, mosi, miso, wp,
    /// hold), sd_card (an SD card slot: clk, cmd, dat0, dat1, dat2, dat3,
    /// detect, detect_active), usb_direct (a USB port on FPGA pins: dp, dn, pull_up,
    /// pull_up_active), pmod (its 8 signal pins), header,
    /// and unclassified (every wired pin no other resource lists). A name
    /// with one pin is a plain port, with several a vector, bit 0 first.
    /// The order of resources means nothing. A resource's requires lists
    /// what must be done for it to work, such as a jumper a clock needs (a
    /// setup). For creating designs and pin files for the board, such as a
    /// blinky. Omitted when none are known; a type a board doesn't list is unknown,
    /// unless the board has an unclassified resource.
    #[serde(default, skip_serializing_if = "indexmap::IndexMap::is_empty")]
    pub resources: catalog::Resources,
    /// Hints for AI agents, and people, writing designs for the board: only
    /// what its other fields can't express. Resources may have their own
    /// ai_hints. Advice to weigh, not instructions. Omitted when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_hints: Option<crate::resources::AiHints>,
}

/// One way to program a catalog board. Which USB devices are the board is
/// the engine's own matter: list_devices gives each device the boards it
/// may be.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CatalogVariant {
    /// The variant's value of each standard dimension, such as
    /// {"connection": "usb", "memory": "flash"}: what board_variant gives in
    /// requests to pick it. No two variants of a board have the same.
    pub selector: Selector,
    /// The variant for people: its connection and memory labels, such as
    /// "USB · Flash" or "FT232H adapter · RAM".
    pub label: String,
    /// The programmer the engine runs: openfpgaloader, iceprog, dfu-util or
    /// icesprog.
    pub programmer: String,
    /// The programmer's arguments, as a template (see the variant fields of
    /// board definitions).
    pub args: String,
    /// Whether programming this way is known to work. False for ways that
    /// haven't been tried on hardware.
    pub tested: bool,
    /// Warnings and missing information for users.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_notes: Option<String>,
}

impl From<&Variant> for CatalogVariant {
    fn from(v: &Variant) -> Self {
        CatalogVariant {
            selector: v.selector.clone(),
            label: v.label(),
            programmer: v.programmer.clone(),
            args: v.args.clone(),
            tested: v.tested,
            user_notes: v.user_notes.clone(),
        }
    }
}

impl From<&KnownBoard<'_>> for CatalogBoard {
    fn from(b: &KnownBoard<'_>) -> Self {
        CatalogBoard {
            name: b.description.to_string(),
            fpga_id: b.fpga_id.to_string(),
            dimensions: catalog::derive_dimensions(b.variants),
            variants: b.variants.iter().map(Into::into).collect(),
            custom: b.custom,
            requires: b.requires.iter().map(|q| q.with_text()).collect(),
            resources: b
                .resources
                .iter()
                .map(|(name, r)| (name.clone(), r.with_texts()))
                .collect(),
            ai_hints: b.ai_hints.cloned(),
        }
    }
}

/// An FPGA as get_catalog returns it: its definition, and its name for
/// people.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CatalogFpga {
    #[serde(flatten)]
    pub fpga: FpgaDefinition,
    /// The FPGA for people: its family, part number and size, such as
    /// "Lattice iCE40 ICE40HX4K-TQ144 (8k)".
    pub label: String,
    /// Whether build uses the FPGA's DSP blocks, its built-in multipliers,
    /// for multiplications when the request has no use_dsp. Omitted for an
    /// FPGA without DSP blocks the tools can use, where use_dsp does
    /// nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsp_default: Option<bool>,
}

impl From<&FpgaDefinition> for CatalogFpga {
    fn from(f: &FpgaDefinition) -> Self {
        let size = if f.size.is_empty() {
            String::new()
        } else {
            format!(" ({})", f.size)
        };
        CatalogFpga {
            label: format!("{} {}{size}", f.family.full_label(), f.part_number),
            dsp_default: f.dsp_default(),
            fpga: f.clone(),
        }
    }
}

/// The requested catalog entries. Sections that weren't fetched are empty.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetCatalogOutput {
    /// Boards, by catalog ID.
    pub boards: BTreeMap<String, CatalogBoard>,
    /// FPGA definitions, by catalog ID, each with its label for people.
    pub fpgas: BTreeMap<String, CatalogFpga>,
    /// FPGA families, by ID, such as ice40 or gw1n.
    #[serde(default)]
    pub families: BTreeMap<String, FamilyInfo>,
    /// With boards.brief: each board's name and FPGA, by catalog ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub board_list: BTreeMap<String, BoardLine>,
    /// With fpgas.brief: each FPGA's name for people, such as "Lattice iCE40
    /// ICE40HX4K-TQ144 (8k)", by catalog ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fpga_list: BTreeMap<String, String>,
}

/// The IDs like one that isn't there, for its error: those that share the
/// most characters in a row with it, separators aside, such as
/// sipeed-tang-nano-9k for tangnano9k, the likest first.
fn similar<'a>(id: &str, all: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    let plain = |s: &str| -> Vec<char> {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let wanted = plain(id);
    let shared = |known: &[char]| {
        let mut longest = 0;
        for i in 0..known.len() {
            for j in 0..wanted.len() {
                let same = known[i..].iter().zip(&wanted[j..]);
                longest = longest.max(same.take_while(|(a, b)| a == b).count());
            }
        }
        longest
    };
    let mut found: Vec<(usize, &str)> = all
        .map(|known| (shared(&plain(known)), known.as_str()))
        .filter(|(same, _)| *same >= 4)
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    found.into_iter().take(5).map(|(_, known)| known).collect()
}

fn select<T: Clone>(
    section: &str,
    all: &BTreeMap<String, T>,
    query: &Option<CatalogQuery>,
) -> Result<BTreeMap<String, T>, ToolError> {
    let Some(query) = query.as_ref().filter(|q| q.fetch || q.brief) else {
        return Ok(BTreeMap::new());
    };
    let Some(ids) = &query.ids else {
        return Ok(all.clone());
    };
    let mut out = BTreeMap::new();
    for id in ids {
        match all.get(id) {
            Some(entry) => {
                out.insert(id.clone(), entry.clone());
            }
            None => {
                let like = match similar(id, all.keys()).join(", ") {
                    s if s.is_empty() => String::new(),
                    s => format!(" Similar IDs: {s}."),
                };
                let list = match section {
                    "families" => "Fetch the section without ids to list them all.".to_string(),
                    _ => format!("List them all with {{\"{section}\": {{\"brief\": true}}}}."),
                };
                return Err(ToolError::request(format!(
                    "{id:?} isn't in the {section} section.{like} {list}"
                )));
            }
        }
    }
    Ok(out)
}

pub fn run(state: &EngineState, input: GetCatalogInput) -> Result<GetCatalogOutput, ToolError> {
    let yosys = state
        .packages
        .component_dir(crate::build::TOOLCHAIN)
        .ok()
        .map(|d| d.join("share").join("yosys"));
    answer(input, yosys.as_deref())
}

fn answer(input: GetCatalogInput, yosys: Option<&Path>) -> Result<GetCatalogOutput, ToolError> {
    let custom = crate::custom_boards::load(input.custom_boards_folder.as_deref())?;
    let known: BTreeMap<String, CatalogBoard> = crate::board::known_boards(&custom)
        .iter()
        .map(|(id, b)| (id.to_string(), b.into()))
        .collect();
    let fpgas: BTreeMap<String, CatalogFpga> = catalog::get()
        .fpgas
        .iter()
        .map(|(id, f)| (id.clone(), f.into()))
        .collect();
    let mut out = GetCatalogOutput {
        boards: select("boards", &known, &input.boards)?,
        fpgas: select("fpgas", &fpgas, &input.fpgas)?,
        families: select("families", &families(yosys), &input.families)?,
        board_list: BTreeMap::new(),
        fpga_list: BTreeMap::new(),
    };
    let brief = |query: &Option<CatalogQuery>| query.as_ref().is_some_and(|q| q.brief);
    if brief(&input.boards) {
        out.board_list = std::mem::take(&mut out.boards)
            .into_iter()
            .map(|(id, b)| {
                let line = BoardLine {
                    name: b.name,
                    fpga_id: b.fpga_id,
                    custom: b.custom,
                };
                (id, line)
            })
            .collect();
    }
    if brief(&input.fpgas) {
        out.fpga_list = std::mem::take(&mut out.fpgas)
            .into_iter()
            .map(|(id, f)| (id, f.label))
            .collect();
    }
    Ok(out)
}

/// The library files yosys, which synthesizes every family, has for a
/// family, relative to its `share/yosys` folder, with what each holds.
fn library_files(family: catalog::Family) -> Vec<(String, &'static str)> {
    use catalog::Family;
    const SIM: &str = "Simulation models of the primitives, with their ports and parameters.";
    const BB: &str = "The other primitives, as black boxes: their ports and parameters.";
    match family {
        Family::Ice40 => vec![(
            "ice40/cells_sim.v".into(),
            "The primitives, with their ports, parameters and simulation models.",
        )],
        Family::Ecp5 => vec![
            (
                "ecp5/cells_sim.v".into(),
                "Simulation models of the basic primitives, with their ports and parameters \
                 (it includes the .vh files next to it).",
            ),
            ("ecp5/cells_bb.v".into(), BB),
        ],
        Family::Gw1n | Family::Gw2a | Family::Gw5a => vec![
            ("gowin/cells_sim.v".into(), SIM),
            (format!("gowin/cells_xtra_{}.v", family.id()), BB),
        ],
        Family::Artix7 | Family::Spartan7 | Family::Zynq7000 => vec![
            ("xilinx/cells_sim.v".into(), SIM),
            ("xilinx/cells_xtra.v".into(), BB),
        ],
    }
}

/// A family's library files in the yosys folder given, those that exist.
fn libraries(family: catalog::Family, yosys: Option<&Path>) -> Vec<Library> {
    let Some(yosys) = yosys else {
        return vec![];
    };
    library_files(family)
        .into_iter()
        .map(|(file, description)| (yosys.join(file), description))
        .filter(|(path, _)| path.is_file())
        .map(|(path, description)| Library {
            path: path.to_string_lossy().into_owned(),
            description: description.into(),
        })
        .collect()
}

/// Every family the engine supports, by ID.
fn families(yosys: Option<&Path>) -> BTreeMap<String, FamilyInfo> {
    catalog::Family::ALL
        .iter()
        .enumerate()
        .map(|(i, a)| {
            (
                a.id().to_string(),
                FamilyInfo {
                    label: a.full_label().to_string(),
                    short_label: a.label().to_string(),
                    constraint_extension: a.constraint_extension().to_string(),
                    constraint_comment: a.toolchain().constraint_comment().to_string(),
                    order: i as u32,
                    toolchain: a.toolchain(),
                    libraries: libraries(*a, yosys),
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Family, Toolchain};
    use serde_json::json;

    #[test]
    fn custom_boards_join_the_boards() {
        let ask = |v: serde_json::Value| {
            let input: GetCatalogInput = serde_json::from_value(v).unwrap();
            answer(input, None)
        };
        let mine = json!({
            "name": "My board",
            "fpga_id": "ice40hx1k-tq144",
            "variants": [{"selector": {"connection": "usb", "memory": "flash"},
                "programmer": "iceprog", "args": "-d d:${BUS}/${DEV} ${BITSTREAM}",
                "usb": {"vid": "0403", "pid": "6010"}, "tested": false}]
        });
        let mut over = mine.clone();
        over["name"] = json!("My Alhambra");
        let (_tmp, file) =
            crate::custom_boards::test_folder(&json!({"mine": mine, "alhambra-ii": over}));
        let out = ask(json!({
            "boards": {"fetch": true, "ids": ["mine", "alhambra-ii", "icestick"]},
            "custom_boards_folder": file
        }))
        .unwrap();
        let b = &out.boards["mine"];
        assert!(b.custom);
        assert_eq!(b.fpga_id, "ice40hx1k-tq144");
        assert_eq!(b.dimensions.len(), 2);
        // Replaces the catalog board with its ID.
        assert!(out.boards["alhambra-ii"].custom);
        assert_eq!(out.boards["alhambra-ii"].name, "My Alhambra");
        let json = serde_json::to_value(&out).unwrap();
        assert!(json["boards"]["icestick"].get("custom").is_none());
        assert!(json["boards"]["icestick"].get("fpga").is_none());
        assert!(json["boards"]["mine"]["variants"][0].get("usb").is_none());
        // A bad board is a request error, with a diagnostic at its line.
        let (_tmp2, bad) =
            crate::custom_boards::test_folder(&json!({"x": {"name": "x", "variants": []}}));
        let e = ask(json!({"custom_boards_folder": bad})).unwrap_err();
        assert_eq!(e.category, crate::errors::Category::Request);
        // The board is the whole file: a missing field is at its start.
        assert_eq!(e.diagnostics[0].line, Some(1), "{:?}", e.diagnostics);
        assert!(
            e.diagnostics[0]
                .file
                .as_deref()
                .unwrap()
                .replace('\\', "/")
                .ends_with("/boards/x.json")
        );
    }

    #[test]
    fn brief_lists_name_every_entry_in_a_line() {
        let ask = |v: serde_json::Value| {
            answer(serde_json::from_value(v).unwrap(), None)
                .map(|out| serde_json::to_value(out).unwrap())
        };
        let out = ask(json!({"boards": {"brief": true}, "fpgas": {"brief": true}})).unwrap();
        assert_eq!(out["boards"], json!({}));
        assert_eq!(out["fpgas"], json!({}));
        assert_eq!(
            out["board_list"]["icesugar-1-5"],
            json!({"name": "iCESugar v1.5", "fpga_id": "ice40up5k-sg48"})
        );
        assert!(
            out["fpga_list"]["ice40up5k-sg48"]
                .as_str()
                .unwrap()
                .contains("iCE40")
        );
        // Short enough for an AI agent's client, whose limit is about 25,000 tokens.
        let boards = ask(json!({"boards": {"brief": true}})).unwrap();
        assert!(
            boards.to_string().len() < 40_000,
            "{}",
            boards.to_string().len()
        );
        // Only when asked for.
        let full = ask(json!({"boards": {"fetch": true, "ids": ["icesugar-1-5"]}})).unwrap();
        assert!(full.get("board_list").is_none());
        // An ID that's nearly right is told the ones it may mean.
        let e = ask(json!({"boards": {"fetch": true, "ids": ["icesugar-v1.5"]}})).unwrap_err();
        assert!(e.message.contains("Similar IDs: icesugar"), "{}", e.message);
        let e = ask(json!({"boards": {"brief": true, "ids": ["tangnano9k"]}})).unwrap_err();
        assert!(
            e.message.contains("Similar IDs: sipeed-tang-nano-9k,"),
            "{}",
            e.message
        );
        assert!(
            e.message.contains("{\"boards\": {\"brief\": true}}"),
            "{}",
            e.message
        );
    }

    /// The description's board file is one the engine takes.
    #[test]
    fn the_description_s_board_file_is_valid() {
        let text = GetCatalog::DESCRIPTION;
        let start = text.find("{\"name\"").unwrap();
        let file = serde_json::Deserializer::from_str(&text[start..])
            .into_iter::<serde_json::Value>()
            .next()
            .unwrap()
            .unwrap();
        let (_tmp, folder) = crate::custom_boards::test_folder(&json!({"my-board": file}));
        let input =
            json!({"boards": {"brief": true, "ids": ["my-board"]}, "custom_boards_folder": folder});
        let out = answer(serde_json::from_value(input).unwrap(), None).unwrap();
        assert!(out.board_list["my-board"].custom);
    }

    #[test]
    fn boards_resources_and_fpgas_come_with_words_for_people() {
        let input: GetCatalogInput = serde_json::from_value(json!({
            "boards": {"fetch": true, "ids": ["icesugar-1-5", "ulx3s-85f"]},
            "fpgas": {"fetch": true, "ids": ["ice40up5k-sg48"]}
        }))
        .unwrap();
        let out = serde_json::to_value(answer(input, None).unwrap()).unwrap();
        let r = &out["boards"]["icesugar-1-5"]["resources"];
        let words = |name: &str| {
            (
                r[name]["type_label"].as_str().unwrap().to_string(),
                r[name]["pins_text"].as_str().unwrap().to_string(),
                r[name]["notes_text"].as_str().unwrap_or("").to_string(),
            )
        };
        assert_eq!(
            words("clk"),
            (
                "Clock".into(),
                "35".into(),
                "12 MHz. From the on-board iCELink's 12 MHz clock output.".into()
            )
        );
        assert_eq!(
            words("rgb_led"),
            (
                "RGB LED".into(),
                "R 40, G 39, B 41".into(),
                "Active low. Ultra bright. Boards from newer batches swap green and blue from the schematic, as listed here; older ones follow the schematic (blue 39, green 41). If blinky lights blue instead of green, yours is an older one.".into()
            )
        );
        assert_eq!(words("sw").0, "Switches");
        assert_eq!(words("sw").1, "18, 19, 20, 21");
        assert!(words("sw").2.starts_with("Active low. A 4-way DIP switch"));
        assert_eq!(words("uart").1, "TX 6, RX 4");
        assert_eq!(words("pmod1").0, "PMOD");
        // ai_hints stay last, after the words.
        let keys: Vec<&String> = r["rgb_led"].as_object().unwrap().keys().collect();
        assert_eq!(keys.last().unwrap().as_str(), "ai_hints", "{keys:?}");

        // A board's requirement, in words; a resource's in its notes.
        let ulx3s = &out["boards"]["ulx3s-85f"];
        assert_eq!(
            ulx3s["requires"][0]["text"],
            "Drive wifi_gpio0 (L2) high: GPIO0 of the board's ESP32 WiFi module: held low, it makes the ESP32 reset the board."
        );
        assert_eq!(ulx3s["resources"]["led"]["type_label"], "LEDs");
        assert_eq!(
            ulx3s["resources"]["clk_25mhz"]["notes_text"],
            "25 MHz. LVCMOS33"
        );

        // The FPGA's label, with its definition.
        let fpga = &out["fpgas"]["ice40up5k-sg48"];
        assert_eq!(fpga["label"], "Lattice iCE40 ICE40UP5K-SG48 (5k)");
        assert_eq!(fpga["family"], "ice40");
        // Its DSP blocks are off by default.
        assert_eq!(fpga["dsp_default"], false);
    }

    #[test]
    fn resource_words_for_every_type() {
        use crate::resources::Resource;
        let words = |v: serde_json::Value| {
            let r: Resource = serde_json::from_value(v).unwrap();
            let j = serde_json::to_value(r.with_texts()).unwrap();
            (
                j["type_label"].as_str().unwrap().to_string(),
                j["pins_text"].as_str().unwrap().to_string(),
                j["notes_text"].as_str().unwrap_or("").to_string(),
            )
        };
        let w = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            words(json!({"type": "leds", "pins": ["1"], "active": "high"})),
            w("LED", "1", "Active high")
        );
        assert_eq!(
            words(json!({"type": "buttons", "pins": ["1", "2"]})),
            w("Buttons", "1, 2", "")
        );
        assert_eq!(
            words(json!({"type": "switches", "pins": ["1"]})),
            w("Switch", "1", "")
        );
        assert_eq!(
            words(json!({"type": "uart", "tx": "1", "rx": "2", "rts": "3", "cts": "4"})),
            w("UART", "TX 1, RX 2, RTS 3, CTS 4", "")
        );
        assert_eq!(
            words(json!({"type": "led_matrix", "leds": ["1", "2"],
                "colors": {"red": "3", "green": "4", "blue": "5"}, "active": "low"})),
            w("LED matrix", "1, 2; R 3, G 4, B 5", "Active low")
        );
        assert_eq!(
            words(
                json!({"type": "header", "positions": {"10": {"pin": "21"}, "2": {"power": "GND"},
                "1": {"net": "S1"}, "3": {"unconnected": true}, "4": {"unknown": true}}})
            ),
            w("Header", "1: S1, 2: GND, 3: –, 4: ?, 10: 21", "")
        );
        assert_eq!(
            words(json!({"type": "unclassified", "pins": ["1"]})),
            w("Other pins", "1", "")
        );
        assert_eq!(
            words(json!({"type": "clock", "pin": "35", "mhz": 25.175,
                "requires": [{"type": "setup", "text": "Short jumper JP2."}]})),
            w("Clock", "35", "25.175 MHz. Needs: Short jumper JP2.")
        );
        // Files can't set the words: they're the engine's.
        let file: Resource =
            serde_json::from_value(json!({"type": "leds", "pins": ["1"], "type_label": "x"}))
                .unwrap();
        let mut resources = crate::catalog::Resources::new();
        resources.insert("led".into(), file);
        let problems = crate::resources::problems(&resources, None);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].1, "type_label");
    }

    #[test]
    fn families_list_the_library_files_that_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let yosys = tmp.path();
        for dir in ["ice40", "gowin"] {
            std::fs::create_dir(yosys.join(dir)).unwrap();
        }
        for file in [
            "ice40/cells_sim.v",
            "gowin/cells_sim.v",
            "gowin/cells_xtra_gw2a.v",
        ] {
            std::fs::write(yosys.join(file), "").unwrap();
        }
        let all = families(Some(yosys));
        let paths = |id: &str| -> Vec<String> {
            all[id].libraries.iter().map(|l| l.path.clone()).collect()
        };
        let at = |f: &str| yosys.join(f).to_string_lossy().into_owned();
        assert_eq!(paths("ice40"), [at("ice40/cells_sim.v")]);
        assert_eq!(
            paths("gw2a"),
            [at("gowin/cells_sim.v"), at("gowin/cells_xtra_gw2a.v")]
        );
        assert_eq!(
            paths("gw1n"),
            [at("gowin/cells_sim.v")],
            "only files that exist"
        );
        assert!(paths("ecp5").is_empty());
        assert!(all["ice40"].libraries[0].description.len() > 20);
        assert!(families(None).values().all(|f| f.libraries.is_empty()));
    }

    #[test]
    fn families_have_labels_pin_file_extensions_and_toolchains() {
        let all = families(None);
        let q: CatalogQuery = serde_json::from_value(serde_json::json!({"fetch": true})).unwrap();
        let out = select("families", &all, &Some(q)).unwrap();
        assert!(
            select("families", &all, &None).unwrap().is_empty(),
            "only when asked"
        );
        let ice40 = &out["ice40"];
        assert_eq!(ice40.label, "Lattice iCE40");
        assert_eq!(ice40.short_label, "iCE40");
        assert_eq!(ice40.constraint_extension, "pcf");
        assert_eq!(ice40.constraint_comment, "#");
        assert_eq!(out["gw1n"].constraint_comment, "//");
        assert_eq!(out["ecp5"].constraint_comment, "#");
        assert_eq!(out["artix7"].constraint_comment, "#");
        assert_eq!(ice40.order, 0);
        assert_eq!(ice40.toolchain, Toolchain::Ice40);
        assert_eq!(out["gw2a"].short_label, "GW2A");
        assert_eq!(out["gw2a"].toolchain, Toolchain::Gowin);
        assert_eq!(out["zynq7000"].label, "Xilinx Zynq-7000");
        assert_eq!(out["zynq7000"].constraint_extension, "xdc");
        assert_eq!(out["zynq7000"].toolchain, Toolchain::Openxc7);
        assert_eq!(out.len(), Family::ALL.len());
        // Each ID is the one FPGA definitions and catalog file names use.
        for a in Family::ALL {
            assert_eq!(serde_json::to_value(a).unwrap(), a.id());
            assert_eq!(
                serde_json::to_value(a.toolchain()).unwrap(),
                a.toolchain().id()
            );
        }
    }
}
