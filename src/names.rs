//! Finds every use of a name of a design, for renaming it (the
//! find_name_uses tool, docs/tool-api.md): a signal, port, parameter, module,
//! instance, function or named block, in the Verilog files, and in the files
//! that name the design's nets: the pin file, the debug file and the
//! waveform views. It also finds where a name is declared (the
//! find_definition tool).
//!
//! Its own light reading of the files, not a parser: scopes (modules,
//! functions, blocks), declarations, instances with their named connections,
//! and hierarchical paths (dut.count). Verible's rename was tried first
//! (2026-12-25) and misses parameters and nets declared with a value, and
//! some connections. Reading both sides of every `ifdef, it finds uses in
//! code that is off, too.
//!
//! The rule: never a wrong answer. Where a use can't be told, such as in a
//! macro's text or a .* connection, or in code whose begin and end don't
//! match, the name is refused, with the reason for people.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a name names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NameKind {
    /// A module.
    Module,
    /// A module's port, or a function's or task's argument.
    Port,
    /// A parameter, a localparam or an enum's value.
    Parameter,
    /// A net or a variable.
    Signal,
    /// An instance of a module.
    Instance,
    /// A function or a task.
    Function,
    /// A named block, such as a generate loop's.
    Block,
    /// A type a typedef makes.
    Type,
}

/// One place a name is used.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NameUse {
    /// The file, as the request names it.
    pub file: String,
    /// The line, from 1.
    pub line: u32,
    /// The column of the name's first character, from 1, in characters.
    pub column: u32,
}

/// A file and its text.
pub struct Source {
    pub name: String,
    pub text: String,
}

/// What names a design's nets, besides its Verilog: files, and names a host
/// keeps.
#[derive(Default)]
pub struct OtherFiles {
    pub constraint: Option<Source>,
    pub debug: Option<Source>,
    pub views: Vec<Source>,
    /// Nets by their paths from the top module, such as clk or div1.tick.
    pub nets: Vec<String>,
}

/// A name and its uses.
#[derive(Debug)]
pub struct Found {
    pub name: String,
    pub kind: NameKind,
    /// The module it's in; none for a module's own name.
    pub module: Option<String>,
    pub uses: Vec<NameUse>,
    /// How many comments of the Verilog files mention it.
    pub comments: u32,
    /// Where it is in `OtherFiles::nets`: each net's index and the name's
    /// place in its path, in bytes.
    nets: Vec<(usize, usize)>,
}

// --- Tokens ------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    line: u32,
    column: u32,
}

/// Verilog's and SystemVerilog's reserved words (IEEE 1800-2017, Annex B).
const KEYWORDS: &str = "accept_on alias always always_comb always_ff always_latch and assert assign \
    assume automatic before begin bind bins binsof bit break buf bufif0 bufif1 byte case casex casez \
    cell chandle checker class clocking cmos config const constraint context continue cover \
    covergroup coverpoint cross deassign default defparam design disable dist do edge else end \
    endcase endchecker endclass endclocking endconfig endfunction endgenerate endgroup endinterface \
    endmodule endpackage endprimitive endprogram endproperty endspecify endsequence endtable endtask \
    enum event eventually expect export extends extern final first_match for force foreach forever \
    fork forkjoin function generate genvar global highz0 highz1 if iff ifnone ignore_bins \
    illegal_bins implements implies import incdir include initial inout input inside instance int \
    integer interconnect interface intersect join join_any join_none large let liblist library local \
    localparam logic longint macromodule matches medium modport module nand negedge nettype new \
    nexttime nmos nor noshowcancelled not notif0 notif1 null or output package packed parameter pmos \
    posedge primitive priority program property protected pull0 pull1 pulldown pullup \
    pulsestyle_ondetect pulsestyle_onevent pure rand randc randcase randsequence rcmos real realtime \
    ref reg reject_on release repeat restrict return rnmos rpmos rtran rtranif0 rtranif1 s_always \
    s_eventually s_nexttime s_until s_until_with scalared sequence shortint shortreal showcancelled \
    signed small soft solve specify specparam static string strong strong0 strong1 struct super \
    supply0 supply1 sync_accept_on sync_reject_on table tagged task this throughout time \
    timeprecision timeunit tran tranif0 tranif1 tri tri0 tri1 triand trior trireg type typedef union \
    unique unique0 unsigned until until_with untyped use uwire var vectored virtual void wait \
    wait_order wand weak weak0 weak1 while wildcard wire with within wor xnor xor";

static KEYWORD_SET: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| KEYWORDS.split_whitespace().collect());

static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z_][\w$]*").unwrap());

fn is_keyword(s: &str) -> bool {
    KEYWORD_SET.contains(s)
}

/// An identifier that isn't a reserved word.
fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && !is_keyword(s)
}

/// The keywords that start a declaration, with what it declares.
fn declares(word: &str) -> Option<NameKind> {
    Some(match word {
        "input" | "output" | "inout" | "ref" => NameKind::Port,
        "parameter" | "localparam" | "specparam" => NameKind::Parameter,
        "wire" | "reg" | "logic" | "integer" | "genvar" | "real" | "int" | "bit" | "tri"
        | "event" | "time" | "byte" | "shortint" | "longint" | "string" | "wor" | "wand"
        | "uwire" | "tri0" | "tri1" | "triand" | "trior" | "trireg" | "supply0" | "supply1"
        | "realtime" | "shortreal" => NameKind::Signal,
        _ => return None,
    })
}

/// What reading a file's text gives besides its tokens.
#[derive(Default)]
struct Extras<'a> {
    comments: Vec<&'a str>,
    /// Names the text of a macro (`define) uses.
    macro_names: HashSet<String>,
    /// Macros that make names of their arguments (``).
    pasting: HashSet<String>,
}

fn tokenize<'a>(text: &'a str, extras: &mut Extras<'a>) -> Vec<Token<'a>> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let (mut i, mut line, mut line_start) = (0usize, 1u32, 0usize);
    // The end of the word starting at `at`.
    let word_end = |at: usize| {
        at + text[at..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(text.len() - at)
    };
    let line_end = |at: usize| at + text[at..].find('\n').unwrap_or(text.len() - at);
    let spaces = |at: usize| {
        at + text[at..]
            .find(|c: char| c != ' ' && c != '\t')
            .unwrap_or(text.len() - at)
    };
    while i < b.len() {
        let start = i;
        let c = b[i];
        let mut emit = true;
        if c == b'\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        } else if c.is_ascii_whitespace() {
            i += 1;
            continue;
        } else if text[i..].starts_with("//") {
            i = line_end(i);
            extras.comments.push(&text[start..i]);
            emit = false;
        } else if text[i..].starts_with("/*") {
            i = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |n| i + 2 + n + 2);
            extras.comments.push(&text[start..i]);
            emit = false;
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
        } else if c == b'`' {
            i = word_end(i + 1);
            match &text[start + 1..i] {
                "define" => {
                    i = line_end(i);
                    while i < b.len() && text[start..i].trim_end_matches('\r').ends_with('\\') {
                        i = line_end(i + 1);
                    }
                    read_macro(&text[start + "`define".len()..i], extras);
                    emit = false;
                }
                "ifdef" | "ifndef" | "elsif" | "undef" => {
                    i = word_end(spaces(i));
                    emit = false;
                }
                "include" | "timescale" | "default_nettype" | "line" | "pragma" => {
                    // To the line's end, or to a comment on it.
                    let end = line_end(i);
                    i += text[i..end].find("//").unwrap_or(end - i);
                    emit = false;
                }
                "else" | "endif" | "resetall" | "celldefine" | "endcelldefine" => emit = false,
                _ => i = i.max(start + 1),
            }
        } else if c == b'\\' {
            i += text[i..]
                .find(char::is_whitespace)
                .unwrap_or(text.len() - i);
        } else if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' {
            i = word_end(i);
        } else if c == b'\'' {
            // A based number's digits ('hFF, 'sd1), a fill ('0, 'x) or '{.
            i += 1;
            if i < b.len() && b[i] == b'{' {
                i += 1;
            } else if i < b.len() && b[i].is_ascii_alphanumeric() {
                let base = word_end(i);
                let digits = spaces(base);
                // 'h FF: the digits may stand apart.
                let marker = text[i..base].trim_start_matches(['s', 'S']);
                i = if marker.len() == 1 && "bodhBODH".contains(marker) && digits < b.len() {
                    word_end(digits)
                } else {
                    base
                };
                while i < b.len() && b[i] == b'?' {
                    i = word_end(i + 1);
                }
            }
        } else if text[i..].starts_with("::") {
            i += 2;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
        i = i.min(b.len());
        while !text.is_char_boundary(i) {
            i += 1;
        }
        let piece = &text[start..i];
        if emit {
            out.push(Token {
                text: piece,
                line,
                column: text[line_start..start].chars().count() as u32 + 1,
            });
        }
        if let Some(last) = piece.rfind('\n') {
            line += piece.matches('\n').count() as u32;
            line_start = start + last + 1;
        }
    }
    out
}

/// Reads a macro: ` NAME(args) text`, after `define.
fn read_macro(text: &str, extras: &mut Extras) {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(text.len());
    let (name, mut body) = text.split_at(end);
    let mut args = HashSet::new();
    if body.starts_with('(')
        && let Some(close) = body.find(')')
    {
        args.extend(IDENTIFIER.find_iter(&body[..close]).map(|m| m.as_str()));
        body = &body[close..];
    }
    // `"x`" only prints the name; x``_q makes another.
    if body.contains("``") {
        extras.pasting.insert(name.to_string());
    }
    let mut inner = Extras::default();
    let body = body.replace("\\\n", " \n").replace("\\\r\n", " \n");
    let names: Vec<String> = tokenize(&body, &mut inner)
        .iter()
        .map(|t| t.text)
        .filter(|t| is_name(t) && !args.contains(t))
        .map(str::to_string)
        .collect();
    extras.macro_names.extend(names);
}

// --- Scopes ------------------------------------------------------------------

type ScopeId = usize;

struct Scope {
    parent: Option<ScopeId>,
    module: String,
    names: HashMap<String, NameKind>,
    /// Instances: the module each is of; none for one the files don't have
    /// (an FPGA primitive) or that differs between modules of one name.
    instances: HashMap<String, Option<String>>,
    /// Named blocks and functions.
    children: HashMap<String, ScopeId>,
}

/// A name's identity: a module, or a name declared in a scope.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Module(String),
    Name(ScopeId, String),
}

/// A use to resolve once every declaration is known.
enum Later<'a> {
    /// A path from a scope: a name, then names in what it names.
    Path(ScopeId, Vec<Token<'a>>),
    /// A connection .name(...) of an instance of the module.
    Connection(String, Token<'a>),
    /// A connection .name with no parentheses: both the module's name and
    /// this scope's.
    Shorthand(ScopeId, String, Token<'a>),
}

#[derive(Default)]
struct Design {
    scopes: Vec<Scope>,
    /// Each module's scope and the files that define it.
    modules: HashMap<String, (ScopeId, Vec<usize>)>,
    uses: HashMap<Key, BTreeSet<(usize, u32, u32)>>,
    /// Each name's declaration, the first where it has two (output o; reg o;).
    declared: HashMap<Key, (usize, u32, u32)>,
    at: HashMap<(usize, u32, u32), Key>,
    /// Names whose uses can't all be told, wherever they're declared.
    unsure: HashMap<String, String>,
    /// The same for one name.
    refused: HashMap<Key, String>,
    /// Every name each module's code uses, for a new name's check.
    words: HashMap<String, HashSet<String>>,
}

/// The index of the bracket that closes the one at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        match t.text {
            "(" | "[" | "{" | "'{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            "endmodule" => return None,
            _ => {}
        }
    }
    None
}

/// The path starting at `i` (a.b[2].c) and the index after it.
fn path_at<'a>(tokens: &[Token<'a>], i: usize) -> (Vec<Token<'a>>, usize) {
    let mut path = vec![tokens[i]];
    let mut end = i + 1;
    loop {
        let mut j = end;
        while tokens.get(j).is_some_and(|t| t.text == "[") {
            match closing(tokens, j) {
                Some(close) => j = close + 1,
                None => return (path, end),
            }
        }
        match (tokens.get(j), tokens.get(j + 1)) {
            (Some(dot), Some(name)) if dot.text == "." && is_name(name.text) => {
                path.push(*name);
                end = j + 2;
            }
            _ => return (path, end),
        }
    }
}

impl Design {
    fn scope(&mut self, parent: Option<ScopeId>, module: &str) -> ScopeId {
        self.scopes.push(Scope {
            parent,
            module: module.to_string(),
            names: HashMap::new(),
            instances: HashMap::new(),
            children: HashMap::new(),
        });
        self.scopes.len() - 1
    }

    fn add_use(&mut self, key: Key, file: usize, t: Token) {
        let place = (file, t.line, t.column);
        self.at.insert(place, key.clone());
        self.uses.entry(key).or_default().insert(place);
    }

    fn declare(&mut self, scope: ScopeId, kind: NameKind, file: usize, t: Token) {
        // The first says what it is: output o; reg o; is a port.
        self.scopes[scope]
            .names
            .entry(t.text.to_string())
            .or_insert(kind);
        let key = Key::Name(scope, t.text.to_string());
        self.declared
            .entry(key.clone())
            .or_insert((file, t.line, t.column));
        self.add_use(key, file, t);
    }

    /// A named block's or function's scope: one per name, so the branches
    /// of a generate if that share a label share a scope.
    fn child(&mut self, scope: ScopeId, name: &str) -> ScopeId {
        if let Some(&s) = self.scopes[scope].children.get(name) {
            return s;
        }
        let module = self.scopes[scope].module.clone();
        let s = self.scope(Some(scope), &module);
        self.scopes[scope].children.insert(name.to_string(), s);
        s
    }

    /// The scope, this one or one around it, that declares a name.
    fn declaring(&self, mut scope: ScopeId, name: &str) -> Option<ScopeId> {
        loop {
            if self.scopes[scope].names.contains_key(name) {
                return Some(scope);
            }
            scope = self.scopes[scope].parent?;
        }
    }

    fn unsure(&mut self, name: &str, why: impl FnOnce() -> String) {
        if !self.unsure.contains_key(name) {
            self.unsure.insert(name.to_string(), why());
        }
    }

    /// Resolves a path. False when its first name isn't known.
    fn resolve(&mut self, scope: ScopeId, path: &[Token], file: usize) -> bool {
        let first = path[0];
        let mut inside = if let Some(s) = self.declaring(scope, first.text) {
            self.add_use(Key::Name(s, first.text.to_string()), file, first);
            self.below(s, first.text)
        } else if let Some(&(s, _)) = self.modules.get(first.text) {
            self.add_use(Key::Module(first.text.to_string()), file, first);
            Below::Scope(s)
        } else {
            for t in &path[1..] {
                self.unsure(t.text, || {
                    format!(
                        "it may be used in {}, which starts with a name that isn't declared.",
                        join(path)
                    )
                });
            }
            return false;
        };
        for t in &path[1..] {
            match inside {
                Below::Scope(s) if self.scopes[s].names.contains_key(t.text) => {
                    self.add_use(Key::Name(s, t.text.to_string()), file, *t);
                    inside = self.below(s, t.text);
                }
                // A struct's field, or inside an FPGA primitive.
                Below::Value => return true,
                Below::Scope(_) | Below::Unknown => {
                    self.unsure(t.text, || {
                        format!("what {} names can't be told.", join(path))
                    });
                    return true;
                }
            }
        }
        true
    }

    fn below(&self, scope: ScopeId, name: &str) -> Below {
        let s = &self.scopes[scope];
        if let Some(of) = s.instances.get(name) {
            return match of.as_ref().and_then(|m| self.modules.get(m)) {
                Some(&(s, _)) => Below::Scope(s),
                None => Below::Unknown,
            };
        }
        s.children
            .get(name)
            .map_or(Below::Value, |&s| Below::Scope(s))
    }
}

enum Below {
    Scope(ScopeId),
    /// A signal: what follows is a field of it.
    Value,
    Unknown,
}

fn join(path: &[Token]) -> String {
    path.iter().map(|t| t.text).collect::<Vec<_>>().join(".")
}

// --- Reading a file ----------------------------------------------------------

struct Reader<'a, 'd> {
    design: &'d mut Design,
    file: usize,
    tokens: Vec<Token<'a>>,
    /// The index of the token being read.
    reading: usize,
    later: &'d mut Vec<(usize, Later<'a>)>,
}

/// A declaration being read: at which bracket depth, what it declares, and
/// whether a name (not a value) comes next.
struct Declaration {
    depth: usize,
    kind: NameKind,
    name_next: bool,
}

impl<'a> Reader<'a, '_> {
    fn text(&self, i: usize) -> &'a str {
        self.tokens.get(i).map_or("", |t| t.text)
    }

    fn later(&mut self, use_: Later<'a>) {
        self.later.push((self.file, use_));
    }

    /// The names between two tokens, as uses.
    fn expression(&mut self, scope: ScopeId, from: usize, to: usize) {
        let mut open: Vec<&str> = Vec::new();
        let mut i = from;
        while i < to {
            let w = self.text(i);
            match w {
                "(" | "[" | "{" | "'{" => open.push(w),
                ")" | "]" | "}" => {
                    open.pop();
                }
                _ => {}
            }
            i = self.name_use(scope, i, open.last() == Some(&"'{"));
        }
    }

    /// Reads one token as a use when it's a name. Returns the next index.
    fn name_use(&mut self, scope: ScopeId, i: usize, in_pattern: bool) -> usize {
        if !is_name(self.text(i)) {
            return i + 1;
        }
        let prev = if i > 0 { self.text(i - 1) } else { "" };
        // .name of something that isn't a name, a package's name, or a
        // field in '{field: value}.
        if prev == "."
            || prev == "::"
            || self.text(i + 1) == "::"
            || (in_pattern && matches!(prev, "'{" | ",") && self.text(i + 1) == ":")
        {
            return i + 1;
        }
        let (path, end) = path_at(&self.tokens, i);
        self.later(Later::Path(scope, path));
        // The indexes between the path's names (g[i].w).
        let mut j = i;
        while j < end {
            if self.text(j) == "["
                && let Some(close) = closing(&self.tokens, j)
            {
                self.expression(scope, j + 1, close);
                j = close;
            }
            j += 1;
        }
        end
    }

    /// An instance's connections or parameters: (.a(x), .b, .*), from `open`
    /// to `close`.
    fn connections(&mut self, scope: ScopeId, module: Option<&str>, open: usize, close: usize) {
        let mut i = open + 1;
        while i < close {
            if self.text(i) == "." && matches!(self.text(i - 1), "(" | ",") {
                let name = self.tokens[i + 1];
                if name.text == "*" {
                    self.star(scope, module);
                } else if self.text(i + 2) == "(" {
                    if let Some(m) = module {
                        self.later(Later::Connection(m.to_string(), name));
                    }
                    let end = closing(&self.tokens, i + 2).unwrap_or(close).min(close);
                    self.expression(scope, i + 3, end);
                    i = end + 1;
                    continue;
                } else if is_name(name.text) {
                    self.later(Later::Shorthand(
                        scope,
                        module.unwrap_or_default().to_string(),
                        name,
                    ));
                }
                i += 2;
            } else {
                // Up to the next comma of this level.
                let start = i;
                while i < close && self.text(i) != "," {
                    i = match self.text(i) {
                        "(" | "[" | "{" | "'{" => closing(&self.tokens, i).map_or(close, |c| c + 1),
                        _ => i + 1,
                    };
                }
                self.expression(scope, start, i.min(close));
                i += 1;
            }
        }
    }

    /// A .* connects every port to a net of its name.
    fn star(&mut self, scope: ScopeId, module: Option<&str>) {
        self.later(Later::Path(scope, Vec::new()));
        // Resolved with the others: an empty path marks it, with the module.
        if let Some(m) = module {
            let t = Token {
                text: "*",
                line: 0,
                column: 0,
            };
            self.later(Later::Connection(m.to_string(), t));
        }
    }

    /// Instances of a module from `i` (after its name), or none when the
    /// tokens aren't an instance's. Returns the index of the ;.
    fn instances(&mut self, scope: ScopeId, i: usize) -> Option<usize> {
        let of = self.tokens[i];
        let known = self.design.modules.contains_key(of.text);
        let module = known.then_some(of.text);
        let mut j = i + 1;
        let mut parameters = None;
        if self.text(j) == "#" {
            j += 1;
            if self.text(j) == "(" {
                let close = closing(&self.tokens, j)?;
                parameters = Some((j, close));
                j = close + 1;
            } else {
                j += 1;
            }
        }
        // Checked before anything is noted: name [range] ( ... ) , or ;
        let mut found = Vec::new();
        loop {
            let name = *self.tokens.get(j)?;
            if !is_name(name.text) {
                return None;
            }
            j += 1;
            let mut ranges = Vec::new();
            while self.text(j) == "[" {
                let close = closing(&self.tokens, j)?;
                ranges.push((j + 1, close));
                j = close + 1;
            }
            if self.text(j) != "(" {
                return None;
            }
            let close = closing(&self.tokens, j)?;
            found.push((name, ranges, j, close));
            j = close + 1;
            match self.text(j) {
                "," => j += 1,
                ";" => break,
                _ => return None,
            }
        }
        if known {
            self.design
                .add_use(Key::Module(of.text.to_string()), self.file, of);
        }
        if let Some((open, close)) = parameters {
            self.connections(scope, module, open, close);
        }
        for (name, ranges, open, close) in found {
            self.design
                .declare(scope, NameKind::Instance, self.file, name);
            let module_name = module.map(str::to_string);
            self.design.scopes[scope]
                .instances
                .entry(name.text.to_string())
                .and_modify(|m| {
                    if *m != module_name {
                        *m = None;
                    }
                })
                .or_insert(module_name);
            for (a, b) in ranges {
                self.expression(scope, a, b);
            }
            self.connections(scope, module, open, close);
        }
        Some(j)
    }

    /// An enum's or a struct's braces. Returns the index after them.
    fn type_body(&mut self, scope: ScopeId, i: usize) -> usize {
        let is_enum = self.text(i) == "enum";
        let mut open = i + 1;
        while !matches!(self.text(open), "{" | ";" | "" | "endmodule") {
            open += 1;
        }
        if self.text(open) != "{" {
            return i + 1;
        }
        self.expression(scope, i + 1, open);
        let Some(close) = closing(&self.tokens, open) else {
            return open + 1;
        };
        let mut j = open + 1;
        while j < close {
            let w = self.text(j);
            if w == "[" {
                let end = closing(&self.tokens, j).unwrap_or(close);
                self.expression(scope, j + 1, end);
                j = end + 1;
            } else if is_enum && is_name(w) && matches!(self.text(j - 1), "{" | ",") {
                self.design
                    .declare(scope, NameKind::Parameter, self.file, self.tokens[j]);
                j += 1;
            } else if is_enum || (is_name(w) && is_name(self.text(j + 1))) {
                // An enum value's number, or a field's type.
                j = self.name_use(scope, j, false);
            } else {
                j += 1; // A field's name.
            }
        }
        close + 1
    }

    fn read(&mut self, pasting: &HashSet<String>) {
        let mut i = 0;
        while i < self.tokens.len() {
            if matches!(self.text(i), "module" | "macromodule") {
                i = self.module(i, pasting);
                continue;
            }
            // Code outside every module: an included file's, a package's.
            let w = self.text(i);
            if is_name(w) {
                self.design.unsure(w, || {
                    "it's used outside a module, such as in an included file.".to_string()
                });
            }
            i += 1;
        }
    }

    /// Reads a module from its `module`. Returns the index after its end.
    fn module(&mut self, start: usize, pasting: &HashSet<String>) -> usize {
        let mut i = start + 1;
        while matches!(self.text(i), "automatic" | "static") {
            i += 1;
        }
        let name = self.tokens.get(i).copied();
        let end = (i..self.tokens.len())
            .find(|&j| self.text(j) == "endmodule")
            .unwrap_or(self.tokens.len());
        let words: Vec<String> = (i + 1..end)
            .map(|j| self.text(j))
            .filter(|w| is_name(w))
            .map(str::to_string)
            .collect();
        let after = if self.text(end + 1) == ":" {
            end + 3
        } else {
            end + 1
        };
        let Some(name) = name.filter(|n| is_name(n.text)) else {
            for w in words {
                self.design.unsure(&w, || {
                    "it's used in a module whose name can't be read.".into()
                });
            }
            return after;
        };
        self.design
            .words
            .entry(name.text.to_string())
            .or_default()
            .extend(words);
        self.design
            .add_use(Key::Module(name.text.to_string()), self.file, name);
        if after == end + 3 && self.text(end + 2) == name.text {
            self.design.add_use(
                Key::Module(name.text.to_string()),
                self.file,
                self.tokens[end + 2],
            );
        }
        let scope = self.design.modules[name.text].0;
        if let Err(line) = self.whole_body(scope, i + 1, end, pasting) {
            // Its names aren't in the scopes they belong to.
            let what = format!("{} line {line}", name.text);
            for j in i + 1..end {
                let w = self.text(j);
                if is_name(w) {
                    self.design.unsure(w, || {
                        format!(
                            "the module {what} can't be read: its begin and end, or its \
                             brackets, don't match."
                        )
                        .replace(" line", ", at line")
                    });
                }
            }
        }
        after
    }

    /// Reads a module's code, going on after an error (find_definition
    /// works in unfinished code), outside the blocks open there. Gives the
    /// first error.
    fn whole_body(
        &mut self,
        module: ScopeId,
        from: usize,
        end: usize,
        pasting: &HashSet<String>,
    ) -> Result<(), u32> {
        let mut result = Ok(());
        let mut from = from;
        while from < end {
            let part = self.body(module, from, end, pasting);
            if part.is_ok() {
                break;
            }
            result = result.and(part);
            // A begin inside brackets left open: the block is read.
            let again = self.reading > from && self.text(self.reading) == "begin";
            from = self.reading + usize::from(!again);
        }
        result
    }

    /// Reads a module's code. An error is the line where its blocks or
    /// brackets don't match, at the token `reading`.
    fn body(
        &mut self,
        module: ScopeId,
        from: usize,
        end: usize,
        pasting: &HashSet<String>,
    ) -> Result<(), u32> {
        let mut scope = module;
        // What each open block closes with, and the scope around it.
        let mut blocks: Vec<(&str, ScopeId)> = Vec::new();
        let mut open: Vec<&str> = Vec::new();
        let mut decl: Option<Declaration> = None;
        let mut i = from;
        while i < end {
            self.reading = i;
            let t = self.tokens[i];
            let w = t.text;
            let next = self.text(i + 1);
            match w {
                "function" | "task" => {
                    // function [3:0] name(...); or name;
                    let mut j = i + 1;
                    while j < end
                        && !(is_name(self.text(j)) && matches!(self.text(j + 1), "(" | ";"))
                    {
                        j = match self.text(j) {
                            "[" => {
                                let close = closing(&self.tokens, j).ok_or(t.line)?;
                                self.expression(scope, j + 1, close);
                                close + 1
                            }
                            ";" | "(" => return Err(t.line),
                            _ => self.name_use(scope, j, false),
                        };
                    }
                    let name = *self.tokens.get(j).ok_or(t.line)?;
                    self.design
                        .declare(scope, NameKind::Function, self.file, name);
                    let inner = self.design.child(scope, name.text);
                    let closes = if w == "task" {
                        "endtask"
                    } else {
                        "endfunction"
                    };
                    blocks.push((closes, scope));
                    scope = inner;
                    decl = None;
                    i = j + 1;
                    continue;
                }
                "begin" | "fork" => {
                    if w == "fork" && i > 0 && matches!(self.text(i - 1), "wait" | "disable") {
                        i += 1;
                        continue;
                    }
                    if !open.is_empty() {
                        return Err(t.line);
                    }
                    let closes = if w == "fork" { "join" } else { "end" };
                    blocks.push((closes, scope));
                    decl = None;
                    if next == ":" && is_name(self.text(i + 2)) {
                        let label = self.tokens[i + 2];
                        self.design
                            .declare(scope, NameKind::Block, self.file, label);
                        scope = self.design.child(scope, label.text);
                        i += 3;
                    } else {
                        let of = self.design.scopes[scope].module.clone();
                        scope = self.design.scope(Some(scope), &of);
                        i += 1;
                    }
                    continue;
                }
                "end" | "join" | "join_any" | "join_none" | "endfunction" | "endtask" => {
                    let closes = if w.starts_with("join") { "join" } else { w };
                    match blocks.pop() {
                        Some((expected, around)) if expected == closes && open.is_empty() => {
                            scope = around;
                        }
                        _ => return Err(t.line),
                    }
                    decl = None;
                    // end : name
                    if next == ":" && is_name(self.text(i + 2)) {
                        self.later(Later::Path(scope, vec![self.tokens[i + 2]]));
                        i += 3;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                "enum" | "struct" | "union" => {
                    let kind = match &decl {
                        Some(d) => d.kind,
                        None if i > 0 && self.text(i - 1) == "typedef" => NameKind::Type,
                        None => NameKind::Signal,
                    };
                    i = self.type_body(scope, i);
                    decl = Some(Declaration {
                        depth: open.len(),
                        kind,
                        name_next: true,
                    });
                    continue;
                }
                "(" | "[" | "{" | "'{" => open.push(w),
                ")" | "]" | "}" => {
                    let matches = match open.pop() {
                        Some("(") => w == ")",
                        Some("[") => w == "]",
                        Some(_) => w == "}",
                        None => false,
                    };
                    if !matches {
                        return Err(t.line);
                    }
                    if decl.as_ref().is_some_and(|d| open.len() < d.depth) {
                        decl = None;
                    }
                }
                ";" => decl = None,
                "=" | "," => {
                    if let Some(d) = decl.as_mut().filter(|d| d.depth == open.len()) {
                        d.name_next = w == ",";
                    }
                }
                _ => {
                    if let Some(kind) = declares(w) {
                        // output reg o, parameter int N: the first word says.
                        let same = decl
                            .as_ref()
                            .filter(|d| d.name_next && d.depth == open.len())
                            .filter(|_| {
                                kind == NameKind::Signal && !matches!(self.text(i - 1), ",")
                            });
                        let kind = if self.text(i.saturating_sub(1)) == "typedef" {
                            NameKind::Type
                        } else {
                            same.map_or(kind, |d| d.kind)
                        };
                        decl = Some(Declaration {
                            depth: open.len(),
                            kind,
                            name_next: true,
                        });
                    } else if let Some(name) = w.strip_prefix('`') {
                        if pasting.contains(name)
                            && next == "("
                            && let Some(close) = closing(&self.tokens, i + 1)
                        {
                            for j in i + 2..close {
                                let arg = self.text(j);
                                if is_name(arg) {
                                    self.design.unsure(arg, || {
                                        format!("the macro {name} makes other names of it.")
                                    });
                                }
                            }
                        }
                    } else if is_name(w) {
                        if let Some(d) = decl
                            .as_ref()
                            .filter(|d| d.name_next && d.depth == open.len())
                        {
                            // A name; or its type, when a name follows.
                            let mut j = i + 1;
                            while self.text(j) == "[" {
                                j = closing(&self.tokens, j).ok_or(t.line)? + 1;
                            }
                            if next != "::" && !is_name(self.text(j)) {
                                let kind = d.kind;
                                self.design.declare(scope, kind, self.file, t);
                                i += 1;
                                continue;
                            }
                        } else if open.is_empty()
                            && decl.is_none()
                            && (next == "#" || is_name(next) || next == "[")
                            && self.text(i - 1) != "."
                        {
                            if next != "["
                                && let Some(semicolon) = self.instances(scope, i)
                            {
                                i = semicolon;
                                continue;
                            }
                            // state_t next, last; declares, with a type of
                            // the design's.
                            let mut j = i + 1;
                            while self.text(j) == "[" {
                                j = closing(&self.tokens, j).ok_or(t.line)? + 1;
                            }
                            if is_name(self.text(j)) {
                                self.later(Later::Path(scope, vec![t]));
                                decl = Some(Declaration {
                                    depth: 0,
                                    kind: NameKind::Signal,
                                    name_next: true,
                                });
                                i += 1;
                                continue;
                            }
                        }
                        i = self.name_use(scope, i, open.last() == Some(&"'{"));
                        continue;
                    }
                }
            }
            i += 1;
        }
        self.reading = end;
        if blocks.is_empty() && open.is_empty() {
            Ok(())
        } else {
            Err(self.tokens.get(end).map_or(0, |t| t.line))
        }
    }
}

/// Reads the Verilog files.
fn read_design<'a>(sources: &'a [Source], comments: &mut Vec<&'a str>) -> Design {
    let mut design = Design::default();
    let mut extras = Extras::default();
    let files: Vec<Vec<Token>> = sources
        .iter()
        .map(|s| tokenize(&s.text, &mut extras))
        .collect();
    for (f, tokens) in files.iter().enumerate() {
        for (i, t) in tokens.iter().enumerate() {
            if !matches!(t.text, "module" | "macromodule") {
                continue;
            }
            let name = tokens[i + 1..]
                .iter()
                .find(|t| !matches!(t.text, "automatic" | "static"));
            if let Some(name) = name.filter(|n| is_name(n.text)) {
                match design.modules.get_mut(name.text) {
                    Some((_, files)) => files.push(f),
                    None => {
                        let s = design.scope(None, name.text);
                        design.modules.insert(name.text.to_string(), (s, vec![f]));
                        design.declared.insert(
                            Key::Module(name.text.to_string()),
                            (f, name.line, name.column),
                        );
                    }
                }
            }
        }
    }
    let mut later = Vec::new();
    for (file, tokens) in files.into_iter().enumerate() {
        Reader {
            design: &mut design,
            file,
            tokens,
            reading: 0,
            later: &mut later,
        }
        .read(&extras.pasting);
    }
    // A .*'s scope, until its module comes.
    let mut star = None;
    for (file, use_) in later {
        match use_ {
            Later::Path(scope, path) if path.is_empty() => star = Some(scope),
            Later::Path(scope, path) => {
                design.resolve(scope, &path, file);
            }
            Later::Connection(module, t) if t.text == "*" => {
                let of = design.modules[&module].0;
                let names: Vec<String> = design.scopes[of].names.keys().cloned().collect();
                for n in names {
                    let why = format!("it's connected with .* to an instance of {module}.");
                    if let Some(s) = star.and_then(|s| design.declaring(s, &n)) {
                        design.refused.insert(Key::Name(s, n.clone()), why.clone());
                    }
                    design.refused.insert(Key::Name(of, n), why);
                }
            }
            Later::Connection(module, t) => {
                let of = design.modules[&module].0;
                if design.scopes[of].names.contains_key(t.text) {
                    design.add_use(Key::Name(of, t.text.to_string()), file, t);
                }
            }
            Later::Shorthand(scope, module, t) => {
                let why = format!(
                    "it's connected as .{0}, short for .{0}({0}). Write it in full first.",
                    t.text
                );
                let of = design.modules.get(&module).map(|m| m.0);
                let here = design.declaring(scope, t.text);
                for s in [of, here].into_iter().flatten() {
                    let key = Key::Name(s, t.text.to_string());
                    design.refused.insert(key.clone(), why.clone());
                    design.at.insert((file, t.line, t.column), key);
                }
            }
        }
    }
    for n in extras.macro_names {
        design
            .unsure
            .insert(n, "a macro (`define) uses it in its text.".into());
    }
    *comments = extras.comments;
    design
}

// --- The other files ---------------------------------------------------------

/// The quoted texts of a TOML (`comments`: # starts one) or JSON file, each
/// with its line and the column of its first character.
fn quoted(text: &str, comments: bool) -> Vec<(&str, u32, u32)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut start: Option<usize> = None;
        let mut escaped = false;
        for (i, c) in line.char_indices() {
            match start {
                _ if escaped => escaped = false,
                Some(_) if c == '\\' => escaped = true,
                Some(s) if c == '"' => {
                    let column = line[..s].chars().count() as u32 + 1;
                    out.push((&line[s..i], n as u32 + 1, column));
                    start = None;
                }
                None if c == '"' => start = Some(i + 1),
                None if comments && c == '#' => break,
                _ => {}
            }
        }
    }
    out
}

static PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z_][\w$]*(?:\[[^\]]*\])*(?:\.[A-Za-z_][\w$]*(?:\[[^\]]*\])*)*$").unwrap()
});
static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());

/// The names of a path in quotes, such as main.uart.data[3:0].
fn path_tokens(text: &str, line: u32, column: u32) -> Vec<Token<'_>> {
    if !PATH.is_match(text) {
        return Vec::new();
    }
    let indexes: Vec<_> = INDEX.find_iter(text).map(|m| m.range()).collect();
    IDENTIFIER
        .find_iter(text)
        .filter(|m| !indexes.iter().any(|r| r.contains(&m.start())))
        .map(|m| Token {
            text: m.as_str(),
            line,
            column: column + m.start() as u32,
        })
        .collect()
}

/// The top module's ports a pin file names: .pcf, .lpf, .cst or .xdc.
fn pin_file_ports(source: &Source) -> Vec<Token<'_>> {
    static PCF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^\s*(?:set_io(?:\s+(?:-(?:pullup|pullup_resistor|io_standard)\s+\S+|-\S+))*|set_frequency)\s+([A-Za-z_][\w$]*)",
        )
        .unwrap()
    });
    static LPF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)\b(?:COMP|PORT|NET)\s+"?([A-Za-z_][\w$]*)"#).unwrap());
    static CST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)\b(?:IO_LOC|IO_PORT)\s+"?([A-Za-z_][\w$]*)"#).unwrap());
    static XDC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\bget_ports\s+(\{[^}]*\}|"[^"]*"|[^\s\]]+)"#).unwrap());
    let mut out = Vec::new();
    let format = source.name.rsplit('.').next().unwrap_or("");
    let (pattern, comments): (&Regex, &[&str]) = match format {
        "pcf" => (&PCF, &["#"]),
        "lpf" => (&LPF, &["#", "//"]),
        "cst" => (&CST, &["//"]),
        "xdc" => (&XDC, &["#"]),
        _ => return out,
    };
    for (n, line) in source.text.lines().enumerate() {
        let end = comments.iter().filter_map(|c| line.find(c)).min();
        let line = &line[..end.unwrap_or(line.len())];
        for found in pattern.captures_iter(line).filter_map(|c| c.get(1)) {
            let mut add = |start: usize, text| {
                out.push(Token {
                    text,
                    line: n as u32 + 1,
                    column: line[..start].chars().count() as u32 + 1,
                })
            };
            if format == "xdc" {
                let indexes: Vec<_> = INDEX.find_iter(found.as_str()).map(|m| m.range()).collect();
                for m in IDENTIFIER.find_iter(found.as_str()) {
                    if !indexes.iter().any(|r| r.contains(&m.start())) {
                        add(found.start() + m.start(), m.as_str());
                    }
                }
            } else {
                add(found.start(), found.as_str());
            }
        }
    }
    out
}

// --- Finding -----------------------------------------------------------------

/// Which name is meant.
pub enum Wanted<'a> {
    /// The one at a place in one of the files.
    At {
        file: &'a str,
        line: u32,
        column: u32,
    },
    /// This port of the top module.
    Port(&'a str),
}

/// The name, and the project's facts the answer depends on.
pub struct Query<'a> {
    pub wanted: Wanted<'a>,
    pub top_module: Option<&'a str>,
    pub wizards_file: Option<&'a str>,
}

/// A name's declaration (find_definition's result).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// The name at the place given.
    pub name: String,
    /// What it names.
    pub kind: NameKind,
    /// The module it's in. Absent for a module's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The file with its declaration, relative to the source folder.
    pub file: String,
    /// The declaration's line, from 1.
    pub line: u32,
    /// The column of the name's first character there, from 1.
    pub column: u32,
    /// The declaration as the code has it, without its comments and without
    /// the other names of a list, to show people, such as
    /// "localparam [4:0] LAST = LENGTH - 1". A module's is its header; an
    /// instance's is its module and name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<String>,
    /// The declaration's comment: the one after it on its line, or else the
    /// comment lines right above it, without their marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// A design's names, read once for a request.
pub struct Names<'a> {
    sources: &'a [Source],
    others: &'a OtherFiles,
    design: Design,
    comments: Vec<&'a str>,
    /// The other files' names, in order, after the sources'.
    other_names: Vec<&'a str>,
}

impl<'a> Names<'a> {
    pub fn read(sources: &'a [Source], others: &'a OtherFiles, top: Option<&str>) -> Names<'a> {
        let mut comments = Vec::new();
        let mut design = read_design(sources, &mut comments);
        let mut other_names = Vec::new();
        let top_scope = top.and_then(|t| design.modules.get(t)).map(|m| m.0);
        if let Some(pins) = &others.constraint {
            let file = sources.len() + other_names.len();
            other_names.push(pins.name.as_str());
            if let Some(s) = top_scope {
                for t in pin_file_ports(pins) {
                    if design.scopes[s].names.get(t.text) == Some(&NameKind::Port) {
                        design.add_use(Key::Name(s, t.text.to_string()), file, t);
                    }
                }
            }
        }
        for (source, toml) in others
            .debug
            .iter()
            .map(|s| (s, true))
            .chain(others.views.iter().map(|s| (s, false)))
        {
            let file = sources.len() + other_names.len();
            other_names.push(source.name.as_str());
            for (text, line, column) in quoted(&source.text, toml) {
                let path = path_tokens(text, line, column);
                match (path.len(), top_scope) {
                    (0, _) => {}
                    // clock = "clk": one of the top module's own.
                    (1, Some(s)) if toml => {
                        let l = source.text.lines().nth(line as usize - 1).unwrap_or("");
                        if l.trim_start().starts_with("clock")
                            && design.scopes[s].names.contains_key(path[0].text)
                        {
                            design.add_use(Key::Name(s, path[0].text.to_string()), file, path[0]);
                        }
                    }
                    (1, _) => {}
                    _ => design.resolve_from_module(&path, file),
                }
            }
        }
        // As one more file, after the others, with a line for each net.
        if let Some(s) = top_scope {
            let file = sources.len() + other_names.len();
            for (net, line) in others.nets.iter().zip(1..) {
                design.resolve_below(s, &path_tokens(net, line, 0), file);
            }
        }
        Names {
            sources,
            others,
            design,
            comments,
            other_names,
        }
    }

    fn file_name(&self, file: usize) -> &str {
        match self.sources.get(file) {
            Some(s) => &s.name,
            None => self.other_names[file - self.sources.len()],
        }
    }

    /// The name at a place, and what it names: none when that can't be told.
    fn word_at(&self, file: &str, line: u32, column: u32) -> Result<(&str, Option<&Key>), String> {
        let (text, index) = self
            .sources
            .iter()
            .chain(&self.others.constraint)
            .chain(&self.others.debug)
            .chain(&self.others.views)
            .zip(0..)
            .find(|(s, _)| s.name == file)
            .map(|(s, i)| (s.text.as_str(), i))
            .ok_or_else(|| format!("{file} isn't one of the files given."))?;
        let shown = text.lines().nth(line as usize - 1).unwrap_or("");
        // The identifier the place is in, or right after.
        let at = column as usize - 1;
        let word = IDENTIFIER
            .find_iter(shown)
            .map(|m| (shown[..m.start()].chars().count(), m.as_str()))
            .find(|(start, w)| (*start..=*start + w.len()).contains(&at));
        let Some((start, name)) = word else {
            return Err("There's no name there.".into());
        };
        if is_keyword(name) {
            return Err(format!("{name} is a word of the Verilog language."));
        }
        Ok((name, self.design.at.get(&(index, line, start as u32 + 1))))
    }

    /// The name at a place, and what it names, to rename it.
    fn at(&self, file: &str, line: u32, column: u32) -> Result<(&str, &Key), String> {
        let (name, key) = self.word_at(file, line, column)?;
        key.map(|k| (name, k))
            .ok_or_else(|| match self.design.unsure.get(name) {
                Some(why) => format!("Can't rename {name}: {why}"),
                None => format!("{name} isn't a name this design declares."),
            })
    }

    /// What a name names, and the module it's in.
    fn kind(&self, key: &Key) -> (NameKind, Option<String>) {
        match key {
            Key::Module(_) => (NameKind::Module, None),
            Key::Name(s, n) => {
                let scope = &self.design.scopes[*s];
                (scope.names[n], Some(scope.module.clone()))
            }
        }
    }

    /// Where the name at a place is declared, or why that can't be told.
    /// What stops a rename, such as a use in a macro, doesn't matter here.
    pub fn definition(&self, file: &str, line: u32, column: u32) -> Result<Definition, String> {
        let (name, key) = self.word_at(file, line, column)?;
        let missing = || format!("The files given have no definition of {name}.");
        let key = key.ok_or_else(missing)?;
        let (kind, module) = self.kind(key);
        let of = module.as_deref().unwrap_or(name);
        let count = self.design.modules[of].1.len();
        if count > 1 {
            return Err(format!("There are {count} modules named {of}."));
        }
        let &(f, line, column) = self.design.declared.get(key).ok_or_else(missing)?;
        let (declaration, comment) = self
            .sources
            .get(f)
            .and_then(|s| declaration::read(&s.text, kind, line, column))
            .unzip();
        Ok(Definition {
            name: name.to_string(),
            kind,
            module,
            file: self.file_name(f).to_string(),
            line,
            column,
            declaration,
            comment: comment.flatten(),
        })
    }

    /// A port of the top module.
    fn port(&self, name: &str, top: Option<&str>) -> Result<(&str, &Key), String> {
        let top = top.ok_or("port needs top_module.")?;
        let (scope, _) = self
            .design
            .modules
            .get(top)
            .ok_or_else(|| format!("There's no module named {top}."))?;
        if self.design.scopes[*scope].names.get(name) != Some(&NameKind::Port) {
            return Err(format!("{top} has no port named {name}."));
        }
        let wanted = Key::Name(*scope, name.to_string());
        match self.design.uses.get_key_value(&wanted) {
            Some((key @ Key::Name(_, name), _)) => Ok((name, key)),
            _ => Err(format!("{top} has no port named {name}.")),
        }
    }

    /// The name asked for and its uses, or why it can't be renamed.
    pub fn find(&self, q: &Query) -> Result<Found, String> {
        let (name, key) = match q.wanted {
            Wanted::At { file, line, column } => self.at(file, line, column)?,
            Wanted::Port(name) => self.port(name, q.top_module)?,
        };
        let cant = |why: &str| format!("Can't rename {name}: {why}");
        let (kind, module) = self.kind(key);
        let of = module.as_deref().unwrap_or(name);
        let (_, defined_in) = &self.design.modules[of];
        if q.wizards_file
            .is_some_and(|w| defined_in.iter().any(|&f| self.file_name(f) == w))
        {
            return Err(cant(&match kind {
                NameKind::Module => {
                    "a Code Wizard makes this module. Change its name there.".into()
                }
                _ => format!("it's part of {of}, which a Code Wizard makes. Change it there."),
            }));
        }
        if defined_in.len() > 1 {
            return Err(cant(&format!(
                "there are {} modules named {of}.",
                defined_in.len()
            )));
        }
        if kind == NameKind::Module && q.top_module == Some(name) {
            return Err(cant("it's the design's top module."));
        }
        if let Some(why) = self
            .design
            .refused
            .get(key)
            .or_else(|| self.design.unsure.get(name))
        {
            return Err(cant(why));
        }
        let nets_file = self.sources.len() + self.other_names.len();
        let (uses, nets): (Vec<_>, Vec<_>) = self.design.uses[key]
            .iter()
            .partition(|(f, ..)| *f < nets_file);
        let mut uses: Vec<NameUse> = uses
            .into_iter()
            .map(|&(f, line, column)| NameUse {
                file: self.file_name(f).to_string(),
                line,
                column,
            })
            .collect();
        uses.dedup();
        let mentions = |c: &&&str| IDENTIFIER.find_iter(c).any(|m| m.as_str() == name);
        Ok(Found {
            name: name.to_string(),
            kind,
            module,
            uses,
            comments: self.comments.iter().filter(mentions).count() as u32,
            nets: nets
                .into_iter()
                .map(|(_, line, column)| (*line as usize - 1, *column as usize))
                .collect(),
        })
    }

    /// `OtherFiles::nets` as they are once the name is `new`.
    pub fn renamed_nets(&self, found: &Found, new: &str) -> Vec<String> {
        let mut nets = self.others.nets.clone();
        // From the last, so the earlier places stay right.
        for &(net, at) in found.nets.iter().rev() {
            nets[net].replace_range(at..at + found.name.len(), new);
        }
        nets
    }

    /// Why a name can't take a new name, or none when it can.
    pub fn new_name_problem(&self, found: &Found, new: &str) -> Option<String> {
        static WHOLE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_$]*$").unwrap());
        if new == found.name {
            return None;
        }
        if new.is_empty() {
            return Some("Give the new name.".into());
        }
        if !WHOLE.is_match(new) {
            return Some(
                "A name has only letters, digits, _ and $, and starts with a letter or _.".into(),
            );
        }
        if is_keyword(new) {
            return Some(format!("{new} is a word of the Verilog language."));
        }
        match &found.module {
            None if self.design.modules.contains_key(new) => {
                return Some(format!("There's already a module named {new}."));
            }
            Some(m) if self.design.words.get(m).is_some_and(|w| w.contains(new)) => {
                return Some(format!("The module {m} already uses the name {new}."));
            }
            _ => {}
        }
        self.design
            .unsure
            .contains_key(new)
            .then(|| format!("The name {new} is already used, in a macro or an included file."))
    }
}

impl Design {
    /// A path in the debug file or a waveform view, which starts at a module.
    fn resolve_from_module(&mut self, path: &[Token], file: usize) {
        let Some(&(scope, _)) = self.modules.get(path[0].text) else {
            return;
        };
        self.add_use(Key::Module(path[0].text.to_string()), file, path[0]);
        self.resolve_below(scope, &path[1..], file);
    }

    /// The names of a path from a module, without the module's own.
    fn resolve_below(&mut self, mut scope: ScopeId, path: &[Token], file: usize) {
        for t in path {
            // An old name the design no longer has changes nothing.
            if !self.scopes[scope].names.contains_key(t.text) {
                return;
            }
            self.add_use(Key::Name(scope, t.text.to_string()), file, *t);
            match self.below(scope, t.text) {
                Below::Scope(s) => scope = s,
                _ => return,
            }
        }
    }
}

#[path = "names_declaration.rs"]
mod declaration;

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
