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
// may carry a starting value ("rx_valid = 1'b0").
function ports(list) {
  // Verible pads the ranges' left numbers to one width: [ 2:0] by [29:0].
  var msb = 0;
  // A width may also be a parameter's name, such as W: [W-1:0].
  var wide = function (p) { return typeof p[2] === "string" || p[2] > 1; };
  var left = function (p) { return typeof p[2] === "string" ? p[2] + "-1" : String(p[2] - 1); };
  list.forEach(function (p) { if (wide(p)) msb = Math.max(msb, left(p).length); });
  var rows = columns(list.map(function (p, i) {
    var l = left(p);
    while (l.length < msb) l = " " + l;
    return [p[0], p[1], wide(p) ? "[" + l + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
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
// aligned. `conns` is a list of [port, net].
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
// input starts tied to 0, so the module runs as it is.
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

// ---------- The Reset Generator Wizard ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

var MAX_CLOCKS = 100000000;

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  // PERIOD, as a parameter, sets the reset's length where the module is
  // instantiated; a required one shows 16 there.
  var mode = params.period_mode || "hard_coded";
  var byParam = mode !== "hard_coded";
  var n = mode === "required" ? 16 : params.period;
  if (!(n >= 1 && n <= MAX_CLOCKS && n === Math.floor(n))) {
    return {
      error: "The reset lasts 1 to " + MAX_CLOCKS + " cycles of the clock. " +
        "Choose a whole number of clocks for the period in that range."
    };
  }
  var w = byParam ? "W" : bitsFor(n);
  var last = byParam ? "W'(PERIOD)" : dec(n, w);
  var said = byParam ? "PERIOD" : n;
  var cycles = function (k) { return k + (k === 1 ? " cycle" : " cycles"); };
  // What it does, how to use it, then its power-up, in short lines
  // (docs/wizards.md). It has no reset input: it's the reset's source.
  var L = describe("Power-on reset: reset is 1 while the design starts, then 0.", [
    "After power-up, reset is 1 for " + (byParam ? "PERIOD cycles" : cycles(n)) + " of clk, then 0."
  ].concat(mode === "optional" ? [
    "PERIOD, the reset's cycles, is " + n + " unless the instantiation sets it."
  ] : mode === "required" ? [
    "PERIOD, the reset's cycles, has no default: the instantiation sets it."
  ] : []).concat(byParam ? ["PERIOD must be 1 to " + MAX_CLOCKS + "."] : []).concat([
    "Wire reset to every module's reset input and to your own logic.",
    "It comes from a register, so all it resets leaves reset in the same cycle.",
    "Before clk's first edge, reset is 0, like every register."
  ]));
  var p = [
    ["input", "wire", 1, "clk", "The clock of the logic it resets"],
    ["output", "reg", 1, "reset = 1'b0", "1 while resetting"]
  ];
  if (mode === "optional") {
    L.push("module " + name + " #(");
    L.push("    parameter integer PERIOD = " + n + "  // cycles, 1 to " + MAX_CLOCKS);
    L.push(") (");
  } else if (mode === "required") {
    L.push("module " + name + " #(");
    L.push("    parameter integer PERIOD  // required, cycles, 1 to " + MAX_CLOCKS);
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L.push("  // A PERIOD outside 1 to " + MAX_CLOCKS + " stops the build.");
    L.push("  if (PERIOD < 1 || PERIOD > " + MAX_CLOCKS + ") begin : g_period_check");
    L.push("    $error(\"PERIOD must be 1 to " + MAX_CLOCKS + ".\");");
    L.push("  end");
    L.push("  localparam integer W = $clog2(PERIOD + 1);  // count's width in bits");
  }
  L = L.concat(comment("  ", [
    "count counts the cycles of the reset, from 0.",
    "It stays at " + said + " once the reset is over."
  ]));
  L.push("  reg " + (byParam ? "[W-1:0] " : range(w)) + "count = " + (byParam ? "'0" : dec(0, w)) + ";");
  L = L.concat(comment("  ", [
    "reset is 1 until count reaches " + said + ".",
    "Like every register, it starts at 0, so it rises at the first clock edge.",
    "That's before any other register has changed."
  ]));
  L.push("  always @(posedge clk) begin");
  L.push("    if (count != " + last + ") count <= count + " + (byParam ? "W'(1)" : dec(1, w)) + ";");
  L.push("    reset <= count != " + last + ";");
  L.push("  end");
  L.push("endmodule");
  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, mode === "required" ? [["PERIOD", n]] : null),
    // A period without a default has no value here (the instantiation's is
    // only an example), so it isn't given as a result.
    results: mode === "required" ? [] : [{ id: "cycles", label: byParam ? "Reset, as instantiated" : "Reset", value: n, unit: "cycles" }],
    // A name that says its period, such as reset_gen_16.
    module_name: byParam ? "reset_gen" : "reset_gen_" + n
  };
}
