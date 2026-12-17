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
// ---------- The SPI Controller Wizard ----------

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
// modules): spi, SCK's frequency unless it's a parameter, the mode, then
// the bits unless they're 8 or a parameter, and the order unless it's MSB
// first, such as spi_1mhz_mode0 or spi_mode3_16bit_lsb.
function suggestedName(params) {
  var name = "spi";
  if ((params.sck_mode || "hard_coded") === "hard_coded") name += "_" + freqName(params.sck_hz);
  name += "_" + params.mode;
  if ((params.bits_mode || "hard_coded") === "hard_coded" && params.bits !== 8) name += "_" + params.bits + "bit";
  if (params.order === "lsb_first") name += "_lsb";
  return name;
}

// The values a required parameter's instantiation sets: SCK's frequency
// and the bits (the clock's is the board's first clock).
var EXAMPLE_SCK_HZ = 1000000;
var EXAMPLE_BITS = 8;

function isNum(x) { return typeof x === "number"; }

// range() and zero, for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? range(w) : "[" + w + "-1:0] "; }
function zeroOf(w) { return isNum(w) ? dec(0, w) : "'0"; }

// The clock, SCK's frequency and the bits (docs/wizards.md, mode_for):
// each a number, built into the module, or a parameter, CLOCK_HZ, SCK_HZ
// and BITS, optional (with the field's value as its default) or required
// (no default: the instantiation sets an example). `mhz`, `sck` and `n`
// are the values the results are for: the fixed ones, the defaults or the
// instantiation's.
function spiValues(params, context) {
  var c = clocks(context);
  var s = {
    cMode: params.clock_mode || "hard_coded",
    sMode: params.sck_mode || "hard_coded",
    bMode: params.bits_mode || "hard_coded",
    mhz: params.clock_mhz !== undefined ? params.clock_mhz : c.length ? c[0].mhz : 12,
    sck: params.sck_hz !== undefined ? params.sck_hz : EXAMPLE_SCK_HZ,
    n: params.bits !== undefined ? params.bits : EXAMPLE_BITS
  };
  // byRate: HALF follows from a parameter; byBits: the bits are BITS.
  s.byRate = s.cMode !== "hard_coded" || s.sMode !== "hard_coded";
  s.byBits = s.bMode !== "hard_coded";
  s.byParam = s.byRate || s.byBits;
  s.hz = Math.round(s.mhz * 1e6);
  // In the module's Verilog: the clock and SCK in Hz.
  s.clock = s.cMode === "hard_coded" ? String(s.hz) : "CLOCK_HZ";
  s.rate = s.sMode === "hard_coded" ? String(Math.round(s.sck)) : "SCK_HZ";
  return s;
}

// The parameters' lines, from "module" to ") (", or the plain module line.
function spiHeader(name, s) {
  if (!s.byParam) return ["module " + name + " ("];
  var items = [];
  if (s.cMode === "optional") items.push(["parameter integer CLOCK_HZ = " + s.hz, "clk's frequency in Hz"]);
  if (s.cMode === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
  if (s.sMode === "optional") items.push(["parameter integer SCK_HZ = " + s.sck, "SCK's top frequency in Hz"]);
  if (s.sMode === "required") items.push(["parameter integer SCK_HZ", "required, SCK's top frequency in Hz"]);
  if (s.bMode === "optional") items.push(["parameter integer BITS = " + s.n, "2 or more: bits per transfer"]);
  if (s.bMode === "required") items.push(["parameter integer BITS", "required, 2 or more: bits per transfer"]);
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
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var s = spiValues(params, context);
  var n = s.n;
  if (!(n >= 2 && n <= 64 && n === Math.floor(n))) return { error: "The bits must be 2 to 64." };
  if (s.cMode === "optional" && Math.abs(params.clock_mhz * 1e6 - s.hz) > 1e-6) {
    return { error: "CLOCK_HZ's default must be a whole number of Hz, and " +
      fmt(params.clock_mhz, 9) + " MHz isn't." };
  }
  if (s.sMode === "optional" && params.sck_hz !== Math.floor(params.sck_hz)) {
    return { error: "SCK_HZ's default must be a whole number of Hz, and " + params.sck_hz + " isn't." };
  }
  var byParam = s.byParam, byRate = s.byRate, byBits = s.byBits;
  // With a parameter for the rate, the module's integer HALF and the
  // results use the clock and SCK in whole Hz.
  var clockHz = byRate ? s.hz : s.mhz * 1e6;
  var asked = byRate ? Math.round(s.sck) : s.sck;
  if (!(clockHz > 0) || !(asked > 0)) return { error: "The clock and SCK's frequency must be more than 0." };
  var mode = Number(params.mode.replace("mode", ""));
  var cpol = mode >> 1, cpha = mode & 1;
  var msb = params.order === "msb_first";
  // Never faster than asked: devices give a top speed.
  var half = Math.max(1, Math.ceil(clockHz / (2 * asked) - 1e-9));
  var real = clockHz / (2 * half);
  var off = Math.abs(real - asked) / asked > 0.005;
  var warnings = [];
  // A clock or SCK without a default has no value here (the instantiation's
  // is only an example), so nothing is said of SCK.
  var unknown = s.cMode === "required" || s.sMode === "required";
  if (asked > clockHz / 2 && !unknown) {
    warnings.push("SCK can be at most half the clock, " + fmt(real / 1e6, 6) + " MHz" +
      (byRate ? ", as instantiated." : "."));
  }
  var top = n - 1;
  var cw = bitsFor(half - 1), tw = bitsFor(2 * n + 1);
  // count's width, its zero and one, and a half period's last cycle, as
  // numbers or from HALF.
  var cRange = byRate ? "[W-1:0] " : range(cw);
  var zero = byRate ? "{W{1'b0}}" : dec(0, cw);
  var one = byRate ? "1'b1" : dec(1, cw);
  var last = byRate ? "LAST[W-1:0]" : dec(half - 1, cw);
  // The bits' width and top bit, and step's width and values, as numbers
  // or from BITS.
  var bw = byBits ? "BITS" : n;
  var topT = byBits ? "BITS-1" : String(top);
  var topC = byBits ? "BITS - 1" : String(top);
  var tRange = byBits ? "[TW-1:0] " : range(tw);
  var t0 = byBits ? "'0" : dec(0, tw);
  var t1 = byBits ? "TW'(1)" : dec(1, tw);
  var tEnd = byBits ? "TW'(2 * BITS)" : dec(2 * n, tw);
  var points = [];
  if (s.cMode === "optional") points.push("CLOCK_HZ, the clock in Hz, is " + s.hz + " unless the instantiation sets it.");
  if (s.cMode === "required") points.push("CLOCK_HZ, the clock in Hz, has no default: the instantiation sets it.");
  if (s.sMode === "optional") points.push("SCK_HZ, SCK's top frequency, is " + s.sck + " unless the instantiation sets it.");
  if (s.sMode === "required") points.push("SCK_HZ, SCK's top frequency, has no default: the instantiation sets it.");
  if (s.bMode === "optional") points.push("BITS, the bits per transfer, is " + n + " unless the instantiation sets it.");
  if (s.bMode === "required") points.push("BITS, the bits per transfer, has no default: the instantiation sets it.");
  if (byBits) points.push("A BITS below 2 stops the build.");
  if (byRate) {
    points.push("SCK's half period is HALF clk cycles: SCK is never faster than " +
      (s.sMode === "hard_coded" ? fmtHz(asked) : "SCK_HZ") + ".");
  } else {
    points.push("SCK runs at " + fmtHz(real) + " from a " + fmt(s.mhz, 6) + " MHz clock.");
  }
  points = points.concat([
    "SCK rests at " + cpol + ", and data is read on its " + (cpha ? "second" : "first") + " edge.",
    "Each transfer sends " + (msb ? "the top bit" : "bit 0") + " first.",
    "A transfer sends tx_data and reads rx_data at once, with cs_n low.",
    "To start one, wait for ready, then set start to 1 for a cycle.",
    "tx_data and hold are taken then: they may change afterwards.",
    "start while ready is 0 is ignored.",
    "When the transfer ends, rx_valid is 1 for a cycle, with rx_data.",
    "With hold, cs_n stays low after the transfer, until one without hold ends.",
    "So a command and its data can take several transfers.",
    "Without hold, cs_n is high for half an SCK period before ready is 1.",
    "While reset is 1, it stops: cs_n goes high and SCK rests.",
    "Reset also sets rx_data to 0.",
    "It has one cs_n, for one device."
  ]);
  var L = describe("SPI controller: " + (byBits ? "BITS" : n) + "-bit transfers in SPI mode " + mode + ".",
    points.concat(byRate ? [] : warnings.map(function (w) { return "Warning: " + w; })));
  // The ports, with the bits' width a number or BITS.
  var portList = function (w) {
    return [
    ["input", "wire", 1, "clk", s.cMode !== "hard_coded" ? "CLOCK_HZ Hz" : fmt(s.mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 1, "start", "1: start a transfer, if ready"],
    ["input", "wire", w, "tx_data", "The bits to send"],
    // With BITS, two comments are shorter, for 80 columns.
    ["input", "wire", 1, "hold", byBits ? "1: cs_n stays low afterwards" : "1: keep cs_n low after this transfer"],
    ["output", "wire", 1, "ready", "1: it can start a transfer"],
    ["output", "reg", w, "rx_data = " + zeroOf(w), "The bits received last"],
    ["output", "reg", 1, "rx_valid = 1'b0", byBits ? "1 for a cycle: rx_data is new" : "1 for a cycle when rx_data is new"],
    ["output", "wire", 1, "sck", "SPI clock"],
    ["output", "wire", 1, "mosi", "Data to the device"],
    ["input", "wire", 1, "miso", "Data from the device"],
    ["output", "wire", 1, "cs_n", "Chip select, 0 during a transfer"]
    ];
  };
  var p = portList(bw);
  L = L.concat(spiHeader(name, s));
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L.push("");
    var notes = [];
    if (byRate) {
      notes = notes.concat([
        "HALF is the clk cycles per half period of SCK: the clock over twice",
        "SCK's frequency, rounded up, so SCK is never faster.",
        "W is count's width in bits, enough for 0 to HALF - 1, and at least 1.",
        "LAST is a half period's last cycle.",
        "{W{1'b0}} is W bits of 0.",
        "[W-1:0] takes the low W bits of a number, count's width."
      ]);
    }
    if (byBits) {
      notes = notes.concat([
        "TW is step's width in bits, enough for 0 to 2 * BITS + 1.",
        "TW'(x) is x in TW bits, and '0 is all bits 0."
      ]);
    }
    L = L.concat(comment("  ", notes));
    if (byRate) {
      L.push("  localparam integer HALF = (" + s.clock + " + 2 * " + s.rate + " - 1) / (2 * " + s.rate + ");");
      L.push("  localparam W = HALF > 1 ? $clog2(HALF) : 1;");
      L.push("  localparam integer LAST = HALF - 1;");
    }
    if (byBits) {
      L.push("  localparam TW = $clog2(2 * BITS + 2);");
      L.push("  // A BITS below 2 stops the build.");
      L.push("  if (BITS < 2) begin : g_bits_check");
      L.push("    $error(\"BITS must be 2 or more.\");");
      L.push("  end");
    }
    L.push("");
  }
  L = L.concat(comment("  ", ["1 from start until the transfer ends, while start is ignored."]));
  L.push("  reg busy = 1'b0;");
  L = L.concat(comment("  ", [
    "1 while cs_n is low: from start until the transfer ends.",
    "With hold, it stays 1 on to the next transfer."
  ]));
  L.push("  reg selected = 1'b0;");
  L.push("  reg keep = 1'b0;  // hold, from the transfer's start");
  L.push("  reg level = 1'b0;  // 1 between SCK's first and second edges");
  L = L.concat(comment("  ", ["count counts clock cycles, 0 to " + (byParam ? "LAST" : half - 1) +
    ", in each half period of SCK."]));
  L.push("  reg " + cRange + "count = " + zero + ";");
  L = L.concat(comment("  ", [
    "step counts SCK's half periods: SCK changes as steps 0 to " +
      (byBits ? "2 * BITS - 1" : 2 * n - 1) + " end.",
    "The transfer ends with step " + (byBits ? "2 * BITS" : 2 * n) + ".",
    "Without hold, step " + (byBits ? "2 * BITS + 1" : 2 * n + 1) + " keeps cs_n high for a half period."
  ]));
  L.push("  reg " + tRange + "step = " + t0 + ";");
  L = L.concat(comment("  ", [
    "The bits still to send, the next one at bit " + (msb ? topC : 0) + ".",
    "They move " + (msb ? "up" : "down") + " one place after each bit sent."
  ]));
  L.push("  reg " + rangeOf(bw) + "tx_bits = " + zeroOf(bw) + ";");
  L = L.concat(comment("  ", [
    "The bits read so far: each one read from miso comes in at bit " + (msb ? 0 : topC) + ".",
    "It moves the others " + (msb ? "up" : "down") + " one place."
  ]));
  L.push("  reg " + rangeOf(bw) + "rx_bits = " + zeroOf(bw) + ";");
  L.push("  assign ready = !busy;");
  L.push("  assign cs_n  = !selected;");
  L.push("  assign sck   = " + (cpol ? "!level" : "level") + ";");
  L.push("  assign mosi  = tx_bits[" + (msb ? topT : 0) + "];");
  var shiftTx = "tx_bits <= tx_bits " + (msb ? "<<" : ">>") + " 1;";
  var shiftRx = "rx_bits <= " + (msb ? "{rx_bits[" + (byBits ? "BITS-2" : top - 1) + ":0], miso};" :
    "{miso, rx_bits[" + topT + ":1]};");
  L.push("  always @(posedge clk) begin");
  L.push("    rx_valid <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      busy     <= 1'b0;");
  L.push("      selected <= 1'b0;");
  L.push("      keep     <= 1'b0;");
  L.push("      level    <= 1'b0;");
  L.push("      count    <= " + zero + ";");
  L.push("      step     <= " + t0 + ";");
  L.push("      tx_bits  <= " + zeroOf(bw) + ";");
  L.push("      rx_bits  <= " + zeroOf(bw) + ";");
  L.push("      rx_data  <= " + zeroOf(bw) + ";");
  L.push("    end else begin");
  L.push("      if (!busy) begin");
  L.push("        if (start) begin");
  L.push("          busy     <= 1'b1;");
  L.push("          selected <= 1'b1;");
  L.push("          keep     <= hold;");
  L.push("          tx_bits  <= tx_data;");
  L.push("          step     <= " + t0 + ";");
  L.push("          count    <= " + zero + ";");
  L.push("        end");
  L.push("      end else if (count != " + last + ") begin");
  L.push("        count <= count + " + one + ";");
  L.push("      end else begin");
  L.push("        count <= " + zero + ";");
  L.push("        step  <= step + " + t1 + ";");
  L.push("        if (step < " + tEnd + ") begin");
  L.push("          level <= !level;");
  L.push("          if (!step[0]) begin  // SCK's first edge");
  L.push("            " + (cpha ? "if (step != " + t0 + ") " + shiftTx : shiftRx));
  L.push("          end else begin  // SCK's second edge");
  L.push("            " + (cpha ? shiftRx : shiftTx));
  L.push("          end");
  L.push("        end else if (step == " + tEnd + ") begin");
  L.push("          rx_data  <= rx_bits;");
  L.push("          rx_valid <= 1'b1;");
  L.push("          selected <= keep;");
  L.push("          if (keep) busy <= 1'b0;");
  L.push("        end else begin");
  L.push("          busy <= 1'b0;  // After cs_n has been high for a half period");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");

  var overrides = [];
  if (s.cMode === "required") overrides.push(["CLOCK_HZ", s.hz]);
  if (s.sMode === "required") overrides.push(["SCK_HZ", asked]);
  if (s.bMode === "required") overrides.push(["BITS", n]);
  var as = byRate ? ", as instantiated" : "";
  var r = {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, portList(n), null, null, overrides),
    results: unknown ? [] : [
      { id: "sck_hz", label: "SCK" + as, value: Number(fmt(real, 1)), unit: "Hz", emphasize: off },
      { id: "half", label: "Clock cycles per half period" + as, value: half }
    ],
    module_name: suggestedName(params)
  };
  if (warnings.length) r.warnings = warnings;
  return r;
}

// A frequency for people: 1.5 MHz, 400 kHz or 50 Hz.
function fmtHz(hz) {
  if (hz >= 1e6) return fmt(hz / 1e6, 6) + " MHz";
  if (hz >= 1e3) return fmt(hz / 1e3, 3) + " kHz";
  return fmt(hz, 1) + " Hz";
}

// A frequency for a name: 1mhz, 2_5mhz or 100khz.
function freqName(hz) {
  var t = hz >= 1e6 ? fmt(hz / 1e6, 3) + "mhz" : hz >= 1e3 ? fmt(hz / 1e3, 3) + "khz" : fmt(hz, 3) + "hz";
  return t.replace(".", "_");
}
