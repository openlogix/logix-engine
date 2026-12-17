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
// A size without a value (a parameter without a default) has none.
function memoryChecks(params, file) {
  var bad = badName("module name", params.module_name);
  if (bad) return bad;
  var w = params.width, d = params.depth;
  if (w !== undefined && !(w >= 1 && w <= 128 && w === Math.floor(w))) {
    return "The width must be 1 to 128 bits.";
  }
  if (d !== undefined && !(d >= 2 && d === Math.floor(d))) {
    return "The depth must be 2 words or more.";
  }
  if (file && !/^[A-Za-z0-9_.\/-]+$/.test(file)) {
    return "The file, " + file + ", must be a path in the project made of letters, digits, " +
      "and . _ - / only.";
  }
  return null;
}

// The declaration of `mem`, the memory's words, with its comment: one
// sentence a line (docs/wizards.md). The width and depth may be
// parameters' names (WIDTH, DEPTH).
function memoryDecl(width, depth) {
  var bits = isNum(width) ? width + (width > 1 ? " bits" : " bit") : width + " bits";
  var lastWord = isNum(depth) ? String(depth - 1) : depth + " - 1";
  var lastIndex = isNum(depth) ? String(depth - 1) : depth + "-1";
  return [
    "  // mem holds the words: " + depth + " of " + bits + ", mem[0] to mem[" + lastWord + "].",
    "  // The FPGA keeps them in its block RAM.",
    "  reg " + rangeOf(width) + "mem[0:" + lastIndex + "];"
  ];
}

// The lines that fill `mem` at the start: the file, or zeros. In a
// simulation, every word the file doesn't give starts at 0, as on the FPGA,
// not x; a build leaves the loop out (Logix Engine defines SYNTHESIZE), since
// the FPGA's block RAM starts at 0 by itself and yosys would unroll it.
function memoryInit(params, file, aw) {
  var zeros = "for (i = 0; i < " + params.depth + "; i = i + 1) mem[i] = " +
    zeroOf(params.width) + ";";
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

// The sizes a parameter without a default gets in the instantiation, and
// the results with them.
var EXAMPLE_WIDTH = 8, EXAMPLE_DEPTH = 256;

function isNum(x) { return typeof x === "number"; }

// range() and zero, for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? range(w) : "[" + w + "-1:0] "; }
function zeroOf(w) { return isNum(w) ? dec(0, w) : "'0"; }

// The memory's size as the code writes it: the width and depth, each a
// number when it's fixed, or its parameter's name (WIDTH, DEPTH) when it's
// a parameter (width_mode and depth_mode: fixed, optional or required); AW,
// the address's width, follows from DEPTH. `exW` and `exD` are the sizes
// the instantiation and the results use.
function memorySize(params) {
  var wMode = params.width_mode || "hard_coded", dMode = params.depth_mode || "hard_coded";
  var w = wMode === "hard_coded" ? params.width : "WIDTH";
  var depth = dMode === "hard_coded" ? params.depth : "DEPTH";
  return {
    w: w, depth: depth, aw: isNum(depth) ? bitsFor(depth - 1) : "AW", zero: zeroOf(w),
    wMode: wMode, dMode: dMode,
    wDefault: params.width, dDefault: params.depth,
    byParam: wMode !== "hard_coded" || dMode !== "hard_coded",
    exW: params.width === undefined ? EXAMPLE_WIDTH : params.width,
    exD: params.depth === undefined ? EXAMPLE_DEPTH : params.depth
  };
}

// The usage points every memory shares: its words at the start, the
// addresses it has. `addr` names its address input(s); `writable` says
// whether its words can change after the start.
function memoryPoints(s, file, binary, addr, writable) {
  var pts = [];
  if (file) {
    pts.push("Its words" + (writable ? " at the start" : "") + " come from " + file + ".");
    pts.push("The file has a word per line in " + (binary ? "binary" : "hexadecimal") +
      ", mem[0] first.");
    pts.push("Words the file leaves out start at 0.");
  } else {
    pts.push("Every word starts at 0.");
  }
  if (!isNum(s.depth)) {
    pts.push("Keep " + addr + " below DEPTH, unless DEPTH is a power of two.");
  } else if ((s.depth & (s.depth - 1)) !== 0) {
    pts.push("Keep " + addr + " below " + s.depth + ": the others aren't words.");
  }
  return pts;
}

// The module's first lines: its description (`first` and `points`, with
// the parameters' points after them) and the module's start, with its
// parameters when it has some.
function memoryStart(name, s, first, points) {
  var pp = [];
  if (s.wMode === "optional") pp.push("WIDTH, the bits in a word, is " + s.wDefault + " unless the instantiation sets it.");
  if (s.wMode === "required") pp.push("WIDTH, the bits in a word, has no default: the instantiation sets it.");
  if (s.dMode === "optional") pp.push("DEPTH, the words it holds, is " + s.dDefault + " unless the instantiation sets it.");
  if (s.dMode === "required") pp.push("DEPTH, the words it holds, has no default: the instantiation sets it.");
  if (s.depth === "DEPTH") pp.push("AW, the address's width, follows from DEPTH.");
  var L = describe(first, points.concat(pp));
  if (!s.byParam) {
    L.push("module " + name + " (");
    return L;
  }
  var items = [];
  if (s.wMode !== "hard_coded") {
    items.push(s.wMode === "optional" ? ["parameter integer WIDTH = " + s.wDefault, "1 or more"] :
      ["parameter integer WIDTH", "required, 1 or more"]);
  }
  if (s.dMode !== "hard_coded") {
    items.push(s.dMode === "optional" ? ["parameter integer DEPTH = " + s.dDefault, "2 or more"] :
      ["parameter integer DEPTH", "required, 2 or more"]);
    items.push(["localparam integer AW = $clog2(DEPTH)", "the address's width"]);
  }
  L.push("module " + name + " #(");
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The checks that stop a build with a WIDTH or DEPTH the Wizard wouldn't
// take, right after the ports.
function memorySizeChecks(s) {
  var L = [];
  if (s.w === "WIDTH") {
    L.push("  // A WIDTH below 1 stops the build.");
    L.push("  if (WIDTH < 1) begin : g_width_check");
    L.push("    $error(\"WIDTH must be 1 or more.\");");
    L.push("  end");
  }
  if (s.depth === "DEPTH") {
    L.push("  // A DEPTH below 2 stops the build.");
    L.push("  if (DEPTH < 2) begin : g_depth_check");
    L.push("    $error(\"DEPTH must be 2 or more.\");");
    L.push("  end");
  }
  return L;
}

// The module's text, file, instantiation, results and warnings, from its
// lines and ports. A size without a default is set in the instantiation,
// and the results are for the instantiation's sizes.
function memoryCode(name, s, L, p, context, params, clock) {
  // The nets of the instantiation have the example sizes.
  var exAw = bitsFor(s.exD - 1);
  var shown = p.map(function (q) {
    var width = q[2] === "WIDTH" ? s.exW : q[2] === "AW" ? exAw : q[2];
    return [q[0], q[1], width, q[3], q[4]];
  });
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
    instantiation: wiring(name, shown, clock, null, overrides),
    results: r.results, warnings: r.warnings
  };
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


// ---------- The RAM Wizard ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var file = params.init_file ? params.init_file.trim() : "";
  var bad = memoryChecks(params, file);
  if (bad) return { error: bad };
  var s = memorySize(params);
  var w = s.w, depth = s.depth, aw = s.aw;
  var dual = params.ports === "dual";
  var two = dual && params.clocks === "two";
  var kind;
  if (!dual) kind = "One port, which writes or reads.";
  else if (two) kind = "A write port and a read port, each on a clock of its own.";
  else kind = "A write port and a read port, on the same clock.";
  // What it is, how to write and read, then what it starts with and the
  // limits, in short lines (docs/wizards.md).
  var points = [kind];
  if (!dual) {
    points.push("write stores write_data at addr, at a rising edge of clk.");
    points.push("read_data shows addr's word after the next rising edge of clk.");
    points.push("While writing, it shows the word as it was before the write.");
  } else {
    points.push("write stores write_data at write_addr, at a rising edge of " +
      (two ? "write_clk." : "clk."));
    points.push("read_data shows read_addr's word after the next rising edge of " +
      (two ? "read_clk." : "clk."));
    if (two) points.push("A word read while it's written may show the old or the new word.");
    else points.push("A word read while it's written shows as it was before the write.");
  }
  points = points.concat(memoryPoints(s, file, params.file_format === "binary",
    dual ? "write_addr and read_addr" : "addr", true));
  points.push("It has no reset input: its words change only by writing.");
  var L = memoryStart(name, s, "RAM: " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
    points);
  var p;
  if (!dual) {
    p = [
      ["input", "wire", 1, "clk", "Acts on its rising edges"],
      ["input", "wire", aw, "addr", "The word written or read"],
      ["input", "wire", 1, "write", "1: write write_data at addr"],
      ["input", "wire", w, "write_data", "The word to write"],
      ["output", "reg", w, "read_data = " + s.zero, "The word at addr, a cycle later"]
    ];
  } else {
    if (two) p = [["input", "wire", 1, "write_clk", "The write port's clock"]];
    else p = [["input", "wire", 1, "clk", "Acts on its rising edges"]];
    p.push(["input", "wire", 1, "write", "1: write write_data"]);
    p.push(["input", "wire", aw, "write_addr", "The word written"]);
    p.push(["input", "wire", w, "write_data", "The word to write"]);
    if (two) p.push(["input", "wire", 1, "read_clk", "The read port's clock"]);
    p.push(["input", "wire", aw, "read_addr", "The word read"]);
    p.push(["output", "reg", w, "read_data = " + s.zero, "read_addr's word, a cycle later"]);
  }
  L = L.concat(ports(p));
  L.push(");");
  L = L.concat(memorySizeChecks(s));
  L = L.concat(memoryDecl(w, depth));
  L = L.concat(memoryInit({ width: w, depth: depth, file_format: params.file_format }, file, aw));
  if (!dual) {
    L.push("  // On each rising edge of clk, a write stores write_data at addr.");
    L.push("  // read_data gets addr's word as it was before the write.");
    L.push("  always @(posedge clk) begin");
    L.push("    if (write) mem[addr] <= write_data;");
    L.push("    read_data <= mem[addr];");
    L.push("  end");
  } else {
    L.push("  // The write port: a write stores write_data at write_addr.");
    L.push("  always @(posedge " + (two ? "write_clk" : "clk") + ") begin");
    L.push("    if (write) mem[write_addr] <= write_data;");
    L.push("  end");
    L.push("  // The read port: read_data gets read_addr's word on each rising edge.");
    if (!two) {
      L.push("  // A word written in the same cycle reads as it was before the write.");
    }
    L.push("  always @(posedge " + (two ? "read_clk" : "clk") + ") begin");
    L.push("    read_data <= mem[read_addr];");
    L.push("  end");
  }
  L.push("endmodule");

  var code = memoryCode(name, s, L, p, context, params, two ? "write_clk" : "clk");
  // A name that says its size, such as ram_8x256 (width x depth); one
  // module with parameters is just ram.
  code.module_name = s.byParam ? "ram" : "ram_" + w + "x" + depth;
  return code;
}
