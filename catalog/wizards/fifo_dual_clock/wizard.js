// ---------- Shared by every Wizard's script (each file stands alone) ----------

// Generated lines are at most 80 characters, indentation included
// (docs/wizards.md).
var WIDTH = 80;

var NET = /^[A-Za-z_][A-Za-z0-9_$]*$/;

// The board's clocks, in its order.
function clocks(context) {
  var out = [];
  var resources = context.board.resources || {};
  for (var name in resources) {
    var r = resources[name];
    if (r.type === "clock") out.push({ name: name, pin: r.pin, mhz: r.mhz });
  }
  return out;
}

// The board's first resource of a type, with its name, or null.
function resource(context, type) {
  var resources = context.board.resources || {};
  for (var name in resources) {
    if (resources[name].type === type) return { name: name, r: resources[name] };
  }
  return null;
}

// A number with up to `digits` decimals, without trailing zeros.
function fmt(x, digits) {
  var s = x.toFixed(digits);
  if (s.indexOf(".") >= 0) s = s.replace(/0+$/, "").replace(/\.$/, "");
  return s;
}

// A number, sized and in decimal.
function dec(value, width) { return width + "'d" + value; }

// The bits that hold every number from 0 to n (at least 1).
function bitsFor(n) {
  var b = 1;
  while (Math.pow(2, b) <= n) b++;
  return b;
}

// [W-1:0], or nothing for one bit.
function range(width) { return width > 1 ? "[" + (width - 1) + ":0] " : ""; }

// Comment lines at `ind`: each of `parts` starts a line, and one too long
// wraps at a space.
function comment(ind, parts) {
  var lines = [];
  parts.forEach(function (part) {
    var line = ind + "//";
    part.split(" ").forEach(function (word) {
      if (line.length > ind.length + 2 && line.length + 1 + word.length > WIDTH) {
        lines.push(line);
        line = ind + "//";
      }
      line += " " + word;
    });
    lines.push(line);
  });
  return lines;
}

// The description above the module (docs/wizards.md): `first` says what
// it is and does, then one line per point, never wrapped.
function describe(first, points) {
  return ["// " + first].concat(points.map(function (p) { return "// - " + p; }));
}

function pad(s, n) { while (s.length < n) s += " "; return s; }

// A module's ports, as Verible formats them: direction, kind, width and
// name in columns, and the comments lined up after the longest line.
// `list` is a list of [direction, kind, width, name, comment], where name
// may carry a starting value ("rx_valid = 1'b0"), and width may be a
// parameter's text, such as "WIDTH" for [WIDTH-1:0].
function ports(list) {
  // Verible pads the ranges' left sides to one width: [ 2:0] by [29:0],
  // [   AW-1:0] by [WIDTH-1:0].
  function leftOf(p) { return typeof p[2] === "number" ? String(p[2] - 1) : p[2] + "-1"; }
  var msb = 0;
  list.forEach(function (p) { if (typeof p[2] !== "number" || p[2] > 1) msb = Math.max(msb, leftOf(p).length); });
  var rows = columns(list.map(function (p, i) {
    var left = leftOf(p);
    while (left.length < msb) left = " " + left;
    return [p[0], p[1], typeof p[2] !== "number" || p[2] > 1 ? "[" + left + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
  }), "    ");
  return withComments(rows, list.map(function (p) { return p[4]; }));
}

// Lines with their comments lined up, two spaces after the longest line.
function withComments(lines, notes) {
  var at = 0;
  lines.forEach(function (l, i) { if (notes[i]) at = Math.max(at, l.length); });
  return lines.map(function (l, i) { return notes[i] ? pad(l, at) + "  // " + notes[i] : l; });
}

// The instantiation of a module, as Verible formats it: its ports' names
// aligned. `conns` is a list of [port, net], `overrides` an optional list of
// [parameter, value].
function instantiation(decls, name, conns, overrides) {
  var width = 0;
  conns.forEach(function (c) { if (c[0].length > width) width = c[0].length; });
  var lines = decls.slice();
  if (overrides && overrides.length) {
    lines.push(name + " #(");
    overrides.forEach(function (o, i) {
      lines.push("    ." + o[0] + "(" + o[1] + ")" + (i < overrides.length - 1 ? "," : ""));
    });
    lines.push(") " + name + "_i (");
  } else {
    lines.push(name + " " + name + "_i (");
  }
  conns.forEach(function (c, i) {
    lines.push("    ." + pad(c[0], width) + "(" + c[1] + ")" + (i < conns.length - 1 ? "," : ""));
  });
  lines.push(");");
  return lines.join("\n") + "\n";
}

// The instantiation of a module from its ports (as ports() takes them):
// its clock port (clk, or the one given) on the net clk, a port in fixed
// on the board net it names, and every other port on a wire named
// <module>_<port>, declared above it, which you rename or connect. A reset
// input starts tied to 0, so the module runs as it is. `overrides` sets
// the module's parameters, as instantiation() takes them.
function wiring(name, list, clock, fixed, overrides) {
  var decls = [], conns = [];
  list.forEach(function (p) {
    var port = p[3].split(" ")[0];
    if (port === (clock || "clk")) { conns.push([port, "clk"]); return; }
    if (fixed && fixed[port]) { conns.push([port, fixed[port]]); return; }
    var net = name + "_" + port;
    decls.push("wire " + range(p[2]) + net +
      (p[0] === "input" && /reset$/.test(port) ? " = 1'b0;  // 1 resets " + name : ";"));
    conns.push([port, net]);
  });
  return instantiation(decls, name, conns, overrides);
}

// Checks names given in the form: the first problem, or null.
function badName(label, value) {
  return NET.test(value) ? null : "The " + label + ", " + value + ", isn't a Verilog name.";
}

// Lines of columns, each column padded to its widest cell, as Verible
// aligns them. A row is a list of cells; empty cells take no space.
function columns(rows, ind) {
  var widths = [];
  rows.forEach(function (row) {
    row.forEach(function (cell, i) {
      if (cell !== "" && i < row.length - 1) widths[i] = Math.max(widths[i] || 0, cell.length);
    });
  });
  return rows.map(function (row) {
    var line = "";
    var last = row.length - 1;
    while (last > 0 && row[last] === "") last--;
    for (var i = 0; i <= last; i++) {
      if (widths[i] === undefined && row[i] === "") continue;
      line += i < last ? pad(row[i], widths[i] || 0) + " " : row[i];
    }
    return ind + line.replace(/\s+$/, "");
  });
}

// Lines with each run of consecutive "<=" assignments at one indentation
// lined up, as Verible lines them up.
function alignAssignments(lines) {
  var re = /^(\s*)([A-Za-z_][A-Za-z0-9_]*(?:\[[^\]]*\])?)\s*<= (.*)$/;
  var out = lines.slice();
  var i = 0;
  while (i < out.length) {
    var m = re.exec(out[i]);
    if (!m) { i++; continue; }
    var j = i, width = 0;
    while (j < out.length) {
      var n = re.exec(out[j]);
      if (!n || n[1] !== m[1]) break;
      width = Math.max(width, n[2].length);
      j++;
    }
    for (var k = i; k < j; k++) {
      var p = re.exec(out[k]);
      out[k] = p[1] + pad(p[2], width) + " <= " + p[3];
    }
    i = j;
  }
  return out;
}

// Lines with each run of consecutive declarations at one indentation
// given ranges of one width ("[ 9:0]" next to "[13:0]") when each of them
// has a range, as Verible lines them up. Verible leaves a run with a
// declaration without a range as it is.
function alignRanges(lines) {
  var decl = /^(\s*)(reg|wire)\b/;
  var re = /^(\s*)(reg|wire) \[ *(\d+):0\] (.*)$/;
  var out = lines.slice();
  var i = 0;
  while (i < out.length) {
    var m = decl.exec(out[i]);
    if (!m) { i++; continue; }
    var j = i, width = 0, all = true;
    while (j < out.length) {
      var d = decl.exec(out[j]);
      if (!d || d[1] !== m[1]) break;
      var n = re.exec(out[j]);
      if (n) width = Math.max(width, n[3].length); else all = false;
      j++;
    }
    for (var k = i; all && k < j; k++) {
      var p = re.exec(out[k]);
      var msb = p[3];
      while (msb.length < width) msb = " " + msb;
      out[k] = p[1] + p[2] + " [" + msb + ":0] " + p[4];
    }
    i = j;
  }
  return out;
}

// The text of generated lines, lined up as Verible lines them up.
function verible(lines) { return alignRanges(alignAssignments(lines)).join("\n") + "\n"; }

// ---------- Block RAM sizes (memory Wizards) ----------

// The block RAM of each FPGA, in kbit, from the vendors' datasheets: the
// first pattern that matches its part number. iCE40 UltraPlus's SPRAM isn't
// counted: a RAM is put in it only when the design asks for it by name.
var BLOCK_RAM_KBIT = [
  [/^ICE40LP384/, 0], [/^ICE40(HX|LP)1K|^ICE5LP1K/, 64], [/^ICE5LP2K/, 80],
  [/^ICE40(HX|LP)4K|^ICE5LP4K/, 80], [/^ICE40(HX|LP)8K/, 128], [/^ICE40UP3K/, 80],
  [/^ICE40UP5K/, 120],
  [/^LFE5UM?5?G?-12F/, 576], [/^LFE5UM?5?G?-25F/, 1008], [/^LFE5UM?5?G?-45F/, 1944],
  [/^LFE5UM?5?G?-85F/, 3744],
  [/^GW1NZ?-[LUZ]V1/, 72], [/^GW1N(SR)?-[LU]V4/, 180], [/^GW1NR?-[LU]V9/, 468],
  [/^GW2AR?-LV18/, 828], [/^GW5A-[LE]V25/, 1008], [/^GW5AST-LV138/, 6120],
  [/^XC7A35T/, 1800], [/^XC7A50T/, 2700], [/^XC7A100T/, 4860], [/^XC7A200T/, 13140],
  [/^XC7S25/, 1620], [/^XC7S50/, 2700], [/^XC7S75/, 3240], [/^XC7S100/, 4320],
  [/^XC7Z007S/, 1800], [/^XC7Z010/, 2160], [/^XC7Z020/, 5040], [/^XC7Z030/, 9540],
  [/^XC7Z035/, 18000], [/^XC7Z045/, 19620], [/^XC7Z100/, 27180]
];

// The FPGA's block RAM in bits, or null when it isn't known.
function blockRamBits(context) {
  var part = context.fpga.part_number || "";
  for (var i = 0; i < BLOCK_RAM_KBIT.length; i++) {
    if (BLOCK_RAM_KBIT[i][0].test(part)) return BLOCK_RAM_KBIT[i][1] * 1024;
  }
  return null;
}

// A number of bits for people: "4 kbit", "1.5 kbit", "96 bits".
function bitsText(bits) {
  return bits < 1024 ? bits + " bits" : fmt(bits / 1024, 1) + " kbit";
}

// A warning when `bits` of memory won't fit in the FPGA's block RAM, or null.
function fitWarning(context, bits) {
  var have = blockRamBits(context);
  if (have === null || bits <= have) return null;
  return "It needs " + bitsText(bits) + " of memory, and the " + context.fpga.part_number +
    " has " + bitsText(have) + " of block RAM in all, so it won't fit. Make it smaller.";
}
// The checks the RAM and ROM Wizards share: names, sizes and the data file.
function memoryChecks(params, file) {
  var bad = badName("module name", params.module_name);
  if (bad) return bad;
  if (!(params.width >= 1 && params.width <= 128 && params.width === Math.floor(params.width))) {
    return "The width must be 1 to 128 bits.";
  }
  if (!(params.depth >= 2 && params.depth === Math.floor(params.depth))) {
    return "The depth must be 2 words or more.";
  }
  if (file && !/^[A-Za-z0-9_.\/-]+$/.test(file)) {
    return "The file, " + file + ", must be a path in the project made of letters, digits, " +
      "and . _ - / only.";
  }
  return null;
}

// The declaration of `mem`, the memory's words, with its comment: one
// sentence a line (docs/wizards.md). The width and depth may be parameters'
// names (WIDTH, DEPTH).
function memoryDecl(width, depth) {
  var num = typeof depth === "number";
  return [
    "  // mem holds the words: " + depth + " of " + width + (width === 1 ? " bit" : " bits") +
      ", mem[0] to mem[" + (num ? depth - 1 : depth + " - 1") + "].",
    "  // The FPGA keeps them in its block RAM.",
    "  reg " + (typeof width === "number" ? range(width) : "[" + width + "-1:0] ") +
      "mem[0:" + (num ? depth - 1 : depth + "-1") + "];"
  ];
}

// The lines that fill `mem` at the start: the file, or zeros. In a
// simulation, every word the file doesn't give starts at 0, as on the FPGA,
// not x; a build leaves the loop out (Logix Engine defines SYNTHESIZE), since
// the FPGA's block RAM starts at 0 by itself and yosys would unroll it.
function memoryInit(params, file, aw) {
  var zeros = "for (i = 0; i < " + params.depth + "; i = i + 1) mem[i] = " + dec(0, params.width) + ";";
  if (file) {
    var binary = params.file_format === "binary";
    // A long file name may wrap its line; the other lines fit.
    return comment("  ", [
      "mem's words at the start are in the project's file " + file + ".",
      "$readmem" + (binary ? "b" : "h") + " reads them into mem, one word per line in " +
        (binary ? "binary" : "hexadecimal") + ".",
      "In a build, they go into the FPGA's block RAM."
    ]).concat([
      "`ifndef SYNTHESIZE",
      "  integer i;",
      "`endif",
      "  initial begin",
      "`ifndef SYNTHESIZE",
      "    // In a simulation, words the file leaves out start at 0, not unknown (x).",
      "    // They start at 0 on the FPGA too.",
      "    " + zeros,
      "`endif",
      "    $readmem" + (binary ? "b" : "h") + "(\"" + file + "\", mem);",
      "  end"
    ]);
  }
  return [
    "`ifndef SYNTHESIZE",
    "  // In a simulation, every word starts at 0, as it does on the FPGA.",
    "  // A build leaves this loop out: the block RAM starts at 0 by itself.",
    "  integer i;",
    "  initial " + zeros,
    "`endif"
  ];
}

// The results and warnings of a memory of `bits`.
function memoryResults(context, params, bits) {
  var results = [{ id: "bits", label: "Memory", value: bits, unit: "bits" }];
  var have = blockRamBits(context);
  var warning = fitWarning(context, bits);
  if (have) {
    results.push({ id: "share", label: "Share of the block RAM", value: Math.round(bits / have * 1000) / 10,
      unit: "%", emphasize: !!warning });
  }
  return { results: results, warnings: warning ? [warning] : [] };
}


// ---------- Sizes that may be parameters (the FIFO Wizards) ----------

// The example sizes, which the instantiation sets and the results count
// when a size is a parameter without a default: the form's defaults.
var EXAMPLE_WIDTH = 8;
var EXAMPLE_DEPTH = 16;

function isNum(x) { return typeof x === "number"; }

// range(), zero and one, for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? range(w) : "[" + w + "-1:0] "; }
function zeroOf(w) { return isNum(w) ? dec(0, w) : "'0"; }
function oneOf(w) { return isNum(w) ? dec(1, w) : w + "'(1)"; }

// The width and depth as the code uses them: each a number when it's fixed,
// or its parameter's name (WIDTH, DEPTH) when it's a parameter (width_mode
// and depth_mode: fixed, optional or required). `ex` holds the sizes the
// instantiation and the results use.
function fifoSizes(params) {
  var wMode = params.width_mode || "hard_coded", dMode = params.depth_mode || "hard_coded";
  return {
    w: wMode === "hard_coded" ? params.width : "WIDTH",
    d: dMode === "hard_coded" ? params.depth : "DEPTH",
    wMode: wMode, dMode: dMode,
    wDefault: params.width, dDefault: params.depth,
    byParam: wMode !== "hard_coded" || dMode !== "hard_coded",
    exW: params.width === undefined ? EXAMPLE_WIDTH : params.width,
    exD: params.depth === undefined ? EXAMPLE_DEPTH : params.depth
  };
}

// The description's points on the parameters, none when there are none.
function paramPoints(s, least, local) {
  var out = [];
  if (s.wMode === "optional") out.push("WIDTH, the bits in a word, is " + s.wDefault + " unless the instantiation sets it.");
  if (s.wMode === "required") out.push("WIDTH, the bits in a word, has no default: the instantiation sets it.");
  if (s.dMode === "optional") out.push("DEPTH, the words it holds, is " + s.dDefault + " unless the instantiation sets it.");
  if (s.dMode === "required") out.push("DEPTH, the words it holds, has no default: the instantiation sets it.");
  if (s.d === "DEPTH") {
    out.push("DEPTH must be a power of 2, " + least + " or more.");
    out.push(local + " follow from DEPTH.");
  }
  return out;
}

// The module's first lines: "module name (", or with its parameters,
// `locals` a list of [localparam, comment] that follow from them.
function fifoHeader(name, s, least, locals) {
  if (!s.byParam) return ["module " + name + " ("];
  var items = [];
  if (s.wMode !== "hard_coded") {
    items.push(s.wMode === "optional"
      ? ["parameter integer WIDTH = " + s.wDefault, "1 or more"]
      : ["parameter integer WIDTH", "required, 1 or more"]);
  }
  if (s.dMode !== "hard_coded") {
    items.push(s.dMode === "optional"
      ? ["parameter integer DEPTH = " + s.dDefault, "a power of 2, " + least + " or more"]
      : ["parameter integer DEPTH", "required, a power of 2, " + least + " or more"]);
  }
  if (s.d === "DEPTH") {
    locals.forEach(function (l) { items.push(["localparam integer " + l[0], l[1]]); });
  }
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The check that stops a build with a DEPTH that isn't a power of 2.
function depthCheck(s, least) {
  if (s.d !== "DEPTH") return [];
  return [
    "  // A DEPTH that isn't a power of 2, " + least + " or more, stops the build.",
    "  if (DEPTH < " + least + " || (DEPTH & (DEPTH - 1)) != 0) begin : g_depth_check",
    "    $error(\"DEPTH must be a power of 2, " + least + " or more.\");",
    "  end"
  ];
}

// The module's text, file, instantiation and results, from its lines and
// its ports with the example sizes. A size without a default is set in the
// instantiation.
function fifoCode(name, s, L, shownPorts, clock, context, params) {
  var overrides = [];
  if (s.wMode === "required") overrides.push(["WIDTH", s.exW]);
  if (s.dMode === "required") overrides.push(["DEPTH", s.exD]);
  // A size without a default has no value here (the instantiation's is only
  // an example), so the results and warnings that count it are left out.
  var unknown = s.wMode === "required" || s.dMode === "required";
  var r = unknown ? { results: [], warnings: [] } : memoryResults(context, params, s.exW * s.exD);
  if (s.byParam && !unknown) r.results[0].label = "Memory, as instantiated";
  return {
    text: verible(L), file: name + (s.byParam ? ".sv" : ".v"),
    instantiation: wiring(name, shownPorts, clock, null, overrides),
    results: r.results, warnings: r.warnings
  };
}

// The checks both FIFO Wizards share; `least` is the smallest depth. A
// size without a value (a parameter without a default) has none.
function fifoChecks(params, least) {
  var bad = badName("module name", params.module_name);
  if (bad) return bad;
  var w = params.width;
  if (w !== undefined && !(w >= 1 && w <= 128 && w === Math.floor(w))) {
    return "The width must be 1 to 128 bits.";
  }
  var d = params.depth;
  if (d !== undefined && !(d >= least && d <= 65536 && Math.pow(2, Math.round(Math.log(d) / Math.LN2)) === d)) {
    return "The depth must be a power of 2 from " + least + " to 65536, such as 16, 512 or 4096.";
  }
  return null;
}

// ---------- The FIFO Wizard (two clocks) ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var bad = fifoChecks(params, 4);
  if (bad) return { error: bad };
  var s = fifoSizes(params), w = s.w, depth = s.d;
  // a: the address's width; p: a position's, a bit more. With DEPTH a
  // parameter, they're the localparams AW and PW.
  var sym = !isNum(depth);
  var a = sym ? "AW" : bitsFor(depth - 1), p = sym ? "PW" : a + 1;
  var top = sym ? "[AW:AW-1]" : "[" + a + ":" + (a - 1) + "]";
  var rest = sym ? "[AW-2:0]" : a > 2 ? "[" + (a - 2) + ":0]" : "[0]";
  var low = sym ? "[AW-1:0]" : "[" + (a - 1) + ":0]";
  // x widened to a position's p bits.
  var widen = function (x) { return sym ? "PW'(" + x + ")" : "{" + a + "'d0, " + x + "}"; };
  // What it holds, how to write and read, the limits, the clocks, reset,
  // then the parameters, in short lines (docs/wizards.md).
  var L = describe("FIFO with two clocks: words written on write_clk come out on read_clk.", [
    "It holds up to " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
    "Words come out in the order they went in.",
    "write stores write_data at a rising edge of write_clk.",
    "read_data shows the oldest word when empty is 0 (first-word fall-through).",
    "read takes that word at a rising edge of read_clk.",
    "A write while full is ignored, and so is a read while empty.",
    "A word written shows on read_data about four read_clk cycles later.",
    "A read makes room for a write about three write_clk cycles later.",
    "So full and empty may stay on a few cycles too long, but never too short.",
    "The clocks can be any two: each side reads the other's position safely.",
    "To empty it, hold both resets at 1 together, for two slower clock cycles.",
    "Reset leaves read_data as it was: empty says there's no word."
  ].concat(paramPoints(s, 4, "AW and PW, the address's and a position's widths,")));
  L = L.concat(fifoHeader(name, s, 4, [
    ["AW = $clog2(DEPTH)", "the address's width"],
    ["PW = AW + 1", "a position's width"]
  ]));
  var portList = function (w) { return [
    ["input", "wire", 1, "write_clk", "The write side's clock"],
    ["input", "wire", 1, "write_reset", "1: empty it, with read_reset"],
    ["input", "wire", w, "write_data", "The word to store"],
    ["input", "wire", 1, "write", "1: store write_data"],
    ["output", "reg", 1, "full = 1'b0", "1: no room, write is ignored"],
    ["input", "wire", 1, "read_clk", "The read side's clock"],
    ["input", "wire", 1, "read_reset", "1: empty it, with write_reset"],
    ["output", "reg", w, "read_data = " + zeroOf(w), "The oldest word, unless empty"],
    ["output", "wire", 1, "empty", "1: nothing to read"],
    ["input", "wire", 1, "read", "1: take read_data"]
  ]; };
  L = L.concat(ports(portList(w)));
  L.push(");");
  L = L.concat(depthCheck(s, 4));
  L = L.concat(memoryDecl(w, depth));
  L.push("  // write_bin: the words written since the start.");
  L.push("  // read_bin: the words taken from mem since the start.");
  L.push("  // Each has a bit more than an address, to tell full from nothing in mem.");
  L.push("  // Their low " + a + " bits are the address in mem.");
  L.push("  // write_gray and read_gray hold the same counts in Gray code.");
  L.push("  // In Gray code, one bit changes at a time, so the other side reads it safely.");
  L.push("  reg " + rangeOf(p) + "write_bin = " + zeroOf(p) + ";");
  L.push("  reg " + rangeOf(p) + "write_gray = " + zeroOf(p) + ";");
  L.push("  reg " + rangeOf(p) + "read_bin = " + zeroOf(p) + ";");
  L.push("  reg " + rangeOf(p) + "read_gray = " + zeroOf(p) + ";");
  L.push("  // The write side's copy of read_gray, through two flip-flops on write_clk.");
  L.push("  // The first may catch it while it changes.");
  L.push("  // The second gives it a whole cycle to settle.");
  L.push("  reg " + rangeOf(p) + "read_gray_w0 = " + zeroOf(p) + ";");
  L.push("  reg " + rangeOf(p) + "read_gray_w1 = " + zeroOf(p) + ";");
  L.push("  // put: write_data goes in at this rising edge of write_clk.");
  L.push("  // That's when write is 1, and full and write_reset are 0.");
  L.push("  // full: mem's places are all taken (read_data may hold one word more).");
  L.push("  // While full, write is ignored, even when a read makes room in that cycle.");
  L.push("  // full turns off about three write_clk cycles after the read.");
  L.push("  wire put = write && !full && !write_reset;");
  L.push("  // write_bin's next value: " + widen("put") + " widens put to " + p + " bits.");
  L.push("  // (x >> 1) ^ x turns a count x into Gray code.");
  L.push("  wire " + rangeOf(p) + "write_bin_next = write_bin + " + widen("put") + ";");
  L.push("  wire " + rangeOf(p) + "write_gray_next = (write_bin_next >> 1) ^ write_bin_next;");
  L.push("  // The memory, which reset leaves as it is.");
  L.push("  always @(posedge write_clk) begin");
  L.push("    if (put) mem[write_bin" + low + "] <= write_data;");
  L.push("  end");
  L.push("  always @(posedge write_clk) begin");
  L.push("    if (write_reset) begin");
  L.push("      write_bin    <= " + zeroOf(p) + ";");
  L.push("      write_gray   <= " + zeroOf(p) + ";");
  L.push("      read_gray_w0 <= " + zeroOf(p) + ";");
  L.push("      read_gray_w1 <= " + zeroOf(p) + ";");
  L.push("      full         <= 1'b0;");
  L.push("    end else begin");
  L.push("      write_bin    <= write_bin_next;");
  L.push("      write_gray   <= write_gray_next;");
  L.push("      read_gray_w0 <= read_gray;");
  L.push("      read_gray_w1 <= read_gray_w0;");
  L.push("      // Full: the write side is a whole lap ahead of the read side.");
  L.push("      // In Gray code, that's the top two bits inverted and the others equal.");
  L.push("      full         <= write_gray_next == {~read_gray_w1" + top + ", read_gray_w1" + rest + "};");
  L.push("    end");
  L.push("  end");
  L.push("  // The read side's copy of write_gray, through two flip-flops on read_clk.");
  L.push("  reg " + rangeOf(p) + "write_gray_r0 = " + zeroOf(p) + ";");
  L.push("  reg " + rangeOf(p) + "write_gray_r1 = " + zeroOf(p) + ";");
  L.push("  // 1 while mem holds words that read_data hasn't taken.");
  L.push("  // That's when read_bin, after this cycle's load, is behind write_bin.");
  L.push("  reg words = 1'b0;");
  L.push("  // 1 while read_data holds a word, the oldest; empty is its opposite.");
  L.push("  reg read_valid = 1'b0;");
  L.push("  // take: read_data's word goes out at this rising edge of read_clk.");
  L.push("  // That's when read is 1, and empty and read_reset are 0.");
  L.push("  // While empty, read is ignored, even when a word is written in that cycle.");
  L.push("  // The word shows on read_data about four read_clk cycles after the write.");
  L.push("  wire take = read && read_valid && !read_reset;");
  L.push("  // load: read_data takes the next word from mem at this edge.");
  L.push("  // It does when read_data is free or being taken, and mem holds a word.");
  L.push("  wire load = (!read_valid || take) && words && !read_reset;");
  L.push("  wire " + rangeOf(p) + "read_bin_next = read_bin + " + widen("load") + ";");
  L.push("  wire " + rangeOf(p) + "read_gray_next = (read_bin_next >> 1) ^ read_bin_next;");
  L.push("  assign empty = !read_valid;");
  L.push("  // read_data, which reset leaves as it is.");
  L.push("  always @(posedge read_clk) begin");
  L.push("    if (load) read_data <= mem[read_bin" + low + "];");
  L.push("  end");
  L.push("  always @(posedge read_clk) begin");
  L.push("    if (read_reset) begin");
  L.push("      read_valid    <= 1'b0;");
  L.push("      read_bin      <= " + zeroOf(p) + ";");
  L.push("      read_gray     <= " + zeroOf(p) + ";");
  L.push("      write_gray_r0 <= " + zeroOf(p) + ";");
  L.push("      write_gray_r1 <= " + zeroOf(p) + ";");
  L.push("      words         <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (load) read_valid <= 1'b1;");
  L.push("      else if (take) read_valid <= 1'b0;");
  L.push("      read_bin      <= read_bin_next;");
  L.push("      read_gray     <= read_gray_next;");
  L.push("      write_gray_r0 <= write_gray;");
  L.push("      write_gray_r1 <= write_gray_r0;");
  L.push("      words         <= read_gray_next != write_gray_r1;");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");

  var out = fifoCode(name, s, L, portList(s.exW), "write_clk", context, params);
  // A name that says its size, such as fifo_dual_clock_8x16 (width x depth),
  // when both are fixed.
  out.module_name = s.byParam ? "fifo_dual_clock" : "fifo_dual_clock_" + w + "x" + depth;
  return out;
}
