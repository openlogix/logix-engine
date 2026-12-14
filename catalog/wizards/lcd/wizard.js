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
      (/reset$/.test(port) ? " = 1'b0;  // 1 resets " + name : ";"));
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
  var cw = bitsFor(waits[0][1] - 1);
  var n = cols * rows;
  var pw = bitsFor(n - 1);
  var colw = bitsFor(cols - 1);
  var roww = bitsFor(rows - 1);
  // Cycles for a byte: 5 short waits and a character's wait, each one more.
  var byteCycles = 5 * us + Math.round(50 * mhz) + 6;
  var fps = mhz * 1e6 / (byteCycles * rows * (cols + 1));
  var L = comment("", [
    "HD44780 LCD: shows " + rows + " rows of " + cols + " characters on a character LCD with an " +
      "HD44780 controller (or one like it), in 4-bit mode, writing only.",
    "After starting the LCD it sends every character again and again, about " + Math.round(fps) +
      " times a second, asking for each character by its position: 0 to " + (cols - 1) + " is the first row, " +
      cols + " to " + (2 * cols - 1) + " the second, and so on.",
    "The LCD's RW pin must be at 0 (ground), and its D0 to D3 pins are unused."
  ]);
  L.push("module " + name + " (");
  var p = [
    ["input", "wire", 1, "clk", fmt(mhz, 6) + " MHz"],
    ["input", "wire", 8, "character", "At position, such as 8'd65 for A"],
    ["output", "reg", pw, "position = " + dec(0, pw), "The character it wants"],
    ["output", "wire", 1, "rs", "LCD RS: 0 for a command"],
    ["output", "reg", 1, "e = 1'b0", "LCD E: it reads d as E falls"],
    ["output", "wire", 4, "d", "LCD D4 to D7"]
  ];
  L = L.concat(ports(p));
  L.push(");");
  L.push("  // Waits, in clock cycles.");
  var ww = 0;
  waits.forEach(function (w) { if (w[0].length > ww) ww = w[0].length; });
  waits.forEach(function (w) {
    L.push("  localparam " + w[0] + " = " + dec(w[1] - 1, cw) + ";  // " + w[2]);
  });
  L.push("  // The steps that start the LCD: three 3s and a 2 (4 bits each) to set");
  L.push("  // 4-bit mode, then 40 (2 lines), 8 (display off), 1 (clear), 6 (move");
  L.push("  // right) and 12 (display on, no cursor).");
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
  L.push("  // Where each row starts in the LCD's memory.");
  L.push("  function [6:0] row_start(input " + range(roww) + "r);");
  L.push("    case (r)");
  var starts = [0, 64, cols, 64 + cols];
  for (var r = 0; r < rows - 1; r++) L.push("      " + dec(r, roww) + ": row_start = " + dec(starts[r], 7) + ";");
  L.push("      default: row_start = " + dec(starts[rows - 1], 7) + ";");
  L.push("    endcase");
  L.push("  endfunction");
  L.push("  reg started = 1'b0;  // The 50 ms after power on are over");
  L.push("  reg [3:0] step = 4'd0;  // The start's step; 9 once it's done");
  L.push("  reg in_row = 1'b0;  // 0: the row's address is next; 1: a character");
  L.push("  reg " + range(roww) + "row = " + dec(0, roww) + ";");
  L.push("  reg " + range(colw) + "col = " + dec(0, colw) + ";");
  L.push("  reg low = 1'b0;  // Sending the byte's low 4 bits");
  L.push("  reg [1:0] part = 2'd0;  // 0: d set, 1: e at 1, 2: e back at 0");
  L.push("  reg [" + (cw - 1) + ":0] count = " + dec(0, cw) + ";");
  L.push("  wire running = step == 4'd9;");
  L.push("  // A row's address, then its characters.");
  L.push("  wire [7:0] text_byte = in_row ? character : {1'b1, row_start(row)};");
  L.push("  wire [7:0] byte_out = running ? text_byte : start(step);");
  L.push("  // The start's first 4 steps send only their top 4 bits.");
  L.push("  wire last = low || step < 4'd4;");
  L.push("  assign rs = running && in_row;");
  L.push("  assign d  = low ? byte_out[3:0] : byte_out[7:4];");
  L.push("  wire [" + (cw - 1) + ":0] wait_for = !started ? POWER :");
  L.push("      part != 2'd2 || !last ? PULSE :");
  L.push("      step < 4'd4 ? SLOW : !running ? CLEAR : CHAR;");
  L.push("  always @(posedge clk) begin");
  L.push("    count <= count == wait_for ? " + dec(0, cw) + " : count + " + dec(1, cw) + ";");
  L.push("    if (count == wait_for) begin");
  L.push("      if (!started) begin");
  L.push("        started <= 1'b1;");
  L.push("      end else if (part == 2'd0) begin");
  L.push("        e    <= 1'b1;");
  L.push("        part <= 2'd1;");
  L.push("      end else if (part == 2'd1) begin");
  L.push("        e    <= 1'b0;");
  L.push("        part <= 2'd2;");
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
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, p),
    results: [
      { id: "refresh", label: "Screens per second", value: Math.round(fps) },
      { id: "characters", label: "Characters", value: n }
    ]
  };
}
