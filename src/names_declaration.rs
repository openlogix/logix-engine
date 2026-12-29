//! A declaration's own text and comment, for people (find_definition's
//! `declaration` and `comment`), read from the file around the name. The code
//! may be unfinished, so it stops where another statement starts.

use super::{NameKind, Token, closing, declares, is_keyword, is_name, tokenize};
use crate::names::Extras;

/// The declaration of the name at a place, and its comment.
pub(super) fn read(
    text: &str,
    kind: NameKind,
    line: u32,
    column: u32,
) -> Option<(String, Option<String>)> {
    let tokens = tokenize(text, &mut Extras::default());
    let name = tokens
        .iter()
        .position(|t| (t.line, t.column) == (line, column))?;
    let mut lines = false;
    // Its tokens, in parts: from, to (not included).
    let parts = match kind {
        NameKind::Module => {
            lines = true;
            vec![(
                back_to(&tokens, name, &["module", "macromodule"])?,
                end(&tokens, name),
            )]
        }
        NameKind::Function => {
            let from = back_to(&tokens, name, &["function", "task"])?;
            let to = match tokens.get(name + 1) {
                Some(t) if t.text == "(" => closing(&tokens, name + 1)? + 1,
                _ => name + 1,
            };
            vec![(from, to)]
        }
        NameKind::Instance => vec![
            (start(&tokens, name).0, start(&tokens, name).0 + 1),
            (name, name + 1),
        ],
        NameKind::Block => vec![(back_to(&tokens, name, &["begin", "fork"])?, name + 1)],
        _ => {
            let (from, first) = start(&tokens, name);
            vec![(from, first), (name, end(&tokens, name))]
        }
    };
    let shown: Vec<&Token> = parts.iter().flat_map(|&(a, b)| &tokens[a..b]).collect();
    let last = *shown.last()?;
    Some((join(text, &shown, lines), comment(text, shown[0], last)))
}

fn offset(text: &str, t: &Token) -> usize {
    t.text.as_ptr() as usize - text.as_ptr() as usize
}

/// The nearest of these words before a name.
fn back_to(tokens: &[Token], name: usize, words: &[&str]) -> Option<usize> {
    tokens[..name].iter().rposition(|t| words.contains(&t.text))
}

/// Whether a word starts a declaration, before its name.
fn starts(word: &str) -> bool {
    declares(word).is_some()
        || matches!(
            word,
            "typedef" | "var" | "const" | "automatic" | "static" | "enum" | "struct" | "union"
        )
}

/// Where the declaration of a name starts, and the first name it declares,
/// which another of its list goes on from: a, in wire [3:0] a, b.
fn start(tokens: &[Token], name: usize) -> (usize, usize) {
    let mut depth = 0;
    // The declaration's first word, once it's found, and the first token of
    // the statement.
    let mut word = None;
    let mut from = name;
    for i in (0..name).rev() {
        let t = tokens[i].text;
        // Its first words stand together, such as output reg: before them is
        // the statement before, or an attribute.
        if word.is_some() && !starts(t) {
            break;
        }
        match t {
            ")" | "]" | "}" => depth += 1,
            "(" | "[" | "{" | "'{" if depth == 0 => break,
            "(" | "[" | "{" | "'{" => depth -= 1,
            _ if depth > 0 => {}
            ";" | "begin" | "end" | "generate" | "endgenerate" | "endfunction" | "endtask"
            | "endmodule" | "endcase" | "else" | "join" => break,
            _ if starts(t) => word = Some(i),
            _ => {}
        }
        from = i;
    }
    let from = word.unwrap_or(from);
    // The first name: one not followed by another, whose type it would be.
    let mut i = from;
    while i < name {
        match tokens[i].text {
            "[" | "(" | "{" | "'{" => match closing(tokens, i) {
                Some(close) => i = close,
                None => return (from, name),
            },
            t if is_name(t) => {
                let mut next = i + 1;
                while tokens.get(next).is_some_and(|t| t.text == "[") {
                    match closing(tokens, next) {
                        Some(close) => next = close + 1,
                        None => return (from, name),
                    }
                }
                if tokens
                    .get(next)
                    .is_none_or(|t| t.text != "::" && !is_name(t.text))
                {
                    return (from, i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (from, name)
}

/// Where a declared name's own part ends: its dimensions and value.
fn end(tokens: &[Token], name: usize) -> usize {
    let mut i = name + 1;
    while let Some(t) = tokens.get(i) {
        match t.text {
            ";" | "," | ")" | "]" | "}" => break,
            "(" | "[" | "{" | "'{" => match closing(tokens, i) {
                Some(close) => i = close,
                // Not closed yet: without it.
                None => break,
            },
            // The next statement, when this one has no ; yet.
            w if is_keyword(w) && !matches!(w, "signed" | "unsigned" | "import") => break,
            _ => {}
        }
        i += 1;
    }
    i
}

/// The tokens as written, without comments: on one line, or with `lines` on
/// their own.
fn join(text: &str, tokens: &[&Token], lines: bool) -> String {
    let mut out = String::new();
    let mut last: Option<&Token> = None;
    for t in tokens {
        if let Some(l) = last {
            let gap = &text[offset(text, l) + l.text.len()..offset(text, t)];
            if lines && gap.contains('\n') {
                out.push('\n');
                let indent = gap.rsplit('\n').next().unwrap_or("");
                out.extend(indent.chars().map(|c| if c == '\t' { '\t' } else { ' ' }));
            } else if !gap.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(t.text);
        last = Some(t);
    }
    out
}

/// The comment after the declaration on its last line, or the comment lines
/// right above its first.
fn comment(text: &str, first: &Token, last: &Token) -> Option<String> {
    let rest = text[offset(text, last) + last.text.len()..]
        .lines()
        .next()?;
    // After it, only what ends it: ; , ) or nothing.
    if let Some(at) = rest.find("//")
        && rest[..at]
            .chars()
            .all(|c| c.is_whitespace() || ";,)(".contains(c))
        && let Some(words) = words(&rest[at..])
    {
        return Some(words.to_string());
    }
    // Above, when nothing but an attribute, such as (* keep *), is before it.
    let attribute = |l: &str| l.starts_with("(*") && l.ends_with("*)");
    let at = offset(text, first);
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let before = text[line..at].trim();
    if !before.is_empty() && !attribute(before) {
        return None;
    }
    let above: Vec<&str> = text[..line]
        .lines()
        .rev()
        .map(str::trim)
        .skip_while(|l| attribute(l))
        .map_while(|l| l.starts_with("//").then(|| words(l)))
        .map(Option::unwrap_or_default)
        .collect();
    let joined = above.into_iter().rev().collect::<Vec<_>>().join("\n");
    let joined = joined.trim_matches('\n');
    (!joined.is_empty()).then(|| joined.to_string())
}

/// A // comment's text, without its marks.
fn words(comment: &str) -> Option<&str> {
    let words = comment.trim().trim_start_matches('/').trim();
    (!words.is_empty()).then_some(words)
}
