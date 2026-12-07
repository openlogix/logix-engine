//! check_debug_file: what Logix Engine says of a debug file's text, and a
//! copy with what it would refuse taken out, comments and layout kept, for
//! hosts that edit the file (docs/debugger.md, The debug configuration
//! file). Stateless: it reads only the text it's given.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use crate::errors::ToolError;
use crate::tools::EngineTool;

use super::config;

pub struct CheckDebugFile;

impl EngineTool for CheckDebugFile {
    const NAME: &'static str = "check_debug_file";
    const DESCRIPTION: &'static str = "Checks a debug file's text (debug.toml, \
        schemas/logix-debug-v1.json) without a design or a board: problem says why a debug \
        build would refuse it, as build with debug_file would. When it holds lines that \
        aren't TOML, or settings the engine refuses (unknown keys, values of the wrong kind, entries without a net, a \
        test point of a net list without pins, the reserved trigger, count and capture), cleaned is the \
        text with them taken out (a line that isn't TOML whole, the rest kept), its comments and layout kept, removed says what was taken \
        out, for people, and cleaned_problem what is still wrong (such as no clock). For \
        hosts that edit the file, so they never hand a build one it can't read. Checks that \
        need the design (do the nets exist, are they on the clock) come with the build.";
    const READ_ONLY: bool = true;
    type Input = CheckDebugFileInput;
    type Output = CheckDebugFileOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckDebugFileInput {
    /// The debug file's text.
    pub text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckDebugFileOutput {
    /// Why a debug build would refuse the text, in one line; omitted when
    /// it's fine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The text with what the engine refuses taken out, comments and
    /// layout kept; a list of inline tables (watch = [{ net = "a" }])
    /// becomes [[watch]] entries; a line that isn't TOML is taken out
    /// whole, and the lines that still read are kept. Omitted when
    /// nothing was taken out, or when no line of the text reads as TOML.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned: Option<String>,
    /// What cleaned took out, for people, such as "the unknown setting
    /// `colour` of [[watch]] main.led" or "line 3, `clock =`, which isn't
    /// valid TOML".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Why a debug build would still refuse cleaned; omitted when it's
    /// fine, or when there's no cleaned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned_problem: Option<String>,
}

pub fn check(input: CheckDebugFileInput) -> Result<CheckDebugFileOutput, ToolError> {
    let problem = config::parse(&input.text).err();
    let mut out = CheckDebugFileOutput {
        problem,
        cleaned: None,
        removed: Vec::new(),
        cleaned_problem: None,
    };
    if out.problem.is_none() {
        return Ok(out);
    }
    let (mut doc, mut removed) = match input.text.parse::<DocumentMut>() {
        Ok(doc) => (doc, Vec::new()),
        Err(_) => match salvage(&input.text) {
            Some(found) => found,
            None => return Ok(out),
        },
    };
    removed.extend(clean(&mut doc));
    if !removed.is_empty() {
        let text = doc.to_string();
        out.cleaned_problem = config::parse(&text).err();
        out.cleaned = Some(text);
        out.removed = removed;
    }
    Ok(out)
}

/// The most lines salvage takes out before it gives up on a text.
const SALVAGE_LINES: usize = 20;

/// Text that isn't TOML, as a document of the lines that still read: takes
/// out the line each parse error is on, one at a time, until the rest
/// parses, and says which lines it took (their numbers in the text given).
/// None when that takes more than SALVAGE_LINES lines, or leaves nothing.
fn salvage(text: &str) -> Option<(DocumentMut, Vec<String>)> {
    let ends_with_newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut lines: Vec<(usize, &str)> = body.split('\n').enumerate().collect();
    let mut removed = Vec::new();
    for _ in 0..SALVAGE_LINES {
        let mut joined = lines.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("\n");
        if ends_with_newline {
            joined.push('\n');
        }
        let err = match joined.parse::<DocumentMut>() {
            Ok(doc) => return (!removed.is_empty()).then_some((doc, removed)),
            Err(err) => err,
        };
        // The line the error starts on; past the end, the last line.
        let at = err
            .span()
            .map_or(joined.len(), |s| s.start)
            .min(joined.len());
        let line = joined[..at]
            .matches('\n')
            .count()
            .min(lines.len().checked_sub(1)?);
        let (number, bad) = lines.remove(line);
        let shown: String = bad.trim().chars().take(40).collect();
        let more = if bad.trim().chars().count() > 40 {
            "…"
        } else {
            ""
        };
        removed.push(format!(
            "line {}, `{shown}{more}`, which isn't valid TOML",
            number + 1
        ));
        if lines.is_empty() {
            return None;
        }
    }
    None
}

/// The keys logix-debug-v1.json allows, by place.
const TOP_KEYS: &[&str] = &[
    "clock",
    "clock_mhz",
    "uplink",
    "drive",
    "watch",
    "test_point",
    "panel",
];
/// Keys version 1 reserves for later phases and refuses.
const RESERVED_KEYS: &[&str] = &["trigger", "count", "capture"];
const UPLINK_KEYS: &[&str] = &["kind", "resource", "tx", "rx", "baud"];
const NET_KEYS: &[&str] = &["name", "net", "format", "color"];
const TEST_POINT_KEYS: &[&str] = &["name", "net", "pin", "io_standard"];
const PANEL_KEYS: &[&str] = &["refresh_ms", "window_s"];
const FORMATS: &[&str] = &["hex", "dec", "bin"];
const COLORS: &[&str] = &[
    "default", "green", "blue", "orange", "purple", "magenta", "teal",
];

/// An entry's net, as text for messages: the path, or a list joined.
fn net_label(t: &Table) -> Option<String> {
    let net = t.get("net")?;
    if let Some(one) = net.as_str() {
        return Some(one.to_string());
    }
    let arr = net.as_array()?;
    let nets: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
    (nets.len() == arr.len() && !nets.is_empty()).then(|| nets.join(", "))
}

/// Takes out of the file what parse refuses by its shape (unknown settings,
/// values of the wrong kind, entries without a net), and says what it took.
/// What needs judgment (a missing clock, no nets, two entries of one name)
/// stays, for cleaned_problem to say.
fn clean(doc: &mut DocumentMut) -> Vec<String> {
    let mut out = Vec::new();
    let keys: Vec<String> = doc.iter().map(|(k, _)| k.to_string()).collect();
    for k in keys {
        if RESERVED_KEYS.contains(&k.as_str()) {
            doc.remove(&k);
            out.push(format!("`{k}`, which isn't supported yet"));
        } else if !TOP_KEYS.contains(&k.as_str()) {
            doc.remove(&k);
            out.push(format!("the unknown setting `{k}`"));
        }
    }
    let wrong = |doc: &mut DocumentMut,
                 key: &str,
                 ok: fn(&Item) -> bool,
                 what: &str,
                 out: &mut Vec<String>| {
        if doc.get(key).is_some_and(|i| !ok(i)) {
            doc.remove(key);
            out.push(format!("`{key}`, which isn't {what}"));
        }
    };
    wrong(doc, "clock", Item::is_str, "a net's name", &mut out);
    wrong(
        doc,
        "clock_mhz",
        |i| i.is_float() || i.is_integer(),
        "a number",
        &mut out,
    );
    wrong(doc, "uplink", Item::is_table_like, "a table", &mut out);
    wrong(doc, "panel", Item::is_table_like, "a table", &mut out);
    if let Some(up) = doc.get_mut("uplink").and_then(Item::as_table_like_mut) {
        let keys: Vec<String> = up.iter().map(|(k, _)| k.to_string()).collect();
        for k in keys {
            let item = up.get(&k);
            let bad = match k.as_str() {
                "kind" => item.and_then(Item::as_str) != Some("uart"),
                "resource" | "tx" | "rx" => !item.is_some_and(Item::is_str),
                "baud" => !item
                    .and_then(Item::as_integer)
                    .is_some_and(|n| u32::try_from(n).is_ok_and(|n| n > 0)),
                _ => true,
            };
            if bad {
                up.remove(&k);
                out.push(if UPLINK_KEYS.contains(&k.as_str()) {
                    format!("the uplink's `{k}`, which isn't valid")
                } else {
                    format!("the unknown uplink setting `{k}`")
                });
            }
        }
    }
    if let Some(panel) = doc.get_mut("panel").and_then(Item::as_table_like_mut) {
        let keys: Vec<String> = panel.iter().map(|(k, _)| k.to_string()).collect();
        for k in keys {
            let ok = PANEL_KEYS.contains(&k.as_str())
                && panel
                    .get(&k)
                    .and_then(Item::as_integer)
                    .is_some_and(|n| u32::try_from(n).is_ok_and(|n| n > 0));
            if !ok {
                panel.remove(&k);
                out.push(format!("the panel setting `{k}`, which isn't valid"));
            }
        }
    }
    for key in ["watch", "drive", "test_point"] {
        // Inline tables in a list, as [[key]] entries.
        let inline: Option<ArrayOfTables> = doc.get(key).and_then(Item::as_array).and_then(|a| {
            a.iter()
                .map(|v| v.as_inline_table().map(|t| t.clone().into_table()))
                .collect::<Option<Vec<Table>>>()
                .map(|ts| ts.into_iter().collect())
        });
        if let Some(arr) = inline {
            doc[key] = Item::ArrayOfTables(arr);
        }
        if doc.get(key).is_some_and(|i| !i.is_array_of_tables()) {
            doc.remove(key);
            out.push(format!("`{key}`, which isn't a list of [[{key}]] entries"));
            continue;
        }
        let Some(arr) = doc.get_mut(key).and_then(Item::as_array_of_tables_mut) else {
            continue;
        };
        let allowed = if key == "test_point" {
            TEST_POINT_KEYS
        } else {
            NET_KEYS
        };
        let mut kept = ArrayOfTables::new();
        for t in arr.iter() {
            let Some(label) = net_label(t) else {
                out.push(format!("a [[{key}]] entry without a net"));
                continue;
            };
            let mut t = t.clone();
            let keys: Vec<String> = t.iter().map(|(k, _)| k.to_string()).collect();
            for k in keys {
                let item = t.get(&k);
                let bad = if !allowed.contains(&k.as_str()) {
                    Some(format!("the unknown setting `{k}` of [[{key}]] {label}"))
                } else {
                    let ok = match k.as_str() {
                        "name" | "io_standard" => item.is_some_and(Item::is_str),
                        "format" => item
                            .and_then(Item::as_str)
                            .is_some_and(|f| FORMATS.contains(&f)),
                        "color" => item
                            .and_then(Item::as_str)
                            .is_some_and(|c| COLORS.contains(&c)),
                        "pin" => item.is_some_and(|p| {
                            p.is_str() || p.as_array().is_some_and(|a| a.iter().all(|v| v.is_str()))
                        }),
                        _ => true,
                    };
                    (!ok).then(|| format!("the {k} of [[{key}]] {label}, which isn't valid"))
                };
                if let Some(why) = bad {
                    t.remove(&k);
                    out.push(why);
                }
            }
            // A net list's test point without pins is taken out: a host's
            // picker can't give a list its pins. One net's stays, for a
            // host to choose its pin (cleaned_problem says it has none).
            if key == "test_point"
                && t.get("pin").is_none()
                && t.get("net").is_some_and(|n| n.as_array().is_some())
            {
                out.push(format!("[[test_point]] {label}, which has no pins"));
                continue;
            }
            kept.push(t);
        }
        // Removed and inserted again, so an inline list's key (`watch = `)
        // leaves no spacing in the [[watch]] headers.
        doc.remove(key);
        if !kept.is_empty() {
            doc.insert(key, Item::ArrayOfTables(kept));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> CheckDebugFileOutput {
        check(CheckDebugFileInput { text: text.into() }).unwrap()
    }

    const GOOD: &str =
        "clock = \"clk\"\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\n";

    #[test]
    fn a_good_file_has_no_problem() {
        let out = run(GOOD);
        assert!(out.problem.is_none() && out.cleaned.is_none() && out.removed.is_empty());
    }

    #[test]
    fn text_with_nothing_readable_has_a_problem_and_no_cleaned_copy() {
        let out = run("clock = ");
        assert!(out.problem.is_some());
        assert!(out.cleaned.is_none());
        let out = run("[[watch\n");
        assert!(out.cleaned.is_none());
    }

    #[test]
    fn lines_that_arent_toml_are_taken_out_and_the_rest_kept() {
        let out = run(
            "# my file\nclock =\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\nformat = \"hex\n\n[[watch]]\nnet = \"main.count\"\n",
        );
        assert!(out.problem.is_some());
        let cleaned = out.cleaned.unwrap();
        assert_eq!(
            cleaned,
            "# my file\nuplink = { kind = \"uart\" }\n\n[[watch]]\nnet = \"main.led\"\n\n[[watch]]\nnet = \"main.count\"\n"
        );
        assert_eq!(
            out.removed,
            [
                "line 2, `clock =`, which isn't valid TOML",
                "line 7, `format = \"hex`, which isn't valid TOML",
            ]
        );
        // What only the user can fix: the clock.
        assert!(
            out.cleaned_problem
                .as_deref()
                .unwrap_or("")
                .contains("clock"),
            "{:?}",
            out.cleaned_problem
        );
    }

    #[test]
    fn salvaged_text_is_cleaned_too() {
        let out = run(
            "clock = \"clk\"\nuplink = { kind = \"uart\" }\ncolour = \nshade = 1\n\n[[watch]]\nnet = \"a.b\"\n",
        );
        assert_eq!(
            out.removed,
            [
                "line 3, `colour =`, which isn't valid TOML",
                "the unknown setting `shade`",
            ]
        );
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
    }

    #[test]
    fn cleaning_keeps_comments_and_takes_out_what_is_refused() {
        let text = format!(
            "colour = \"red\"\n# my nets\n{GOOD}\n[[watch]]\nnet = \"main.count\" # the counter\nformat = \"octal\"\n\n[[drive]]\nname = \"x\"\n\n[[test_point]]\nnet = [\"main.a\", \"main.b\"]\n\n[trigger]\nwhen = 1\n"
        );
        let out = run(&text);
        assert!(out.problem.is_some());
        let cleaned = out.cleaned.unwrap();
        assert!(cleaned.contains("# my nets"), "{cleaned}");
        assert!(cleaned.contains("# the counter"), "{cleaned}");
        assert!(
            !cleaned.contains("colour") && !cleaned.contains("octal"),
            "{cleaned}"
        );
        assert!(
            !cleaned.contains("trigger") && !cleaned.contains("test_point"),
            "{cleaned}"
        );
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
        assert_eq!(
            out.removed,
            [
                "the unknown setting `colour`",
                "`trigger`, which isn't supported yet",
                "the format of [[watch]] main.count, which isn't valid",
                "a [[drive]] entry without a net",
                "[[test_point]] main.a, main.b, which has no pins",
            ]
        );
    }

    #[test]
    fn what_cleaning_cant_fix_is_still_a_problem() {
        let out =
            run("uplink = { kind = \"uart\", speed = 9600 }\n\n[[watch]]\nnet = \"main.led\"\n");
        assert!(out.cleaned.is_some());
        assert!(
            out.cleaned_problem
                .as_deref()
                .unwrap_or("")
                .contains("clock"),
            "{:?}",
            out.cleaned_problem
        );
    }

    #[test]
    fn inline_lists_become_entries() {
        let out = run(
            "clock = \"clk\"\nuplink = { kind = \"uart\" }\nwatch = [{ net = \"a.b\", shade = 1 }]\n",
        );
        let cleaned = out.cleaned.unwrap();
        assert!(cleaned.contains("[[watch]]"), "{cleaned}");
        assert!(out.cleaned_problem.is_none(), "{:?}", out.cleaned_problem);
    }
}
