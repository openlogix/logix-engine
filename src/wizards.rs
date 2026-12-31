//! Wizards (docs/tool-api.md, get_wizards and run_wizard): modules for a
//! design made from what the user chooses, such as a PLL from the
//! frequencies wanted. They are data in Logix Catalog, `wizards/<id>/`,
//! downloaded with the catalog, so a new Wizard needs no engine release
//! (Logix Catalog's docs/wizards.md owns the format and the script API).
//!
//! A Wizard is its `wizard.json` and either a script, which the engine runs
//! in QuickJS, or a fixed Verilog file, which it gives as it is. The engine
//! checks what it can without the script (the board's FPGA family, the
//! resource types the board must have), checks the parameters against
//! `wizard.json`, and builds the context the script gets from the resolved
//! board. It writes no files: it returns the text, and the client decides
//! where it goes.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use rquickjs::{Context, Runtime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::board::ResolvedBoard;
use crate::errors::ToolError;
use crate::resources::Resource;

/// The Wizard script API this engine runs: what a script defines, METHODS.
/// A Wizard written for another one is left out. The API changes only with
/// the engine's config version, so an engine's catalogs always have its API.
pub const API: u32 = 2;

/// A script's time limit, for each call. Wizards are small: a script that
/// runs this long is stuck.
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// A script's memory limit.
const MEMORY_LIMIT: usize = 64 << 20;

/// What a script may not use: its output must depend only on its inputs.
const SANDBOX: &str = "delete globalThis.Date;\
    Math.random = function () { throw new Error(\"Wizards can't use random numbers.\"); };";

/// One field of a Wizard's form, as `wizard.json` gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Parameter {
    /// Its key in run_wizard's parameters.
    pub id: String,
    /// Its label in the form.
    pub label: String,
    /// The group of fields it's in, by its name for people, such as
    /// Handshake: fields of one group come one after the other, after those
    /// with none. Hosts may show the name above the group's first field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// number: a number; net: a Verilog name; choice: one of choices; text:
    /// one line of text; boolean: true or false.
    #[serde(rename = "type")]
    pub kind: String,
    /// The number's unit, such as MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// The smallest number allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The largest number allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Its starting value for this board: wizard.json's, or a better one
    /// the Wizard gives for the board (such as the board's clock).
    pub default: Value,
    /// A choice's options, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// A short help line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// The families it's for, when not all of the Wizard's: on the others
    /// it's left out of the form and of what the script gets. get_wizards
    /// gives only a board's own parameters, so it doesn't say.
    #[serde(default, skip_serializing)]
    #[schemars(skip)]
    pub families: Vec<String>,
    /// When it's in the form: each key names a choice parameter before it,
    /// with the values it's shown for. Hosts hide it otherwise, and
    /// run_wizard leaves its value out of what the script gets and of the
    /// code's marks.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shown_when: BTreeMap<String, Vec<String>>,
    /// A number's mode: this choice says how the module takes the number it
    /// names, the next parameter, such as built in or as a module parameter;
    /// its choices' labels and help say which. Hosts may show it in the
    /// number's row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_for: Option<String>,
    /// A number's unit by other values, such as a count in bytes when
    /// another value makes each item 8 bits: the first entry whose when
    /// holds gives the unit, otherwise unit does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unit_when: Vec<UnitWhen>,
    /// A number that must be a power of 2, such as a FIFO's depth: hosts
    /// may step through powers of 2, stopping at min and max. The script
    /// still checks the value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub power_of_2: bool,
    /// A number's usual values, offered in a menu next to its field (any
    /// value can still be typed), such as a UART's standard baud rates. In
    /// wizard.json a list (numbers, or objects with value and label), or
    /// "board_clocks"; get_wizards always gives a list of objects, the
    /// board's clocks filled in, each labeled with its resource's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<Suggestions>,
    /// False for a number whose steps of 1 mean nothing, such as a
    /// frequency or a time: hosts show no arrows and the Up and Down keys
    /// don't change it. Left out when true, the arrows then step as usual,
    /// with or without suggestions.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub arrows: bool,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// A number's suggestions: wizard.json's list, or "board_clocks".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Suggestions {
    /// The values, in the order to show.
    List(Vec<Suggestion>),
    /// "board_clocks": the board's clocks, in MHz, in its order.
    Named(String),
}

/// One suggested value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Suggestion {
    /// The value, with what to show next to it, such as "1 MHz" for
    /// 1000000 Hz, or a board clock's resource name.
    Labeled {
        value: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
    },
    /// The value alone.
    Plain(f64),
}

impl Suggestion {
    fn labeled(&self) -> Suggestion {
        match self {
            Suggestion::Plain(v) => Suggestion::Labeled {
                value: *v,
                label: String::new(),
            },
            s => s.clone(),
        }
    }
}

/// The board's clocks as suggestions, from the Wizard context: each
/// clock resource's frequency, labeled with its name, in the board's
/// order.
fn board_clocks(context: &Value) -> Vec<Suggestion> {
    let mut out = Vec::new();
    if let Some(resources) = context["board"]["resources"].as_object() {
        for (name, r) in resources {
            if r["type"] == "clock"
                && let Some(mhz) = r["mhz"].as_f64()
            {
                out.push(Suggestion::Labeled {
                    value: mhz,
                    label: name.clone(),
                });
            }
        }
    }
    out
}

/// get_wizards' suggestions: always a list of labeled values, the board's
/// clocks filled in; an unknown name (a newer catalog) gives none.
fn resolve_suggestions(p: &mut Parameter, context: &Value) {
    p.suggestions = match p.suggestions.take() {
        Some(Suggestions::List(l)) => Some(Suggestions::List(
            l.iter().map(Suggestion::labeled).collect(),
        )),
        Some(Suggestions::Named(n)) if n == "board_clocks" => {
            Some(Suggestions::List(board_clocks(context)))
        }
        _ => None,
    };
}

/// One entry of a number's unit_when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UnitWhen {
    /// Each key names a parameter before it, with the values this entry is
    /// for; a parameter that's hidden or has no value holds for none.
    pub when: BTreeMap<String, Vec<Value>>,
    /// The unit then.
    pub unit: String,
}

impl Parameter {
    /// True when it's for this FPGA family.
    pub fn for_family(&self, family: &str) -> bool {
        self.families.is_empty() || self.families.iter().any(|f| f == family)
    }

    /// True when its shown_when holds for the values chosen so far.
    pub fn shown(&self, values: &Map<String, Value>) -> bool {
        self.shown_when.iter().all(|(id, allowed)| {
            values
                .get(id)
                .and_then(Value::as_str)
                .is_some_and(|v| allowed.iter().any(|a| a == v))
        })
    }
}

/// One option of a choice parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Choice {
    /// The value run_wizard takes.
    pub value: String,
    /// Its label in the form.
    pub label: String,
    /// A short help line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// A group of Wizards, by what they do, such as Clocks.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Group {
    /// The group's ID, such as clocks.
    pub id: String,
    /// Its name for people, such as Clocks.
    pub name: String,
    /// One line saying what its Wizards do.
    pub description: String,
}

/// A Wizard's `wizard.json`.
#[derive(Debug, Clone, Deserialize)]
struct Definition {
    name: String,
    description: String,
    group: String,
    api: u32,
    /// The Wizard context version it needs (CONTEXT_VERSION); 1 when the
    /// file has none.
    #[serde(default = "first_version")]
    context: u32,
    /// The version of its parameters (wizard_code writes it into the
    /// code); 1 when the file has none.
    #[serde(default = "first_version")]
    version: u32,
    families: Vec<String>,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    parameters: Vec<Parameter>,
    /// Hints for AI agents using the Wizard, given unchanged.
    #[serde(default)]
    ai_hints: Vec<String>,
}

fn first_version() -> u32 {
    1
}

/// What a Wizard runs: its script, or the fixed module it gives.
#[derive(Debug, Clone)]
enum Source {
    /// The scripts to run, in order, each its name and code: the catalog's
    /// base.js, then the Wizard's own.
    Script(Vec<(String, String)>),
    File {
        name: String,
        text: String,
    },
}

/// The file every Wizard's script extends, in the catalog's wizards/. The
/// engine only runs it first: what it calls is `wizard`'s METHODS.
const BASE: &str = "base.js";

/// The methods the engine calls on the object `wizard` a script defines
/// (Logix Catalog's docs/wizards.md, The script API).
const METHODS: [&str; 5] = ["available", "defaults", "run", "upgrade", "describe"];

/// One Wizard, read from the catalog.
#[derive(Debug, Clone)]
pub struct Wizard {
    /// Its ID, its folder's name, such as pll.
    pub id: String,
    def: Definition,
    /// Its wizard.json's text, which describe() gets whole.
    json: String,
    source: Source,
}

impl Wizard {
    pub fn name(&self) -> &str {
        &self.def.name
    }
    pub fn description(&self) -> &str {
        &self.def.description
    }
    pub fn group(&self) -> &str {
        &self.def.group
    }
    /// Its parameters, as wizard.json gives them (for every family).
    pub fn parameters(&self) -> &[Parameter] {
        &self.def.parameters
    }
    /// The version of its parameters, as wizard_code writes it.
    pub fn version(&self) -> u32 {
        self.def.version
    }
    /// Its hints for AI agents, as wizard.json gives them.
    pub fn ai_hints(&self) -> &[String] {
        &self.def.ai_hints
    }
    /// The fixed module's file name, for a Wizard without a script.
    pub fn fixed_file(&self) -> Option<&str> {
        match &self.source {
            Source::File { name, .. } => Some(name),
            Source::Script(_) => None,
        }
    }
}

/// The catalog's Wizards and their groups.
#[derive(Debug, Clone, Default)]
pub struct Wizards {
    /// Every group, in groups.json's order.
    pub groups: Vec<Group>,
    /// The Wizards, by group (in the groups' order), then by name.
    pub wizards: Vec<Wizard>,
}

impl Wizards {
    /// The Wizard with this ID.
    pub fn get(&self, id: &str) -> Result<&Wizard, ToolError> {
        self.wizards.iter().find(|w| w.id == id).ok_or_else(|| {
            ToolError::request(format!(
                "{id:?} isn't a Wizard. Use get_wizards to list them."
            ))
        })
    }

    /// The groups that have a Wizard, in order.
    pub fn used_groups(&self) -> Vec<Group> {
        self.groups
            .iter()
            .filter(|g| self.wizards.iter().any(|w| w.def.group == g.id))
            .cloned()
            .collect()
    }
}

/// The Wizards of the catalog in `catalog`, its `wizards/` folder. A
/// catalog without one has none. A Wizard this engine can't use (another
/// script API, a group it doesn't list, a file it can't read) is left out
/// and logged, so the others still work.
pub fn load(catalog: &Path) -> Result<Wizards, ToolError> {
    let folder = catalog.join("wizards");
    if !folder.is_dir() {
        return Ok(Wizards::default());
    }
    let read =
        |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
    let groups_path = folder.join("groups.json");
    let groups: IndexMap<String, Value> = read(&groups_path)
        .and_then(|t| serde_json::from_str(&t).map_err(|e| format!("groups.json: {e}")))
        .map_err(|e| {
            ToolError::setup(format!(
                "Can't read the catalog's Wizard groups: {e}. The logix-catalog package may be damaged."
            ))
        })?;
    let groups: Vec<Group> = groups
        .into_iter()
        .filter(|(id, _)| id != "$schema")
        .filter_map(|(id, v)| {
            Some(Group {
                name: v.get("name")?.as_str()?.to_string(),
                description: v.get("description")?.as_str()?.to_string(),
                id,
            })
        })
        .collect();

    let mut ids: Vec<String> = std::fs::read_dir(&folder)
        .map_err(|e| ToolError::setup(format!("Can't read {}: {e}", folder.display())))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .collect();
    ids.sort();
    let base = folder.join(BASE);
    let base = match base.is_file() {
        true => Some((
            format!("wizards/{BASE}"),
            read(&base).map_err(ToolError::setup)?,
        )),
        false => None,
    };
    let mut wizards = Vec::new();
    for id in ids {
        let dir = folder.join(&id);
        let loaded = (|| -> Result<Option<Wizard>, String> {
            let json = read(&dir.join("wizard.json"))?;
            let def: Definition =
                serde_json::from_str(&json).map_err(|e| format!("wizard.json: {e}"))?;
            if def.api != API {
                log::info!(
                    "wizards/{id}: left out: it is for Wizard API {}, this engine has {API}",
                    def.api
                );
                return Ok(None);
            }
            if !groups.iter().any(|g| g.id == def.group) {
                return Err(format!("unknown group {:?}", def.group));
            }
            let source = match (&def.script, &def.file) {
                (Some(s), None) => Source::Script(
                    base.iter()
                        .cloned()
                        .chain([(format!("wizards/{id}/{s}"), read(&dir.join(s))?)])
                        .collect(),
                ),
                (None, Some(f)) if def.parameters.is_empty() => Source::File {
                    name: f.clone(),
                    text: read(&dir.join(f))?,
                },
                (None, Some(_)) => return Err("a fixed module has no parameters".into()),
                _ => return Err("it needs a script or a file, not both".into()),
            };
            Ok(Some(Wizard {
                id: id.clone(),
                def,
                json,
                source,
            }))
        })();
        match loaded {
            Ok(Some(w)) => wizards.push(w),
            Ok(None) => {}
            Err(e) => log::warn!("wizards/{id}: left out: {e}"),
        }
    }
    let order = |w: &Wizard| groups.iter().position(|g| g.id == w.def.group);
    wizards.sort_by(|a, b| {
        order(a)
            .cmp(&order(b))
            .then_with(|| sort_name(&a.def.name).cmp(&sort_name(&b.def.name)))
            .then_with(|| a.def.name.cmp(&b.def.name))
    });
    Ok(Wizards { groups, wizards })
}

/// A Wizard's name as menus show it, without " Wizard", in lowercase: what
/// Wizards are sorted by in their group, so "FIFO Dual-Clock Wizard" comes
/// right after "FIFO Wizard" rather than before it.
fn sort_name(name: &str) -> String {
    name.strip_suffix(" Wizard").unwrap_or(name).to_lowercase()
}

/// The version of the Wizard context this engine gives
/// (schemas/logix-wizard-context-v1.json). Within a version the context
/// only gains fields; a change that would break a Wizard makes a new one.
pub const CONTEXT_VERSION: u32 = 1;

/// The Wizard context's schema, as its `$schema` names it.
pub const CONTEXT_SCHEMA_URL: &str =
    "https://www.openlogix.org/schemas/logix-wizard-context-v1.json";

/// The Wizard context: what the engine knows of the board a Wizard runs
/// for, the same for every Wizard (Logix Catalog's docs/wizards.md). It
/// depends only on the board and its variant; the user's choices are
/// given to the script apart from it. Its schema is
/// schemas/logix-wizard-context-v1.json, written from these types.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(
    title = "Logix Wizard context, version 1",
    description = "What Logix Engine gives a Wizard's script about the board it runs for: the board, its FPGA and the FPGA's package pins. The same for every Wizard. Within version 1 it only gains fields: a Wizard that uses a field added after version 1's first release treats it as optional."
)]
pub struct WizardContext {
    /// This schema's URL, which names the context's version.
    #[serde(rename = "$schema")]
    pub schema: String,
    /// The board, a catalog board or a custom one, as the request chose it.
    pub board: ContextBoard,
    /// The board's FPGA.
    pub fpga: ContextFpga,
    /// The FPGA's package pins, as get_fpga_pins gives them: each pin's
    /// name and, when known, what it is (FpgaPin's function).
    pub fpga_pins: Vec<crate::fpga_pins::FpgaPin>,
}

/// The board in a Wizard context.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ContextBoard {
    /// The board's ID, such as icesugar-1-5.
    pub id: String,
    /// The board's name for people, such as "iCESugar v1.5".
    pub name: String,
    /// The FPGA's catalog ID, such as ice40up5k-sg48.
    pub fpga_id: String,
    /// True for a board from the request's custom boards folder, omitted
    /// for catalog boards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    /// The variant chosen: its value of each standard dimension, such as
    /// {"connection": "usb", "memory": "flash"}.
    pub variant: crate::catalog::Selector,
    /// What every design for the board must do, as get_catalog gives it.
    /// Omitted when nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: crate::resources::Requires,
    /// What the board wires to FPGA pins, by port name, as get_catalog
    /// gives it, such as {"clk": {"type": "clock", "pin": "35", "mhz": 12}}.
    /// Omitted when none are known.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub resources: crate::resources::Resources,
    /// The board's hints for AI agents, as get_catalog gives them. Omitted
    /// when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_hints: Option<crate::resources::AiHints>,
}

/// The FPGA in a Wizard context: its catalog definition, as get_catalog
/// gives it, with what the engine derives from it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ContextFpga {
    /// The FPGA's catalog ID, such as ice40up5k-sg48.
    pub id: String,
    #[serde(flatten)]
    pub fpga: crate::catalog::FpgaDefinition,
    /// The FPGA for people, such as "Lattice iCE40 ICE40UP5K-SG48 (5k)".
    pub label: String,
    /// The toolchain the engine builds the family with: ice40, ecp5, gowin
    /// or openxc7.
    pub toolchain: crate::catalog::Toolchain,
}

impl ContextFpga {
    /// The context's FPGA for this catalog ID and definition.
    pub fn new(id: &str, definition: &crate::catalog::FpgaDefinition) -> Self {
        let fpga = crate::tools::get_catalog::CatalogFpga::from(definition);
        ContextFpga {
            id: id.to_string(),
            toolchain: definition.family.toolchain(),
            label: fpga.label,
            fpga: fpga.fpga,
        }
    }
}

/// The Wizard context for a board (`board::known_boards`) with its chosen
/// variant, and the FPGA's package pins (`fpga_pins::read`).
pub fn context(
    board: &crate::board::KnownBoard<'_>,
    variant: &crate::catalog::Variant,
    fpga_pins: Vec<crate::fpga_pins::FpgaPin>,
) -> Value {
    let context = WizardContext {
        schema: CONTEXT_SCHEMA_URL.to_string(),
        board: ContextBoard {
            id: board.id.to_string(),
            name: board.description.to_string(),
            fpga_id: board.fpga_id.to_string(),
            custom: board.custom,
            variant: variant.selector.clone(),
            requires: board.requires.iter().map(|q| q.with_text()).collect(),
            resources: board
                .resources
                .iter()
                .map(|(name, r)| (name.clone(), r.with_texts()))
                .collect(),
            ai_hints: board.ai_hints.cloned(),
        },
        fpga: ContextFpga::new(board.fpga_id, &board.fpga),
        fpga_pins,
    };
    serde_json::to_value(context).expect("the Wizard context is JSON")
}

/// The context's schema, as written to schemas/logix-wizard-context-v1.json
/// (by the context_schema_file_is_current test).
#[cfg(test)]
pub fn context_schema_json() -> String {
    let mut schema = serde_json::to_value(schemars::schema_for!(WizardContext)).unwrap();
    if let Some(o) = schema.as_object_mut() {
        o.insert("$id".into(), CONTEXT_SCHEMA_URL.into());
    }
    serde_json::to_string_pretty(&schema).unwrap() + "\n"
}

/// A resource's type, as board files and `requires` name it, such as clock.
fn resource_type(r: &Resource) -> String {
    serde_json::to_value(r)
        .ok()
        .and_then(|v| v.get("type")?.as_str().map(String::from))
        .unwrap_or_default()
}

/// Why the Wizard can't be used for this board, from wizard.json alone:
/// a Wizard context newer than this engine's, the FPGA's family, or a
/// resource type the board lacks.
pub fn declared_reason(wizard: &Wizard, board: &ResolvedBoard) -> Option<String> {
    if wizard.def.context > CONTEXT_VERSION {
        return Some(format!(
            "The {} needs a newer Logix Engine (Wizard context version {}; this one gives version {CONTEXT_VERSION}).",
            wizard.def.name, wizard.def.context
        ));
    }
    let family = board.fpga.family;
    if !wizard.def.families.iter().any(|f| f == family.id()) {
        return Some(format!(
            "The {} doesn't work on {} FPGAs.",
            wizard.def.name,
            family.full_label()
        ));
    }
    let types: Vec<String> = board.resources.values().map(resource_type).collect();
    for need in &wizard.def.requires {
        if !types.contains(need) {
            return Some(format!(
                "The {} needs a board with a {}, and {} has none.",
                wizard.def.name,
                need.replace('_', " "),
                board.name
            ));
        }
    }
    None
}

/// A Wizard as get_wizards lists it for a board: whether it can be used,
/// and its parameters with their defaults for the board.
pub struct Offer {
    pub reason: Option<String>,
    pub parameters: Vec<Parameter>,
}

/// What get_wizards says of a Wizard for this board: runs its script's
/// available() and defaults() when wizard.json doesn't already rule it out.
pub fn offer(wizard: &Wizard, context: &Value, board: &ResolvedBoard) -> Offer {
    let family = board.fpga.family.id();
    let mut parameters: Vec<Parameter> = wizard
        .def
        .parameters
        .iter()
        .filter(|p| p.for_family(family))
        .cloned()
        .collect();
    for p in &mut parameters {
        resolve_suggestions(p, context);
    }
    if let Some(reason) = declared_reason(wizard, board) {
        return Offer {
            reason: Some(reason),
            parameters,
        };
    }
    let Source::Script(scripts) = &wizard.source else {
        return Offer {
            reason: None,
            parameters,
        };
    };
    let ctx = context.to_string();
    let answers = run_script(
        scripts,
        &[("available", vec![ctx.clone()]), ("defaults", vec![ctx])],
    );
    let reason = match &answers {
        Ok(a) => match &a[0] {
            Value::Null => None,
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            other => Some(format!(
                "The {} said {other} for this board.",
                wizard.def.name
            )),
        },
        Err(e) => Some(format!("The {} failed: {e}", wizard.def.name)),
    };
    if reason.is_none()
        && let Ok(a) = &answers
        && let Value::Object(better) = &a[1]
    {
        for p in &mut parameters {
            if let Some(v) = better.get(&p.id)
                && check_value(p, v).is_ok()
            {
                p.default = v.clone();
            }
        }
    }
    Offer { reason, parameters }
}

/// What run_wizard returns from a Wizard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Output {
    /// The Verilog: lines to paste, or a whole file (with file).
    pub text: String,
    /// The file name text is meant for, such as pll.v, when it's a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// How to use the file's module: lines to paste where it's needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instantiation: Option<String>,
    /// The values the instantiation gives the module's Verilog parameters,
    /// such as {"DIVISOR": "1000"}: examples for those without a default.
    /// The diagram tool's parameters takes them, to draw the module on its
    /// own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instantiation_parameters: BTreeMap<String, String>,
    /// What the Wizard worked out, such as the frequency the PLL really
    /// makes, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<WizardResult>,
    /// Other values for a parameter that would do better, for people to
    /// pick from, such as exact frequencies near one the PLL can't make.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub better_values: Vec<BetterValues>,
    /// How the module's signals follow each other, for people: a table with
    /// a row per signal and a value per clock cycle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timing: Vec<TimingRow>,
    /// Lines the user should read, such as a frequency outside the PLL's
    /// range.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The module name the Wizard suggests for these values, such as
    /// clock_divider_1khz, or the plain name for a generic module whose
    /// values are Verilog parameters. A host's Module name field follows
    /// it until people type a name of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_name: Option<String>,
    /// The code without its marks (text without the begin line, the
    /// values and the end line): the module and its own comments, for a
    /// host to show.
    #[serde(default)]
    pub module_text: String,
    /// The module's ports, in order, read from its code: for a host to draw
    /// the module or list what to connect. Empty for lines to paste.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<crate::wizards_file::Port>,
}

/// One thing a Wizard worked out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WizardResult {
    /// Its ID, such as output_mhz.
    pub id: String,
    /// Its label for people, such as "Frequency".
    pub label: String,
    /// Its value: a number or a text.
    pub value: Value,
    /// Its unit, such as MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// True when people should notice it, such as a frequency other than
    /// the one asked for: hosts show it emphasized.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub emphasize: bool,
}

/// A signal's row in a module's timing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimingRow {
    /// The part of the module it's for, for people, such as Send, when its
    /// parts work on their own. Each group's rows follow each other, and are
    /// a table of their own, with their own cycles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The signal's name, or several that go together, such as "a, b".
    pub signal: String,
    /// Its value at each clock cycle, as many in every row (of its group):
    /// 0 or 1 for a bit, a short mark such as #1 (the first number, or its result), or
    /// an empty text where it doesn't matter.
    pub values: Vec<String>,
}

/// Other values a Wizard suggests for one of its parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BetterValues {
    /// The parameter's ID, such as output_mhz.
    pub parameter: String,
    /// What the values are, for people, such as "Exact nearby".
    pub label: String,
    /// The values, in order: each can be given as the parameter's.
    pub values: Vec<Value>,
    /// Their unit, such as MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// Runs a Wizard for a board with the parameters given (the others take
/// their defaults for the board). A value given for a parameter of other
/// families only is ignored, so code made for one board opens on another,
/// and so is one its shown_when hides.
pub fn run(
    wizard: &Wizard,
    context: &Value,
    board: &ResolvedBoard,
    given: &BTreeMap<String, Value>,
) -> Result<Output, ToolError> {
    for id in given.keys() {
        if !wizard.def.parameters.iter().any(|p| &p.id == id) {
            let known: Vec<&str> = wizard
                .def
                .parameters
                .iter()
                .map(|p| p.id.as_str())
                .collect();
            return Err(ToolError::request(format!(
                "The {} has no parameter {id:?}. Its parameters: {}.",
                wizard.def.name,
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            )));
        }
    }
    let offer = offer(wizard, context, board);
    if let Some(reason) = offer.reason {
        return Err(ToolError::request(reason));
    }
    let scripts = match &wizard.source {
        Source::File { name, text } => {
            return Ok(Output {
                text: crate::wizard_code::wrap(wizard, &Map::new(), text),
                file: Some(name.clone()),
                instantiation: None,
                instantiation_parameters: BTreeMap::new(),
                results: Vec::new(),
                better_values: Vec::new(),
                timing: Vec::new(),
                warnings: Vec::new(),
                module_name: None,
                module_text: text.trim_end_matches(['\n', '\r']).to_string(),
                ports: ports_of(text),
            });
        }
        Source::Script(scripts) => scripts,
    };
    let mut parameters = Map::new();
    for p in &offer.parameters {
        if !p.shown(&parameters) {
            continue;
        }
        let v = given.get(&p.id).unwrap_or(&p.default);
        check_value(p, v)
            .map_err(|e| ToolError::request(format!("{} ({}): {e}", p.label, p.id)))?;
        parameters.insert(p.id.clone(), v.clone());
    }
    let answers = run_script(
        scripts,
        &[(
            "run",
            vec![
                Value::Object(parameters.clone()).to_string(),
                context.to_string(),
            ],
        )],
    )
    .map_err(|e| ToolError::engine(format!("The {} failed: {e}", wizard.def.name)))?;
    let answer = answers.into_iter().next().unwrap_or(Value::Null);
    if let Some(e) = answer.get("error").and_then(Value::as_str) {
        return Err(ToolError::request(e.to_string()));
    }
    let out: Output = serde_json::from_value(answer).map_err(|e| {
        ToolError::engine(format!(
            "The {} gave an output the engine can't read: {e}",
            wizard.def.name
        ))
    })?;
    Ok(Output {
        instantiation_parameters: out
            .instantiation
            .as_deref()
            .map(instantiation_parameters)
            .unwrap_or_default(),
        text: crate::wizard_code::wrap(wizard, &parameters, &out.text),
        module_text: out.text.trim_end_matches(['\n', '\r']).to_string(),
        ports: ports_of(&out.text),
        ..out
    })
}

/// The ports of the module in a Wizard's code.
fn ports_of(text: &str) -> Vec<crate::wizards_file::Port> {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    crate::wizards_file::ports(&lines)
}

/// The parameter values of an instantiation, `m #(.A(1), .B(2)) i (...)`,
/// as written.
fn instantiation_parameters(text: &str) -> BTreeMap<String, String> {
    let code: String = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut values = BTreeMap::new();
    let Some((_, list)) = code
        .split_once('#')
        .and_then(|(_, after)| after.split_once('('))
    else {
        return values;
    };
    // Each .NAME(value), up to the parenthesis that ends the list.
    let mut depth = 0;
    let (mut name, mut value) = (String::new(), String::new());
    for c in list.chars() {
        match c {
            ')' if depth == 0 => break,
            ')' if depth == 1 => {
                let name = std::mem::take(&mut name);
                let name = name.trim_start_matches([',', ' ', '\n']).trim();
                if let Some(name) = name.strip_prefix('.') {
                    values.insert(name.trim().into(), value.trim().into());
                }
                value.clear();
                depth = 0;
            }
            '(' if depth == 0 => depth = 1,
            _ => {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    name.push(c);
                } else {
                    value.push(c);
                }
            }
        }
    }
    values
}

/// The values for the Wizard's current version from code made with
/// `version` of its parameters (find_wizard_code's version and
/// parameters): what its upgrade(parameters, version, context) gives, then
/// only those whose parameter the Wizard still has, so run() takes defaults for the
/// rest. An error says why the code can't be made again, such as code made
/// by a newer version of the Wizard than this catalog has.
pub fn upgrade(
    wizard: &Wizard,
    context: &Value,
    saved: &Map<String, Value>,
    version: u32,
) -> Result<BTreeMap<String, Value>, String> {
    let current = wizard.version();
    let mut values = saved.clone();
    if version > current {
        return Err(format!(
            "This code was made by version {version} of the {}'s parameters, newer than \
             this Logix Catalog's ({current}): a newer Logix Catalog may have it.",
            wizard.def.name
        ));
    }
    if version < current
        && let Source::Script(scripts) = &wizard.source
    {
        let answers = run_script(
            scripts,
            &[(
                "upgrade",
                vec![
                    Value::Object(saved.clone()).to_string(),
                    version.to_string(),
                    context.to_string(),
                ],
            )],
        )
        .map_err(|e| format!("The {} failed: {e}", wizard.def.name))?;
        match answers.into_iter().next().unwrap_or(Value::Null) {
            Value::Null => {}
            Value::Object(o) => {
                if let Some(e) = o.get("error").and_then(Value::as_str) {
                    return Err(e.to_string());
                }
                values = o;
            }
            other => {
                return Err(format!(
                    "The {}'s upgrade() gave {other}, not the values.",
                    wizard.def.name
                ));
            }
        }
    }
    Ok(values
        .into_iter()
        .filter(|(id, _)| wizard.def.parameters.iter().any(|p| &p.id == id))
        .collect())
}

/// A module's values for people and its one-line summary, from the values
/// its code was made with (find_wizard_code's parameters), as the Wizard
/// words them: which value to show, and how, is the Wizard's to say.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Description {
    pub values: Vec<crate::wizards_file::ModuleValue>,
    pub summary: String,
}

/// What the Wizard's describe(parameters, definition) gives. A fixed
/// module has no values.
pub fn describe(wizard: &Wizard, values: &Map<String, Value>) -> Result<Description, String> {
    let Source::Script(scripts) = &wizard.source else {
        return Ok(Description {
            values: Vec::new(),
            summary: String::new(),
        });
    };
    let args = vec![
        Value::Object(values.clone()).to_string(),
        wizard.json.clone(),
    ];
    let answer = run_script(scripts, &[("describe", args)])
        .map_err(|e| format!("The {} failed: {e}", wizard.def.name))?
        .into_iter()
        .next()
        .unwrap_or(Value::Null);
    serde_json::from_value(answer).map_err(|e| {
        format!(
            "The {}'s describe() gave an answer the engine can't read: {e}",
            wizard.def.name
        )
    })
}

/// Whether a value fits a parameter.
fn check_value(p: &Parameter, v: &Value) -> Result<(), String> {
    match p.kind.as_str() {
        "number" => {
            let n = v.as_f64().ok_or("it must be a number")?;
            if let Some(min) = p.min
                && n < min
            {
                return Err(format!("{n} is below {min}"));
            }
            if let Some(max) = p.max
                && n > max
            {
                return Err(format!("{n} is above {max}"));
            }
            Ok(())
        }
        "net" => {
            let s = v.as_str().ok_or("it must be a net name")?;
            let mut chars = s.chars();
            let first_ok = chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
            if first_ok && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
                Ok(())
            } else {
                Err(format!(
                    "{s:?} isn't a Verilog name: letters, digits and _, starting with a letter or _"
                ))
            }
        }
        "choice" => {
            let s = v.as_str().ok_or("it must be one of its choices")?;
            if p.choices.iter().any(|c| c.value == s) {
                Ok(())
            } else {
                let all: Vec<&str> = p.choices.iter().map(|c| c.value.as_str()).collect();
                Err(format!("{s:?} isn't one of {}", all.join(", ")))
            }
        }
        "text" => match v.as_str() {
            Some(s) if !s.contains('\n') => Ok(()),
            Some(_) => Err("it must be one line".into()),
            None => Err("it must be a text".into()),
        },
        "boolean" => v
            .as_bool()
            .map(|_| ())
            .ok_or_else(|| "it must be true or false".into()),
        // A type this engine doesn't know: the script checks it.
        _ => Ok(()),
    }
}

/// Runs a Wizard's scripts, each a name and its code, in a fresh sandbox and
/// calls methods of the object `wizard` they define in turn, each with its
/// arguments as JSON texts, returning each answer. An object without one of
/// METHODS is an error, whatever is called.
/// The sandbox has no files, network, time or random numbers, a memory
/// limit and a time limit for each call. It's dropped afterwards, so a
/// script stopped at its time limit leaves nothing behind.
fn run_script(
    scripts: &[(String, String)],
    calls: &[(&str, Vec<String>)],
) -> Result<Vec<Value>, String> {
    let rt = Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(MEMORY_LIMIT);
    rt.set_max_stack_size(512 << 10);
    let deadline = std::sync::Arc::new(std::sync::Mutex::new(Instant::now() + TIME_LIMIT));
    let d = deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > *d.lock().unwrap())));
    let ctx = Context::full(&rt).map_err(|e| e.to_string())?;
    let stopped = |e: String| {
        if Instant::now() > *deadline.lock().unwrap() {
            "it ran too long".to_string()
        } else {
            e
        }
    };
    ctx.with(|ctx| -> Result<Vec<Value>, String> {
        let fail = |e: rquickjs::Error| -> String {
            let caught = ctx.catch();
            let message = caught
                .as_exception()
                .map(|x| {
                    let m = x.message().unwrap_or_default();
                    match x.stack() {
                        Some(s) if !s.is_empty() => format!("{m}\n{s}"),
                        _ => m,
                    }
                })
                .or_else(|| caught.as_string().and_then(|s| s.to_string().ok()))
                .unwrap_or_else(|| e.to_string());
            stopped(message)
        };
        ctx.eval::<(), _>(SANDBOX).map_err(fail)?;
        for (name, code) in scripts {
            let mut options = rquickjs::context::EvalOptions::default();
            options.global = true;
            options.strict = false;
            ctx.eval_with_options::<(), _>(code.as_str(), options)
                .map_err(|e| format!("{name}: {}", fail(e)))?;
        }
        let name = scripts.last().map_or("the script", |(name, _)| name);
        let check = format!(
            "(function () {{ if (typeof wizard !== 'object' || !wizard) \
             throw new Error('{name} defines no wizard'); \
             {METHODS:?}.forEach(function (m) {{ if (typeof wizard[m] !== 'function') \
             throw new Error('{name}: wizard has no ' + m + '()'); }}); }})()"
        );
        ctx.eval::<(), _>(check).map_err(fail)?;
        let mut answers = Vec::new();
        for (function, args) in calls {
            *deadline.lock().unwrap() = Instant::now() + TIME_LIMIT;
            let globals = ctx.globals();
            for (i, a) in args.iter().enumerate() {
                globals.set(format!("__arg{i}"), a.as_str()).map_err(fail)?;
            }
            let list: Vec<String> = (0..args.len()).map(|i| format!("JSON.parse(__arg{i})")).collect();
            let call = format!(
                "(function () {{ var r = wizard.{function}({}); return r === undefined ? 'null' : JSON.stringify(r); }})()",
                list.join(", ")
            );
            let text: String = ctx.eval(call).map_err(fail)?;
            answers.push(serde_json::from_str(&text).map_err(|e| e.to_string())?);
        }
        Ok(answers)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The catalog's Wizards, the iCESugar v1.5 and its Wizard context,
    /// from the repo's catalog copy.
    pub(crate) fn icesugar_setup() -> (Wizards, ResolvedBoard, Value) {
        let all = load(&crate::catalog::test_copy_folder()).unwrap();
        let b = board("icesugar-1-5");
        let c = ctx(&b, Vec::new());
        (all, b, c)
    }

    /// A script whose wizard has these methods, and plain ones for the rest.
    fn scripts(methods: &str) -> Vec<(String, String)> {
        let code = format!(
            "var wizard = Object.assign({{ available() {{ return null; }}, \
             defaults() {{ return {{}}; }}, run() {{}}, upgrade(p) {{ return p; }}, \
             describe() {{ return {{ values: [], summary: '' }}; }} }}, {{ {methods} }});"
        );
        vec![("test.js".into(), code)]
    }

    /// A Wizard with a script of these methods.
    fn scripted(methods: &str) -> Wizard {
        let (all, _, _) = icesugar_setup();
        let mut w = all.get("heartbeat").unwrap().clone();
        w.source = Source::Script(scripts(methods));
        w
    }

    #[test]
    fn sorted_by_the_name_menus_show() {
        let mut names = vec![
            "FIFO Dual-Clock Wizard",
            "RAM Wizard",
            "FIFO Wizard",
            "fast Wizard",
        ];
        names.sort_by_key(|n| sort_name(n));
        assert_eq!(
            names,
            [
                "fast Wizard",
                "FIFO Wizard",
                "FIFO Dual-Clock Wizard",
                "RAM Wizard"
            ]
        );
    }

    #[test]
    fn upgrade_reads_older_values() {
        let saved: Map<String, Value> =
            serde_json::from_value(serde_json::json!({"clock_mhz": 25, "gone": 1})).unwrap();
        let ctx = serde_json::json!({});
        let w = scripted("");
        let current = w.version();
        // A plain upgrade(): the values as they are, without parameters it lost.
        let v = upgrade(&w, &ctx, &saved, current - 1).unwrap();
        assert_eq!(v.get("clock_mhz"), Some(&serde_json::json!(25)));
        assert!(!v.contains_key("gone"));
        // upgrade() gets the values and their version.
        let w =
            scripted("upgrade(p, v, c) { return { clock_mhz: p.clock_mhz * 2 + v, gone: 3 }; }");
        let v = upgrade(&w, &ctx, &saved, 1).unwrap();
        assert_eq!(v.get("clock_mhz"), Some(&serde_json::json!(51)));
        assert!(!v.contains_key("gone"));
        // Not called for the current version.
        let v = upgrade(&w, &ctx, &saved, current).unwrap();
        assert_eq!(v.get("clock_mhz"), Some(&serde_json::json!(25)));
        let w = scripted("upgrade() { return { error: 'too old' }; }");
        assert_eq!(upgrade(&w, &ctx, &saved, 1).unwrap_err(), "too old");
        let e = upgrade(&w, &ctx, &saved, current + 1).unwrap_err();
        assert!(e.contains("newer"), "{e}");
    }

    #[test]
    fn better_values_pass_through() {
        let (_, board, ctx) = icesugar_setup();
        let made = |more: &str| {
            let w = scripted(&format!("run() {{ return {{ text: 'x\\n'{more} }}; }}"));
            run(&w, &ctx, &board, &BTreeMap::new()).unwrap()
        };
        let out = made(
            ", better_values: [{ parameter: 'clock_mhz', label: 'Exact nearby', \
             values: [48, 49.5], unit: 'MHz' }]",
        );
        let s = &out.better_values[0];
        assert_eq!(
            (s.parameter.as_str(), s.label.as_str()),
            ("clock_mhz", "Exact nearby")
        );
        assert_eq!(s.values, [serde_json::json!(48), serde_json::json!(49.5)]);
        assert_eq!(s.unit.as_deref(), Some("MHz"));
        // None: the field is left out.
        let none = serde_json::to_value(made("")).unwrap();
        assert!(none.get("better_values").is_none());
    }

    fn script(methods: &str, calls: &[(&str, Vec<String>)]) -> Result<Vec<Value>, String> {
        run_script(&scripts(methods), calls)
    }

    #[test]
    fn calls_functions_with_json() {
        let out = script(
            "run(p, c) { return { text: p.a + c.b + '\\n' }; }",
            &[("run", vec!["{\"a\":1}".into(), "{\"b\":2}".into()])],
        )
        .unwrap();
        assert_eq!(out, [serde_json::json!({ "text": "3\n" })]);
    }

    #[test]
    fn no_time_or_random_numbers() {
        let e = script("run() { return Date.now(); }", &[("run", vec![])]).unwrap_err();
        assert!(e.contains("Date"), "{e}");
        let e = script("run() { return Math.random(); }", &[("run", vec![])]).unwrap_err();
        assert!(e.contains("random"), "{e}");
    }

    #[test]
    fn stops_a_stuck_script() {
        let t = Instant::now();
        let e = script("run() { for (;;) {} }", &[("run", vec![])]).unwrap_err();
        assert_eq!(e, "it ran too long");
        assert!(t.elapsed() < TIME_LIMIT * 3);
    }

    #[test]
    fn reports_errors_and_missing_functions() {
        let e = script("run() { throw new Error('bad'); }", &[("run", vec![])]).unwrap_err();
        assert!(e.starts_with("bad"), "{e}");
        let e = script("defaults: 1", &[("run", vec![])]).unwrap_err();
        assert!(e.contains("test.js: wizard has no defaults()"), "{e}");
        let none = [("test.js".to_string(), "var x = 1;".to_string())];
        let e = run_script(&none, &[("run", vec![])]).unwrap_err();
        assert!(e.contains("test.js defines no wizard"), "{e}");
    }

    #[test]
    fn checks_values() {
        let p: Parameter = serde_json::from_value(serde_json::json!({
            "id": "n", "label": "N", "type": "number", "min": 1, "max": 10, "default": 2
        }))
        .unwrap();
        assert!(check_value(&p, &5.into()).is_ok());
        assert!(check_value(&p, &11.into()).is_err());
        assert!(check_value(&p, &"5".into()).is_err());
        let net: Parameter = serde_json::from_value(serde_json::json!({
            "id": "net", "label": "Net", "type": "net", "default": "clk"
        }))
        .unwrap();
        assert!(check_value(&net, &"clk_pll".into()).is_ok());
        assert!(check_value(&net, &"2clk".into()).is_err());
        assert!(check_value(&net, &"clk pll".into()).is_err());
    }

    #[test]
    fn reads_ai_hints() {
        let base = serde_json::json!({
            "name": "W", "description": "D.", "group": "g", "api": 1, "families": ["ice40"]
        });
        let d: Definition = serde_json::from_value(base.clone()).unwrap();
        assert!(d.ai_hints.is_empty());
        let mut with = base;
        with["ai_hints"] = serde_json::json!(["Use it so."]);
        let d: Definition = serde_json::from_value(with).unwrap();
        assert_eq!(d.ai_hints, ["Use it so."]);
    }

    /// get_wizards gives suggestions as labeled values, fills in
    /// board_clocks with the board's clocks, and passes arrows on (left
    /// out when true).
    #[test]
    fn suggestions_and_arrows_reach_get_wizards() {
        let (all, b, c) = icesugar_setup();
        let mut w = all.get("uart").unwrap().clone();
        fn add(w: &mut Wizard, id: &str, extra: Value) {
            let p = w.def.parameters.iter_mut().find(|p| p.id == id).unwrap();
            let mut v = serde_json::to_value(&*p).unwrap();
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            *p = serde_json::from_value(v).unwrap();
        }
        add(
            &mut w,
            "baud",
            serde_json::json!({"suggestions": [9600, {"value": 115200, "label": "usual"}], "arrows": false}),
        );
        add(
            &mut w,
            "clock_mhz",
            serde_json::json!({"suggestions": "board_clocks", "arrows": true}),
        );
        let offer = offer(&w, &c, &b);
        let p = |pid: &str| {
            let p = offer.parameters.iter().find(|p| p.id == pid).unwrap();
            serde_json::to_value(p).unwrap()
        };
        assert_eq!(
            p("baud")["suggestions"],
            serde_json::json!([{"value": 9600.0}, {"value": 115200.0, "label": "usual"}])
        );
        assert_eq!(p("baud")["arrows"], serde_json::json!(false));
        assert_eq!(
            p("clock_mhz")["suggestions"],
            serde_json::json!([{"value": 12.0, "label": "clk"}])
        );
        assert!(p("clock_mhz").get("arrows").is_none());
        // A name this engine doesn't know (a newer catalog) gives none.
        add(
            &mut w,
            "clock_mhz",
            serde_json::json!({"suggestions": "later_kind"}),
        );
        let offer2 = super::offer(&w, &c, &b);
        let clk = offer2
            .parameters
            .iter()
            .find(|p| p.id == "clock_mhz")
            .unwrap();
        assert!(clk.suggestions.is_none());
    }

    /// get_wizards passes power_of_2 on: the FIFOs' depth has it, their
    /// width hasn't, and a parameter without it leaves it out of the JSON.
    #[test]
    fn power_of_2_reaches_get_wizards() {
        let (all, b, c) = icesugar_setup();
        for id in ["fifo", "fifo_dual_clock"] {
            let offer = offer(all.get(id).unwrap(), &c, &b);
            let p = |pid: &str| {
                offer
                    .parameters
                    .iter()
                    .find(|p| p.id == pid)
                    .unwrap()
                    .clone()
            };
            assert!(p("depth").power_of_2, "{id}");
            assert!(!p("width").power_of_2, "{id}");
            let json = serde_json::to_value(p("width")).unwrap();
            assert!(json.get("power_of_2").is_none(), "{json}");
        }
    }

    /// The timing a script gives is passed on, and left out without one.
    #[test]
    fn a_wizards_timing_is_passed_on() {
        let rows = serde_json::json!([
            {"signal": "a, b", "values": ["#1", ""]},
            {"group": "Send", "signal": "tx", "values": ["1", "start", "bit 0"]}
        ]);
        let out: Output =
            serde_json::from_value(serde_json::json!({"text": "x", "timing": rows})).unwrap();
        assert_eq!(serde_json::to_value(out).unwrap()["timing"], rows);
        let out: Output = serde_json::from_value(serde_json::json!({"text": "x"})).unwrap();
        assert!(serde_json::to_value(out).unwrap().get("timing").is_none());
    }

    /// A field's group reaches get_wizards, and a field without one leaves
    /// it out of the JSON.
    #[test]
    fn a_fields_group_is_passed_on() {
        let field = |more: Value| {
            let mut v =
                serde_json::json!({"id": "a", "label": "A", "type": "number", "default": 1});
            v.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let p: Parameter = serde_json::from_value(v).unwrap();
            serde_json::to_value(p).unwrap()
        };
        assert_eq!(
            field(serde_json::json!({"group": "Number A"}))["group"],
            "Number A"
        );
        assert!(field(serde_json::json!({})).get("group").is_none());
    }

    fn icesugar() -> ResolvedBoard {
        board("icesugar-1-5")
    }

    fn board(id: &str) -> ResolvedBoard {
        let custom = crate::custom_boards::load(None).unwrap();
        crate::board::resolve(id, &None, &custom).unwrap()
    }

    /// The pin function of an iCE40 pin that is a global buffer input and
    /// the PLL's own input (fpga_pins).
    fn pll_pad(pin: &str) -> crate::fpga_pins::FpgaPin {
        crate::fpga_pins::FpgaPin {
            pin: pin.to_string(),
            function: Some("GBIN/PLL_PAD".to_string()),
        }
    }

    /// A catalog board's Wizard context, in its default variant, with
    /// these FPGA pins.
    fn ctx(board: &ResolvedBoard, pins: Vec<crate::fpga_pins::FpgaPin>) -> Value {
        let custom = crate::custom_boards::load(None).unwrap();
        let known = crate::board::known_boards(&custom);
        let id = board.board_id.as_deref().unwrap();
        context(&known[id], &board.variant, pins)
    }

    /// The context's schema, to check contexts against.
    fn context_validator() -> jsonschema::Validator {
        let schema: Value = serde_json::from_str(&context_schema_json()).unwrap();
        jsonschema::validator_for(&schema).unwrap()
    }

    /// schemas/logix-wizard-context-v1.json is the schema these types
    /// make. With UPDATE_SCHEMA set (scripts/update-schemas.sh), writes it.
    #[test]
    fn context_schema_file_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("schemas/logix-wizard-context-v1.json");
        let made = context_schema_json();
        if std::env::var_os("UPDATE_SCHEMA").is_some() {
            std::fs::write(&path, &made).unwrap();
        }
        let file = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            file.replace("\r\n", "\n"),
            made,
            "schemas/logix-wizard-context-v1.json is out of date: run scripts/update-schemas.sh"
        );
    }

    /// Every catalog board's context fits the schema, and names it.
    #[test]
    fn every_board_context_fits_the_schema() {
        let validator = context_validator();
        let custom = crate::custom_boards::load(None).unwrap();
        let known = crate::board::known_boards(&custom);
        assert!(known.len() > 10);
        for (id, b) in &known {
            for variant in b.variants {
                let c = context(b, variant, vec![pll_pad("1")]);
                let errors: Vec<String> =
                    validator.iter_errors(&c).map(|e| e.to_string()).collect();
                assert!(errors.is_empty(), "{id}: {errors:?}");
                assert_eq!(c["$schema"], CONTEXT_SCHEMA_URL);
                assert_eq!(c["board"]["id"], *id);
            }
        }
        let c = ctx(&icesugar(), vec![]);
        assert_eq!(c["fpga"]["family"], "ice40");
        assert_eq!(c["fpga"]["toolchain"], "ice40");
        assert_eq!(c["board"]["resources"]["clk"]["mhz"].as_f64(), Some(12.0));
    }

    /// A Wizard that needs a newer context is unavailable, with the reason.
    #[test]
    fn newer_context_is_unavailable() {
        let all = load(&crate::catalog::test_copy_folder()).unwrap();
        let mut pll = all.get("pll").unwrap().clone();
        assert_eq!(pll.def.context, 1);
        pll.def.context = CONTEXT_VERSION + 1;
        let ice = icesugar();
        let reason = declared_reason(&pll, &ice).unwrap();
        assert!(reason.contains("needs a newer Logix Engine"), "{reason}");
    }

    #[test]
    fn pll_on_the_icesugar() {
        let all = load(&crate::catalog::test_copy_folder()).unwrap();
        assert!(all.used_groups().iter().any(|g| g.id == "clocks"));
        let pll = all.get("pll").unwrap();
        let board = icesugar();
        // Pin 35, the board's clock, is the PLL's own pin (fpga_pins).
        let ctx = ctx(&board, vec![pll_pad("35")]);
        let offer = offer(pll, &ctx, &board);
        assert_eq!(offer.reason, None);
        let input = offer
            .parameters
            .iter()
            .find(|p| p.id == "input_mhz")
            .unwrap();
        assert_eq!(input.default, serde_json::json!(12));
        let given = BTreeMap::from([("output_mhz".to_string(), serde_json::json!(48))]);
        let out = run(pll, &ctx, &board, &given).unwrap();
        assert!(out.text.contains("SB_PLL40_PAD"), "{}", out.text);
        let got = out.results.iter().find(|r| r.id == "output_mhz").unwrap();
        assert_eq!(got.value, serde_json::json!(48));
        // Bad values are request errors that say why.
        let bad = BTreeMap::from([("module_name".to_string(), serde_json::json!("2x"))]);
        assert!(run(pll, &ctx, &board, &bad).is_err());
        let unknown = BTreeMap::from([("speed".to_string(), serde_json::json!(1))]);
        assert!(run(pll, &ctx, &board, &unknown).is_err());
        let far = BTreeMap::from([("output_mhz".to_string(), serde_json::json!(5000))]);
        assert!(run(pll, &ctx, &board, &far).is_err());
        // The code is marked with every value, so it can be opened again.
        assert!(
            out.text
                .starts_with("// ---- Begin Open Logix Wizard ----\n")
        );
        let found = crate::wizard_code::find(&format!("module top;\n{}endmodule\n", out.text));
        assert_eq!(found.len(), 1, "{}", out.text);
        let b = &found[0];
        assert_eq!((b.wizard.as_str(), b.version, b.edited), ("pll", 4, false));
        assert_eq!(b.problem, None);
        assert_eq!(b.first_line, 2);
        assert_eq!(b.last_line, out.text.lines().count() + 1);
        let ids: Vec<&str> = b.parameters.keys().map(String::as_str).collect();
        let order: Vec<&str> = pll.def.parameters.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, order);
        assert_eq!(b.parameters["output_mhz"], serde_json::json!(48));
        // The code without its marks, the same as find_wizard_code reads.
        assert!(out.module_text.contains("SB_PLL40_PAD"));
        assert!(!out.module_text.contains("Open Logix Wizard"));
        assert_eq!(b.module_text, out.module_text);
    }

    /// The PLL cell is for iCE40 FPGAs only: other boards don't get it,
    /// and a value given for it there is ignored.
    #[test]
    fn parameters_for_some_families_only() {
        let all = load(&crate::catalog::test_copy_folder()).unwrap();
        let pll = all.get("pll").unwrap();
        let has = |o: &Offer| o.parameters.iter().any(|p| p.id == "pll_cell");
        let ice = icesugar();
        assert!(has(&offer(pll, &ctx(&ice, vec![]), &ice)));
        let ecp5 = board("icesugar-pro");
        let ctx_ecp5 = ctx(&ecp5, vec![]);
        let ctx = ctx_ecp5;
        assert!(!has(&offer(pll, &ctx, &ecp5)));
        let given = BTreeMap::from([("pll_cell".to_string(), serde_json::json!("SB_PLL40_PAD"))]);
        let out = run(pll, &ctx, &ecp5, &given).unwrap();
        assert!(!out.text.contains("pll_cell"), "{}", out.text);
        // On the iCESugar, its clock is on the PLL's own pin, so the form
        // starts on SB_PLL40_PAD, and SB_PLL40_CORE can be chosen.
        let ctx = self::ctx(&ice, vec![pll_pad("35")]);
        let start = offer(pll, &ctx, &ice);
        let cell = start
            .parameters
            .iter()
            .find(|p| p.id == "pll_cell")
            .unwrap();
        assert_eq!(cell.default, serde_json::json!("SB_PLL40_PAD"));
        let core = BTreeMap::from([("pll_cell".to_string(), serde_json::json!("SB_PLL40_CORE"))]);
        let out = run(pll, &ctx, &ice, &core).unwrap();
        assert!(out.text.contains("SB_PLL40_CORE"), "{}", out.text);
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    }

    /// A parameter its shown_when hides is left out of what the script
    /// gets and of the marks, so the script uses its own value. No Wizard
    /// uses shown_when today: this test gives the PLL's simulation one.
    #[test]
    fn hidden_parameters_are_left_out() {
        let all = load(&crate::catalog::test_copy_folder()).unwrap();
        let mut pll = all.get("pll").unwrap().clone();
        for p in pll.def.parameters.iter_mut() {
            if p.id == "simulation" {
                p.shown_when =
                    BTreeMap::from([("pll_cell".to_string(), vec!["SB_PLL40_CORE".to_string()])]);
            }
        }
        let ice = icesugar();
        let ctx = ctx(&ice, vec![pll_pad("35")]);
        let given = |cell: &str| {
            BTreeMap::from([
                ("pll_cell".to_string(), serde_json::json!(cell)),
                ("simulation".to_string(), serde_json::json!("exact")),
            ])
        };
        let out = run(&pll, &ctx, &ice, &given("SB_PLL40_PAD")).unwrap();
        assert!(!out.text.contains("\"simulation\""), "{}", out.text);
        assert!(out.text.contains("the PLL is bypassed"), "{}", out.text);
        let out = run(&pll, &ctx, &ice, &given("SB_PLL40_CORE")).unwrap();
        assert!(
            out.text.contains("\"simulation\": \"exact\""),
            "{}",
            out.text
        );
    }

    #[test]
    fn reads_an_instantiations_parameters() {
        let read = |t: &str| {
            instantiation_parameters(t)
                .into_iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(read("m i (.a(b));"), "");
        assert_eq!(read("m #(.A(1), .B (8'hff)) i (.a(b));"), "A=1 B=8'hff");
        assert_eq!(
            read(
                "// Set it (#1).\nm #(\n    .A(12),  // (a)\n    .W($clog2(12))\n) i (\n    .a(b)\n);"
            ),
            "A=12 W=$clog2(12)"
        );
        assert_eq!(read("m #(.A(1"), "");
    }

    /// Each Wizard's tests.json, the catalog's own tests (its
    /// tools/test_wizards.mjs runs them in Node), run here in QuickJS, so
    /// the engine runs Wizards as the catalog tested them.
    #[test]
    fn catalog_wizard_tests_in_quickjs() {
        let folder = crate::catalog::test_copy_folder();
        let catalog = crate::catalog::get();
        let validator = context_validator();
        let all = load(&folder).unwrap();
        let mut count = 0;
        let mut examples = 0;
        let number = regex::Regex::new(r"^-?[0-9]+$|^[0-9]*'[a-z]+[0-9a-fA-F_]+$").unwrap();
        let no_default = regex::Regex::new(r"(?m)^ *parameter [^=\n]*?(\w+),? *(//.*)?$").unwrap();
        for w in &all.wizards {
            let Source::Script(scripts) = &w.source else {
                continue;
            };
            let tests: Value = serde_json::from_str(
                &std::fs::read_to_string(folder.join("wizards").join(&w.id).join("tests.json"))
                    .unwrap(),
            )
            .unwrap();
            for t in tests["tests"].as_array().unwrap() {
                count += 1;
                let what = format!("{}: {}", w.id, t["name"]);
                // As tools/test_wizards.mjs: the board's context, with the
                // test's FPGA pins, and its FPGA or resources in place of
                // the board's where it gives them.
                let id = t["board"].as_str().unwrap();
                let pins: Vec<crate::fpga_pins::FpgaPin> = t
                    .get("fpga_pins")
                    .map(|p| serde_json::from_value(p.clone()).unwrap())
                    .unwrap_or_default();
                let mut ctx = self::ctx(&board(id), pins);
                if let Some(f) = t["fpga"].as_str() {
                    ctx["fpga"] =
                        serde_json::to_value(ContextFpga::new(f, &catalog.fpgas[f])).unwrap();
                    ctx["board"]["fpga_id"] = f.into();
                }
                if let Some(r) = t.get("resources") {
                    ctx["board"]["resources"] = r.clone();
                }
                let errors: Vec<String> =
                    validator.iter_errors(&ctx).map(|e| e.to_string()).collect();
                assert!(errors.is_empty(), "{what}: {errors:?}");
                let c = ctx.to_string();
                let [why, defaults] = &run_script(
                    scripts,
                    &[
                        ("available", vec![c.clone()]),
                        ("defaults", vec![c.clone()]),
                    ],
                )
                .unwrap_or_else(|e| panic!("{what}: {e}"))[..] else {
                    unreachable!()
                };
                let expect = &t["expect"];
                if let Some(u) = expect["unavailable"].as_str() {
                    assert!(why.as_str().is_some_and(|w| w.contains(u)), "{what}: {why}");
                    continue;
                }
                assert!(why.is_null(), "{what}: unavailable: {why}");
                // As offer(): only the parameters for the board's family.
                let mine: Vec<&Parameter> = w
                    .def
                    .parameters
                    .iter()
                    .filter(|p| p.for_family(ctx["fpga"]["family"].as_str().unwrap()))
                    .collect();
                let mut params = Map::new();
                for p in &mine {
                    params.insert(p.id.clone(), p.default.clone());
                }
                if let Some(m) = defaults.as_object() {
                    for p in &mine {
                        if let Some(v) = m.get(&p.id) {
                            params.insert(p.id.clone(), v.clone());
                        }
                    }
                }
                if let Some(m) = t["parameters"].as_object() {
                    for id in m.keys() {
                        assert!(
                            mine.iter().any(|p| &p.id == id),
                            "{what}: {id} isn't for this family"
                        );
                    }
                    params.extend(m.clone());
                }
                // As run(): a parameter its shown_when hides is left out.
                let mut shown = Map::new();
                for p in &mine {
                    if p.shown(&shown)
                        && let Some(v) = params.get(&p.id)
                    {
                        shown.insert(p.id.clone(), v.clone());
                    }
                }
                let params = shown;
                let out = &run_script(
                    scripts,
                    &[("run", vec![Value::Object(params.clone()).to_string(), c])],
                )
                .unwrap_or_else(|e| panic!("{what}: {e}"))[0];
                let about = describe(w, &params).unwrap_or_else(|e| panic!("{what}: {e}"));
                assert!(!about.values.is_empty(), "{what}");
                if let Some(s) = expect["summary"].as_str() {
                    assert_eq!(about.summary, s, "{what}");
                }
                if let Some(e) = expect["error"].as_str() {
                    assert!(
                        out["error"].as_str().is_some_and(|x| x.contains(e)),
                        "{what}: {out}"
                    );
                    continue;
                }
                assert!(out["error"].is_null(), "{what}: {out}");
                for (id, v) in expect["results"].as_object().into_iter().flatten() {
                    let r = out["results"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| &r["id"] == id)
                        .unwrap();
                    assert_eq!(&r["value"], v, "{what}: {id}");
                }
                let text = format!(
                    "{}{}",
                    out["text"].as_str().unwrap(),
                    out["instantiation"].as_str().unwrap_or("")
                );
                // The instantiation has a whole number for every parameter
                // without a default, for a diagram of the module alone.
                let given = instantiation_parameters(out["instantiation"].as_str().unwrap_or(""));
                for c in no_default.captures_iter(out["text"].as_str().unwrap()) {
                    let value = given.get(&c[1]);
                    assert!(
                        value.is_some_and(|v| number.is_match(v)),
                        "{what}: {} {given:?}",
                        &c[1]
                    );
                    examples += 1;
                }
                for s in expect["contains"].as_array().into_iter().flatten() {
                    assert!(text.contains(s.as_str().unwrap()), "{what}: no {s}");
                }
                for s in expect["lacks"].as_array().into_iter().flatten() {
                    assert!(!text.contains(s.as_str().unwrap()), "{what}: has {s}");
                }
                if !expect["file"].is_null() {
                    assert_eq!(out["file"], expect["file"], "{what}");
                }
            }
        }
        assert!(examples > 20, "{examples}");
        assert!(count > 0);
    }
}
