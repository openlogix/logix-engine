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

// ---------- The PWM Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var bits = params.bits;
  var n = params.channels;
  // Dimming: count gets k bits more than duty, so a period has 2^k times
  // the steps, and the largest duty is on for 1/2^k of what it was.
  // Dimming's choices: how many times dimmer the brightest is.
  var dims = {
    none: 1, half: 2, quarter: 4, eighth: 8, sixteenth: 16, thirtysecond: 32
  };
  var dim = dims[params.dimming || "none"];
  var k = Math.round(Math.log(dim) / Math.LN2);
  var cw = bits + k;
  // With Frequency Parameter, DIVIDE sets the clock cycles per step where
  // the module is instantiated (a generic module). The Clock and Frequency
  // fields are hidden then, so the instantiation's example DIVIDE is for
  // 1 kHz from 12 MHz.
  var byParam = params.frequency_by === "parameter";
  if (byParam) {
    params.clock_mhz = 12;
    params.frequency_khz = 1;
  }
  var clockHz = params.clock_mhz * 1e6;
  var steps = Math.pow(2, bits);
  var wanted = params.frequency_khz * 1000;
  var divide = Math.round(clockHz / (wanted * steps));
  if (divide < 1 && !byParam) {
    return {
      error: "A " + fmt(params.clock_mhz, 6) + " MHz clock can't make " + bits + "-bit PWM at " +
        fmt(params.frequency_khz, 6) + " kHz. The most it can make is " + fmt(clockHz / steps / 1000, 3) +
        " kHz. Lower the frequency or the resolution."
    };
  }
  // With dimming, the period's longer count takes its steps from the
  // step's clock cycles first: the frequency drops only at 1 cycle a step.
  var dimmedSlow = false;
  if (k > 0) {
    divide = Math.round(clockHz / (wanted * steps * dim));
    if (divide < 1) { divide = 1; dimmedSlow = true; }
  }
  // The period's steps, and the duty's: the same without dimming.
  var dsteps = steps;
  steps = steps * dim;
  var actual = clockHz / divide / steps;
  var brightest = (dsteps - 1) / steps * 100;
  var error = Math.abs(actual - wanted) / wanted * 100;
  var warnings = [];
  if (byParam) divide = Math.max(divide, 1);
  if (error > 5 && !byParam && !dimmedSlow) {
    warnings.push("The frequency is " + fmt(actual / 1000, 4) + " kHz, " + fmt(error, 2) +
      "% from the " + fmt(params.frequency_khz, 6) + " kHz asked for. The clock can't divide closer.");
  }
  var dw = bitsFor(divide - 1);
  var one = n === 1;
  // Active low: the register, on, is 1 for the duty, and out is its inverse,
  // so out is 1 (off) at power-up and on reset.
  var low = params.active === "low";
  var reg = low ? "on" : "out";
  var onIs = low ? "0" : "1", offIs = low ? "1" : "0";
  // What it makes, its steps, how duty acts, then what reset and
  // power-up do, in short lines (docs/wizards.md).
  var L = describe("PWM: " + (one ? "a channel" : n + " channels") +
    (byParam ? "" : " at " + fmt(actual / 1000, 4) + " kHz") + ", with " + bits + "-bit resolution.",
  (byParam ? [
    "Each step is DIVIDE cycles of clk.",
    "So the frequency is clk's / DIVIDE / " + steps + ".",
    "DIVIDE (1 or more) has no default: set it where you instantiate it."
  ] : [
    divide > 1 ? "Each step is " + divide + " cycles of the " + fmt(params.clock_mhz, 6) + " MHz clock." :
      "Each step is one cycle of the " + fmt(params.clock_mhz, 6) + " MHz clock."
  ]).concat([
    "A period is " + steps + " steps; " + (one ? "out is " + onIs + " for duty of them." :
      "out[i] is " + onIs + " for duty<i> of them."),
    "A duty of 0 is always off; " + (dsteps - 1) + " is on for " + (dsteps - 1) +
      (dsteps === 2 ? " step" : " steps") + " of " + steps + "."
  ]).concat(k > 0 ? [
    "Its brightest is 1/" + dim + " of full: a duty of " + (dsteps - 1) + " is on " +
      fmt(brightest, 1) + "% of the time."
  ] : []).concat([
    (one ? "duty" : "A duty") + " can change at any time, and acts from the next cycle of clk.",
    "Its period may then have a pulse of neither the old length nor the new."
  ]).concat(low ? [
    "out is active low, for an LED lit by a 0: on is 0, off is 1."
  ] : []).concat(one ? [] : [
    "The channels share one count, so their pulses all start together."
  ]).concat([
    "While reset is 1, out is " + offIs + (low ? ", off." : "."),
    "A period starts when reset goes back to 0, as at power-up."
  ]));
  if (byParam) {
    // W is in the parameter list, since it comes from DIVIDE.
    L.push("module " + name + " #(");
    L.push("    parameter integer DIVIDE,  // required, 1 to 2147483647");
    L = L.concat(comment("    ", ["W is divide's width in bits: 0 to DIVIDE - 1, and 1 at least."]));
    L.push("    localparam W = DIVIDE > 1 ? $clog2(DIVIDE) : 1");
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  var p = [
    ["input", "wire", 1, "clk", byParam ? "The clock" : fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start, out at " + offIs]
  ];
  if (one) {
    p.push(["input", "wire", bits, "duty", "0 to " + (dsteps - 1)]);
  } else {
    for (var i = 0; i < n; i++) {
      p.push(["input", "wire", bits, "duty" + i, "Channel " + i + "'s duty, 0 to " + (dsteps - 1)]);
    }
  }
  p.push(low ? ["output", "wire", n, "out", one ? "0 for duty steps of each period" : "Channel i on out[i]"] :
    ["output", "reg", n, "out = " + dec(0, n), one ? "1 for duty steps of each period" : "Channel i on out[i]"]);
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L = L.concat(comment("  ", [
      "divide counts the clock cycles of a step, 0 to LAST, DIVIDE - 1.",
      "Then it starts again, as on reset.",
      "step is 1 in a step's last cycle, and always with DIVIDE 1.",
      "[W-1:0] takes LAST's low W bits, divide's width."
    ]));
    L.push("  localparam integer LAST = DIVIDE - 1;");
    L.push("  reg [W-1:0] divide = '0;");
    L.push("  wire step = divide == LAST[W-1:0];");
    L.push("  always @(posedge clk) divide <= reset || step ? '0 : divide + 1'b1;");
  } else if (divide > 1) {
    L = L.concat(comment("  ", [
      "divide counts the clock cycles of a step, 0 to " + (divide - 1) + ".",
      "Then it starts again, as on reset.",
      "step is 1 in a step's last cycle."
    ]));
    // Verible lines a 1-bit reg up with the wire under it: "reg  divide".
    L.push("  reg " + (dw === 1 ? " " : range(dw)) + "divide = " + dec(0, dw) + ";");
    L.push("  wire step = divide == " + dec(divide - 1, dw) + ";");
    L.push("  always @(posedge clk) divide <= reset || step ? " + dec(0, dw) + " : divide + " + dec(1, dw) + ";");
  }
  L = L.concat(comment("  ", [
    "count is the step in the period, 0 to " + (steps - 1) + ".",
    "It takes a step " + (byParam || divide > 1 ? "when step is 1" : "each cycle") + ".",
    "From " + (steps - 1) + " it goes back to 0 by itself.",
    steps + " doesn't fit in " + (cw === 1 ? "1 bit" : cw + " bits") + "."
  ].concat(k > 0 ? [
    "It has " + (k === 1 ? "1 bit" : k + " bits") + " more than duty, for dimming."
  ] : [], ["Reset brings it back to 0."])));
  L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) count <= " + dec(0, cw) + ";");
  L.push(byParam || divide > 1 ? "    else if (step) count <= count + " + dec(1, cw) + ";" :
    "    else count <= count + " + dec(1, cw) + ";");
  L.push("  end");
  if (low) {
    L = L.concat(comment("  ", [
      "out is the inverse of on, a register: out is 0 while on is 1.",
      "on starts at 0, so out starts at 1, off."
    ]));
    L.push("  reg " + range(n) + "on = " + dec(0, n) + ";");
    L.push("  assign out = ~on;");
  }
  // duty, widened with k 0s to count's width.
  var wide = function (d) { return k > 0 ? "{" + dec(0, k) + ", " + d + "}" : d; };
  var widened = k > 0 ? ["duty gets " + (k === 1 ? "a 0" : k + " 0s") + " in front, to count's width."] : [];
  if (one) {
    L = L.concat(comment("  ", [
      reg + " is 1 for the steps before duty: duty steps of each period."
    ].concat(widened, ["!reset keeps it at 0 on reset."])));
    L.push("  always @(posedge clk) " + reg + " <= !reset && count < " + wide("duty") + ";");
  } else {
    L = L.concat(comment("  ", [
      "Channel i's " + reg + "[i] is 1 for the steps before its duty, duty<i>.",
      "That's duty<i> steps of each period.",
      "The channels share count, so their periods start together."
    ].concat(widened.length ? ["Each duty gets " + (k === 1 ? "a 0" : k + " 0s") + " in front, to count's width."] : [],
      ["!reset keeps them at 0 on reset."])));
    L.push("  always @(posedge clk) begin");
    for (var c = 0; c < n; c++) L.push("    " + reg + "[" + c + "] <= !reset && count < " + wide("duty" + c) + ";");
    L.push("  end");
  }
  L.push("endmodule");
  var brightestResult = { id: "brightest", label: "Brightest", value: Math.round(brightest * 10) / 10, unit: "%" };
  if (byParam) {
    return {
      text: verible(L), file: name + ".sv",
      instantiation: wiring(name, p, null, null, [["DIVIDE", divide]]),
      results: k > 0 ? [brightestResult] : [], module_name: "pwm" + (low ? "_low" : "")
    };
  }
  return {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, p),
    module_name: "pwm_" + (one ? "" : n + "ch_") + bits + "bit_" +
      (fmt(params.frequency_khz, 3) + "khz").replace(".", "_") + (low ? "_low" : ""),
    results: [
      // In Hz below 100 Hz, so a low frequency keeps its digits.
      actual < 100 ?
        { id: "frequency", label: "Frequency", value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 5 } :
        { id: "frequency", label: "Frequency", value: Math.round(actual / 1000 * 1000) / 1000, unit: "kHz", emphasize: error > 5 },
      { id: "error", label: "Error", value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 5 },
      { id: "divide", label: "Step", value: divide, unit: divide === 1 ? "clock cycle" : "clock cycles" }
    ].concat(k > 0 ? [brightestResult] : []),
    warnings: warnings
  };
}
