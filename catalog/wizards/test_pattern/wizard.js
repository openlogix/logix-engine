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
// ---------- The Test Pattern Wizard ----------

// Maximal-length taps of an n-bit LFSR, its bits numbered from 1 (n is the
// first): with XNOR feedback it goes through every value but all 1s, and
// starts at 0.
var TAPS = {
  2: [2, 1], 3: [3, 2], 4: [4, 3], 5: [5, 3], 6: [6, 5], 7: [7, 6], 8: [8, 6, 5, 4],
  9: [9, 5], 10: [10, 7], 11: [11, 9], 12: [12, 6, 4, 1], 13: [13, 4, 3, 1],
  14: [14, 5, 3, 1], 15: [15, 14], 16: [16, 15, 13, 4], 17: [17, 14], 18: [18, 11],
  19: [19, 6, 2, 1], 20: [20, 17], 21: [21, 19], 22: [22, 21], 23: [23, 18],
  24: [24, 23, 22, 17], 25: [25, 22], 26: [26, 6, 2, 1], 27: [27, 5, 2, 1],
  28: [28, 25], 29: [29, 27], 30: [30, 6, 4, 1], 31: [31, 28], 32: [32, 22, 2, 1],
  33: [33, 20], 34: [34, 27, 2, 1], 35: [35, 33], 36: [36, 25], 37: [37, 5, 4, 3, 2, 1],
  38: [38, 6, 5, 1], 39: [39, 35], 40: [40, 38, 21, 19], 41: [41, 38],
  42: [42, 41, 20, 19], 43: [43, 42, 38, 37], 44: [44, 43, 18, 17],
  45: [45, 44, 42, 41], 46: [46, 45, 26, 25], 47: [47, 42], 48: [48, 47, 21, 20],
  49: [49, 40], 50: [50, 49, 24, 23], 51: [51, 50, 36, 35], 52: [52, 49],
  53: [53, 52, 38, 37], 54: [54, 53, 18, 17], 55: [55, 31], 56: [56, 55, 35, 34],
  57: [57, 50], 58: [58, 39], 59: [59, 58, 38, 37], 60: [60, 59],
  61: [61, 60, 46, 45], 62: [62, 61, 6, 5], 63: [63, 62], 64: [64, 63, 61, 60]
};

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var w = params.bits;
  if (!(w >= 2 && w <= 64 && w === Math.floor(w))) {
    return { error: "The values have 2 to 64 bits. Choose a number in that range." };
  }
  var lfsr = params.pattern === "lfsr";
  var gen = params.parts !== "checker";
  var chk = params.parts !== "generator";
  var top = w - 1;
  var values = lfsr ? (w <= 53 ? Math.pow(2, w) - 1 : "2^" + w + " - 1") :
    (w <= 53 ? Math.pow(2, w) : "2^" + w);
  var what = gen && chk ? "a generator and a checker" : gen ? "a generator" : "a checker";
  // "an 8-bit", "a 16-bit": the article follows how the number is said.
  var article = /^(8|11|18|8\d)$/.test(String(w)) ? "an " : "a ";
  var L = describe("Test pattern: " + what + " of " + article + w + "-bit " +
    (lfsr ? "pseudo-random pattern." : "count."), [
    lfsr ? "It's an LFSR, which goes through every value but all 1s, then repeats." :
      "It goes through every value, then repeats."
  ].concat(chk ? [
    "The checker takes the first value it gets as its start.",
    "Then it expects each value to follow the one before.",
    "A wrong value counts twice: itself, and the value after it.",
    "The checker then carries on from the wrong value."
  ] : []).concat([
    "While reset is 1, it stops and goes back to its start, as at power-up."
  ]).concat(gen ? ["At its start, pattern is 0."] : []).concat(chk ? [
    "At its start, the checker has no errors and no value to follow."
  ] : []));

  var p = [
    ["input", "wire", 1, "clk", "The clock"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"]
  ];
  if (gen) {
    p.push(["input", "wire", 1, "step", "1: move to the next value"]);
    p.push(["output", "reg", w, "pattern = " + dec(0, w), "The pattern's value"]);
  }
  if (chk) {
    p.push(["input", "wire", 1, "check_valid", "1: check check_data"]);
    p.push(["input", "wire", w, "check_data", "The value to check"]);
    p.push(["output", "reg", 1, "checking = 1'b0", "1 once it has a value to follow"]);
    p.push(["output", "reg", 1, "mismatch = 1'b0", "1 for a cycle after a wrong value"]);
    p.push(["output", "reg", 16, "errors = 16'd0", "Wrong values, up to 65535"]);
  }
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  var bitList = function (list) {
    return list.slice(0, -1).join(", ") + " and " + list[list.length - 1];
  };
  L = L.concat(comment("  ", lfsr ? [
    "next(v) is the value that follows v in the pattern.",
    "{v[" + (top - 1) + ":0], b} moves v's bits up one place and puts b in bit 0.",
    "b is the XNOR (~^) of bits " + bitList(TAPS[w].map(function (t) { return String(t - 1); })) + ".",
    "It's 1 when an even number of them are 1."
  ] : [
    "next(v) is the value that follows v: v + 1.",
    "After all 1s it's 0, since the sum keeps only " + w + " bits."
  ]));
  L.push("  function " + range(w).trim() + " next;");
  L.push("    input " + range(w).trim() + " v;");
  if (lfsr) {
    var taps = TAPS[w].map(function (t) { return "v[" + (t - 1) + "]"; });
    var fb = taps.length === 2 ? taps[0] + " ~^ " + taps[1] : "~^{" + taps.join(", ") + "}";
    L.push("    next = {v[" + (top - 1) + ":0], " + fb + "};");
  } else {
    L.push("    next = v + " + dec(1, w) + ";");
  }
  L.push("  endfunction");
  if (gen) {
    L.push("");
    L = L.concat(comment("  ", [
      "pattern holds the generator's value, 0 at the start and on reset.",
      "At each rising edge of clk where step is 1, it moves to the next value."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) pattern <= " + dec(0, w) + ";");
    L.push("    else if (step) pattern <= next(pattern);");
    L.push("  end");
  }
  if (chk) {
    L.push("");
    L.push("  reg " + range(w) + "last = " + dec(0, w) + ";  // The value checked last");
    L = L.concat(comment("  ", [
      "At each rising edge of clk where check_valid is 1, it checks check_data.",
      "It keeps check_data in last, as the value to follow.",
      "checking turns 1, until a reset.",
      "From the second value on, a value other than next(last) sets mismatch.",
      "It also adds 1 to errors, which stops at 65535.",
      "mismatch <= 1'b0 comes first: the last assignment in a cycle wins.",
      "So mismatch is 0 in every cycle where the lines after it don't set it."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    mismatch <= 1'b0;");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, with no value to follow and no errors.");
    L.push("      checking <= 1'b0;");
    L.push("      last <= " + dec(0, w) + ";");
    L.push("      errors <= 16'd0;");
    L.push("    end else if (check_valid) begin");
    L.push("      checking <= 1'b1;");
    L.push("      last     <= check_data;");
    L.push("      if (checking && check_data != next(last)) begin");
    L.push("        mismatch <= 1'b1;");
    L.push("        if (errors != 16'd65535) errors <= errors + 16'd1;");
    L.push("      end");
    L.push("    end");
    L.push("  end");
  }
  L.push("endmodule");

  return {
    text: verible(L), file: name + ".v", instantiation: wiring(name, p),
    results: [{ id: "values", label: "Values before it repeats", value: values }],
    // The name that says the values, such as test_lfsr_8bit or test_count_16bit_check.
    module_name: "test_" + params.pattern + "_" + w + "bit" +
      (gen && chk ? "" : gen ? "_gen" : "_check")
  };
}
