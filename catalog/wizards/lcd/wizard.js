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

// ---------- The HD44780 LCD Wizard ----------

// Sizes: columns and rows.
var LCD_SIZES = {
  c8x2: [8, 2], c16x2: [16, 2], c20x2: [20, 2], c40x2: [40, 2], c16x4: [16, 4], c20x4: [20, 4]
};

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
  var mhz = params.clock_mhz;
  if (mhz < 1) return { error: "The clock must be 1 MHz or more." };
  var exMhz = mhz !== undefined ? mhz : defaults(context).clock_mhz || 12;
  var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
    mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
    "the clock in Hz", "the clock in Hz, 1000000 or more");
  if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
    return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
  }
  var byClock = !clockP.fixed;
  // With CLOCK_HZ, the description and the results use its example.
  if (byClock) mhz = clockP.example / 1e6;
  var size = LCD_SIZES[params.size];
  var cols = size[0], rows = size[1];
  var us = Math.round(mhz);  // cycles of about 1 us
  var waits = [
    ["POWER", Math.round(50000 * mhz), "50 ms after power on"],
    ["SLOW", Math.round(5000 * mhz), "5 ms after the first 4 steps"],
    ["CLEAR", Math.round(2000 * mhz), "2 ms after the other start steps"],
    ["CHAR", Math.round(50 * mhz), "50 us after a character"],
    ["PULSE", us, "About 1 us around each E pulse"]
  ];
  var cw = byClock ? "CW" : bitsFor(waits[0][1] - 1);
  var n = cols * rows;
  var pw = bitsFor(n - 1);
  var colw = bitsFor(cols - 1);
  var roww = bitsFor(rows - 1);
  // Cycles for a byte: 5 short waits and a character's wait, each one more.
  var byteCycles = 5 * us + Math.round(50 * mhz) + 6;
  var fps = mhz * 1e6 / (byteCycles * rows * (cols + 1));
  // What it does, how it asks for characters and sends them, then what
  // reset does, in short lines (docs/wizards.md).
  var L = describe("HD44780 LCD: shows " + rows + " rows of " + cols + " characters on a character LCD.", [
    "The LCD has an HD44780 controller, or one like it.",
    "It uses the LCD's 4-bit mode, and only writes to it.",
    "At power-up, it waits 50 ms, then starts the LCD.",
    byClock ? "Then it sends every character again and again." :
      "Then it sends every character again and again, about " + Math.round(fps) + " times a second.",
    byClock ? "That's about " + Math.round(fps) + " times a second with a " + fmt(mhz, 6) + " MHz clock." : null,
    "position says which character it wants; character gives it.",
    "Positions 0 to " + (cols - 1) + " are the first row, " + cols + " to " + (2 * cols - 1) +
      " the second" + (rows > 2 ? ", and so on." : "."),
    "Each byte goes in two halves of 4 bits on d, the top half first.",
    "The LCD reads each half as e falls from 1 to 0.",
    "While reset is 1, it stops, with e at 0.",
    "When reset goes back to 0, it starts again as at power-up."
  ].filter(function (x) { return x !== null; }).concat(paramPoints([clockP])).concat(byClock ? [
    "Its waits, in clock cycles, come from CLOCK_HZ.",
    "A clock under 1 MHz stops the build."
  ] : []));
  L = L.concat(paramHeader(name, [clockP]));
  var p = [
    ["input", "wire", 1, "clk", byClock ? "CLOCK_HZ Hz" : fmt(mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 8, "character", "At position, such as 8'd65 for A"],
    ["output", "reg", pw, "position = " + dec(0, pw), "The character it wants"],
    ["output", "reg", 1, "rs = 1'b0", "LCD RS: 0 for a command"],
    ["output", "reg", 1, "e = 1'b0", "LCD E: it reads d as E falls"],
    ["output", "reg", 4, "d = 4'd0", "LCD D4 to D7"]
  ];
  L = L.concat(ports(p));
  L.push(");");
  if (byClock) {
    L = L.concat(comment("  ", [
      "Waits, in clock cycles from CLOCK_HZ, rounded, less 1.",
      "POWER: 50 ms after power on.",
      "SLOW: 5 ms after the first 4 steps.",
      "CLEAR: 2 ms after the other start steps.",
      "CHAR: 50 us after a character.",
      "PULSE: about 1 us around each E pulse.",
      "64'(x) makes x 64 bits wide, so the sums can't overflow.",
      "CW is count's width in bits, enough for POWER."
    ]));
    L.push("  localparam [63:0] HZ = 64'(CLOCK_HZ);");
    L.push("  localparam [63:0] POWER = (HZ + 10) / 20 - 1;");
    L.push("  localparam [63:0] SLOW = (HZ + 100) / 200 - 1;");
    L.push("  localparam [63:0] CLEAR = (HZ + 250) / 500 - 1;");
    L.push("  localparam [63:0] CHAR = (HZ + 10000) / 20000 - 1;");
    L.push("  localparam [63:0] PULSE = (HZ + 500000) / 1000000 - 1;");
    L.push("  localparam integer CW = $clog2(POWER + 1);");
    L = L.concat(comment("  ", ["A clock under 1 MHz stops the build."]));
    L = L.concat(buildCheck("clock", "CLOCK_HZ < 1000000", "The clock must be 1 MHz or more."));
  } else {
    L.push("  // Waits, in clock cycles.");
    waits.forEach(function (w) {
      L.push("  localparam " + w[0] + " = " + dec(w[1] - 1, cw) + ";  // " + w[2]);
    });
  }
  // One short sentence per line (docs/wizards.md).
  L = L.concat(comment("  ", [
    "start gives the bytes that start the LCD, by step.",
    "Three 3s and a 2 (4 bits each) set 4-bit mode.",
    "Then 40 sets 2 lines, 8 turns the display off, and 1 clears it.",
    "6 moves the cursor right, and 12 turns the display on, no cursor."
  ]));
  L.push("  function [7:0] start(input [3:0] i);");
  L.push("    case (i)");
  L.push("      4'd0, 4'd1, 4'd2: start = 8'd48;");
  L.push("      4'd3: start = 8'd32;");
  L.push("      4'd4: start = 8'd40;");
  L.push("      4'd5: start = 8'd8;");
  L.push("      4'd6: start = 8'd1;");
  L.push("      4'd7: start = 8'd6;");
  L.push("      default: start = 8'd12;");
  L.push("    endcase");
  L.push("  endfunction");
  L.push("  // row_start gives where each row starts in the LCD's memory.");
  L.push("  function [6:0] row_start(input " + range(roww) + "r);");
  L.push("    case (r)");
  var starts = [0, 64, cols, 64 + cols];
  for (var r = 0; r < rows - 1; r++) L.push("      " + dec(r, roww) + ": row_start = " + dec(starts[r], 7) + ";");
  L.push("      default: row_start = " + dec(starts[rows - 1], 7) + ";");
  L.push("    endcase");
  L.push("  endfunction");
  L = L.concat(comment("  ", ["started is 1 once the 50 ms after power on are over."]));
  L.push("  reg started = 1'b0;");
  L = L.concat(comment("  ", [
    "step is the start's step, 0 to 8.",
    "It goes up after each step's byte.",
    "It stays at 9 once the LCD is started."
  ]));
  L.push("  reg [3:0] step = 4'd0;");
  L = L.concat(comment("  ", [
    "in_row is 0 while a row's address is sent.",
    "It's 1 while the row's characters are."
  ]));
  L.push("  reg in_row = 1'b0;");
  L = L.concat(comment("  ", [
    "row and col are the row and the column of the character being sent.",
    "They move on after each character, and back to 0 after the last."
  ]));
  L.push("  reg " + range(roww) + "row = " + dec(0, roww) + ";");
  L.push("  reg " + range(colw) + "col = " + dec(0, colw) + ";");
  L = L.concat(comment("  ", ["low is 1 while the byte's low 4 bits are sent."]));
  L.push("  reg low = 1'b0;");
  L = L.concat(comment("  ", [
    "part is the part of sending 4 bits.",
    "0 sets d, 1 raises enable, 2 lowers it.",
    "Each part lasts until count reaches wait_for."
  ]));
  L.push("  reg [1:0] part = 2'd0;");
  L = L.concat(comment("  ", [
    "count counts clock cycles from 0 up to wait_for.",
    "It starts again at 0 as the next part begins."
  ]));
  L.push("  reg " + rangeOf(cw) + "count = " + zeroOf(cw) + ";");
  L = L.concat(comment("  ", [
    "enable is the pulse on the LCD's E pin.",
    "e is enable a cycle later, with rs and d."
  ]));
  L.push("  reg enable = 1'b0;");
  L.push("  wire running = step == 4'd9;  // 1 once the LCD is started");
  L = L.concat(comment("  ", [
    "The byte to send: a row's address, then its characters.",
    "{a, b} joins bits.",
    "The 1 on top makes the address a command that moves the LCD's cursor."
  ]));
  L.push("  wire [7:0] text_byte = in_row ? character : {1'b1, row_start(row)};");
  L.push("  wire [7:0] byte_out = running ? text_byte : start(step);");
  L = L.concat(comment("  ", [
    "last is 1 while the 4 bits sent are the byte's last.",
    "That's its low half, or the top half alone in the start's first 4 steps."
  ]));
  L.push("  wire last = low || step < 4'd4;");
  L = L.concat(comment("  ", [
    "The pins are driven by registers, for clean edges.",
    "rs, d and e take their values a cycle late, all together.",
    "So the LCD sees the same timing."
  ]));
  L.push("  always @(posedge clk) begin");
  L.push("    rs <= running && in_row;");
  L.push("    d  <= low ? byte_out[3:0] : byte_out[7:4];");
  L.push("    e  <= enable;");
  L.push("  end");
  L = L.concat(comment("  ", [
    "wait_for is how long the part being sent lasts.",
    "always @(*) makes logic, not registers.",
    "wait_for follows the values it reads at once."
  ].concat(byClock ? ["[CW-1:0] takes a wait's low CW bits, count's width."] : [])));
  L.push("  reg " + rangeOf(cw) + "wait_for;");
  L.push("  always @(*) begin");
  L.push("    if (!started) begin");
  L.push("      wait_for = POWER" + (byClock ? "[CW-1:0]" : "") + ";");
  L.push("    end else if (part != 2'd2 || !last) begin");
  L.push("      wait_for = PULSE" + (byClock ? "[CW-1:0]" : "") + ";");
  L.push("    end else if (step < 4'd4) begin");
  L.push("      wait_for = SLOW" + (byClock ? "[CW-1:0]" : "") + ";");
  L.push("    end else if (!running) begin");
  L.push("      wait_for = CLEAR" + (byClock ? "[CW-1:0]" : "") + ";");
  L.push("    end else begin");
  L.push("      wait_for = CHAR" + (byClock ? "[CW-1:0]" : "") + ";");
  L.push("    end");
  L.push("  end");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L = L.concat(comment("      ", ["Reset: back to the start, as at power-up."]));
  L.push("      started  <= 1'b0;");
  L.push("      step     <= 4'd0;");
  L.push("      in_row   <= 1'b0;");
  L.push("      row      <= " + dec(0, roww) + ";");
  L.push("      col      <= " + dec(0, colw) + ";");
  L.push("      low      <= 1'b0;");
  L.push("      part     <= 2'd0;");
  L.push("      count    <= " + zeroOf(cw) + ";");
  L.push("      position <= " + dec(0, pw) + ";");
  L.push("      enable   <= 1'b0;");
  L.push("    end else if (count != wait_for) begin");
  L.push("      count <= count + " + (byClock ? "1'b1" : dec(1, cw)) + ";");
  L.push("    end else begin");
  L.push("      count <= " + zeroOf(cw) + ";");
  L.push("      if (!started) begin");
  L.push("        started <= 1'b1;");
  L.push("      end else if (part == 2'd0) begin");
  L.push("        enable <= 1'b1;");
  L.push("        part   <= 2'd1;");
  L.push("      end else if (part == 2'd1) begin");
  L.push("        enable <= 1'b0;");
  L.push("        part   <= 2'd2;");
  L.push("      end else begin");
  L.push("        part <= 2'd0;");
  L.push("        low  <= !last;");
  L.push("        if (last && !running) begin");
  L.push("          step <= step + 4'd1;");
  L.push("        end else if (last && !in_row) begin");
  L.push("          in_row <= 1'b1;");
  L.push("        end else if (last) begin");
  L.push("          position <= position == " + dec(n - 1, pw) + " ? " + dec(0, pw) + " : position + " + dec(1, pw) + ";");
  L.push("          col <= col == " + dec(cols - 1, colw) + " ? " + dec(0, colw) + " : col + " + dec(1, colw) + ";");
  L.push("          if (col == " + dec(cols - 1, colw) + ") begin");
  L.push("            in_row <= 1'b0;");
  L.push("            row    <= row == " + dec(rows - 1, roww) + " ? " + dec(0, roww) + " : row + " + dec(1, roww) + ";");
  L.push("          end");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  return {
    text: verible(L), file: name + (byClock ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, paramOverrides([clockP])),
    // The name suggested says its size: lcd_16x2.
    module_name: "lcd_" + cols + "x" + rows,
    // A clock without a default has no value here (the instantiation's is
    // only an example), so the screens per second are left out.
    results: (clockP.mode === "required" ? [] : [
      { id: "refresh", label: "Screens per second" + (byClock ? ", as instantiated" : ""), value: Math.round(fps) }
    ]).concat([
      { id: "characters", label: "Characters", value: n }
    ])
  };
}
