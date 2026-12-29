use super::*;

/// The files given, a query at the `n`th (from 1) whole word `name` of the
/// first, and its uses as file:line:column, or the reason it's refused.
fn uses(files: &[(&str, &str)], name: &str, n: usize) -> Result<Vec<String>, String> {
    ask(files, OtherFiles::default(), name, n).map(|f| places(&f))
}

fn places(f: &Found) -> Vec<String> {
    f.uses
        .iter()
        .map(|u| format!("{}:{}:{}", u.file, u.line, u.column))
        .collect()
}

fn sources(files: &[(&str, &str)]) -> Vec<Source> {
    files
        .iter()
        .map(|(n, t)| Source {
            name: n.to_string(),
            text: t.to_string(),
        })
        .collect()
}

fn ask(files: &[(&str, &str)], others: OtherFiles, name: &str, n: usize) -> Result<Found, String> {
    let sources = sources(files);
    let m = IDENTIFIER
        .find_iter(files[0].1)
        .filter(|m| m.as_str() == name)
        .nth(n - 1)
        .expect("the name is there");
    let before = &files[0].1[..m.start()];
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    Names::read(&sources, &others, Some("main")).find(&Query {
        wanted: Wanted::At {
            file: files[0].0,
            line: before.matches('\n').count() as u32 + 1,
            column: before[line_start..].chars().count() as u32 + 1,
        },
        top_module: Some("main"),
        wizards_file: Some("wizards.sv"),
    })
}

/// One module's text: every use is on the lines given.
fn lines(text: &str, name: &str, n: usize) -> Vec<u32> {
    ask(&[("m.sv", text)], OtherFiles::default(), name, n)
        .unwrap()
        .uses
        .iter()
        .map(|u| u.line)
        .collect()
}

const BLINKER: &str = "module blinker #(parameter PERIOD = 4) (input clk, output out);
  localparam HALF = PERIOD / 2;
  reg [3:0] count = 0; // count of clk
  wire top = count == HALF - 1;
  always @(posedge clk) count <= top ? 0 : count + 1;
  assign out = top;
endmodule
";
const MAIN: &str = "module main #(parameter N = 8) (input clk, output led);
  wire lit;
  blinker #(.PERIOD(N)) green (
    .clk(clk), .out(lit));
  assign led = ~lit;
endmodule
";
const TB: &str = "module main_tb;
  reg clk = 0;
  wire led;
  main #(.N(4)) dut (.clk(clk), .led(led));
  always #5 clk = ~clk;
  initial begin
    $dumpvars(0, main_tb);
    if (dut.green.count !== 0) $fatal(1, \"count\");
    $finish;
  end
endmodule
";

#[test]
fn a_port_is_followed_to_its_connections_only() {
    let all = [("main.v", MAIN), ("blinker.v", BLINKER), ("main_tb.v", TB)];
    // main's clk: not blinker's, nor the testbench's own.
    assert_eq!(
        uses(&all, "clk", 1).unwrap(),
        ["main.v:1:39", "main.v:4:10", "main_tb.v:4:23"]
    );
    // The connection's name is blinker's.
    let clk = ["main.v:4:6", "blinker.v:1:47", "blinker.v:5:20"];
    assert_eq!(uses(&all, "clk", 2).unwrap(), clk);
    assert_eq!(
        uses(&all, "N", 2).unwrap(),
        ["main.v:1:25", "main.v:3:21", "main_tb.v:4:11"]
    );
    let all = [("blinker.v", BLINKER), ("main.v", MAIN), ("main_tb.v", TB)];
    // A parameter, and a net a testbench's path names.
    assert_eq!(
        uses(&all, "PERIOD", 2).unwrap(),
        ["blinker.v:1:28", "blinker.v:2:21", "main.v:3:14"]
    );
    let count = ask(&all, OtherFiles::default(), "count", 1).unwrap();
    assert_eq!(places(&count).last().unwrap(), "main_tb.v:8:19");
    assert_eq!((count.uses.len(), count.comments), (5, 1));
    assert_eq!(
        (count.kind, count.module.as_deref()),
        (NameKind::Signal, Some("blinker"))
    );
    // A wire declared with a value, a module.
    assert_eq!(uses(&all, "top", 1).unwrap().len(), 3);
    assert_eq!(
        uses(&all, "blinker", 1).unwrap(),
        ["blinker.v:1:8", "main.v:3:3"]
    );
}

#[test]
fn the_pin_debug_and_view_files_are_followed() {
    let file = |name: &str, text: &str| Source {
        name: name.into(),
        text: text.into(),
    };
    let all = [("main.v", MAIN), ("blinker.v", BLINKER), ("main_tb.v", TB)];
    for (name, text, places) in [
        (
            "p.pcf",
            "# clk\nset_io clk 35 # clk\nset_io -nowarn -pullup yes clk 3\nset_frequency clk 12",
            vec!["2:8", "3:28", "4:15"],
        ),
        (
            "p.lpf",
            "LOCATE COMP \"clk\" SITE \"P3\";\nFREQUENCY PORT \"clk\" 25 MHZ;",
            vec!["1:14", "2:17"],
        ),
        (
            "p.cst",
            "IO_LOC \"clk\" 52; // clk\nIO_PORT \"clk\" IO_TYPE=LVCMOS33;",
            vec!["1:9", "2:10"],
        ),
        (
            "p.xdc",
            "set_property -dict { PACKAGE_PIN clk } [get_ports {clk}]\ncreate_clock -period 10 [get_ports clk]\nset_property A B [get_ports { led[clk] clk }]",
            vec!["1:52", "2:36", "3:40"],
        ),
    ] {
        let others = OtherFiles {
            constraint: Some(file(name, text)),
            ..Default::default()
        };
        let found = ask(&all, others, "clk", 1).unwrap();
        let got: Vec<_> = found
            .uses
            .iter()
            .filter(|u| u.file == name)
            .map(|u| format!("{}:{}", u.line, u.column))
            .collect();
        assert_eq!(got, places, "{name}");
    }
    let others = || OtherFiles {
        constraint: None,
        debug: Some(file(
            "debug.toml",
            "# \"main.clk\"\nclock = \"clk\"\nuplink = { kind = \"uart\", resource = \"clk\" }\n[[watch]]\nnet = \"main.green.count\" # \"x\"\nnet = \"main.lit[0]\"\n",
        )),
        views: vec![file(
            "main_tb.view",
            "{\"rows\": [{\"group\": \"clk\"},\n{\"signal\": \"main_tb.dut.clk\", \"show_as\": \"bin\"}, {\"signal\": \"main_tb.dut.green.count[3:0]\"}, {\"signal\": \"main_tb.gone.clk\"}]}",
        )],
        nets: Vec::new(),
    };
    let clk = places(&ask(&all, others(), "clk", 1).unwrap());
    assert_eq!(clk[3..], ["debug.toml:2:10", "main_tb.view:2:25"]);
    let green = places(&ask(&all, others(), "green", 1).unwrap());
    assert_eq!(
        green,
        [
            "main.v:3:25",
            "main_tb.v:8:13",
            "debug.toml:5:13",
            "main_tb.view:2:74"
        ]
    );
    assert_eq!(
        places(&ask(&all, others(), "lit", 1).unwrap())
            .last()
            .unwrap(),
        "debug.toml:6:13"
    );
}

#[test]
fn scopes_keep_names_apart() {
    let f = "module m(input clk, output [3:0] o);
  reg [3:0] v;
  function [3:0] f(input [3:0] v);
    f = v + 1;
  endfunction
  always @(posedge clk) begin : b
    reg [3:0] t;
    t = f(v);
    v <= t;
  end
  assign o = v;
endmodule : m
";
    assert_eq!(lines(f, "v", 1), [2, 8, 9, 11]);
    assert_eq!(lines(f, "v", 2), [3, 4]);
    assert_eq!(lines(f, "f", 1), [3, 4, 8]);
    assert_eq!(lines(f, "m", 1), [1, 12]);
    // Generate loops, and paths into them.
    let g = "module m(output o, output [1:0] p);
  genvar i;
  generate for (i = 0; i < 2; i = i + 1) begin : g
    wire w;
    assign w = 1;
    assign p[i] = w;
  end endgenerate
  wire w = 0;
  assign o = g[0].w & g[w].w;
endmodule
";
    assert_eq!(lines(g, "w", 1), [4, 5, 6, 9, 9]);
    assert_eq!(lines(g, "w", 4), [8, 9]);
    assert_eq!(lines(g, "g", 1), [3, 9, 9]);
}

#[test]
fn reads_systemverilog_types_and_old_ports() {
    let t = "module m(clk, o);
  input clk;
  output o;
  reg o;
  typedef enum logic [1:0] {IDLE, RUN = 2, DONE} state_t;
  typedef struct packed { logic valid; logic [3:0] data; } word_t;
  state_t state, next;
  word_t word;
  logic valid;
  always_comb begin
    next = state;
    case (state)
      IDLE: next = RUN;
      default: next = IDLE;
    endcase
    word = '{valid: valid, data: 4'h f};
    valid = word.valid;
  end
  always_ff @(posedge clk) state <= next;
  always @(posedge clk) o <= ~o;
endmodule
";
    assert_eq!(lines(t, "o", 1), [1, 3, 4, 20, 20]);
    assert_eq!(lines(t, "IDLE", 1), [5, 13, 14]);
    assert_eq!(lines(t, "state_t", 1), [5, 7]);
    assert_eq!(lines(t, "next", 1), [7, 11, 13, 14, 19]);
    assert_eq!(lines(t, "word", 1), [8, 16, 17]);
    // Not the struct's field of that name.
    assert_eq!(lines(t, "valid", 2), [9, 16, 17]);
    assert!(uses(&[("m.sv", t)], "valid", 1).is_err());
}

#[test]
fn both_sides_of_an_ifdef_are_read_and_columns_are_characters() {
    let t = "module m(output o);\n  wire a; /* é */ wire b = a;\n`ifdef OTHER\n  assign o = ~b;\n`else\n  assign o = b;\n`endif\nendmodule\n";
    assert_eq!(
        uses(&[("m.v", t)], "b", 1).unwrap(),
        ["m.v:2:24", "m.v:4:15", "m.v:6:14"]
    );
    // Right after the name is on it too, and code with an error elsewhere.
    let t = "module m(output o);\n  wire a;\n  assign o = a;\n  wire q = ;\nendmodule\n";
    assert_eq!(lines(t, "a", 1), [2, 3]);
}

#[test]
fn refuses_what_it_cant_be_sure_of() {
    for (files, name, n, why) in [
        (
            vec![(
                "m.v",
                "`define NEXT (cnt + 1)\nmodule m;\n reg cnt;\nendmodule",
            )],
            "cnt",
            2,
            "a macro",
        ),
        (
            vec![(
                "m.v",
                "`define Q(x) x``_q\nmodule m;\n reg d; reg d_q;\n assign d = `Q(d);\nendmodule",
            )],
            "d",
            1,
            "the macro Q",
        ),
        (
            vec![(
                "m.sv",
                "module s(input clk);\nendmodule\nmodule m(input clk);\n s a(.clk);\nendmodule",
            )],
            "clk",
            2,
            ".clk(clk)",
        ),
        (
            vec![(
                "m.sv",
                "module s(input clk);\nendmodule\nmodule m(input clk);\n s a(.*);\nendmodule",
            )],
            "clk",
            2,
            ".*",
        ),
        (
            vec![(
                "m.v",
                "module m;\n reg a;\n initial begin a = 1;\nendmodule",
            )],
            "a",
            1,
            "at line 4 can't be read",
        ),
        (
            vec![
                ("m.v", "module m;\n reg a;\n`include \"x.vh\"\nendmodule"),
                ("x.vh", "initial a = 1;"),
            ],
            "a",
            1,
            "outside a module",
        ),
        (
            vec![
                ("m.v", "module m;\n reg a;\nendmodule"),
                ("n.v", "module m;\nendmodule"),
            ],
            "a",
            1,
            "2 modules named m",
        ),
        (
            vec![("m.v", "module m;\n assign up.a = 1;\n reg a;\nendmodule")],
            "a",
            1,
            "up.a",
        ),
        (
            vec![("wizards.sv", "module pll(input clk);\nendmodule")],
            "clk",
            1,
            "a Code Wizard",
        ),
        (
            vec![
                ("m.v", "module m;\n pll p();\nendmodule"),
                ("wizards.sv", "module pll;\nendmodule"),
            ],
            "pll",
            1,
            "a Code Wizard",
        ),
        (
            vec![("m.v", "module main;\nendmodule")],
            "main",
            1,
            "top module",
        ),
        (
            vec![("m.v", "module m;\n SB_IO io();\nendmodule")],
            "SB_IO",
            1,
            "isn't a name",
        ),
        (
            vec![("m.v", "module m;\n wire a;\nendmodule")],
            "wire",
            1,
            "a word of",
        ),
    ] {
        let e = uses(&files, name, n).unwrap_err();
        assert!(e.contains(why), "{name}: {e}");
    }
    // Printing a name in a macro doesn't make another.
    let t = "`define SHOW(v) $display(\"%s %d\", `\"v`\", v)\nmodule m;\n reg a;\n initial `SHOW(a);\nendmodule";
    assert_eq!(uses(&[("m.v", t)], "a", 1).unwrap().len(), 2);
    // A macro's own arguments aren't uses.
    let t =
        "`define INC(cnt) (cnt + 1)\nmodule m;\n reg cnt;\n always @* cnt = `INC(cnt);\nendmodule";
    assert_eq!(uses(&[("m.v", t)], "cnt", 3).unwrap().len(), 3);
}

#[test]
fn checks_the_new_name() {
    let files = [("main.v", MAIN), ("blinker.v", BLINKER), ("main_tb.v", TB)];
    let list = sources(&files);
    let others = OtherFiles::default();
    let names = Names::read(&list, &others, Some("main"));
    let clk = ask(&files, OtherFiles::default(), "clk", 1).unwrap();
    for (new, problem) in [
        ("clock", None),
        ("clk", None),
        // Another module's name is free here.
        ("HALF", None),
        ("", Some("Give")),
        ("2x", Some("letters, digits")),
        ("a b", Some("letters, digits")),
        ("logic", Some("word of the Verilog")),
        ("lit", Some("The module main already uses")),
    ] {
        let p = names.new_name_problem(&clk, new);
        match problem {
            None => assert_eq!(p, None, "{new}"),
            Some(w) => assert!(p.as_deref().unwrap_or("").contains(w), "{new}: {p:?}"),
        }
    }
    let files = [files[1], files[0], files[2]];
    let module = ask(&files, OtherFiles::default(), "blinker", 1).unwrap();
    assert!(
        names
            .new_name_problem(&module, "main_tb")
            .unwrap()
            .contains("already a module")
    );
}

#[test]
fn a_port_of_the_top_module_by_its_name() {
    let by_name = |main: &str, port: &str| {
        let sources = sources(&[("main.v", main), ("blinker.v", BLINKER), ("main_tb.v", TB)]);
        let others = OtherFiles::default();
        Names::read(&sources, &others, Some("main")).find(&Query {
            wanted: Wanted::Port(port),
            top_module: Some("main"),
            wizards_file: None,
        })
    };
    let files = [("main.v", MAIN), ("blinker.v", BLINKER), ("main_tb.v", TB)];
    let clk = by_name(MAIN, "clk").unwrap();
    assert_eq!((clk.name.as_str(), clk.kind), ("clk", NameKind::Port));
    // As from its declaration.
    assert_eq!(places(&clk), uses(&files, "clk", 1).unwrap());
    // Another module's port, one of main's signals, and no name at all.
    for name in ["out", "lit", "nothing"] {
        assert_eq!(
            by_name(MAIN, name).unwrap_err(),
            format!("main has no port named {name}.")
        );
    }
    // One that can't be renamed says why, as from a place.
    let macros = format!("`define LED led\n{MAIN}");
    let refused = by_name(&macros, "led").unwrap_err();
    assert!(refused.starts_with("Can't rename led: "), "{refused}");
    assert_eq!(
        by_name("module other; endmodule", "clk").unwrap_err(),
        "There's no module named main."
    );
}

#[test]
fn nets_a_host_keeps_follow_the_name() {
    let main = "module main(input clk, output [1:0] o);
  divider div1 (.clk(clk), .out(o[0]));
  divider div2 (.clk(clk), .out(o[1]));
  genvar i;
  generate for (i = 0; i < 2; i = i + 1) begin : g
    divider d (.clk(clk), .out());
  end endgenerate
endmodule
";
    let divider = "module divider(input clk, output out);
  reg tick = 0;
  always @(posedge clk) tick <= !tick;
  assign out = tick;
endmodule
";
    let before = [
        "clk",
        "div1.tick",
        "div2.tick",
        "div1.clk",
        "g[1].d.tick",
        "gone.tick",
        "$abc$1",
    ];
    let after = |files: [(&str, &str); 2], name: &str, new: &str| {
        let others = OtherFiles {
            nets: before.map(String::from).to_vec(),
            ..Default::default()
        };
        let found = ask(&files, others, name, 1).unwrap();
        // They're no uses in a file.
        assert!(found.uses.iter().all(|u| u.file.ends_with(".v")));
        let others = OtherFiles {
            nets: before.map(String::from).to_vec(),
            ..Default::default()
        };
        let sources = sources(&files);
        let changed = Names::read(&sources, &others, Some("main")).renamed_nets(&found, new);
        let changed: Vec<_> = before
            .iter()
            .zip(changed)
            .filter(|(b, a)| *b != a)
            .map(|(_, a)| a)
            .collect();
        changed
    };
    let from_main = [("main.v", main), ("divider.v", divider)];
    let from_divider = [("divider.v", divider), ("main.v", main)];
    // In every instance of its module.
    assert_eq!(
        after(from_divider, "tick", "pulse"),
        ["div1.pulse", "div2.pulse", "g[1].d.pulse"]
    );
    // Names of different modules are apart.
    assert_eq!(after(from_main, "clk", "osc"), ["osc"]);
    assert_eq!(after(from_divider, "clk", "c"), ["div1.c"]);
    // An instance, and a generate loop.
    assert_eq!(after(from_main, "div1", "a"), ["a.tick", "a.clk"]);
    assert_eq!(after(from_main, "g", "lane"), ["lane[1].d.tick"]);
    // An instance in another module than the top one.
    let others = OtherFiles {
        nets: vec!["green.div1.tick".into(), "div1.tick".into()],
        ..Default::default()
    };
    let nested = [
        (
            "blinker.v",
            "module blinker(input clk);\n divider div1 (.clk(clk), .out());\nendmodule",
        ),
        (
            "main.v",
            "module main(input clk);\n blinker green (.clk(clk));\nendmodule",
        ),
        ("divider.v", divider),
    ];
    let sources = sources(&nested);
    let names = Names::read(&sources, &others, Some("main"));
    let found = ask(&nested, OtherFiles::default(), "div1", 1).unwrap();
    assert!(found.nets.is_empty());
    let found = names
        .find(&Query {
            wanted: Wanted::At {
                file: "blinker.v",
                line: 2,
                column: 10,
            },
            top_module: Some("main"),
            wizards_file: None,
        })
        .unwrap();
    assert_eq!(
        names.renamed_nets(&found, "a"),
        ["green.a.tick", "div1.tick"]
    );
}

/// Where the `n`th whole word `name` of the first file is declared, as
/// file:line:column.
fn defined(files: &[(&str, &str)], name: &str, n: usize) -> Result<String, String> {
    let sources = sources(files);
    let m = IDENTIFIER
        .find_iter(files[0].1)
        .filter(|m| m.as_str() == name)
        .nth(n - 1)
        .expect("the name is there");
    let before = &files[0].1[..m.start()];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.lines().last().map_or(0, |l| l.chars().count());
    let column = if before.ends_with('\n') { 0 } else { column } as u32 + 1;
    Names::read(&sources, &OtherFiles::default(), None)
        .definition(files[0].0, line, column)
        .map(|d| format!("{}:{}:{}", d.file, d.line, d.column))
}

#[test]
fn finds_definitions() {
    let main = "module main(clk, led);
  input clk;
  output led;
  reg led;
  localparam HALF = 3;
  wire tick = clk;
  wire a = 0, b = HALF;
  sub s (.x(tick), .y);
  always @(posedge clk) led <= tick ^ b;
  SB_IO pad (.D_IN_0(a));
endmodule
module main_tb;
  main dut ();
  initial $display(dut.tick, dut.s.x);
endmodule
";
    let sub = "module sub(input wire x, y);\nendmodule\n";
    let files = [("main.v", main), ("sub.v", sub)];
    let at = |name, n| defined(&files, name, n);
    let ok = |s: &str| Ok(s.to_string());
    // Nets and parameters declared with a value, and in lists.
    assert_eq!(at("tick", 2), ok("main.v:6:8"));
    assert_eq!(at("HALF", 2), ok("main.v:5:14"));
    assert_eq!(at("b", 2), ok("main.v:7:15"));
    // On the declaration itself.
    assert_eq!(at("tick", 1), ok("main.v:6:8"));
    // A module, and a connection's port, in another file.
    assert_eq!(at("sub", 1), ok("sub.v:1:8"));
    assert_eq!(at("x", 1), ok("sub.v:1:23"));
    // Paths from a testbench.
    assert_eq!(at("main", 2), ok("main.v:1:8"));
    assert_eq!(at("dut", 2), ok("main.v:13:8"));
    assert_eq!(at("tick", 4), ok("main.v:6:8"));
    assert_eq!(at("x", 2), ok("sub.v:1:23"));
    // An FPGA primitive isn't in the files.
    assert_eq!(
        at("SB_IO", 1),
        Err("The files given have no definition of SB_IO.".into())
    );
    assert_eq!(
        at("always", 1).unwrap_err(),
        "always is a word of the Verilog language."
    );
}

/// Each name's declaration and comment, at its first use in the code.
#[test]
fn gives_declarations_and_comments() {
    let code = r#"// Blinks.
module main #(
    parameter WIDTH = 8,  // How wide.
    parameter int DEPTH = f(2, 3), LAST = DEPTH - 1
) (
    input clk, rst,
    output reg [WIDTH-1:0] q  // The count.
);
  // Counts the quiet time.
  // 26 bits.

  localparam LENGTH = 30;
  localparam [8*LENGTH-1:0] GREETING =
      "\015;Hello, //you";
  localparam [4:0] HELLO = 5'd2;   // Where it starts: "Hello".
  // Counts the quiet time.
  // 26 bits.
  (* keep *) reg [25:0] quiet = 26'd0;
  wire [3:0] a, b [0:1], c = {a, 2'b0};  /* no */
  typedef enum logic [1:0] {IDLE, RUN = 2'd2} state_t;
  state_t state = IDLE, next;
  function automatic [3:0] f(input [3:0] x, y); f = x; endfunction
  sub #(.N(4)) s (.clk(clk));
  generate
    for (genvar i = 0; i < 4; i = i + 1) begin : row
      wire inner;
    end
  endgenerate
endmodule
module sub #(parameter N = 1) (input clk); endmodule
"#;
    let sources = sources(&[("main.sv", code)]);
    let others = OtherFiles::default();
    let names = Names::read(&sources, &others, None);
    let of = |name: &str| {
        let m = IDENTIFIER
            .find_iter(code)
            .filter(|m| m.as_str() == name)
            .find_map(|m| {
                let before = &code[..m.start()];
                let line = before.matches('\n').count() as u32 + 1;
                let column = before.rsplit('\n').next().unwrap().len() as u32 + 1;
                names.definition("main.sv", line, column).ok()
            })
            .unwrap_or_else(|| panic!("{name} is declared"));
        (
            m.declaration.expect("a declaration"),
            m.comment.unwrap_or_default(),
        )
    };
    for (name, declaration, comment) in [
        ("WIDTH", "parameter WIDTH = 8", "How wide."),
        ("DEPTH", "parameter int DEPTH = f(2, 3)", ""),
        ("LAST", "parameter int LAST = DEPTH - 1", ""),
        ("clk", "input clk", ""),
        ("rst", "input rst", ""),
        ("q", "output reg [WIDTH-1:0] q", "The count."),
        ("LENGTH", "localparam LENGTH = 30", ""),
        (
            "GREETING",
            "localparam [8*LENGTH-1:0] GREETING = \"\\015;Hello, //you\"",
            "",
        ),
        (
            "HELLO",
            "localparam [4:0] HELLO = 5'd2",
            "Where it starts: \"Hello\".",
        ),
        (
            "quiet",
            "reg [25:0] quiet = 26'd0",
            "Counts the quiet time.\n26 bits.",
        ),
        ("a", "wire [3:0] a", ""),
        ("b", "wire [3:0] b [0:1]", ""),
        ("c", "wire [3:0] c = {a, 2'b0}", ""),
        ("IDLE", "IDLE", ""),
        ("RUN", "RUN = 2'd2", ""),
        (
            "state_t",
            "typedef enum logic [1:0] {IDLE, RUN = 2'd2} state_t",
            "",
        ),
        ("state", "state_t state = IDLE", ""),
        ("next", "state_t next", ""),
        ("f", "function automatic [3:0] f(input [3:0] x, y)", ""),
        ("y", "input [3:0] y", ""),
        ("s", "sub s", ""),
        ("i", "genvar i = 0", ""),
        ("row", "begin : row", ""),
        ("inner", "wire inner", ""),
        (
            "main",
            "module main #(\n    parameter WIDTH = 8,\n    \
             parameter int DEPTH = f(2, 3), LAST = DEPTH - 1\n) (\n    \
             input clk, rst,\n    output reg [WIDTH-1:0] q\n)",
            "Blinks.",
        ),
        ("sub", "module sub #(parameter N = 1) (input clk)", ""),
    ] {
        assert_eq!(of(name), (declaration.into(), comment.into()), "{name}");
    }
}

/// Without its ;, a declaration ends where the next statement starts.
#[test]
fn gives_unfinished_declarations() {
    let code = "module main;\n  localparam A = 3\n  wire b = (A\n  assign c = ;\nendmodule\n";
    let sources = sources(&[("main.v", code)]);
    let others = OtherFiles::default();
    let names = Names::read(&sources, &others, None);
    let of = |line, column| {
        names
            .definition("main.v", line, column)
            .unwrap()
            .declaration
    };
    assert_eq!(of(2, 14).as_deref(), Some("localparam A = 3"));
    assert_eq!(of(3, 8).as_deref(), Some("wire b ="));
}

/// What stops a rename, or a build, doesn't stop this.
#[test]
fn finds_definitions_in_unfinished_code() {
    let ok = |s: &str| Ok(s.to_string());
    for unfinished in [
        "assign = ;",
        "assign x = (count",
        "if (count) begin",
        "end",
        "wire q",
        "sub s (.a(",
        "`define NEXT count + 1",
        "sub s (.*);",
        "always @(posedge",
        "always @(posedge clk begin y = count; end",
        "function f(input a",
        "function f; f = count) + 1; endfunction",
    ] {
        let text = format!(
            "module main(input clk);\n  reg count = 0;\n  {unfinished}\n  assign y = count;\nendmodule\n"
        );
        let n = text.matches("count").count();
        let sub = "module sub(input a, count);\nendmodule\n";
        assert_eq!(
            defined(&[("main.v", &text), ("sub.v", sub)], "count", n),
            ok("main.v:2:7"),
            "{unfinished}"
        );
        // Declared after the unfinished line.
        let text = text.replace(
            "  assign y",
            "  wire last = clk;\n  assign z = last;\n  assign y",
        );
        assert_eq!(
            defined(&[("main.v", &text), ("sub.v", sub)], "last", 2),
            ok("main.v:4:8"),
            "{unfinished}, then a declaration"
        );
    }
    let two = "module a(input x);\nendmodule\nmodule a(input x);\nendmodule\n";
    assert_eq!(
        defined(&[("a.v", two)], "x", 2),
        Err("There are 2 modules named a.".into())
    );
}
