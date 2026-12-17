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
// ---------- Numbers as parameters ----------

// A number the module takes as it is (fixed), or as a parameter with a
// default (optional) or without one (required), as its _mode field says.
// Each is { name, mode, value, example, what, note }: value is the number
// (undefined when required), example the one the instantiation and the
// results use, what the description's words for it, note the header's.
function isNum(x) { return typeof x === "number"; }
function whole(x) { return Math.abs(x - Math.round(x)) < 1e-6; }

// range() and a zero for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? range(w) : "[" + w + "-1:0] "; }
function zeroOf(w) { return isNum(w) ? dec(0, w) : "'0"; }

function param(mode, name, value, example, what, note) {
  mode = mode || "hard_coded";
  return {
    mode: mode, name: name, value: value, example: example, what: what,
    note: note, fixed: mode === "hard_coded"
  };
}

// The description's points on the parameters, none when all are fixed.
function paramPoints(list) {
  var out = [];
  list.forEach(function (p) {
    if (p.mode === "optional") {
      out.push(p.name + ", " + p.what + ", is " + p.value + " unless the instantiation sets it.");
    } else if (p.mode === "required") {
      out.push(p.name + ", " + p.what + ", has no default: the instantiation sets it.");
    }
  });
  return out;
}

// The module's first lines: "module name (", or with its parameters.
function paramHeader(name, list) {
  var items = [];
  list.forEach(function (p) {
    if (p.mode === "optional") items.push(["parameter integer " + p.name + " = " + p.value, p.note]);
    if (p.mode === "required") items.push(["parameter integer " + p.name, "required, " + p.note]);
  });
  if (!items.length) return ["module " + name + " ("];
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The instantiation's parameter values: every required one, its example.
function paramOverrides(list) {
  return list.filter(function (p) { return p.mode === "required"; }).map(function (p) {
    return [p.name, p.example];
  });
}

// A check that stops the build when `cond` holds, with `message`.
function buildCheck(label, cond, message) {
  return [
    "  if (" + cond + ") begin : g_" + label + "_check",
    "    $error(\"" + message + "\");",
    "  end"
  ];
}

// ---------- The Seven-Segment Display Wizard ----------

// Each hex digit's segments, g to a (bit 0 is a).
var SEGMENTS = [
  "0111111", "0000110", "1011011", "1001111", "1100110", "1101101", "1111101", "0000111",
  "1111111", "1101111", "1110111", "1111100", "0111001", "1011110", "1111001", "1110001"
];

// Lines with each run of consecutive assign statements lined up at their
// "=", as Verible lines them up.
function alignAssigns(lines) {
  var re = /^(\s*)assign (\S+) = (.*)$/;
  var out = lines.slice();
  for (var i = 0; i < out.length;) {
    var j = i, width = 0;
    while (j < out.length && re.test(out[j])) { width = Math.max(width, re.exec(out[j])[2].length); j++; }
    for (var k = i; k < j; k++) {
      var m = re.exec(out[k]);
      out[k] = m[1] + "assign " + pad(m[2], width) + " = " + m[3];
    }
    i = j > i ? j : i + 1;
  }
  return out;
}

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

// The clock cycles each digit is lit, as the module rounds them: CYCLES,
// from the clock in Hz and the refresh rate in Hz (or mHz, for a fixed
// rate that isn't whole).
function cyclesLines(hz, refresh, n) {
  var clk = hz === null ? "64'(CLOCK_HZ)" : "64'd" + hz;
  var two = "2", r = "REFRESH_HZ";
  if (refresh !== null && whole(refresh)) r = String(Math.round(refresh));
  if (refresh !== null && !whole(refresh)) {
    two = "2000";
    r = String(Math.round(refresh * 1000));
  }
  var rhs = "(" + two + " * " + clk + " + " + r + " * " + n + ") / (2 * " + r + " * " + n + ");";
  var line = "  localparam [63:0] CYCLES = " + rhs;
  return line.length <= 80 ? [line] : ["  localparam [63:0] CYCLES =", "      " + rhs];
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var n = params.digits;
  var dots = params.decimal_points;
  // With one digit, it's always on: the clock and the refresh rate don't
  // matter, so they're never parameters.
  var many = n > 1;
  var mhz = params.clock_mhz, refresh = params.refresh_hz;
  var d = defaults(context);
  var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
  var exRefresh = refresh !== undefined ? refresh : 250;
  var clockP = param(many ? params.clock_mhz_mode : "hard_coded", "CLOCK_HZ",
    mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
    "the clock in Hz", "the clock in Hz");
  var refreshP = param(many ? params.refresh_hz_mode : "hard_coded", "REFRESH_HZ",
    refresh === undefined ? undefined : Math.round(refresh), Math.round(exRefresh),
    "the refresh rate", "the refresh rate in Hz, 1 or more");
  var list = [clockP, refreshP];
  if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
    return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
  }
  if (refreshP.mode === "optional" && !whole(refresh)) {
    return { error: "REFRESH_HZ takes the refresh rate in whole Hz: give a whole number of Hz." };
  }
  if (!refreshP.fixed) exRefresh = refreshP.example;
  var byParam = list.some(function (p) { return !p.fixed; });
  var clockHz = exMhz * 1e6;
  // Each digit is lit for `divide` cycles in turn.
  var divide = n === 1 ? 1 : Math.round(clockHz / (exRefresh * n));
  if (n > 1 && divide < 2) return { error: "The refresh rate is too high for the clock. Choose a lower rate or a faster clock." };
  if (divide > 4294967296) return { error: "The refresh rate is too low for the clock. Choose a higher rate or a slower clock." };
  var actual = clockHz / (divide * n);
  var warnings = [];
  // A clock or refresh rate without a default has no value here (the
  // instantiation's is only an example), so nothing is said of the rate.
  var unknown = clockP.mode === "required" || refreshP.mode === "required";
  if (n > 1 && actual < 60 && !unknown) {
    warnings.push("At " + fmt(actual, 1) + " Hz the display may flicker. Choose 60 Hz or more.");
  }
  var segLow = params.segments_active === "low";
  var digLow = params.digits_active === "low";
  var sw = dots ? 8 : 7;
  var dw = bitsFor(n - 1);
  var cycles = byParam ? "CYCLES" : divide;
  var cw = byParam ? "W" : bitsFor(divide - 1);
  var noClock = !clockP.fixed || mhz === undefined;
  // What it shows and how, its pins, then reset and power-up, in short
  // lines (docs/wizards.md).
  var L = describe("Seven-segment display: " + n + " digit" + (n > 1 ? "s" : "") +
    " of hex (0 to F)" + (noClock ? "." : ", from a " + fmt(mhz, 6) + " MHz clock."), (byParam ? [
    "The digits are lit one at a time, each for CYCLES clock cycles.",
    "So the display is drawn about " + (refreshP.fixed ? fmt(refresh, 1) : "REFRESH_HZ") + " times a second.",
    "From 60 times a second it doesn't flicker."
  ].concat(paramPoints(list)).concat([
    "CYCLES, the cycles per digit, comes from the clock and the refresh rate.",
    "A refresh rate too high or too low for the clock stops the build."
  ]) : n > 1 ? [
    "The digits are lit one at a time, each for " + divide + " clock cycles.",
    "The whole display is drawn " + fmt(actual, 1) + " times a second."
  ] : ["The digit is always on."]).concat([
    "Segments: bit 0 is a, then b, c, d, e, f, g" + (dots ? " and the decimal point (bit 7)." : "."),
    "Each segment is lit when its bit is " + (segLow ? "0" : "1") + ".",
    (n > 1 ? "A digit" : "The digit") + " is on when its pin is " + (digLow ? "0" : "1") + "."
  ]).concat(n > 1 ? ["Digit 0 is the rightmost."] : []).concat([
    "While reset is 1, the display is dark, as at power-up."
  ]).concat(n > 1 ? ["After reset, it starts again from digit 0."] : []));
  L = L.concat(paramHeader(name, list));
  var ports_ = [
    ["input", "wire", 1, "clk", noClock ? (clockP.fixed ? "The clock" : "CLOCK_HZ Hz") : fmt(mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, display dark"],
    ["input", "wire", 4 * n, "value", n > 1 ? "A hex digit each, digit 0's lowest" : "The hex digit"]
  ];
  if (dots) ports_.push(["input", "wire", n, "dots", n > 1 ? "Each digit's decimal point, lit when 1" : "The decimal point, lit when 1"]);
  ports_.push(["output", "wire", sw, "segments", "To the segments' pins"]);
  ports_.push(["output", "wire", n, "digits", "To the digits' pins"]);
  L = L.concat(ports(ports_));
  L.push(");");
  if (byParam) {
    L = L.concat(comment("  ", [
      "CYCLES is the clock cycles each digit is lit, rounded.",
      "64'(x) makes x 64 bits wide, so the product can't overflow.",
      "W is count's width in bits: 0 to CYCLES - 1, and 1 at least.",
      "LAST is count's last value, CYCLES - 1."
    ]));
    L = L.concat(cyclesLines(clockP.fixed ? Math.round(mhz * 1e6) : null, refreshP.fixed ? refresh : null, n));
    L.push("  localparam integer W = CYCLES > 1 ? $clog2(CYCLES) : 1;");
    L.push("  localparam [63:0] LAST = CYCLES - 1;");
    L.push("  // A refresh rate too high or too low for the clock stops the build.");
    if (!refreshP.fixed) {
      L = L.concat(buildCheck("refresh", "REFRESH_HZ < 1", "REFRESH_HZ must be 1 or more."));
    }
    L = L.concat(buildCheck("fast", "CYCLES < 2", "The refresh rate is too high for the clock."));
    L = L.concat(buildCheck("slow", "CYCLES > 64'd4294967296", "The refresh rate is too low for the clock."));
  }
  if (n > 1) {
    // One short sentence per line (docs/wizards.md).
    L = L.concat(comment("  ", [
      "count counts clock cycles from 0 to " + (byParam ? "LAST (CYCLES - 1)" : divide - 1) + ", then starts again.",
      "So each digit is lit for " + cycles + " cycles.",
      "digit is the digit to light, 0 to " + (n - 1) + ".",
      "It moves to the next one each time count starts again.",
      Math.pow(2, dw) === n ? "After " + (n - 1) + " it overflows back to 0." : "After " + (n - 1) + " it goes back to 0."
    ].concat(byParam ? ["'0 is 0 in every bit.", "[W-1:0] takes LAST's low W bits, count's width."] : [])));
    if (byParam) {
      L.push("  reg [W-1:0] count = '0;");
    } else {
      L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
    }
    // Verible lines digit's range up with count's [W-1:0].
    var dr = byParam && dw > 1 ? "[" + ("  " + (dw - 1)).slice(-3) + ":0] " : range(dw);
    L.push("  reg " + dr + "digit = " + dec(0, dw) + ";");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, with digit 0.");
    L.push("      count <= " + (byParam ? "'0" : dec(0, cw)) + ";");
    L.push("      digit <= " + dec(0, dw) + ";");
    L.push("    end else if (count == " + (byParam ? "LAST[W-1:0]" : dec(divide - 1, cw)) + ") begin");
    L.push("      count <= " + (byParam ? "'0" : dec(0, cw)) + ";");
    if (Math.pow(2, dw) === n) {
      L.push("      digit <= digit + " + dec(1, dw) + ";");
    } else {
      L.push("      digit <= digit == " + dec(n - 1, dw) + " ? " + dec(0, dw) + " : digit + " + dec(1, dw) + ";");
    }
    L.push("    end else begin");
    L.push("      count <= count + " + (byParam ? "1'b1" : dec(1, cw)) + ";");
    L.push("    end");
    L.push("  end");
  }
  if (n > 1) {
    L = L.concat(comment("  ", ["The digit's 4 bits of value: [digit*4+:4] is 4 bits from bit digit*4 up."]));
  }
  L.push("  wire [3:0] hex = " + (n > 1 ? "value[digit*4+:4]" : "value") + ";");
  L = L.concat(comment("  ", [
    "pattern holds the segments that show hex, g to a, 1 for lit.",
    "A case picks them on every clock cycle, or none on reset."
  ]));
  // Two spaces after reg: Verible lines it up with the wire above.
  L.push("  reg  [6:0] pattern = 7'd0;");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      pattern <= 7'd0;");
  L.push("    end else begin");
  L.push("      case (hex)");
  SEGMENTS.forEach(function (s, i) {
    L.push("        " + pad("4'd" + i + ":", 6) + " pattern <= 7'b" + s + ";");
  });
  L.push("      endcase");
  L.push("    end");
  L.push("  end");
  if (n > 1) {
    L = L.concat(comment("  ", [
      "on has a 1 for the digit that pattern is for, a cycle late as pattern is.",
      "1 << digit is a 1 moved up to bit digit.",
      "On reset, and at power-up, no digit is on."
    ]));
    L.push("  reg " + range(n) + "on = " + dec(0, n) + ";");
    L.push("  always @(posedge clk) on <= reset ? " + dec(0, n) + " : " + dec(1, n) + " << digit;");
  }
  if (dots) {
    L.push("  // The digit's decimal point, 1 for lit, a cycle later as pattern is.");
    L.push("  reg dot = 1'b0;");
    L.push("  always @(posedge clk) dot <= !reset && " + (n > 1 ? "dots[digit]" : "dots") + ";");
  }
  var lit = dots ? "{dot, pattern}" : "pattern";
  var notes = [];
  if (dots) notes.push("{a, b} joins bits.");
  if (segLow || (digLow && n > 1)) notes.push("~ turns each 1 into 0 and each 0 into 1, for pins lit at 0.");
  if (notes.length) L = L.concat(comment("  ", notes));
  L.push("  assign segments = " + (segLow ? "~" + lit : lit) + ";");
  if (n > 1) {
    L.push("  assign digits = " + (digLow ? "~on" : "on") + ";");
  } else {
    L.push("  assign digits = " + (digLow ? "1'b0" : "1'b1") + ";  // Always on");
  }
  L.push("endmodule");
  L = alignAssigns(L);

  // The name suggested says its digits: seven_segment_4digit.
  var as = byParam ? ", as instantiated" : "";
  var out = {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, ports_, null, null, paramOverrides(list)),
    module_name: "seven_segment_" + n + "digit",
    results: n === 1 || unknown ? [] : [
      { id: "refresh", label: "Refresh rate" + as, value: Math.round(actual * 10) / 10, unit: "Hz", emphasize: actual < 60 },
      { id: "cycles", label: "Clock cycles per digit" + as, value: divide }
    ]
  };
  if (warnings.length) out.warnings = warnings;
  return out;
}
