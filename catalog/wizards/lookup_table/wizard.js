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

// The description above the module (docs/wizards.md): `first` says what
// it is and does, then one line per point, never wrapped.
function describe(first, points) {
  return ["// " + first].concat(points.map(function (p) { return "// - " + p; }));
}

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

function pad(s, n) { while (s.length < n) s += " "; return s; }

// A module's ports, as Verible formats them: direction, kind, width and
// name in columns, and the comments lined up after the longest line.
// `list` is a list of [direction, kind, width, name, comment], where name
// may carry a starting value ("rx_valid = 1'b0").
function ports(list) {
  // Verible pads the ranges' left numbers to one width: [ 2:0] by [29:0].
  var msb = 0;
  list.forEach(function (p) { if (p[2] > 1) msb = Math.max(msb, String(p[2] - 1).length); });
  var rows = columns(list.map(function (p, i) {
    var left = String(p[2] - 1);
    while (left.length < msb) left = " " + left;
    return [p[0], p[1], p[2] > 1 ? "[" + left + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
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
function instantiation(decls, name, conns) {
  var width = 0;
  conns.forEach(function (c) { if (c[0].length > width) width = c[0].length; });
  var lines = decls.slice();
  lines.push(name + " " + name + "_i (");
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
function wiring(name, list, clock, fixed) {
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
  return instantiation(decls, name, conns);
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

// ---------- The Lookup Table Wizard ----------

function available(context) { return null; }

function defaults(context) { return {}; }

var LABELS = { gamma: "Gamma", sine: "Sine", cosine: "Cosine", log: "Log", exp: "Exp" };

// The function's table: f(x) for x from 0 to n - 1, as whole numbers,
// with its formula (`says`, before rounding) and what more it needs said
// (`notes`), in words.
function table(fn, g, a, b, signed) {
  var n = Math.pow(2, a), m = Math.pow(2, b) - 1, half = Math.pow(2, b - 1);
  var f, says, notes = [];
  if (fn === "gamma") {
    f = function (x) { return Math.round(m * Math.pow(x / (n - 1), g)); };
    says = "y = " + m + " * (x / " + (n - 1) + ") ^ " + fmt(g, 6);
  } else if (fn === "sine" || fn === "cosine") {
    var trig = fn === "sine" ? Math.sin : Math.cos;
    var mid = signed ? 0 : half;
    f = function (x) { return mid + Math.round((half - 1) * trig(2 * Math.PI * x / n)); };
    says = "y = " + (signed ? "" : half + " + ") + (half - 1) + " * " + (fn === "sine" ? "sin" : "cos") +
      "(2 * pi * x / " + n + ")";
    notes = ["That's one period over the " + n + " values of x."];
  } else if (fn === "log") {
    f = function (x) { return Math.round(m * Math.log2(1 + x) / a); };
    says = "y = " + m + " * log2(1 + x) / " + a;
  } else {
    f = function (x) { return Math.round(m * (Math.pow(2, a * x / (n - 1)) - 1) / (n - 1)); };
    says = "y = " + m + " * (2 ^ (" + a + " * x / " + (n - 1) + ") - 1) / " + (n - 1);
    notes = ["It's the inverse of a log."];
  }
  var values = [];
  for (var x = 0; x < n; x++) values.push(f(x));
  return { values: values, says: says, notes: notes };
}

// A value of the table, sized and in decimal, negative ones too.
function entry(v, b, signed) {
  if (!signed) return dec(v, b);
  return (v < 0 ? "-" : "") + b + "'sd" + Math.abs(v);
}

// The name that says the values, such as gamma_8bit or sine_8_to_12.
function suggestName(fn, g, a, b, signed) {
  var name = fn;
  if (fn === "gamma" && g !== 2.2) name += "_" + fmt(g, 6).replace(".", "_");
  name += a === b ? "_" + a + "bit" : "_" + a + "_to_" + b;
  if (signed) name += "_signed";
  return name;
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var fn = params["function"];
  var g = params.gamma === undefined ? 2.2 : params.gamma;
  var a = params.input_bits, b = params.output_bits;
  var signed = (fn === "sine" || fn === "cosine") && params.output === "signed";
  if (!(a >= 2 && a <= 10 && a === Math.floor(a))) {
    return { error: "The input has " + a + " bits. Choose a whole number from 2 to 10." };
  }
  if (!(b >= 2 && b <= 16 && b === Math.floor(b))) {
    return { error: "The output has " + b + " bits. Choose a whole number from 2 to 16." };
  }
  if (fn === "gamma" && !(g >= 0.1 && g <= 10)) {
    return { error: "The exponent is " + g + ". Choose one from 0.1 to 10." };
  }
  var n = Math.pow(2, a);
  var t = table(fn, g, a, b, signed);
  var lo = Math.min.apply(null, t.values), hi = Math.max.apply(null, t.values);
  var range = lo + " to " + hi;
  // What it computes, how to use it, then what reset and power-up do, in
  // short lines (docs/wizards.md).
  var L = describe(LABELS[fn] + ": " + t.says + ", for x from 0 to " + (n - 1) + ".",
    t.notes.concat(["y is rounded to the nearest whole number."]).concat(fn === "gamma" ? [
      "It makes brightness steps look even to the eye.",
      "Give it the brightness you want, and drive the LED with y."
    ] : []).concat([
      "y follows x one clk cycle later.",
      "So delay anything that goes with x by one clk cycle too.",
      "y is 0 at power-up and while reset is 1.",
      "The values are fixed when the FPGA starts: they can't change while it runs."
    ]));
  L.push("module " + name + " (");
  var portList = [
    ["input", "wire", 1, "clk", "The clock"],
    ["input", "wire", 1, "reset", "1: y back to 0"],
    ["input", "wire", a, "x", "0 to " + (n - 1)],
    ["output", signed ? "reg signed" : "reg", b, "y = " + (signed ? b + "'sd0" : dec(0, b)),
      range + ", a cycle after x"]
  ];
  L = L.concat(ports(portList));
  L.push(");");
  L = L.concat(comment("  ", [
    "values holds y for every x.",
    "The initial block fills it as the FPGA starts.",
    "A build makes it a memory or logic."
  ]));
  L.push("  reg " + (signed ? "signed " : "") + "[" + (b - 1) + ":0] values[0:" + (n - 1) + "];");
  L.push("  initial begin");
  var w = 12 + String(n - 1).length;
  t.values.forEach(function (v, x) {
    L.push(pad("    values[" + x + "]", w) + " = " + entry(v, b, signed) + ";");
  });
  L.push("  end");
  L = L.concat(comment("  ", [
    "At each rising edge of clk, y takes the value for x.",
    "On reset, y goes back to 0, as at the start.",
    "values stays as it is."
  ]));
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) y <= " + (signed ? b + "'sd0" : dec(0, b)) + ";");
  L.push("    else y <= values[x];");
  L.push("  end");
  L.push("endmodule");
  var zeros = 0;
  while (zeros < n && t.values[zeros] === 0) zeros++;
  var out = {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, portList),
    module_name: suggestName(fn, g, a, b, signed),
    results: [
      { id: "entries", label: "Values", value: n },
      { id: "memory_bits", label: "Memory", value: n * b, unit: "bits" },
      { id: "range", label: "Output", value: range }
    ]
  };
  if (fn === "gamma" && zeros > 1) {
    out.warnings = ["x from 0 to " + (zeros - 1) + " all give 0: use more output bits to " +
      "keep the dim end apart."];
  }
  return out;
}
