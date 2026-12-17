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

// ---------- The Heartbeat LED Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  var l = resource(context, "leds");
  if (l) {
    out.active = l.r.active || "high";
  }
  return out;
}

// The rate the instantiation sets, and the results count, for a parameter
// without a default; the clock's is the board's first clock.
var EXAMPLE_RATE_HZ = 1;

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  // The clock, CLOCK_HZ, and the rate, RATE_HZ, may be the module's
  // parameters (docs/wizards.md, Modes). sym: one is, so the code has
  // DIVIDE, the cycles of a slice, as a localparam that follows from them.
  // A parameter's module is SystemVerilog (a required parameter has no
  // default): its file is .sv.
  var m = { c: params.clock_mhz_mode || "hard_coded", r: params.rate_hz_mode || "hard_coded" };
  var sym = m.c !== "hard_coded" || m.r !== "hard_coded";
  var cs = clocks(context);
  var clockHz = m.c === "required" ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
  var wanted = m.r === "required" ? EXAMPLE_RATE_HZ : params.rate_hz;
  if (sym) {
    // The module's code has the clock and the rate in whole Hz.
    if (Math.abs(clockHz - Math.round(clockHz)) > 1e-6) {
      return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
        fmt(Math.round(clockHz) / 1e6, 6) + " MHz." };
    }
    clockHz = Math.round(clockHz);
    if (Math.abs(wanted - Math.round(wanted)) > 1e-9 || Math.round(wanted) < 1) {
      return { error: "With a parameter, the rate must be a whole number of Hz, such as " +
        Math.max(1, Math.round(wanted)) + " Hz." };
    }
    wanted = Math.round(wanted);
  }
  var mhz = fmt(clockHz / 1e6, 6);
  var beat = params.style === "beat";
  // A period is 16 slices: blink lights the first 8, beat slices 0 and 2.
  var divide = Math.round(clockHz / (wanted * 16));
  if (divide < 1) {
    return {
      error: "The rate is too high for a " + mhz + " MHz clock. The most it can make is " +
        fmt(clockHz / 16, 3) + " Hz. Lower the rate."
    };
  }
  if (divide > 4294967296) {
    return {
      error: "The rate is too low for a " + mhz + " MHz clock. The least it can make is " +
        fmt(clockHz / 16 / 4294967296, 3) + " Hz. Raise the rate."
    };
  }
  var actual = clockHz / (divide * 16);
  var error = Math.abs(actual - wanted) / wanted * 100;
  var low = params.active === "low";
  var cw = bitsFor(divide - 1);
  var rate = fmt(actual, 3);
  var what = beat ? "beat" : "blink";
  // In the code: the clock and the rate, numbers or their parameters.
  var C = m.c === "hard_coded" ? String(clockHz) : "CLOCK_HZ";
  var R = m.r === "hard_coded" ? String(wanted) : "RATE_HZ";
  // The description's points on the parameters, none when there are none.
  var pp = [];
  if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + clockHz + " unless the instantiation sets it.");
  if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
  if (m.r === "optional") pp.push("RATE_HZ, " + what + "s a second, is " + wanted + " unless the instantiation sets it.");
  if (m.r === "required") pp.push("RATE_HZ, " + what + "s a second, has no default: the instantiation sets it.");
  // What it does, then what reset does, in short lines (docs/wizards.md).
  var first = sym ?
    "Heartbeat LED: " + (beat ? "beats " : "blinks ") +
      (m.r === "hard_coded" ? (wanted === 1 ? "about once" : "about " + wanted + " times") : "RATE_HZ times") +
      " a second" + (m.c === "hard_coded" ? " on a " + mhz + " MHz clock." : ".") :
    "Heartbeat LED: " + (beat ? "beats " : "blinks ") +
      (rate === "1" ? "once" : rate + " times") + " a second on a " + mhz + " MHz clock.";
  var L = describe(first, pp.concat([
    beat ? "Each beat is two short flashes, like a heartbeat." : "Each blink lights the LED half the time.",
    "While it " + (beat ? "beats" : "blinks") + ", the design is loaded and its clock runs.",
    "led follows the count one clk cycle late, so it comes from a register.",
    "While reset is 1, it stops with the LED lit, as at its start.",
    "It starts again when reset goes back to 0."
  ]));
  var overrides = [];
  if (sym) {
    var items = [];
    if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + clockHz, "clk's frequency in Hz"]);
    if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
    if (m.r === "optional") items.push(["parameter integer RATE_HZ = " + wanted, what + "s a second"]);
    if (m.r === "required") items.push(["parameter integer RATE_HZ", "required, " + what + "s a second"]);
    if (m.c === "required") overrides.push(["CLOCK_HZ", clockHz]);
    if (m.r === "required") overrides.push(["RATE_HZ", wanted]);
    L.push("module " + name + " #(");
    // Verible leaves each comment two spaces after its line.
    items.forEach(function (it, i) {
      L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
    });
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  var p = [
    ["input", "wire", 1, "clk", m.c === "hard_coded" ? mhz + " MHz" : "CLOCK_HZ Hz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["output", "wire", 1, "led", "The LED, lit when " + (low ? "0" : "1")]
  ];
  L = L.concat(ports(p));
  L.push(");");
  if (sym) {
    // DIVIDE from the values, then the check the fixed form makes in the
    // Wizard: it stops the build.
    L = L.concat(comment("  ", [
      "DIVIDE, the cycles of a slice, is " + C + " / (16 * " + R + "), rounded.",
      "64-bit math: the numbers may not fit in 32 bits."
    ]));
    L.push("  localparam integer DIVIDE =");
    L.push("      32'((64'd2 * " + C + " + 64'd16 * " + R + ") / (64'd32 * " + R + "));");
    L = L.concat(comment("  ", ["A rate the clock can't make (DIVIDE below 1) stops the build."]));
    L.push("  if (" + (m.r === "hard_coded" ? "" : "RATE_HZ < 1 || ") + "64'd2 * " + C + " < 64'd16 * " + R +
      ") begin : g_rate_check");
    L.push("    $error(\"The clock is too slow for this rate.\");");
    L.push("  end");
    L = L.concat(comment("  ", [
      "Each " + what + " is 16 slices of DIVIDE cycles.",
      "count counts a slice's cycles, 0 to LAST, DIVIDE - 1, then starts again.",
      "slice counts the slices, 0 to 15.",
      "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits.",
      "W is count's width in bits, 1 at least.",
      "[W-1:0] takes LAST's low W bits, count's width."
    ]));
    L.push("  localparam W = DIVIDE > 1 ? $clog2(DIVIDE) : 1;");
    L.push("  localparam integer LAST = DIVIDE - 1;");
    L.push("  reg [W-1:0] count = '0;");
    L.push("  reg [3:0] slice = 4'd0;");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, the LED lit.");
    L.push("      count <= '0;");
    L.push("      slice <= 4'd0;");
    L.push("    end else if (count == LAST[W-1:0]) begin");
    L.push("      count <= '0;");
    L.push("      slice <= slice + 4'd1;");
    L.push("    end else begin");
    L.push("      count <= count + 1'b1;");
    L.push("    end");
    L.push("  end");
  } else if (divide > 1) {
    L = L.concat(comment("  ", [
      "Each " + what + " is 16 slices of " + divide + " cycles.",
      "count counts the cycles of a slice, 0 to " + (divide - 1) + ", then starts again.",
      "slice counts the slices, 0 to 15.",
      "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits."
    ]));
    L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
    L.push("  reg [3:0] slice = 4'd0;");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, the LED lit.");
    L.push("      count <= " + dec(0, cw) + ";");
    L.push("      slice <= 4'd0;");
    L.push("    end else if (count == " + dec(divide - 1, cw) + ") begin");
    L.push("      count <= " + dec(0, cw) + ";");
    L.push("      slice <= slice + 4'd1;");
    L.push("    end else begin");
    L.push("      count <= count + " + dec(1, cw) + ";");
    L.push("    end");
    L.push("  end");
  } else {
    L = L.concat(comment("  ", [
      "Each " + what + " is 16 cycles.",
      "slice counts them, 0 to 15.",
      "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits."
    ]));
    L.push("  reg [3:0] slice = 4'd0;");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) slice <= 4'd0;  // Reset: back to the start, the LED lit.");
    L.push("    else slice <= slice + 4'd1;");
    L.push("  end");
  }
  L = L.concat(comment("  ", [
    "dark is 1 while the LED is off, so that it starts at 0, lit.",
    beat ? "The LED is lit in slices 0 and 2, two short flashes." :
      "The LED is lit in slices 0 to 7, while bit 3 of slice is 0.",
    "dark follows slice one cycle late, so that led comes from a register."
  ]));
  L.push("  reg dark = 1'b0;");
  L.push("  always @(posedge clk) dark <= " + (beat ? "slice != 4'd0 && slice != 4'd2" : "slice[3]") + ";");
  L.push("  assign led = " + (low ? "dark" : "!dark") + ";");
  L.push("endmodule");
  // The name says the fixed values only: a parameter rate is left out.
  var parts = ["heartbeat"];
  if (beat) parts.push("beat");
  if (m.r === "hard_coded") parts.push((rate + "hz").replace(".", "_"));
  if (low) parts.push("low");
  var as = sym ? ", as instantiated" : "";
  return {
    text: verible(L), file: name + (sym ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, overrides),
    module_name: parts.join("_"),
    // A clock or rate without a default has no value here (the
    // instantiation's is only an example), so the results are left out.
    results: m.c === "required" || m.r === "required" ? [] : [
      { id: "rate", label: "Rate" + as, value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 1 },
      { id: "error", label: "Error" + as, value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 1 }
    ]
  };
}
