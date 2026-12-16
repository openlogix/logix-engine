// ---------- Shared by every Wizard's script (each file stands alone) ----------

var FAMILY_NAMES = {
  ice40: "iCE40", ecp5: "ECP5", gw1n: "GW1N", gw2a: "GW2A", gw5a: "GW5A",
  artix7: "Artix-7", spartan7: "Spartan-7", zynq7000: "Zynq-7000"
};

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
      // Verible lines up a group across its comment lines.
      if (/^\s*\/\//.test(out[j])) { j++; continue; }
      var d = decl.exec(out[j]);
      if (!d || d[1] !== m[1]) break;
      var n = re.exec(out[j]);
      if (n) width = Math.max(width, n[3].length); else all = false;
      j++;
    }
    for (var k = i; all && k < j; k++) {
      var p = re.exec(out[k]);
      if (!p) continue;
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
// ---------- The SPI Flash Wizard ----------

// Why a family can't use it (families it can: iCE40, ECP5, Artix-7, Spartan-7).
var GOWIN_PINS = "Their flash pins are the FPGA's configuration pins, which a design can use " +
  "only with a build option Logix Engine doesn't give.";
var NOT_ON = {
  gw1n: GOWIN_PINS,
  gw2a: GOWIN_PINS,
  gw5a: GOWIN_PINS,
  zynq7000: "Their flash belongs to the processor, not to the FPGA's logic."
};

// The first 64 KB block after the bitstream, by device (the uncompressed
// bitstream's size, measured with Logix Engine's builds): nextpnr's device
// for iCE40 and ECP5, the part's start for Artix-7 and Spartan-7.
var BITSTREAM_END = {
  up5k: 0x20000, up3k: 0x20000,
  hx8k: 0x30000, hx4k: 0x30000, lp8k: 0x30000, lp4k: 0x30000,
  hx1k: 0x10000, lp1k: 0x10000,
  "12k": 0x90000, "25k": 0x90000, "um-25k": 0x90000, "um5g-25k": 0x90000,
  "45k": 0x100000, "um-45k": 0x100000, "um5g-45k": 0x100000,
  "85k": 0x1E0000, "um-85k": 0x1E0000, "um5g-85k": 0x1E0000,
  xc7a15t: 0x220000, xc7a35t: 0x220000, xc7a50t: 0x220000,
  xc7a75t: 0x3B0000, xc7a100t: 0x3B0000,
  xc7s25: 0x130000, xc7s50: 0x220000
};

function bitstreamEnd(context) {
  var f = context.fpga;
  if (f.family === "ice40" || f.family === "ecp5") return BITSTREAM_END[f.nextpnr_device] || null;
  var m = /^(xc7[as]\d+t?)/.exec(String(f.part_number).toLowerCase());
  return m ? BITSTREAM_END[m[1]] || null : null;
}

function available(context) {
  var why = NOT_ON[context.fpga.family];
  if (why) {
    return "The SPI Flash Wizard doesn't work on " + FAMILY_NAMES[context.fpga.family] +
      " FPGAs. " + why;
  }
  if (!resource(context, "spi_flash")) {
    return "The SPI Flash Wizard needs a board whose SPI flash is described, and " +
      context.board.name + " has none.";
  }
  return null;
}

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
    // As fast as the clock allows, up to 20 MHz, which every SPI flash takes:
    // a frequency it makes exactly (rounded up to 0.1 Hz).
    var hz = c[0].mhz * 1e6;
    out.sck_hz = Math.ceil(hz / (2 * Math.ceil(hz / 40e6 - 1e-9)) * 10) / 10;
  }
  return out;
}

// The module name for these values (docs/wizards.md, Generic and specific
// modules): spi_flash and SCK's frequency, such as spi_flash_6mhz. No
// Parameter mode: the module drives the board's own flash pins, through a
// family's configuration cell on ECP5 and Xilinx, and its wake-up wait is
// counted in clock cycles, so it's made for one board and one clock.
function suggestedName(params) {
  return "spi_flash_" + freqName(params.sck_hz);
}

function run(params, context) {
  var why = available(context);
  if (why) return { error: why };
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var clockHz = params.clock_mhz * 1e6, asked = params.sck_hz;
  if (!(clockHz > 0) || !(asked > 0)) return { error: "The clock and SCK's frequency must be more than 0." };
  var family = context.fpga.family;
  var flash = resource(context, "spi_flash");
  var f = flash.r;
  // ECP5 and Xilinx drive the flash's clock through their configuration
  // clock pin: USRMCLK, STARTUPE2.
  var cell = family === "ecp5" ? "USRMCLK" : family === "ice40" ? null : "STARTUPE2";
  var erase = params.erase_size === "block_64k" ? 0xD8 : 0x20;
  if (!cell && !f.clk) return { error: "The board's SPI flash has no clock pin." };
  var half = Math.max(1, Math.ceil(clockHz / (2 * asked) - 1e-9));
  var real = clockHz / (2 * half);
  var off = Math.abs(real - asked) / asked > 0.005;
  var warnings = [];
  if (asked > clockHz / 2) {
    warnings.push("SCK can be at most half the clock, so it gets " + fmt(real / 1e6, 6) + " MHz.");
  }
  // Release from power-down takes a few µs; 50 µs covers every flash.
  var wake = Math.ceil(50e-6 * clockHz);
  var cw = bitsFor(half - 1), ww = bitsFor(wake);
  var end = bitstreamEnd(context);
  var L = describe("SPI flash: reads, programs and erases the FPGA's SPI flash.", [
    "It's the flash the FPGA loads its design from.",
    "SCK runs at " + fmtHz(real) + " from a " + fmt(params.clock_mhz, 6) + " MHz clock.",
    "A read gives bytes one by one.",
    "A program writes 1 to 256 bytes in one 256-byte page of erased memory.",
    "An erase sets a " + (erase === 0x20 ? "4 KB sector" : "64 KB block") + " to 1s.",
    "The FPGA's own bitstream comes first in the flash."
  ].concat(end ? ["The memory from " + hex(end) + " on is free."] : []).concat([
    "After power-up or reset, it wakes the flash, then sets ready to 1.",
    "To start an op, wait for ready, then set start to 1 for a cycle.",
    "op, address and length are taken then: they may change afterwards.",
    "start while ready is 0 is ignored.",
    "A read of length bytes gives each in rd_data, with rd_valid 1 for a cycle.",
    "In a program, hold each byte on wr_data until wr_taken is 1 for it.",
    "After a program or an erase, ready is 1 once the flash has finished.",
    "length 0 reads or programs nothing.",
    "A program past its page's end goes on at the page's start.",
    "An erase uses address's sector or block, whatever its low bits.",
    "While reset is 1, it stops at once: cs_n goes high and SCK rests.",
    "Reset also sets rd_data to 0.",
    "A program or an erase stopped by reset may leave the flash half written.",
    "It has no fast or quad reads, and can't write-protect the flash."
  ]));
  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, start again"],
    ["input", "wire", 1, "start", "1: start op, if ready"],
    ["input", "wire", 2, "op", "0: read, 1: program, 2: erase"],
    ["input", "wire", 24, "address", "The first byte's address"],
    ["input", "wire", 24, "length", "Bytes to read or program"],
    ["input", "wire", 8, "wr_data", "The byte to program"],
    ["output", "reg", 1, "wr_taken = 1'b0", "1 for a cycle when wr_data was taken"],
    ["output", "reg", 1, "ready = 1'b0", "1: it can start an op"],
    ["output", "reg", 8, "rd_data = 8'd0", "The byte read last"],
    ["output", "reg", 1, "rd_valid = 1'b0", "1 for a cycle when rd_data is new"],
    ["output", "wire", 1, "cs_n", "Flash chip select"]
  ];
  if (!cell) p.push(["output", "wire", 1, "sck", "Flash clock"]);
  p.push(["output", "wire", 1, "mosi", "Data to the flash"]);
  p.push(["input", "wire", 1, "miso", "Data from the flash"]);
  if (f.wp) p.push(["output", "wire", 1, "wp_n", "Write protect, kept off"]);
  if (f.hold) p.push(["output", "wire", 1, "hold_n", "Hold, kept off"]);
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  L = L.concat(comment("  ", [
    "The stages, between transfers.",
    "START sends clocks with cs_n high.",
    "WAKE_UP and WAKING wake the flash.",
    "IDLE waits for start.",
    "COMMAND sends a program or an erase.",
    "POLL and CHECK read the flash's status until it has finished."
  ]));
  L.push("  localparam [2:0] START = 3'd0, WAKE_UP = 3'd1, WAKING = 3'd2, IDLE = 3'd3,");
  L.push("    COMMAND = 3'd4, POLL = 3'd5, CHECK = 3'd6;");
  L = L.concat(comment("  ", [
    "The phases of a transfer: NONE between transfers.",
    "HEADER sends a command and its address, DATA the data bytes.",
    "GAP waits a byte's time with cs_n high."
  ]));
  L.push("  localparam [1:0] NONE = 2'd0, HEADER = 2'd1, DATA = 2'd2, GAP = 2'd3;");
  L = L.concat(comment("  ", [
    "Every register starts at 0, and reset sets them back to 0.",
    "A byte goes out and comes in over 8 SCK periods (SPI mode 0).",
    "Each half period is " + half + " clock cycle" + (half > 1 ? "s" : "") + "."
  ]));
  L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";  // Cycles of the half period");
  L.push("  reg [4:0] edges = 5'd0;  // SCK edges left in the byte");
  L.push("  reg level = 1'b0;  // SCK, which flips after each half period");
  L = L.concat(comment("  ", [
    "The byte going out, its top bit on mosi.",
    "It moves up a bit as SCK falls."
  ]));
  L.push("  reg [7:0] tx = 8'd0;");
  L.push("  reg [7:0] rx = 8'd0;  // The byte coming in, miso's bits as SCK rises");
  L.push("  reg selected = 1'b0;  // 1 while a transfer talks to the flash, cs_n low");
  L.push("  reg [2:0] stage = 3'd0;  // The stage, above");
  L.push("  reg [1:0] phase = 2'd0;  // The transfer's phase, above");
  L = L.concat(comment("  ", [
    "kind, where and size keep op, address and length from start.",
    "They're for the program or erase that follows the write enable."
  ]));
  L.push("  reg [1:0] kind = 2'd0;  // The op started last");
  L.push("  reg [23:0] where = 24'd0;  // Its address");
  L.push("  reg [23:0] size = 24'd0;  // Its length");
  L = L.concat(comment("  ", [
    "The address bytes still to send after the command, the next in the top 8 bits."
  ]));
  L.push("  reg [23:0] header = 24'd0;");
  L.push("  reg [2:0] header_left = 3'd0;  // Header bytes left, the current one included");
  L.push("  reg [23:0] left = 24'd0;  // Data bytes left, the current one included");
  L.push("  reg writing = 1'b0;  // 1 while data bytes come from wr_data, in a program");
  L.push("  reg to_user = 1'b0;  // Bytes read go to rd_data");
  L.push("  reg busy_bit = 1'b0;  // The status register's WIP bit, 1 while busy");
  L.push("  reg " + range(ww) + "timer = " + dec(0, ww) + ";  // The 50 us wake-up");
  L.push("  wire shifting = edges != 5'd0;  // 1 while a byte goes out and in");
  var assigns = [["cs_n", "!selected"], ["mosi", "tx[7]"]];
  if (f.wp) assigns.push(["wp_n", "1'b1"]);
  if (f.hold) assigns.push(["hold_n", "1'b1"]);
  if (!cell) assigns.push(["sck", "level"]);
  var aw = Math.max.apply(null, assigns.map(function (x) { return x[0].length; }));
  assigns.forEach(function (x) { L.push("  assign " + pad(x[0], aw) + " = " + x[1] + ";"); });
  if (cell) {
    L.push("`ifdef SYNTHESIZE");
    L.push("  wire sck = level;");
    if (cell === "USRMCLK") {
      L.push("  // The flash's clock pin is the FPGA's configuration clock.");
      L.push("  USRMCLK sck_pin (");
      L.push("      .USRMCLKI (sck),");
      L.push("      .USRMCLKTS(1'b0)");
      L.push("  );");
    } else {
      L.push("  // The flash's clock pin is the FPGA's configuration clock (CCLK).");
      L.push("  STARTUPE2 sck_pin (");
      L.push("      .CFGCLK   (),");
      L.push("      .CFGMCLK  (),");
      L.push("      .EOS      (),");
      L.push("      .PREQ     (),");
      L.push("      .CLK      (1'b0),");
      L.push("      .GSR      (1'b0),");
      L.push("      .GTS      (1'b0),");
      L.push("      .KEYCLEARB(1'b1),");
      L.push("      .PACK     (1'b0),");
      L.push("      .USRCCLKO (sck),");
      L.push("      .USRCCLKTS(1'b0),");
      L.push("      .USRDONEO (1'b1),");
      L.push("      .USRDONETS(1'b1)");
      L.push("  );");
    }
    L.push("`endif");
  }
  L = L.concat(comment("  ", [
    "At each rising edge of clk: while a byte goes, SCK flips every half period.",
    "As it rises, rx takes in miso.",
    "{rx[6:0], miso} moves rx up a bit and puts miso in bit 0.",
    "As it falls, tx moves up a bit, so mosi shows the next.",
    "After a byte comes the next one or the gap.",
    "Between transfers, the stage says what comes next.",
    "rd_valid and wr_taken are set to 0 first.",
    "So they are 1 only in a cycle where the lines after set them.",
    "The last assignment in a cycle wins."
  ]));
  L.push("  always @(posedge clk) begin");
  L.push("    rd_valid <= 1'b0;");
  L.push("    wr_taken <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      stage    <= START;");
  L.push("      phase    <= NONE;");
  L.push("      edges    <= 5'd0;");
  L.push("      count    <= " + dec(0, cw) + ";");
  L.push("      level    <= 1'b0;");
  L.push("      selected <= 1'b0;");
  L.push("      ready    <= 1'b0;");
  L.push("      timer    <= " + dec(0, ww) + ";");
  L.push("      tx       <= 8'd0;");
  L.push("      rx       <= 8'd0;");
  L.push("      kind     <= 2'd0;");
  L.push("      where    <= 24'd0;");
  L.push("      size     <= 24'd0;");
  L.push("      header   <= 24'd0;");
  L.push("      left     <= 24'd0;");
  L.push("      writing  <= 1'b0;");
  L.push("      to_user  <= 1'b0;");
  L.push("      busy_bit <= 1'b0;");
  L.push("      rd_data  <= 8'd0;");
  L.push("      header_left <= 3'd0;");
  L.push("    end else begin");
  L.push("      if (shifting) begin");
  L.push("        if (count != " + dec(half - 1, cw) + ") begin");
  L.push("          count <= count + " + dec(1, cw) + ";");
  L.push("        end else begin");
  L.push("          count <= " + dec(0, cw) + ";");
  L.push("          edges <= edges - 5'd1;");
  L.push("          level <= !level;");
  L.push("          if (!level) rx <= {rx[6:0], miso};  // SCK rises: read");
  L.push("          else if (edges != 5'd1) tx <= {tx[6:0], 1'b0};  // SCK falls");
  L.push("        end");
  L.push("      end else if (phase == HEADER || phase == DATA) begin");
  L.push("        // A byte has gone: the next one, or the gap.");
  L.push("        if (phase == DATA) begin");
  L.push("          left <= left - 24'd1;");
  L.push("          busy_bit <= rx[0];");
  L.push("          if (to_user) begin");
  L.push("            rd_data  <= rx;");
  L.push("            rd_valid <= 1'b1;");
  L.push("          end");
  L.push("        end else begin");
  L.push("          header_left <= header_left - 3'd1;");
  L.push("          header      <= {header[15:0], 8'd0};");
  L.push("        end");
  L.push("        edges <= 5'd16;");
  L.push("        if (phase == HEADER && header_left != 3'd1) begin");
  L.push("          tx <= header[23:16];");
  L.push("        end else if (left != (phase == HEADER ? 24'd0 : 24'd1)) begin");
  L.push("          // Data bytes are left: left counts the current byte in DATA.");
  L.push("          phase    <= DATA;");
  L.push("          tx       <= writing ? wr_data : 8'd0;");
  L.push("          wr_taken <= writing;");
  L.push("        end else begin");
  L.push("          phase    <= GAP;  // A byte's time with cs_n high");
  L.push("          selected <= 1'b0;");
  L.push("          tx       <= 8'd0;");
  L.push("        end");
  L.push("      end else if (phase == GAP) begin");
  L.push("        phase <= NONE;");
  L.push("        ready <= stage == IDLE;  // After a read");
  L.push("      end else begin");
  L.push("        // Between transfers: what comes next.");
  L.push("        case (stage)");
  L.push("          START: begin  // Clocks with cs_n high, for the FPGA's startup");
  L.push("            phase <= GAP;");
  L.push("            edges <= 5'd16;");
  L.push("            stage <= WAKE_UP;");
  L.push("          end");
  L.push("          WAKE_UP: begin  // Release from power-down");
  L.push("            header <= 24'd0;");
  L.push("            left   <= 24'd0;");
  L.push("            stage  <= WAKING;");
  L.push("            phase  <= HEADER;");
  L.push("            header_left <= 3'd1;");
  L.push("            selected    <= 1'b1;");
  L.push("            edges  <= 5'd16;");
  L.push("            tx     <= 8'd171;");
  L.push("          end");
  L.push("          WAKING: begin");
  L.push("            if (timer != " + dec(wake, ww) + ") timer <= timer + " + dec(1, ww) + ";");
  L.push("            else begin");
  L.push("              stage <= IDLE;");
  L.push("              ready <= 1'b1;");
  L.push("            end");
  L.push("          end");
  L.push("          IDLE: begin");
  L.push("            if (start) begin");
  L.push("              ready    <= 1'b0;");
  L.push("              kind     <= op;");
  L.push("              where    <= address;");
  L.push("              size     <= length;");
  L.push("              writing  <= 1'b0;");
  L.push("              to_user  <= op == 2'd0;");
  L.push("              phase    <= HEADER;");
  L.push("              selected <= 1'b1;");
  L.push("              edges    <= 5'd16;");
  L.push("              if (op == 2'd0) begin  // Read");
  L.push("                header      <= address;");
  L.push("                header_left <= 3'd4;");
  L.push("                left        <= length;");
  L.push("                tx          <= 8'd3;");
  L.push("              end else begin  // Write enable, before program and erase");
  L.push("                header      <= 24'd0;");
  L.push("                header_left <= 3'd1;");
  L.push("                left        <= 24'd0;");
  L.push("                tx          <= 8'd6;");
  L.push("                stage       <= COMMAND;");
  L.push("              end");
  L.push("            end");
  L.push("          end");
  L.push("          COMMAND: begin");
  L.push("            phase       <= HEADER;");
  L.push("            selected    <= 1'b1;");
  L.push("            edges       <= 5'd16;");
  L.push("            header_left <= 3'd4;");
  L.push("            stage       <= POLL;");
  L.push("            if (kind == 2'd1) begin  // Page program");
  L.push("              header  <= where;");
  L.push("              left    <= size;");
  L.push("              writing <= 1'b1;");
  L.push("              tx      <= 8'd2;");
  L.push("            end else begin  // Erase");
  L.push("              header <= where;");
  L.push("              left   <= 24'd0;");
  L.push("              tx     <= " + dec(erase, 8) + ";");
  L.push("            end");
  L.push("          end");
  L.push("          POLL: begin  // Read the status register");
  L.push("            header      <= 24'd0;");
  L.push("            header_left <= 3'd1;");
  L.push("            left        <= 24'd1;");
  L.push("            writing     <= 1'b0;");
  L.push("            phase       <= HEADER;");
  L.push("            selected    <= 1'b1;");
  L.push("            edges       <= 5'd16;");
  L.push("            tx          <= 8'd5;");
  L.push("            stage       <= CHECK;");
  L.push("          end");
  L.push("          default: begin  // CHECK: done yet?");
  L.push("            stage <= busy_bit ? POLL : IDLE;");
  L.push("            ready <= !busy_bit;");
  L.push("          end");
  L.push("        endcase");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");

  var fixed = {};
  var pin = function (port, field) { fixed[port] = flash.name + "_" + field; };
  pin("cs_n", "cs");
  if (!cell) pin("sck", "clk");
  pin("mosi", "mosi");
  pin("miso", "miso");
  if (f.wp) pin("wp_n", "wp");
  if (f.hold) pin("hold_n", "hold");
  var results = [
    { id: "sck_hz", label: "SCK", value: Number(fmt(real, 1)), unit: "Hz", emphasize: off },
    { id: "half", label: "Clock cycles per half period", value: half }
  ];
  if (end) results.push({ id: "free_from", label: "Free from address", value: hex(end) });
  var r = {
    text: verible(L), file: name + ".v", instantiation: wiring(name, p, "clk", fixed),
    results: results, module_name: suggestedName(params)
  };
  if (warnings.length) r.warnings = warnings;
  return r;
}

// A frequency for a name: 1mhz, 2_5mhz or 100khz.
function freqName(hz) {
  var t = hz >= 1e6 ? fmt(hz / 1e6, 3) + "mhz" : hz >= 1e3 ? fmt(hz / 1e3, 3) + "khz" : fmt(hz, 3) + "hz";
  return t.replace(".", "_");
}

function hex(n) { return "0x" + n.toString(16).toUpperCase(); }

// A frequency for people: 1.5 MHz, 400 kHz or 50 Hz.
function fmtHz(hz) {
  if (hz >= 1e6) return fmt(hz / 1e6, 6) + " MHz";
  if (hz >= 1e3) return fmt(hz / 1e3, 3) + " kHz";
  return fmt(hz, 1) + " Hz";
}
