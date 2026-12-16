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

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var clockHz = params.clock_mhz * 1e6;
  var beat = params.style === "beat";
  // A period is 16 slices: blink lights the first 8, beat slices 0 and 2.
  var divide = Math.round(clockHz / (params.rate_hz * 16));
  if (divide < 1) {
    return {
      error: "The rate is too high for a " + fmt(params.clock_mhz, 6) + " MHz clock. The most it can make is " +
        fmt(clockHz / 16, 3) + " Hz. Lower the rate."
    };
  }
  if (divide > 4294967296) {
    return {
      error: "The rate is too low for a " + fmt(params.clock_mhz, 6) + " MHz clock. The least it can make is " +
        fmt(clockHz / 16 / 4294967296, 3) + " Hz. Raise the rate."
    };
  }
  var actual = clockHz / (divide * 16);
  var error = Math.abs(actual - params.rate_hz) / params.rate_hz * 100;
  var low = params.active === "low";
  var cw = bitsFor(divide - 1);
  var rate = fmt(actual, 3);
  // What it does, then what reset does, in short lines (docs/wizards.md).
  var L = describe("Heartbeat LED: " + (beat ? "beats " : "blinks ") +
    (rate === "1" ? "once" : rate + " times") + " a second on a " + fmt(params.clock_mhz, 6) + " MHz clock.", [
    beat ? "Each beat is two short flashes, like a heartbeat." : "Each blink lights the LED half the time.",
    "While it " + (beat ? "beats" : "blinks") + ", the design is loaded and its clock runs.",
    "led follows the count one clk cycle late, so it comes from a register.",
    "While reset is 1, it stops with the LED lit, as at its start.",
    "It starts again when reset goes back to 0."
  ]);
  L.push("module " + name + " (");
  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["output", "wire", 1, "led", "The LED, lit when " + (low ? "0" : "1")]
  ];
  L = L.concat(ports(p));
  L.push(");");
  if (divide > 1) {
    L = L.concat(comment("  ", [
      "Each " + (beat ? "beat" : "blink") + " is 16 slices of " + divide + " cycles.",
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
      "Each " + (beat ? "beat" : "blink") + " is 16 cycles.",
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
  return {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, p),
    module_name: "heartbeat_" + (beat ? "beat_" : "") + (rate + "hz").replace(".", "_") + (low ? "_low" : ""),
    results: [
      { id: "rate", label: "Rate", value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 1 },
      { id: "error", label: "Error", value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 1 }
    ]
  };
}
