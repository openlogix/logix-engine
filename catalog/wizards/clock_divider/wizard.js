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
// aligned. `conns` is a list of [port, net]; `overrides`, optional, a list
// of [parameter, value].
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
// input starts tied to 0, so the module runs as it is. `overrides`,
// optional, sets the module's parameters ([parameter, value]).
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

// ---------- The Clock Divider Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

// A frequency for people, in Hz, kHz or MHz.
function freqText(hz) {
  if (hz >= 1e6) return fmt(hz / 1e6, 6) + " MHz";
  if (hz >= 1e3) return fmt(hz / 1e3, 6) + " kHz";
  return fmt(hz, 6) + " Hz";
}

// A frequency in a module name: 1khz, 2_5mhz, 0_5hz.
function freqName(hz) {
  return freqText(hz).replace(" ", "").replace(".", "_").toLowerCase();
}

// The module name for these values (docs/wizards.md, Generic and specific
// modules): the plain name for the generic module, otherwise the name with
// what it divides to, or by.
function suggestedName(params) {
  if (params.divide_by === "parameter") return "clock_divider";
  if (params.divide_by === "number") return "clock_divider_div" + params.divisor;
  return "clock_divider_" + freqName(params.frequency_hz);
}

function run(params, context) {
  var name = params.module_name;
  var enable = params.output === "enable";
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  // Parameter: the number is the module's DIVISOR, set where it's
  // instantiated. DIVISOR has no default, so an instantiation without it is
  // an error; that's SystemVerilog, so the module's file is .sv.
  var byParam = params.divide_by === "parameter";
  var byNumber = params.divide_by === "number" || byParam;
  // Dividing by a number needs no frequencies: the code then says none.
  var clockHz = byNumber ? null : params.clock_mhz * 1e6;
  var divide;
  if (byParam) {
    // No Number field: the instantiation shows an example DIVISOR, to set.
    divide = 1000;
  } else if (byNumber) {
    divide = params.divisor;
    if (divide !== Math.floor(divide)) {
      return { error: "The number must be a whole number, such as " + Math.round(divide) + "." };
    }
  } else {
    divide = Math.round(clockHz / params.frequency_hz);
  }
  if (byNumber && divide < 2) return { error: "The number must be 2 or more." };
  var wanted = params.frequency_hz;
  var most = clockHz / 2;
  if (divide < 2) {
    return {
      error: "A " + fmt(params.clock_mhz, 6) + " MHz clock can be divided to " + freqText(most) +
        " at most. Lower the frequency."
    };
  }
  if (divide > 4294967296) {
    return {
      error: "The frequency is too low. The clock can be divided by 4294967296 at most. " +
        "Raise the frequency."
    };
  }
  var actual = byNumber ? null : clockHz / divide;
  var error = byNumber ? 0 : Math.abs(actual - wanted) / wanted * 100;
  var warnings = [];
  if (!byNumber && error > 1) {
    warnings.push("The frequency is " + freqText(actual) + ", " + fmt(error, 2) + "% from the " +
      freqText(wanted) + " asked for: the clock can't divide closer.");
  }
  var odd = !enable && !byParam && divide % 2 === 1;
  if (odd) {
    warnings.push("The clock is divided by an odd number, " + divide + ", so the output is 1 for " +
      Math.floor(divide / 2) + " cycles and 0 for " + Math.ceil(divide / 2) + ": not quite half.");
  }
  var cw = bitsFor(divide - 1);
  var port = enable ? "tick" : "clk_out";
  var n = byParam ? "DIVISOR" : String(divide);
  var freq = byNumber ? "" : freqText(actual);
  var clockText = byNumber ? "" : fmt(params.clock_mhz, 6) + " MHz clock";
  var first = byParam ? (enable ? "DIVISOR - 1" : "DIVISOR - DIVISOR / 2") :
    String(enable ? divide - 1 : divide - Math.floor(divide / 2));
  // What it does, how to use it, then what reset and power-up do, in
  // short lines (docs/wizards.md).
  var L = describe(enable ?
    (byNumber ? "Clock divider: tick is 1 for one clk cycle out of every " + n + "." :
      "Clock divider: a " + freq + " tick from a " + clockText + ".") :
    (byNumber ? "Clock divider: clk_out is clk divided by " + n + "." :
      "Clock divider: a " + freq + " clock from a " + clockText + "."),
  (byNumber ? [] : [enable ? "tick is 1 for one clk cycle out of every " + n + "." :
    "clk_out is clk divided by " + n + "."]).concat(enable ? [
    "Slower logic stays on clk and does its work only when tick is 1.",
    "The rest of the logic, such as reset, runs on every clk cycle."
  ] : [
    "clk_out is made by logic, so it lags clk and its edges wander more.",
    "Use it for a slow clock or to drive a pin, not to keep time with clk."
  ]).concat(byParam ? [
    "DIVISOR (2 or more) has no default: set it where you instantiate it."
  ].concat(enable ? [] : ["With an odd DIVISOR, clk_out is 1 for one cycle less than it's 0."]) : []).concat([
    "While reset is 1, " + port + " stays 0.",
    (enable ? "The first tick comes " : "clk_out first rises ") + first +
      (first === "1" ? " cycle" : " cycles") + " after power-up or reset."
  ]));
  if (byParam) {
    L.push("module " + name + " #(");
    L.push("    parameter integer DIVISOR  // required, 2 to 2147483647");
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  var p = [
    ["input", "wire", 1, "clk", byNumber ? "" : fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    enable ? ["output", "reg", 1, "tick = 1'b0", "1 for a cycle every " + n + " cycles"] :
      ["output", "reg", 1, "clk_out = 1'b0", byNumber ? "clk / " + n : freqText(actual)]
  ];
  L = L.concat(ports(p));
  L.push(");");
  // The body, with comments for beginners: what count does, when the
  // output is 1, and why it's set one cycle early (a register).
  var z = byParam ? "{W{1'b0}}" : dec(0, cw);
  var lastText = byParam ? (enable ? "DIVISOR - 1" : "LAST") : String(divide - 1);
  if (byParam) {
    // The counts it acts at follow DIVISOR. Cut to the count's width, they
    // compare without a width warning.
    L = L.concat(comment("  ", ["W is the count's width in bits, enough for the counts 0 to DIVISOR - 1."]));
    L.push("  localparam W = $clog2(DIVISOR);");
    if (enable) {
      L = L.concat(comment("  ", ["BEFORE_LAST is the count's value just before its last, DIVISOR - 1."]));
      L.push("  localparam integer BEFORE_LAST = DIVISOR - 2;");
    } else {
      L = L.concat(comment("  ", ["LAST is the count's last value, RISE the last where clk_out stays 0."]));
      L.push("  localparam integer LAST = DIVISOR - 1;");
      L.push("  localparam integer RISE = DIVISOR - DIVISOR / 2 - 1;");
    }
  }
  // Short lines: each sentence on a line of its own (docs/wizards.md).
  L = L.concat(comment("  ", [
    "count counts clk's cycles: " +
      (byParam || divide > 3 ? "0, 1, 2 and so on up to " + lastText : divide === 2 ? "0, 1" : "0, 1, 2") + ".",
    "Then it starts again at 0."
  ].concat(enable ? [] : ["Each round of it is one cycle of clk_out."],
    byParam ? ["{W{1'b0}} is W bits of 0."] : [])));
  L.push("  reg " + (byParam ? "[W-1:0] " : range(cw)) + "count = " + z + ";");
  L.push("  always @(posedge clk) begin");
  var cut = byParam ? ["[W-1:0] takes the low W bits of a number, the count's width."] : [];
  if (enable) {
    L = L.concat(comment("    ", [
      "On reset, or once count is at its last value, it starts again from 0.",
      "Its last value is " + lastText + ", and tick is 1 then."
    ]));
    L.push("    if (reset || tick) count <= " + z + ";");
    L.push("    else count <= count + " + (byParam ? "1'b1" : dec(1, cw)) + ";");
    L = L.concat(comment("    ", [
      "tick is 1 while count is " + lastText + ".",
      "It's set one cycle early, when count is " + (byParam ? "BEFORE_LAST" : String(divide - 2)) + ".",
      "So it comes from a register (a flip-flop).",
      "The logic it drives gets the whole clock cycle.",
      "!reset keeps it at 0 after a reset."
    ].concat(cut)));
    L.push("    tick <= !reset && count == " +
      (byParam ? "BEFORE_LAST[W-1:0]" : dec(divide - 2, cw)) + ";");
  } else {
    var ind = "      ";
    L.push("    if (reset) begin");
    L = L.concat(comment("      ", ["Reset: back to the start, with clk_out at 0."]));
    L.push("      count <= " + z + ";");
    L.push("      clk_out <= 1'b0;");
    L.push("    end else begin");
    L = L.concat(comment(ind, ["After its last value, " + lastText + ", count starts again from 0."].concat(cut)));
    if (byParam) {
      L.push(ind + "if (count == LAST[W-1:0]) count <= " + z + ";");
      L.push(ind + "else count <= count + 1'b1;");
      L = L.concat(comment(ind, [
        "clk_out is 0 while count is 0 to RISE.",
        "It's 1 while count is RISE + 1 to LAST: about half each.",
        "It's set one cycle early, from the count before.",
        "So it comes from a register (a flip-flop).",
        "It changes right on clk's rising edge.",
        "RISE == 0 || avoids a warning for DIVISOR 2.",
        "count >= 0 is always true."
      ]));
      L.push(ind + "clk_out <= (RISE == 0 || count >= RISE[W-1:0]) && count != LAST[W-1:0];");
    } else {
      var rise = divide - Math.floor(divide / 2) - 1;
      var span = function (a, b) { return a === b ? String(a) : a + " to " + b; };
      L.push(ind + "if (count == " + dec(divide - 1, cw) + ") count <= " + z + ";");
      L.push(ind + "else count <= count + " + dec(1, cw) + ";");
      L = L.concat(comment(ind, [
        "clk_out is 0 while count is " + span(0, rise) + ".",
        "It's 1 while count is " + span(rise + 1, divide - 1) + ".",
        "It's set one cycle early, from the count before.",
        "So it comes from a register (a flip-flop).",
        "It changes right on clk's rising edge."
      ]));
      // Dividing by 2, rise is 0 and count >= 0 is left out, as always true.
      L.push(ind + "clk_out <= " + (rise ? "count >= " + dec(rise, cw) + " && " : "") +
        "count != " + dec(divide - 1, cw) + ";");
    }
    L.push("    end");
  }
  L.push("  end");
  L.push("endmodule");
  var r = {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, byParam ? [["DIVISOR", divide]] : null),
    results: [],
    module_name: suggestedName(params)
  };
  if (!byNumber) {
    r.results.push({ id: "frequency", label: "Frequency", value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 1 });
    r.results.push({ id: "error", label: "Error", value: Math.round(error * 10000) / 10000, unit: "%", emphasize: error > 1 });
    r.results.push({ id: "divide", label: "Divided by", value: divide });
  }
  if (warnings.length) r.warnings = warnings;
  return r;
}
