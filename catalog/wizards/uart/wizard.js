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

// The declaration of `mem`, the memory's words, with its comment: one
// sentence a line (docs/wizards.md).
function memoryDecl(width, depth) {
  if (typeof width !== "number") {
    return [
      "  // mem holds the words: DEPTH of WIDTH bits, mem[0] to mem[DEPTH - 1].",
      "  // The FPGA keeps them in its block RAM.",
      "  reg [WIDTH-1:0] mem[0:DEPTH-1];"
    ];
  }
  return [
    "  // mem holds the words: " + depth + " of " + width + (width > 1 ? " bits" : " bit") +
      ", mem[0] to mem[" + (depth - 1) + "].",
    "  // The FPGA keeps them in its block RAM.",
    "  reg " + range(width) + "mem[0:" + (depth - 1) + "];"
  ];
}

// A FIFO module with one clock, first-word fall-through: read_data shows
// the oldest word whenever empty is 0, and read takes it. `depth` is a
// power of 2. Its lines, from "module" to "endmodule".
function fifoPorts(width, depth, noCount) {
  var c = bitsFor(depth);
  var list = [
    ["input", "wire", 1, "clk", "Acts on its rising edges"],
    ["input", "wire", 1, "reset", "1: empty it"],
    ["input", "wire", width, "write_data", "The word to store"],
    ["input", "wire", 1, "write", "1: store write_data"],
    ["output", "reg", 1, "full = 1'b0", "1: no room, write is ignored"],
    ["output", "reg", width, "read_data = " + dec(0, width), "The oldest word, unless empty"],
    ["output", "wire", 1, "empty", "1: nothing to read"],
    ["input", "wire", 1, "read", "1: take read_data"]
  ];
  if (!noCount) list.push(["output", "reg", c, "count = " + dec(0, c), "The words it holds"]);
  return list;
}

// With `noCount`, count is kept inside, not a port (the FIFO and UART Wizards').
function fifoModule(name, width, depth, noCount) {
  var a = bitsFor(depth - 1);
  var c = bitsFor(depth);
  var L = ["module " + name + " ("];
  L = L.concat(ports(fifoPorts(width, depth, noCount)));
  L.push(");");
  L = L.concat(memoryDecl(width, depth));
  if (noCount) {
    L.push("  // The words it holds, read_data's included.");
    L.push("  reg " + range(c) + "count = " + dec(0, c) + ";");
  }
  L.push("  // write_addr: where the next word written goes in mem.");
  L.push("  // read_addr: where read_data's next word comes from.");
  L.push("  // Each moves on by one a word, and wraps from the last word to 0 by itself.");
  L.push("  reg " + range(a) + "write_addr = " + dec(0, a) + ";");
  L.push("  reg " + range(a) + "read_addr = " + dec(0, a) + ";");
  L.push("  // 1 while read_data holds a word, the oldest; empty is its opposite.");
  L.push("  reg read_valid = 1'b0;");
  L.push("  // put: write_data goes in at this edge (write is 1, full and reset are 0).");
  L.push("  // take: read_data's word goes out (read is 1, empty and reset are 0).");
  L.push("  // When full, a write is ignored, even with a read in the same cycle.");
  L.push("  // When empty, a read is ignored, even with a write in the same cycle.");
  L.push("  wire put = write && !full && !reset;");
  L.push("  wire take = read && read_valid && !reset;");
  L.push("  // load: read_data takes the next word from mem at this edge.");
  L.push("  // It does when read_data is free or being taken, and mem has a word left.");
  L.push("  // count includes read_data's word: mem has another when count > read_valid.");
  L.push("  // {" + (c - 1) + "'d0, read_valid} widens read_valid to count's " + c + " bits.");
  L.push("  wire load = (!read_valid || take) && count > {" + dec(0, c - 1) + ", read_valid} && !reset;");
  L.push("  assign empty = !read_valid;");
  L.push("  // The memory and read_data, which reset leaves as they are.");
  L.push("  always @(posedge clk) begin");
  L.push("    if (put) mem[write_addr] <= write_data;");
  L.push("    if (load) read_data <= mem[read_addr];");
  L.push("  end");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      write_addr <= " + dec(0, a) + ";");
  L.push("      read_addr <= " + dec(0, a) + ";");
  L.push("      read_valid <= 1'b0;");
  L.push("      count <= " + dec(0, c) + ";");
  L.push("      full <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (put) write_addr <= write_addr + " + dec(1, a) + ";");
  L.push("      if (load) read_addr <= read_addr + " + dec(1, a) + ";");
  L.push("      if (load) read_valid <= 1'b1;");
  L.push("      else if (take) read_valid <= 1'b0;");
  L.push("      // count goes up by one when a word goes in, and down when one goes out.");
  L.push("      // It stays when both happen in the same cycle.");
  L.push("      if (put && !take) count <= count + " + dec(1, c) + ";");
  L.push("      else if (take && !put) count <= count - " + dec(1, c) + ";");
  L.push("      // full turns on as a word fills the last free place.");
  L.push("      // It turns off as a word goes out.");
  L.push("      if (put && !take && count == " + dec(depth - 1, c) + ") full <= 1'b1;");
  L.push("      else if (take) full <= 1'b0;");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  return L;
}

// The checks both FIFO Wizards share; `least` is the smallest depth.
function fifoChecks(params, least) {
  var bad = badName("module name", params.module_name);
  if (bad) return bad;
  if (!(params.width >= 1 && params.width <= 128 && params.width === Math.floor(params.width))) {
    return "The width must be 1 to 128 bits.";
  }
  var d = params.depth;
  if (!(d >= least && d <= 65536 && Math.pow(2, Math.round(Math.log(d) / Math.LN2)) === d)) {
    return "The depth must be a power of 2 from " + least + " to 65536, such as 16, 512 or 4096.";
  }
  return null;
}

// ---------- The UART Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

// The module name for these values (docs/wizards.md, Generic and specific
// modules): uart, its part (_tx, _rx), then the baud rate unless it's a
// parameter, such as uart_115200 or uart_tx_9600. Never its FIFOs (the
// user's decision, 2026-12-18).
function suggestedName(params) {
  var name = "uart" + (params.parts === "tx" ? "_tx" : params.parts === "rx" ? "_rx" : "");
  if ((params.baud_mode || "hard_coded") === "hard_coded") name += "_" + String(params.baud).replace(".", "_");
  return name;
}

// Each direction's FIFO depth in bytes, 0 for none or for a direction the
// module doesn't have (its field is hidden then, and has no value).
function fifoDepths(params) {
  var depth = function (v) { return !v || v === "none" ? 0 : Number(v.replace("depth", "")); };
  return {
    tx: params.parts === "rx" ? 0 : depth(params.tx_fifo),
    rx: params.parts === "tx" ? 0 : depth(params.rx_fifo)
  };
}

// The baud rate a required BAUD's instantiation sets.
var EXAMPLE_BAUD = 115200;

// The clock and the baud rate (docs/wizards.md, mode_for): each a number,
// built into the module, or a parameter, CLOCK_HZ and BAUD, optional (with
// the field's value as its default) or required (no default: the
// instantiation sets an example, the board's first clock, 115200 baud).
// The clock cycles per bit are then CYCLES, from them. `mhz` and `baud`
// are the values the results are for: the fixed ones, the defaults or the
// instantiation's.
function uartRates(params, context) {
  var c = clocks(context);
  var s = {
    cMode: params.clock_mode || "hard_coded",
    bMode: params.baud_mode || "hard_coded",
    mhz: params.clock_mhz !== undefined ? params.clock_mhz : c.length ? c[0].mhz : 12,
    baud: params.baud !== undefined ? params.baud : EXAMPLE_BAUD
  };
  s.byParam = s.cMode !== "hard_coded" || s.bMode !== "hard_coded";
  s.hz = Math.round(s.mhz * 1e6);
  // In the module's Verilog: the clock in Hz and the baud rate.
  s.clock = s.cMode === "hard_coded" ? String(s.hz) : "CLOCK_HZ";
  s.rate = s.bMode === "hard_coded" ? String(s.baud) : "BAUD";
  return s;
}

// The parameters' lines, from "module" to ") (", or the plain module line.
function uartHeader(name, s) {
  if (!s.byParam) return ["module " + name + " ("];
  var items = [];
  if (s.cMode === "optional") items.push(["parameter integer CLOCK_HZ = " + s.hz, "clk's frequency in Hz"]);
  if (s.cMode === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
  if (s.bMode === "optional") items.push(["parameter integer BAUD = " + s.baud, "the baud rate"]);
  if (s.bMode === "required") items.push(["parameter integer BAUD", "required, the baud rate"]);
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

function run(params, context) {
  var name = params.module_name;
  var hasTx = params.parts !== "rx";
  var hasRx = params.parts !== "tx";
  var s = uartRates(params, context);
  var byParam = s.byParam;
  if (s.cMode === "optional" && Math.abs(params.clock_mhz * 1e6 - s.hz) > 1e-6) {
    return { error: "CLOCK_HZ's default must be a whole number of Hz, and " +
      fmt(params.clock_mhz, 9) + " MHz isn't." };
  }
  if (s.bMode === "optional" && params.baud !== Math.floor(params.baud)) {
    return { error: "BAUD's default must be a whole number, and " + params.baud + " isn't." };
  }
  var clockHz = s.mhz * 1e6;
  var baud = s.baud;
  var depths = fifoDepths(params);
  var txFifo = depths.tx > 0;
  var rxFifo = depths.rx > 0;

  var bad = badName("module name", name);
  if (bad) return { error: bad };
  if (!(clockHz > 0) || !(baud > 0)) return { error: "The clock and the baud rate must be more than 0." };

  // A clock or baud rate without a default has no value here (the
  // instantiation's is only an example), so nothing is said of the rate.
  var unknown = s.cMode === "required" || s.bMode === "required";
  var cycles = Math.round(clockHz / baud);
  if (cycles < 8 && !unknown) {
    return { error: "A " + fmt(s.mhz, 6) + " MHz clock can't make " + baud +
      " baud. The clock must be at least 8 times the baud rate." };
  }
  var real = clockHz / cycles;
  // Rounded to 0.01%, and never -0 (a baud rate a bit slow that rounds to 0).
  var errorPct = Math.round((real - baud) / baud * 10000) / 100 || 0;
  var tooFar = Math.abs(errorPct) > 2;
  var warnings = [];
  if (tooFar && !unknown) {
    warnings.push("The baud rate" + (byParam ? ", as instantiated," : "") + " is " +
      fmt(Math.abs(errorPct), 2) + "% off " + baud +
      ", and more than 2% may lose bytes. Choose a baud rate that divides the clock better.");
  }

  var cw = bitsFor(cycles - 1);
  // The cycle counts: W bits, its zero, one, a bit's last cycle and half a
  // bit, as numbers or from CYCLES.
  var cwRange = byParam ? "[W-1:0] " : range(cw);
  var zero = byParam ? "{W{1'b0}}" : dec(0, cw);
  var one = byParam ? "1'b1" : dec(1, cw);
  var last = byParam ? "LAST[W-1:0]" : dec(cycles - 1, cw);
  var half = byParam ? "HALF[W-1:0]" : dec(Math.floor(cycles / 2) - 1, cw);
  // One FIFO module serves both directions when their sizes match: else
  // each has its own.
  var oneFifo = !(txFifo && rxFifo) || depths.tx === depths.rx;
  var txFifoName = oneFifo ? name + "_fifo" : name + "_tx_fifo";
  var rxFifoName = oneFifo ? name + "_fifo" : name + "_rx_fifo";
  var what = hasTx && hasRx ? "a transmitter and a receiver" : hasTx ? "a transmitter" : "a receiver";
  var points = ["8N1 is 8 data bits, no parity and 1 stop bit."];
  if (byParam) {
    if (s.cMode === "optional") points.push("CLOCK_HZ, the clock in Hz, is " + s.hz + " unless the instantiation sets it.");
    if (s.cMode === "required") points.push("CLOCK_HZ, the clock in Hz, has no default: the instantiation sets it.");
    if (s.bMode === "optional") points.push("BAUD, the baud rate, is " + s.baud + " unless the instantiation sets it.");
    if (s.bMode === "required") points.push("BAUD, the baud rate, has no default: the instantiation sets it.");
    points = points.concat([
      "Each bit lasts CYCLES clk cycles: the clock over the baud rate, rounded.",
      "A clock less than 8 times the baud rate stops the build.",
      "Keep the clock / CYCLES within 2% of the baud rate at the other end."
    ]);
  } else {
    points = points.concat([
      "Each bit lasts " + cycles + " cycles of the " + fmt(params.clock_mhz, 6) + " MHz clock.",
      "That makes " + fmt(real, 1) + " baud" + (real === baud ? ", exact." : errorPct === 0 ? ", less than 0.01% off." :
        ", " + fmt(Math.abs(errorPct), 2) + "% " + (errorPct > 0 ? "fast." : "slow."))
    ]);
  }
  if (txFifo && rxFifo && depths.tx === depths.rx) {
    points.push("A " + depths.tx + "-byte FIFO holds the bytes to send, and another those received.");
  } else {
    if (txFifo) points.push("A " + depths.tx + "-byte FIFO holds the bytes to send.");
    if (rxFifo) points.push("A " + depths.rx + "-byte FIFO holds the bytes received.");
  }
  if (hasTx && txFifo) {
    points = points.concat([
      "tx_valid puts tx_data in the TX FIFO in a cycle when tx_ready is 1.",
      "tx_ready is 0 while the TX FIFO is full, and tx_valid is ignored then.",
      "The bytes in the TX FIFO are sent one after the other."
    ]);
  } else if (hasTx) {
    points = points.concat([
      "tx_valid sends tx_data in a cycle when tx_ready is 1.",
      "tx_ready is 0 while a byte is sent, and tx_valid is ignored then."
    ]);
  }
  if (rxFifo) {
    points = points.concat([
      "rx_valid is 1 while a byte waits: rx_data shows the oldest.",
      "rx_read takes it, and the next byte shows right after.",
      "rx_read while rx_valid is 0 is ignored.",
      "A byte that comes with the RX FIFO full is lost: rx_lost is 1 for a cycle."
    ]);
  } else if (hasRx) {
    points = points.concat([
      "rx_valid is 1 for a cycle when rx_data gets a byte: take it then.",
      "rx_data keeps the byte until the next one replaces it."
    ]);
  }
  if (hasRx) points.push("A byte without its stop bit is dropped: rx_error is 1 for a cycle.");
  points.push("It has no parity bit and no flow control (RTS and CTS).");
  points.push("While reset is 1, it stops, and a byte being sent or received is lost.");
  if (hasTx) points.push("tx is 1 during reset, as when the line rests.");
  if (txFifo || rxFifo) points.push("Reset empties the " + (txFifo && rxFifo ? "FIFOs." : "FIFO."));
  if (hasRx && !rxFifo) points.push("Reset sets rx_data to 0.");
  if (tooFar && !byParam) {
    points = points.concat([
      "Warning: it's " + fmt(Math.abs(errorPct), 2) + "% off, and more than 2% may lose bytes.",
      "Choose a baud rate that divides the clock better."
    ]);
  }
  var L = describe("UART: " + what + " at " + s.rate + " baud, 8N1.", points);

  var p = [["input", "wire", 1, "clk", s.cMode !== "hard_coded" ? "CLOCK_HZ Hz" : fmt(s.mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, drop what it holds"]];
  if (hasTx) {
    p.push(["input", "wire", 8, "tx_data", "The byte to send"]);
    p.push(["input", "wire", 1, "tx_valid", "1: send tx_data, if tx_ready"]);
    p.push(["output", "wire", 1, "tx_ready", "1: it can take a byte"]);
    p.push(["output", "wire", 1, "tx", "The serial line out"]);
  }
  if (hasRx) {
    p.push(["input", "wire", 1, "rx", "The serial line in"]);
    if (rxFifo) {
      p.push(["output", "wire", 8, "rx_data", "The oldest byte received"]);
      p.push(["output", "wire", 1, "rx_valid", "1: rx_data holds a byte"]);
      p.push(["input", "wire", 1, "rx_read", "1: take rx_data and show the next"]);
      p.push(["output", "reg", 1, "rx_lost = 1'b0", "1 for a cycle: FIFO full, byte lost"]);
    } else {
      p.push(["output", "reg", 8, "rx_data = 8'd0", "The last byte received"]);
      p.push(["output", "reg", 1, "rx_valid = 1'b0", "1 for a cycle when a byte arrives"]);
    }
    p.push(["output", "reg", 1, "rx_error = 1'b0", "1 for a cycle: no stop bit"]);
  }
  L = L.concat(uartHeader(name, s));
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L.push("");
    L = L.concat(comment("  ", [
      "CYCLES is the clk cycles per bit: the clock over the baud rate, rounded.",
      "W is the cycle counts' width in bits, enough for 0 to CYCLES - 1.",
      "LAST is a bit's last cycle."
    ].concat(hasRx ? ["HALF is the wait from a start bit's fall to its middle."] : [],
      ["{W{1'b0}} is W bits of 0.",
        "[W-1:0] takes the low W bits of a number, the counts' width."])));
    L.push("  localparam integer CYCLES = (" + s.clock + " + " + s.rate + " / 2) / " + s.rate + ";");
    L.push("  localparam W = $clog2(CYCLES);");
    L.push("  localparam integer LAST = CYCLES - 1;");
    if (hasRx) L.push("  localparam integer HALF = CYCLES / 2 - 1;");
    L.push("  // A clock less than 8 times the baud rate stops the build.");
    L.push("  if (CYCLES < 8) begin : g_cycles_check");
    L.push("    $error(\"The clock must be 8 or more times the baud rate.\");");
    L.push("  end");
  }

  if (hasTx) {
    L.push("");
    L = L.concat(comment("  ", [
      "Transmitter: a start bit (0), 8 data bits from bit 0, then a stop bit (1).",
      "The line rests at 1."
    ]));
    var data = "tx_data", valid = "tx_valid", ready = "tx_ready";
    if (txFifo) {
      L = L.concat(comment("  ", ["tx_fifo holds the bytes to send: tx_byte is the oldest."]));
      L.push("  wire [7:0] tx_byte;");
      L.push("  wire tx_empty;");
      L.push("  wire tx_full;");
      L.push("  wire tx_take;");
      L.push("  assign tx_ready = !tx_full;");
      L.push("  " + txFifoName + " tx_fifo (");
      L = L.concat(connections("      ", [["clk", "clk"], ["reset", "reset"], ["write_data", "tx_data"], ["write", "tx_valid"],
        ["full", "tx_full"], ["read_data", "tx_byte"], ["empty", "tx_empty"], ["read", "tx_take"]]));
      L.push("  );");
      data = "tx_byte";
      valid = "!tx_empty";
      ready = "tx_idle";
    }
    L.push("  reg [9:0] tx_bits = 10'd0;  // The bits to send, the next at bit 0");
    L.push("  reg [3:0] tx_left = 4'd0;  // The bits left to send");
    L.push("  reg tx_busy = 1'b0;  // 1 while bits are left");
    L.push("  reg " + cwRange + "tx_cycle = " + zero + ";  // Cycles into the bit being sent");
    if (txFifo) {
      L.push("  wire tx_idle = !tx_busy;");
      L.push("  assign tx_take = tx_idle && !tx_empty;");
    } else {
      L.push("  assign tx_ready = !tx_busy;");
    }
    L.push("  assign tx = " + ready + " ? 1'b1 : tx_bits[0];");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      tx_bits  <= 10'd0;");
    L.push("      tx_left  <= 4'd0;");
    L.push("      tx_busy  <= 1'b0;");
    L.push("      tx_cycle <= " + zero + ";");
    L.push("    end else if (" + ready + ") begin");
    L.push("      if (" + valid + ") begin");
    L.push("        // {} joins bits: the stop bit, the byte, then the start bit at bit 0.");
    L.push("        tx_bits  <= {1'b1, " + data + ", 1'b0};");
    L.push("        tx_left  <= 4'd10;");
    L.push("        tx_busy  <= 1'b1;");
    L.push("        tx_cycle <= " + zero + ";");
    L.push("      end");
    L.push("    end else if (tx_cycle == " + last + ") begin");
    L.push("      tx_bits  <= tx_bits >> 1;");
    L.push("      tx_left  <= tx_left - 4'd1;");
    L.push("      tx_busy  <= tx_left != 4'd1;");
    L.push("      tx_cycle <= " + zero + ";");
    L.push("    end else begin");
    L.push("      tx_cycle <= tx_cycle + " + one + ";");
    L.push("    end");
    L.push("  end");
  }

  if (hasRx) {
    L.push("");
    L = L.concat(comment("  ", [
      "Receiver: it finds a start bit by the line's fall.",
      "Then it reads each bit in its middle.",
      "rx_low is rx, inverted, shifted in each cycle.",
      "Its bit 1 has gone through two flip-flops: it has settled in step with clk.",
      "Its bit 2 is bit 1's value a cycle before.",
      "All 0 while the line rests at 1."
    ]));
    L.push("  reg [2:0] rx_low = 3'd0;");
    L.push("  wire low = rx_low[1];  // 1 while the line is low");
    L.push("  reg [3:0] rx_left = 4'd0;  // The bits left to read: 10 at the start bit");
    L.push("  reg " + cwRange + "rx_wait = " + zero + ";  // Cycles to the next bit's middle");
    L.push("  reg [7:0] rx_bits = 8'd0;  // The data bits read, each in at bit 7");
    var out = rxFifo ? "rx_byte" : "rx_data", got = rxFifo ? "rx_got" : "rx_valid";
    if (rxFifo) {
      L.push("  reg [7:0] rx_byte = 8'd0;  // The last byte received, for the FIFO");
      L.push("  reg rx_got = 1'b0;  // 1 for a cycle when rx_byte is new");
      L.push("  wire rx_full;");
    }
    L.push("  always @(posedge clk) begin");
    L.push("    rx_low <= {rx_low[1:0], !rx};");
    L.push("    " + got + " <= 1'b0;");
    L.push("    rx_error <= 1'b0;");
    if (rxFifo) L.push("    rx_lost <= rx_got && rx_full;");
    L.push("    if (reset) begin");
    L.push("      // The last assignment in a cycle wins: these override the ones above.");
    L.push("      rx_low  <= 3'd0;");
    if (rxFifo) L.push("      rx_lost <= 1'b0;");
    L.push("      rx_left <= 4'd0;");
    L.push("      rx_wait <= " + zero + ";");
    L.push("      rx_bits <= 8'd0;");
    L.push("      " + out + " <= 8'd0;");
    L.push("    end else if (rx_left == 4'd0) begin");
    L.push("      if (low && !rx_low[2]) begin");
    L.push("        rx_left <= 4'd10;");
    L.push("        rx_wait <= " + half + ";");
    L.push("      end");
    L.push("    end else if (rx_wait != " + zero + ") begin");
    L.push("      rx_wait <= rx_wait - " + one + ";");
    L.push("    end else begin");
    L.push("      rx_wait <= " + last + ";");
    L.push("      rx_left <= rx_left - 4'd1;");
    L.push("      if (rx_left == 4'd10) begin");
    L.push("        if (!low) rx_left <= 4'd0;  // A glitch, not a start bit");
    L.push("      end else if (rx_left != 4'd1) begin");
    L.push("        rx_bits <= {!low, rx_bits[7:1]};");
    L.push("      end else if (low) begin");
    L.push("        rx_error <= 1'b1;  // No stop bit");
    L.push("      end else begin");
    L.push("        " + out + " <= rx_bits;");
    L.push("        " + got + " <= 1'b1;");
    L.push("      end");
    L.push("    end");
    L.push("  end");
    if (rxFifo) {
      L = L.concat(comment("  ", ["rx_fifo holds the bytes received: rx_data is the oldest."]));
      L.push("  wire rx_empty;");
      L.push("  assign rx_valid = !rx_empty;");
      L.push("  " + rxFifoName + " rx_fifo (");
      L = L.concat(connections("      ", [["clk", "clk"], ["reset", "reset"], ["write_data", "rx_byte"], ["write", "rx_got"],
        ["full", "rx_full"], ["read_data", "rx_data"], ["empty", "rx_empty"], ["read", "rx_read"]]));
      L.push("  );");
    }
  }
  L.push("endmodule");
  if (oneFifo && (txFifo || rxFifo)) {
    L.push("");
    L = L.concat(comment("", ["The FIFO of " + name + "."]));
    L = L.concat(fifoModule(txFifo ? txFifoName : rxFifoName, 8, depths.tx || depths.rx, true));
  } else if (txFifo && rxFifo) {
    L.push("");
    L = L.concat(comment("", ["The TX FIFO of " + name + ": the bytes to send."]));
    L = L.concat(fifoModule(txFifoName, 8, depths.tx, true));
    L.push("");
    L = L.concat(comment("", ["The RX FIFO of " + name + ": the bytes received."]));
    L = L.concat(fifoModule(rxFifoName, 8, depths.rx, true));
  }

  var overrides = [];
  if (s.cMode === "required") overrides.push(["CLOCK_HZ", s.hz]);
  if (s.bMode === "required") overrides.push(["BAUD", s.baud]);
  var as = byParam ? ", as instantiated" : "";
  var r = {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, overrides),
    results: unknown ? [] : [
      { id: "cycles", label: "Clock cycles per bit" + as, value: cycles },
      { id: "baud", label: "Baud rate" + as, value: Number(fmt(real, 1)), unit: "baud", emphasize: tooFar },
      { id: "error", label: "Error" + as, value: errorPct, unit: "%", emphasize: tooFar }
    ],
    module_name: suggestedName(params)
  };
  if (warnings.length) r.warnings = warnings;
  return r;
}

// An instance's connections, as Verible lines them up: [port, net].
function connections(ind, list) {
  var width = 0;
  list.forEach(function (c) { width = Math.max(width, c[0].length); });
  return list.map(function (c, i) {
    return ind + "." + pad(c[0], width) + "(" + c[1] + ")" + (i < list.length - 1 ? "," : "");
  });
}
