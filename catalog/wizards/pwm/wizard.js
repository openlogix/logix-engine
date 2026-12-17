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

// The values the instantiation sets, and the results count, for a parameter
// without a default; the clock's is the board's first clock.
var EXAMPLE_FREQUENCY_HZ = 1000;
var EXAMPLE_BITS = 8;

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var n = params.channels;
  // The clock, CLOCK_HZ, the frequency, FREQUENCY_HZ, and the resolution,
  // BITS, may be the module's parameters (docs/wizards.md, Modes). sym: one
  // is, so the code has DIVIDE, the clock cycles of a step, as a localparam
  // that follows from them. A parameter's module is SystemVerilog (a
  // required parameter has no default): its file is .sv.
  var m = {
    c: params.clock_mhz_mode || "hard_coded",
    f: params.frequency_khz_mode || "hard_coded",
    b: params.bits_mode || "hard_coded"
  };
  var sym = m.c !== "hard_coded" || m.f !== "hard_coded" || m.b !== "hard_coded";
  var cs = clocks(context);
  var clockHz = m.c === "required" ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
  var wanted = m.f === "required" ? EXAMPLE_FREQUENCY_HZ : params.frequency_khz * 1000;
  var bits = m.b === "required" ? EXAMPLE_BITS : params.bits;
  if (bits !== Math.floor(bits)) return { error: "The resolution must be a whole number of bits." };
  if (sym) {
    // The module's code has the clock and the frequency in whole Hz.
    if (Math.abs(clockHz - Math.round(clockHz)) > 1e-6) {
      return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
        fmt(Math.round(clockHz) / 1e6, 6) + " MHz." };
    }
    clockHz = Math.round(clockHz);
    if (Math.abs(wanted - Math.round(wanted)) > 1e-6 || Math.round(wanted) < 1) {
      return { error: "With a parameter, the frequency must be a whole number of Hz, such as " +
        fmt(Math.max(1, Math.round(wanted)) / 1000, 3) + " kHz." };
    }
    wanted = Math.round(wanted);
  }
  var mhzText = fmt(clockHz / 1e6, 6);
  var khzText = fmt(wanted / 1000, 6);
  // Dimming: count gets k bits more than duty, so a period has 2^k times
  // the steps, and the largest duty is on for 1/2^k of what it was.
  // Dimming's choices: how many times dimmer the brightest is.
  var dims = {
    none: 1, half: 2, quarter: 4, eighth: 8, sixteenth: 16, thirtysecond: 32
  };
  var dim = dims[params.dimming || "none"];
  var k = Math.round(Math.log(dim) / Math.LN2);
  var cw = bits + k;
  var steps = Math.pow(2, bits);
  var divide = Math.round(clockHz / (wanted * steps));
  if (divide < 1) {
    return {
      error: "A " + mhzText + " MHz clock can't make " + bits + "-bit PWM at " +
        khzText + " kHz. The most it can make is " + fmt(clockHz / steps / 1000, 3) +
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
  // A clock, frequency or bits without a default has no value here (the
  // instantiation's is only an example), so nothing is said of what
  // follows from it.
  var unknown = m.c === "required" || m.f === "required" || m.b === "required";
  if (error > 5 && !dimmedSlow && !unknown) {
    warnings.push((sym ? "As instantiated, the frequency is " : "The frequency is ") +
      fmt(actual / 1000, 4) + " kHz, " + fmt(error, 2) +
      "% from the " + khzText + " kHz asked for. The clock can't divide closer.");
  }
  var dw = bitsFor(divide - 1);
  var one = n === 1;
  // In the code: the clock, the frequency and the bits, numbers or their
  // parameters; the period's steps and the largest duty.
  var C = m.c === "hard_coded" ? String(clockHz) : "CLOCK_HZ";
  var Fq = m.f === "hard_coded" ? String(wanted) : "FREQUENCY_HZ";
  var bp = m.b !== "hard_coded";
  var cwText = bp ? (k ? "BITS + " + k : "BITS") : String(cw);
  var stepsText = bp ? (k ? "2**(BITS + " + k + ")" : "2**BITS") : String(steps);
  var maxText = bp ? "2**BITS - 1" : String(dsteps - 1);
  var countRange = bp ? (k === 0 ? "[BITS-1:0] " : k === 1 ? "[BITS:0] " : "[BITS+" + (k - 1) + ":0] ") : range(cw);
  var z = bp ? "'0" : dec(0, cw);
  var inc = bp ? "1'b1" : dec(1, cw);
  // Active low: the register, on, is 1 for the duty, and out is its inverse,
  // so out is 1 (off) at power-up and on reset.
  var low = params.active === "low";
  var reg = low ? "on" : "out";
  var onIs = low ? "0" : "1", offIs = low ? "1" : "0";
  // The description's points on the parameters, none when there are none.
  var pp = [];
  if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + clockHz + " unless the instantiation sets it.");
  if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
  if (m.f === "optional") pp.push("FREQUENCY_HZ, periods a second, is " + wanted + " unless the instantiation sets it.");
  if (m.f === "required") pp.push("FREQUENCY_HZ, periods a second, has no default: the instantiation sets it.");
  if (m.b === "optional") pp.push("BITS, duty's width, 1 to 16, is " + bits + " unless the instantiation sets it.");
  if (m.b === "required") pp.push("BITS, duty's width, 1 to 16, has no default: the instantiation sets it.");
  // What it makes, its steps, how duty acts, then what reset and
  // power-up do, in short lines (docs/wizards.md).
  var L = describe("PWM: " + (one ? "a channel" : n + " channels") +
    (!sym ? " at " + fmt(actual / 1000, 4) + " kHz" : m.f === "hard_coded" ? " at about " + khzText + " kHz" : "") +
    ", with " + (bp ? "BITS" : bits) + "-bit resolution.",
  pp.concat(sym ? [
    "A step is DIVIDE cycles of clk" + (k > 0 ? ", 1 at least." : "."),
    "DIVIDE is " + C + " / " + Fq + " / " + stepsText + ", rounded.",
    "So the frequency is clk's / DIVIDE / " + stepsText + "."
  ] : [
    divide > 1 ? "Each step is " + divide + " cycles of the " + mhzText + " MHz clock." :
      "Each step is one cycle of the " + mhzText + " MHz clock."
  ]).concat([
    "A period is " + stepsText + " steps; " + (one ? "out is " + onIs + " for duty of them." :
      "out[i] is " + onIs + " for duty<i> of them."),
    bp ? "A duty of 0 is always off; " + maxText + " is on that many steps." :
      "A duty of 0 is always off; " + maxText + " is on for " + maxText +
      (dsteps === 2 ? " step" : " steps") + " of " + stepsText + "."
  ]).concat(k > 0 ? [
    bp ? "Its brightest is 1/" + dim + " of full, less a step." :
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
  var overrides = [];
  if (sym) {
    var items = [];
    if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + clockHz, "clk's frequency in Hz"]);
    if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
    if (m.f === "optional") items.push(["parameter integer FREQUENCY_HZ = " + wanted, "periods a second"]);
    if (m.f === "required") items.push(["parameter integer FREQUENCY_HZ", "required, periods a second"]);
    if (m.b === "optional") items.push(["parameter integer BITS = " + bits, "duty's width, 1 to 16"]);
    if (m.b === "required") items.push(["parameter integer BITS", "required, duty's width, 1 to 16"]);
    if (m.c === "required") overrides.push(["CLOCK_HZ", clockHz]);
    if (m.f === "required") overrides.push(["FREQUENCY_HZ", wanted]);
    if (m.b === "required") overrides.push(["BITS", bits]);
    L.push("module " + name + " #(");
    // Verible leaves each comment two spaces after its line.
    items.forEach(function (it, i) {
      L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
    });
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  // The ports, with duty's width as the code has it (BITS when it's a
  // parameter), or as instantiated (a number), for the instantiation.
  var portList = function (dutyWidth) {
    var list = [
      ["input", "wire", 1, "clk", m.c === "hard_coded" ? mhzText + " MHz" : "CLOCK_HZ Hz"],
      ["input", "wire", 1, "reset", "1: stop, back to its start, out at " + offIs]
    ];
    if (one) {
      list.push(["input", "wire", dutyWidth, "duty", "0 to " + maxText]);
    } else {
      for (var i = 0; i < n; i++) {
        list.push(["input", "wire", dutyWidth, "duty" + i, "Channel " + i + "'s duty, 0 to " + maxText]);
      }
    }
    list.push(low ? ["output", "wire", n, "out", one ? "0 for duty steps of each period" : "Channel i on out[i]"] :
      ["output", "reg", n, "out = " + dec(0, n), one ? "1 for duty steps of each period" : "Channel i on out[i]"]);
    return list;
  };
  var p = portList(bp ? "BITS" : bits);
  L = L.concat(ports(p));
  L.push(");");
  if (sym) {
    // DIVIDE from the values, then the checks the fixed form makes in the
    // Wizard: they stop the build.
    var shift = "(64'd1 << " + (bp ? (k ? "(BITS + " + k + ")" : "BITS") : cw) + ")";
    L = L.concat(comment("  ", [
      "STEP_HZ is steps a second: " + Fq + " * " + stepsText + ".",
      "DIVIDE" + (k > 0 ? ", NEAREST before it's 1 at least," : "") + " is " + C + " / STEP_HZ, rounded.",
      "64-bit math: the numbers may not fit in 32 bits."
    ]));
    L.push("  localparam [63:0] STEP_HZ = " + Fq + " * " + shift + ";");
    L.push("  localparam integer " + (k > 0 ? "NEAREST" : "DIVIDE") + " =");
    L.push("      32'((64'd2 * " + C + " + STEP_HZ) / (64'd2 * STEP_HZ));");
    if (k > 0) {
      L = L.concat(comment("  ", ["With dimming, a step is 1 cycle at least: the frequency then drops."]));
      L.push("  localparam integer DIVIDE = NEAREST > 1 ? NEAREST : 1;");
    }
    if (bp) {
      L = L.concat(comment("  ", ["A BITS outside 1 to 16 stops the build."]));
      L.push("  if (BITS < 1 || BITS > 16) begin : g_bits_check");
      L.push("    $error(\"BITS must be 1 to 16.\");");
      L.push("  end");
    }
    var tooFast = "64'd" + (2 * dim) + " * " + C + " < STEP_HZ";
    L = L.concat(comment("  ", [
      "A frequency the clock can't make" + (k > 0 ? " without dimming" : "") +
        " (" + (k > 0 ? "a step under 1 cycle" : "DIVIDE below 1") + ") stops the build."
    ]));
    L.push("  if (" + (m.f === "hard_coded" ? "" : "FREQUENCY_HZ < 1 || ") + tooFast + ") begin : g_frequency_check");
    L.push("    $error(\"The clock is too slow for this frequency and resolution.\");");
    L.push("  end");
    L = L.concat(comment("  ", [
      "divide counts the clock cycles of a step, 0 to LAST, DIVIDE - 1.",
      "Then it starts again, as on reset.",
      "step is 1 in a step's last cycle, and always with DIVIDE 1.",
      "W is divide's width in bits, 1 at least.",
      "[W-1:0] takes LAST's low W bits, divide's width."
    ]));
    L.push("  localparam W = DIVIDE > 1 ? $clog2(DIVIDE) : 1;");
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
    "count is the step in the period, 0 to " + (bp ? stepsText + " - 1" : steps - 1) + ".",
    "It takes a step " + (sym || divide > 1 ? "when step is 1" : "each cycle") + ".",
    "From " + (bp ? stepsText + " - 1" : steps - 1) + " it goes back to 0 by itself.",
    stepsText + " doesn't fit in " + (cw === 1 && !bp ? "1 bit" : cwText + " bits") + "."
  ].concat(k > 0 ? [
    "It has " + (k === 1 ? "1 bit" : k + " bits") + " more than duty, for dimming."
  ] : [], ["Reset brings it back to 0."])));
  L.push("  reg " + countRange + "count = " + z + ";");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) count <= " + z + ";");
  L.push(sym || divide > 1 ? "    else if (step) count <= count + " + inc + ";" :
    "    else count <= count + " + inc + ";");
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
  // The name says the fixed values only: a parameter's is left out.
  var parts = ["pwm"];
  if (!one) parts.push(n + "ch");
  if (!bp) parts.push(bits + "bit");
  if (m.f === "hard_coded") parts.push((fmt(params.frequency_khz, 3) + "khz").replace(".", "_"));
  if (low) parts.push("low");
  var as = sym ? ", as instantiated" : "";
  return {
    text: verible(L), file: name + (sym ? ".sv" : ".v"),
    instantiation: wiring(name, portList(bits), null, null, overrides),
    module_name: parts.join("_"),
    results: (unknown ? [] : [
      // In Hz below 100 Hz, so a low frequency keeps its digits.
      actual < 100 ?
        { id: "frequency", label: "Frequency" + as, value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 5 } :
        { id: "frequency", label: "Frequency" + as, value: Math.round(actual / 1000 * 1000) / 1000, unit: "kHz", emphasize: error > 5 },
      { id: "error", label: "Error" + as, value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 5 },
      { id: "divide", label: "Step" + as, value: divide, unit: divide === 1 ? "clock cycle" : "clock cycles" }
    ]).concat(k > 0 && m.b !== "required" ? [{ id: "brightest", label: "Brightest" + (bp ? as : ""), value: Math.round(brightest * 10) / 10, unit: "%" }] : []),
    warnings: warnings
  };
}
