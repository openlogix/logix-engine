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

// ---------- The DDS sine Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

// A number rounded to `d` decimals.
function roundTo(x, d) {
  var f = Math.pow(10, d);
  return Math.round(x * f) / f;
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

// A signed number, sized and in decimal: 8'sd127, -8'sd127.
function sdec(value, width) {
  return (value < 0 ? "-" : "") + width + "'sd" + Math.abs(value);
}

// The frequency the instantiation sets, and the results count, for a
// parameter without a default; the clock's is the board's first clock.
var EXAMPLE_FREQUENCY_HZ = 1000;

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var p = params.phase_bits;
  var b = params.bits;
  var a = parseInt(params.table.slice(1), 10);
  var n = Math.pow(2, a);
  if (a > p) {
    return { error: "A table of " + n + " samples needs at least " + a + " phase bits. " +
      "Use more phase bits or a smaller table." };
  }
  var full = Math.pow(2, p);
  // The clock, CLOCK_HZ, and the frequency, FREQUENCY_HZ, may be the
  // module's parameters (docs/wizards.md, Modes). sym: one is, so the code
  // has STEP as a localparam that follows from them, and a required one
  // has an example value in the instantiation. A parameter's module is
  // SystemVerilog (a required parameter has no default): its file is .sv.
  var m = { c: params.clock_mhz_mode || "hard_coded", f: params.frequency_mode || "hard_coded" };
  var sym = m.c !== "hard_coded" || m.f !== "hard_coded";
  var cs = clocks(context);
  var hz = m.c === "required" ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
  var want = m.f === "required" ? EXAMPLE_FREQUENCY_HZ : params.frequency;
  if (sym) {
    // STEP's 64-bit math in the module holds up to 32 phase bits.
    if (p > 32) {
      return { error: "With a parameter, the phase has 32 bits at most. Use fewer phase bits." };
    }
    // The module's code has the clock and the frequency in whole Hz.
    if (Math.abs(hz - Math.round(hz)) > 1e-6) {
      return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
        fmt(Math.round(hz) / 1e6, 6) + " MHz." };
    }
    hz = Math.round(hz);
    if (Math.abs(want - Math.round(want)) > 1e-9 || Math.round(want) < 1) {
      return { error: "With a parameter, the frequency must be a whole number of Hz, such as " +
        Math.max(1, Math.round(want)) + " Hz." };
    }
    want = Math.round(want);
  }
  var step, got, err, ppm;
  var warnings = [];
  if (!(want > 0) || want >= hz / 2) {
    return { error: "The frequency must be more than 0 and less than half the clock, " +
      fmt(hz / 2, 6) + " Hz." };
  }
  step = Math.round(want * full / hz);
  if (step < 1) {
    return { error: "With " + p + " phase bits, the lowest frequency is " + fmt(hz / full, 6) +
      " Hz. Use more phase bits." };
  }
  got = step * hz / full;
  err = got - want;
  ppm = err / want * 1e6;
  // A clock or frequency without a default has no value here (the
  // instantiation's is only an example), so nothing is said of what it gives.
  var unknown = m.c === "required" || m.f === "required";
  if (got > hz / 8 && !unknown) {
    warnings.push((sym ? "As instantiated, it gives only " : "It gives only ") + fmt(hz / got, 3) +
      " samples a period: a filter after it has little room to smooth them into a sine.");
  }
  // In the code: the clock and the frequency, numbers or their parameters.
  var C = m.c === "hard_coded" ? String(hz) : "CLOCK_HZ";
  var Fq = m.f === "hard_coded" ? String(want) : "FREQUENCY_HZ";
  // The description's points on the parameters, none when there are none.
  var pp = [];
  if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + hz + " unless the instantiation sets it.");
  if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
  if (m.f === "optional") pp.push("FREQUENCY_HZ, the sine's, is " + want + " unless the instantiation sets it.");
  if (m.f === "required") pp.push("FREQUENCY_HZ, the sine's, has no default: the instantiation sets it.");
  var signed = params.output === "signed";
  var half = Math.pow(2, b - 1);
  var top = "phase[" + (p - 1) + ":" + (p - a) + "]";
  // What it makes, how, what it can't do, then what reset and power-up do,
  // in short lines (docs/wizards.md).
  var L = describe(sym ? "DDS: makes a sine, one sample a clock cycle." :
    "DDS: makes a sine of " + fmt(got, 9) + " Hz, one sample a clock cycle.", pp.concat([
    "Each sample has " + b + " bits, " + (signed ? "signed: -" + (half - 1) + " to " + (half - 1) + ", 0" :
      "unsigned: 1 to " + (2 * half - 1) + ", " + half) + " at the middle.",
    "A " + p + "-bit phase grows by STEP each cycle: a round of it is a period.",
    "Its top " + a + " bits pick one of the " + n + " samples of a period."
  ]).concat(sym ? [
    "STEP is FREQUENCY_HZ * 2^" + p + " / CLOCK_HZ, rounded, as the code says."
  ] : []).concat([
    "The frequency and the size of the sine can't change while it runs.",
    "The samples are steps: a low-pass filter after them smooths the sine.",
    "While reset is 1, sample is the middle, as at power-up.",
    "The sine starts from its start when reset goes back to 0."
  ]));
  var overrides = [];
  if (sym) {
    var items = [];
    if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + hz, "clk's frequency in Hz"]);
    if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
    if (m.f === "optional") items.push(["parameter integer FREQUENCY_HZ = " + want, "the sine's frequency"]);
    if (m.f === "required") items.push(["parameter integer FREQUENCY_HZ", "required, the sine's frequency"]);
    if (m.c === "required") overrides.push(["CLOCK_HZ", hz]);
    if (m.f === "required") overrides.push(["FREQUENCY_HZ", want]);
    L.push("module " + name + " #(");
    // Verible leaves each comment two spaces after its line.
    items.forEach(function (it, k) {
      L.push("    " + it[0] + (k < items.length - 1 ? "," : "") + "  // " + it[1]);
    });
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  var portList = [
    ["input", "wire", 1, "clk", m.c === "hard_coded" ? fmt(params.clock_mhz, 6) + " MHz" : "CLOCK_HZ Hz"],
    ["input", "wire", 1, "reset", "1: stop at the sine's start, sample the middle"],
    ["output", "wire", b, "sample",
      (signed ? "-" + (half - 1) + " to " + (half - 1) : "1 to " + (2 * half - 1)) + ", a new one each cycle"]
  ];
  L = L.concat(ports(portList));
  L.push(");");
  if (sym) {
    // STEP from the values, then the checks the fixed form makes in the
    // Wizard: they stop the build.
    L = L.concat(comment("  ", [
      "STEP sets the frequency: STEP = " + Fq + " * 2^" + p + " / " + C + ", rounded.",
      "64-bit math: the numbers may not fit in 32 bits."
    ]));
    L.push("  localparam [" + (p - 1) + ":0] STEP = " + p + "'(");
    L.push("      (64'd2 * " + Fq + " * (64'd1 << " + p + ") + " + C + ") / (64'd2 * " + C + "));");
    L = L.concat(comment("  ", ["A frequency of half the clock or more stops the build."]));
    // C64: the clock in 64 bits, for the checks' comparisons.
    var C64 = m.c === "hard_coded" ? C : "64'(CLOCK_HZ)";
    if (m.f === "hard_coded") {
      L.push("  if (64'd2 * " + Fq + " >= " + C64 + ") begin : g_frequency_check");
    } else {
      L.push("  if (FREQUENCY_HZ < 1 ||");
      L.push("      64'd2 * FREQUENCY_HZ >= " + C64 + ") begin : g_frequency_check");
    }
    L.push("    $error(\"The frequency must be less than half the clock.\");");
    L.push("  end");
    L = L.concat(comment("  ", ["So does a frequency below the lowest the phase bits make (STEP 0)."]));
    L.push("  if (64'd2 * " + Fq + " * (64'd1 << " + p + ") < " + C64 + ") begin : g_step_check");
    L.push("    $error(\"The frequency is too low for these phase bits.\");");
    L.push("  end");
  } else {
    L = L.concat(comment("  ", [
      "STEP sets the frequency: f Hz needs STEP = f * 2^" + p + " / " + fmt(hz, 9) + ", rounded.",
      "Each 1 of STEP adds " + fmt(hz / full, 6) + " Hz."
    ]));
    L.push("  localparam STEP = " + dec(step, p) + ";");
  }
  L = L.concat(comment("  ", [
    "phase grows by STEP each cycle, and wraps around past 2^" + p + " - 1.",
    "One round of it is one period of the sine."
  ]));
  L.push("  reg " + range(p) + "phase = " + dec(0, p) + ";");
  L = L.concat(comment("  ", [
    "sine is a table of " + n + " samples, one period of the sine.",
    "They're signed, 0 at the middle, so the table starts at 0.",
    "The initial block fills it as the FPGA starts.",
    "A build makes it a memory or logic."
  ]));
  L.push("  reg signed " + range(b) + "sine[0:" + (n - 1) + "];");
  L.push("  initial begin");
  for (var i = 0; i < n; i++) {
    var v = Math.round((half - 1) * Math.sin(2 * Math.PI * i / n));
    L.push(pad("    sine[" + i + "]", 10 + String(n - 1).length) + " = " + sdec(v, b) + ";");
  }
  L.push("  end");
  L = L.concat(comment("  ", ["value holds the sample read from the table, 0 (the middle) at the start."]));
  L.push("  reg signed " + range(b) + "value = " + sdec(0, b) + ";");
  L = L.concat(comment("  ", [
    "At each rising edge of clk, phase grows by STEP.",
    "value takes the sample that phase's top " + a + " bits, " + top + ", pick.",
    "reset sets both back to 0: the sine's start, and the middle."
  ]));
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      phase <= " + dec(0, p) + ";");
  L.push("      value <= " + sdec(0, b) + ";");
  L.push("    end else begin");
  L.push("      phase <= phase + STEP;");
  L.push("      value <= sine[" + top + "];");
  L.push("    end");
  L.push("  end");
  if (signed) {
    L.push("  assign sample = value;");
  } else {
    L = L.concat(comment("  ", [
      "Flipping value's top bit (~) adds " + half + ": 0, the middle, becomes " + half + ".",
      "-" + (half - 1) + " becomes 1, and " + (half - 1) + " becomes " + (2 * half - 1) + "."
    ]));
    L.push("  assign sample = {~value[" + (b - 1) + "], value[" + (b - 2) + ":0]};");
  }
  L.push("endmodule");
  var as = sym ? ", as instantiated" : "";
  var out = {
    text: verible(L), file: name + (sym ? ".sv" : ".v"),
    instantiation: sym ? wiring(name, portList, null, null, overrides) : wiring(name, portList),
    module_name: m.f === "hard_coded" ? "dds_" + freqName(want) : "dds",
    results: (unknown ? [] : [
      { id: "frequency", label: "Frequency" + as, value: roundTo(got, 6), unit: "Hz" },
      { id: "error", label: "Error" + as, value: roundTo(err, 6), unit: "Hz" },
      { id: "ppm", label: "Relative error" + as, value: roundTo(ppm, 3), unit: "ppm" }
    ]).concat(m.c === "required" ? [] : [
      // The step follows from the clock alone.
      { id: "resolution", label: "Frequency step" + (m.c === "hard_coded" ? "" : as), value: roundTo(hz / full, 9), unit: "Hz" }
    ]).concat(unknown ? [] : [
      { id: "step", label: "STEP" + as, value: step }
    ])
  };
  if (warnings.length) out.warnings = warnings;
  return out;
}
