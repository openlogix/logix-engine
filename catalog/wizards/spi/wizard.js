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

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var n = params.bits;
  if (!(n >= 2 && n <= 64 && n === Math.floor(n))) return { error: "The bits must be 2 to 64." };
  var clockHz = params.clock_mhz * 1e6, asked = params.sck_hz;
  if (!(clockHz > 0) || !(asked > 0)) return { error: "The clock and SCK's frequency must be more than 0." };
  var mode = Number(params.mode.replace("mode", ""));
  var cpol = mode >> 1, cpha = mode & 1;
  var msb = params.order === "msb_first";
  // Never faster than asked: devices give a top speed.
  var half = Math.max(1, Math.ceil(clockHz / (2 * asked) - 1e-9));
  var real = clockHz / (2 * half);
  var off = Math.abs(real - asked) / asked > 0.005;
  var warnings = [];
  if (asked > clockHz / 2) {
    warnings.push("SCK can be at most half the clock: " + fmt(real / 1e6, 6) + " MHz.");
  }
  var top = n - 1;
  var cw = bitsFor(half - 1), tw = bitsFor(2 * n + 1);
  var L = comment("", [
    "SPI controller, mode " + mode + " (SCK rests at " + cpol + ", data read on its " +
      (cpha ? "second" : "first") + " edge): " + n + "-bit transfers, " +
      (msb ? "top bit first" : "bit 0 first") + ", SCK at " + fmtHz(real) + " from a " +
      fmt(params.clock_mhz, 6) + " MHz clock.",
    "start sends tx_data and reads rx_data at once, with cs_n low. hold keeps cs_n low " +
      "after the transfer, for a command and its data in several transfers."
  ].concat(warnings.map(function (w) { return "Warning: " + w; })));
  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 1, "start", "1: start a transfer, if ready"],
    ["input", "wire", n, "tx_data", "The bits to send"],
    ["input", "wire", 1, "hold", "1: keep cs_n low after this transfer"],
    ["output", "wire", 1, "ready", "1: it can start a transfer"],
    ["output", "reg", n, "rx_data = " + dec(0, n), "The bits received last"],
    ["output", "reg", 1, "rx_valid = 1'b0", "1 for a cycle when rx_data is new"],
    ["output", "wire", 1, "sck", "SPI clock"],
    ["output", "wire", 1, "mosi", "Data to the device"],
    ["input", "wire", 1, "miso", "Data from the device"],
    ["output", "wire", 1, "cs_n", "Chip select, 0 during a transfer"]
  ];
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  L.push("  localparam integer HALF = " + half + ";  // Clock cycles per half period of SCK");
  L.push("  reg busy = 1'b0;");
  L.push("  reg selected = 1'b0;");
  L.push("  reg keep = 1'b0;  // hold, from the transfer's start");
  L.push("  reg level = 1'b0;  // 1 between SCK's first and second edges");
  L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
  L.push("  // Half periods of SCK: SCK's edges, then time for the device after them.");
  L.push("  reg " + range(tw) + "step = " + dec(0, tw) + ";");
  L.push("  reg " + range(n) + "tx_bits = " + dec(0, n) + ";");
  L.push("  reg " + range(n) + "rx_bits = " + dec(0, n) + ";");
  L.push("  assign ready = !busy;");
  L.push("  assign cs_n  = !selected;");
  L.push("  assign sck   = " + (cpol ? "!level" : "level") + ";");
  L.push("  assign mosi  = tx_bits[" + (msb ? top : 0) + "];");
  var shiftTx = "tx_bits <= tx_bits " + (msb ? "<<" : ">>") + " 1;";
  var shiftRx = "rx_bits <= " + (msb ? "{rx_bits[" + (top - 1) + ":0], miso};" :
    "{miso, rx_bits[" + top + ":1]};");
  L.push("  always @(posedge clk) begin");
  L.push("    rx_valid <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      busy     <= 1'b0;");
  L.push("      selected <= 1'b0;");
  L.push("      level    <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (!busy) begin");
  L.push("        if (start) begin");
  L.push("          busy     <= 1'b1;");
  L.push("          selected <= 1'b1;");
  L.push("          keep     <= hold;");
  L.push("          tx_bits  <= tx_data;");
  L.push("          step     <= " + dec(0, tw) + ";");
  L.push("          count    <= " + dec(0, cw) + ";");
  L.push("        end");
  L.push("      end else if (count != " + dec(half - 1, cw) + ") begin");
  L.push("        count <= count + " + dec(1, cw) + ";");
  L.push("      end else begin");
  L.push("        count <= " + dec(0, cw) + ";");
  L.push("        step  <= step + " + dec(1, tw) + ";");
  L.push("        if (step < " + dec(2 * n, tw) + ") begin");
  L.push("          level <= !level;");
  L.push("          if (!step[0]) begin  // SCK's first edge");
  L.push("            " + (cpha ? "if (step != " + dec(0, tw) + ") " + shiftTx : shiftRx));
  L.push("          end else begin  // SCK's second edge");
  L.push("            " + (cpha ? shiftRx : shiftTx));
  L.push("          end");
  L.push("        end else if (step == " + dec(2 * n, tw) + ") begin");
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

  var r = {
    text: verible(L), file: name + ".v", instantiation: wiring(name, p),
    results: [
      { id: "sck_hz", label: "SCK", value: Number(fmt(real, 1)), unit: "Hz", emphasize: off },
      { id: "half", label: "Clock cycles per half period", value: half }
    ]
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
