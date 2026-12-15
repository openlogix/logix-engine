//! The update_wizard_code tool (docs/tool-api.md): makes the Wizard code in
//! a file's text again with the Wizards Logix Catalog has now, each block
//! from its own values (crate::wizard_code), so code made by an older
//! version of a Wizard gets what the Wizard makes today. Without update it
//! only says which blocks would change (outdated); with it, it gives the
//! text with those blocks made again in place. It writes no files.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Call, EngineTool};
use crate::errors::ToolError;
use crate::wizard_code::{self, WizardCode};
use crate::wizards::{self, Wizards};
use crate::{board::ResolvedBoard, state::EngineState};

pub struct UpdateWizardCode;

impl EngineTool for UpdateWizardCode {
    const NAME: &'static str = "update_wizard_code";
    const DESCRIPTION: &'static str = "Makes the Wizard code in a file's text (each block \
        find_wizard_code finds) again for a board, with the Wizard Logix Catalog has now and \
        the values the block was made with, read for the Wizard's current version (its \
        script's upgrade() reads an older version's values). Each block says whether the code \
        would change (outdated: the Wizard now makes other code than the block holds, comments \
        and spacing aside), was changed by hand (edited) or can't be made again (problem). \
        Without update it only checks; with update (block indexes), it returns the text with \
        those blocks made again in place, each in its own values. Making an edited block again \
        loses the hand changes: ask the user first. Use it to bring a project's Wizard code up \
        to date after a newer Logix Catalog, such as the Wizards file's modules. It writes no \
        files.";
    const READ_ONLY: bool = true;
    type Input = UpdateWizardCodeInput;
    type Output = UpdateWizardCodeOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateWizardCodeInput {
    /// The file's text, such as the Wizards file's.
    pub text: String,
    /// The target board's ID, as for build.
    pub board: String,
    /// The board variant, as for build.
    #[serde(default)]
    pub board_variant: Option<crate::catalog::VariantChoice>,
    /// A folder of custom boards, as for build.
    #[serde(default)]
    pub custom_boards_folder: Option<String>,
    /// The blocks to make again, by index (blocks' index, from 0). Left
    /// out or empty: only check, and text is the text given.
    #[serde(default)]
    pub update: Vec<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UpdateWizardCodeOutput {
    /// The text with the blocks in update made again (those with a problem
    /// are left as they are); the text given when there's nothing to update.
    pub text: String,
    /// Every Wizard's code in the text given, in order, as find_wizard_code
    /// finds it.
    pub blocks: Vec<BlockUpdate>,
}

/// One block of Wizard code, checked or made again.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BlockUpdate {
    /// Its place among the text's blocks, from 0: update's index.
    pub index: usize,
    /// The block as find_wizard_code finds it in the text given (its lines
    /// are the given text's, not the new one's).
    pub code: WizardCode,
    /// The Wizard's current version of its parameters (get_wizards'), when
    /// the catalog has the Wizard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<u32>,
    /// The block's values for the Wizard's current version, the ones it's
    /// made again with: for run_wizard, or a Wizard's form. Absent with a
    /// problem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Map<String, Value>>,
    /// True when the Wizard now makes other code than the block holds
    /// (than its Wizard made, when it was changed by hand since), comments
    /// and spacing aside: making it again changes it.
    pub outdated: bool,
    /// True when it was made again in text.
    pub updated: bool,
    /// What making it again warns of, such as a frequency outside a PLL's
    /// range (run_wizard's warnings).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Why it can't be made again: code that can't be read, a Wizard the
    /// catalog doesn't have or this board can't use, or values the Wizard
    /// now refuses. It's then left as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

pub async fn run(
    state: &EngineState,
    input: UpdateWizardCodeInput,
    call: &Call,
) -> Result<UpdateWizardCodeOutput, ToolError> {
    let (all, board, context) = super::get_wizards::prepare(
        state,
        &input.board,
        &input.board_variant,
        input.custom_boards_folder.as_deref(),
        call,
    )
    .await?;
    tokio::task::spawn_blocking(move || update(&all, &board, &context, &input.text, &input.update))
        .await
        .map_err(|e| ToolError::engine(format!("update_wizard_code failed: {e}")))?
}

/// Checks every block of `text`, and makes those in `chosen` again.
fn update(
    all: &Wizards,
    board: &ResolvedBoard,
    context: &Value,
    text: &str,
    chosen: &[usize],
) -> Result<UpdateWizardCodeOutput, ToolError> {
    let found = wizard_code::find(text);
    if let Some(i) = chosen.iter().find(|&&i| i >= found.len()) {
        return Err(ToolError::request(format!(
            "update names block {i}, but the text has {} (from 0).",
            found.len()
        )));
    }
    let mut blocks = Vec::new();
    let mut remade: Vec<(usize, String)> = Vec::new();
    for (index, mut code) in found.into_iter().enumerate() {
        let mut out = BlockUpdate {
            index,
            code: code.clone(),
            current_version: None,
            parameters: None,
            outdated: false,
            updated: false,
            warnings: Vec::new(),
            problem: code.problem.clone(),
        };
        if out.problem.is_none() {
            match all.get(&code.wizard) {
                Err(_) => {
                    out.problem = Some(format!(
                        "This Logix Catalog has no {:?} Wizard: a newer one may have it.",
                        code.wizard
                    ));
                }
                Ok(wizard) => {
                    code.name = wizard.name().to_string();
                    out.code.name = code.name.clone();
                    out.current_version = Some(wizard.version());
                    match remake(wizard, board, context, &code) {
                        Err(e) => out.problem = Some(e),
                        Ok((block, new)) => {
                            out.outdated = new.made != code.made;
                            out.parameters = Some(new.parameters);
                            out.warnings = block.warnings;
                            if chosen.contains(&index) {
                                out.updated = true;
                                remade.push((index, block.text));
                            }
                        }
                    }
                }
            }
        }
        blocks.push(out);
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let crlf = text.contains("\r\n");
    // From the last block to the first, so the earlier ones' lines stay put.
    for (index, new) in remade.iter().rev() {
        let code = &blocks[*index].code;
        let placed: Vec<String> = new
            .trim_end_matches('\n')
            .split('\n')
            .map(|l| {
                let l = if l.is_empty() {
                    String::new()
                } else {
                    format!("{}{l}", code.indent)
                };
                if crlf { l + "\r" } else { l }
            })
            .collect();
        lines.splice(code.first_line - 1..code.last_line, placed);
    }
    Ok(UpdateWizardCodeOutput {
        text: if remade.is_empty() {
            text.to_string()
        } else {
            lines.join("\n")
        },
        blocks,
    })
}

/// A block made again: run_wizard's output and the new block as
/// find_wizard_code reads it.
fn remake(
    wizard: &wizards::Wizard,
    board: &ResolvedBoard,
    context: &Value,
    code: &WizardCode,
) -> Result<(wizards::Output, WizardCode), String> {
    let values = wizards::upgrade(wizard, context, &code.parameters, code.version)?;
    let out = wizards::run(wizard, context, board, &values).map_err(|e| e.message)?;
    let new = wizard_code::find(&out.text)
        .into_iter()
        .next()
        .ok_or("The Wizard's code has no marks.")?;
    Ok((out, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The iCESugar v1.5, its context and the catalog's Wizards, from the
    /// catalog the tests use.
    fn setup() -> (Wizards, ResolvedBoard, Value) {
        crate::wizards::tests::icesugar_setup()
    }

    fn made(all: &Wizards, board: &ResolvedBoard, ctx: &Value, id: &str, p: Value) -> String {
        let given = serde_json::from_value(p).unwrap();
        wizards::run(all.get(id).unwrap(), ctx, board, &given)
            .unwrap()
            .text
    }

    /// `block` with `line` added to its code, as a Wizard that made other
    /// code would have written it (not edited by hand).
    fn with_code_line(all: &Wizards, block: &str, line: &str) -> String {
        let lines: Vec<&str> = block.trim_end().split('\n').collect();
        let start = lines.iter().position(|l| *l == "// }").unwrap() + 1;
        let code = format!("{}\n{line}", lines[start..lines.len() - 1].join("\n"));
        let found = &wizard_code::find(block)[0];
        wizard_code::wrap(all.get(&found.wizard).unwrap(), &found.parameters, &code)
    }

    #[test]
    fn current_code_is_not_outdated_and_old_code_is() {
        let (all, board, ctx) = setup();
        let current = made(&all, &board, &ctx, "heartbeat", serde_json::json!({}));
        // The same block with older code in it (an extra wire), and its
        // checksum made to match, as an older Wizard would have written it.
        let old = with_code_line(&all, &current, "wire older;");
        let text = format!(
            "module top;\n{current}\n  {}endmodule\r\n",
            old.replace('\n', "\n  ")
        );
        let out = update(&all, &board, &ctx, &text, &[]).unwrap();
        assert_eq!(out.text, text);
        assert_eq!(out.blocks.len(), 2);
        assert!(!out.blocks[0].outdated, "{:?}", out.blocks[0]);
        assert!(out.blocks[1].outdated, "{:?}", out.blocks[1]);
        assert!(!out.blocks[1].code.edited);
        assert_eq!(out.blocks[1].code.indent, "  ");

        let out = update(&all, &board, &ctx, &text, &[1]).unwrap();
        assert!(out.blocks[1].updated && !out.blocks[0].updated);
        let again = update(&all, &board, &ctx, &out.text, &[]).unwrap();
        assert!(again.blocks.iter().all(|b| !b.outdated && !b.code.edited));
        assert_eq!(again.blocks[1].code.indent, "  ");
        assert!(out.text.starts_with("module top;\n") && out.text.ends_with("endmodule\r\n"));
        assert!(!out.text.contains("wire older;"));

        let e = update(&all, &board, &ctx, &text, &[2]).unwrap_err();
        assert!(e.message.contains("block 2"), "{}", e.message);
    }

    #[test]
    fn problems_leave_the_block_as_it_is() {
        let (all, board, ctx) = setup();
        let current = made(&all, &board, &ctx, "heartbeat", serde_json::json!({}));
        let unknown = current.replace("\"heartbeat\"", "\"no_such_wizard\"");
        let newer = current.replace(
            &format!("\"version\": {}", all.get("heartbeat").unwrap().version()),
            "\"version\": 999",
        );
        let text = format!("{unknown}{newer}");
        let out = update(&all, &board, &ctx, &text, &[0, 1]).unwrap();
        assert_eq!(out.text, text);
        assert!(
            out.blocks[0]
                .problem
                .as_deref()
                .unwrap()
                .contains("no_such_wizard")
        );
        assert!(out.blocks[1].problem.as_deref().unwrap().contains("newer"));
        assert!(out.blocks.iter().all(|b| !b.updated && !b.outdated));
    }
}
