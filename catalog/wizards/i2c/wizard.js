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
// ---------- The I2C Controller Wizard ----------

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
// modules): i2c and SCL's frequency, such as i2c_100khz, or i2c alone when
// it's a parameter.
function suggestedName(params) {
  return (params.scl_mode || "hard_coded") !== "hard_coded" ? "i2c" : "i2c_" + freqName(params.scl_hz);
}

// The SCL frequency a required parameter's instantiation sets (the clock's
// is the board's first clock).
var EXAMPLE_SCL_HZ = 100000;

// The clock and SCL's frequency (docs/wizards.md, mode_for): each a number,
// built into the module, or a parameter, CLOCK_HZ and SCL_HZ, optional (with
// the field's value as its default) or required (no default: the
// instantiation sets an example). `mhz` and `scl` are the values the results
// are for: the fixed ones, the defaults or the instantiation's.
function i2cRates(params, context) {
  var c = clocks(context);
  var s = {
    cMode: params.clock_mode || "hard_coded",
    sMode: params.scl_mode || "hard_coded",
    mhz: params.clock_mhz !== undefined ? params.clock_mhz : c.length ? c[0].mhz : 12,
    scl: params.scl_hz !== undefined ? params.scl_hz : EXAMPLE_SCL_HZ
  };
  s.byParam = s.cMode !== "hard_coded" || s.sMode !== "hard_coded";
  s.hz = Math.round(s.mhz * 1e6);
  // In the module's Verilog: the clock and SCL in Hz.
  s.clock = s.cMode === "hard_coded" ? String(s.hz) : "CLOCK_HZ";
  s.rate = s.sMode === "hard_coded" ? String(Math.round(s.scl)) : "SCL_HZ";
  return s;
}

// The parameters' lines, from "module" to ") (", or the plain module line.
function i2cHeader(name, s) {
  if (!s.byParam) return ["module " + name + " ("];
  var items = [];
  if (s.cMode === "optional") items.push(["parameter integer CLOCK_HZ = " + s.hz, "clk's frequency in Hz"]);
  if (s.cMode === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
  if (s.sMode === "optional") items.push(["parameter integer SCL_HZ = " + s.scl, "SCL's top frequency in Hz"]);
  if (s.sMode === "required") items.push(["parameter integer SCL_HZ", "required, SCL's top frequency in Hz"]);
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
  var s = i2cRates(params, context);
  if (s.cMode === "optional" && Math.abs(params.clock_mhz * 1e6 - s.hz) > 1e-6) {
    return { error: "CLOCK_HZ's default must be a whole number of Hz, and " +
      fmt(params.clock_mhz, 9) + " MHz isn't." };
  }
  if (s.sMode === "optional" && params.scl_hz !== Math.floor(params.scl_hz)) {
    return { error: "SCL_HZ's default must be a whole number of Hz, and " + params.scl_hz + " isn't." };
  }
  // With a parameter, the module works out QUARTER itself, as a localparam,
  // and the results are for the values instantiated, in whole Hz.
  var byParam = s.byParam;
  var clockHz = byParam ? s.hz : s.mhz * 1e6;
  var asked = byParam ? Math.round(s.scl) : s.scl;
  if (!(clockHz > 0) || !(asked > 0)) return { error: "The clock and SCL's frequency must be more than 0." };
  // A quarter of SCL's period, never shorter than asked, and at least 4
  // cycles of the clock, so SCL's input can catch up after it's let go.
  var quarter = Math.max(4, Math.ceil(clockHz / (4 * asked) - 1e-9));
  var real = clockHz / (4 * quarter);
  var warnings = [];
  // A clock or SCL without a default has no value here (the instantiation's
  // is only an example), so nothing is said of SCL.
  var unknown = s.cMode === "required" || s.sMode === "required";
  if (asked > clockHz / 16 && !unknown) {
    warnings.push("SCL can be at most a 16th of the clock, " + fmtHz(clockHz / 16) +
      (byParam ? ", as instantiated." : "."));
  }
  var cw = bitsFor(quarter - 1);
  // count's width, its zero and one, and a quarter's last cycle, as
  // numbers or from QUARTER.
  var cRange = byParam ? "[W-1:0] " : range(cw);
  var zero = byParam ? "{W{1'b0}}" : dec(0, cw);
  var one = byParam ? "1'b1" : dec(1, cw);
  var last = byParam ? "LAST[W-1:0]" : dec(quarter - 1, cw);
  // What it does, its commands, then its wiring, in short lines
  // (docs/wizards.md).
  var first = byParam ? "I2C controller: SCL at up to " + (s.sMode === "hard_coded" ? fmtHz(asked) : "SCL_HZ") + "." :
    "I2C controller: SCL at up to " + fmtHz(real) + " from a " + fmt(s.mhz, 6) +
    " MHz clock.";
  var points = [];
  if (s.cMode === "optional") points.push("CLOCK_HZ, the clock in Hz, is " + s.hz + " unless the instantiation sets it.");
  if (s.cMode === "required") points.push("CLOCK_HZ, the clock in Hz, has no default: the instantiation sets it.");
  if (s.sMode === "optional") points.push("SCL_HZ, SCL's top frequency, is " + s.scl + " unless the instantiation sets it.");
  if (s.sMode === "required") points.push("SCL_HZ, SCL's top frequency, has no default: the instantiation sets it.");
  if (byParam) {
    points.push("Each quarter of SCL's period is QUARTER clk cycles, 4 or more.");
  }
  points = points.concat([
    "SCL is slower while a target holds it low (clock stretching).",
    "It runs commands one at a time.",
    "To run one, wait for ready, then set go to 1 for a cycle.",
    "command, tx_data and ack_read are taken then: they may change afterwards.",
    "go while ready is 0 is ignored.",
    "When a command ends, done is 1 for a cycle, and ready is 1 again.",
    "Command 0 sends a start, or a repeated start.",
    "Command 1 writes tx_data and reads the target's ACK into acked.",
    "Command 2 reads a byte into rx_data, and answers ACK if ack_read is 1.",
    "Command 3 sends a stop.",
    "It only pulls SCL and SDA low or lets them go.",
    "Both lines need pull-up resistors, which make a line 1 when it's let go.",
    "While reset is 1, it stops at once and lets SCL and SDA go.",
    "Reset also sets rx_data and acked to 0.",
    "It must be the only controller on the bus: it has no arbitration."
  ]);
  var L = describe(first, points.concat(byParam ? [] : warnings.map(function (w) { return "Warning: " + w; })));
  var p = [
    ["input", "wire", 1, "clk", s.cMode !== "hard_coded" ? "CLOCK_HZ Hz" : fmt(s.mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 1, "go", "1: start command, if ready"],
    ["input", "wire", 2, "command", "0 start, 1 write, 2 read, 3 stop"],
    ["input", "wire", 8, "tx_data", "The byte to write"],
    ["input", "wire", 1, "ack_read", "1: ACK the byte read, 0: the last"],
    ["output", "wire", 1, "ready", "1: it can start a command"],
    ["output", "reg", 1, "done = 1'b0", "1 for a cycle when a command ends"],
    ["output", "reg", 8, "rx_data = 8'd0", "The byte read last"],
    ["output", "reg", 1, "acked = 1'b0", "1: the target ACKed the last write"],
    ["inout", "wire", 1, "scl", "I2C clock"],
    ["inout", "wire", 1, "sda", "I2C data"]
  ];
  L = L.concat(i2cHeader(name, s));
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L.push("");
    L = L.concat(comment("  ", [
      "Q is the clock over 4 times SCL's frequency, rounded up, so SCL is",
      "never faster. QUARTER, the clk cycles per quarter of SCL's period, is",
      "Q and at least 4, so SCL's input can catch up after it's let go.",
      "W is count's width in bits, enough for 0 to QUARTER - 1.",
      "LAST is a quarter's last cycle.",
      "{W{1'b0}} is W bits of 0.",
      "[W-1:0] takes the low W bits of a number, count's width."
    ]));
    L.push("  localparam integer Q = (" + s.clock + " + 4 * " + s.rate + " - 1) / (4 * " + s.rate + ");");
    L.push("  localparam integer QUARTER = Q > 4 ? Q : 4;");
    L.push("  localparam W = $clog2(QUARTER);");
    L.push("  localparam integer LAST = QUARTER - 1;");
    L.push("");
  }
  L.push("  reg scl_low = 1'b0;  // 1: pull SCL low");
  L.push("  reg sda_low = 1'b0;  // 1: pull SDA low");
  L = L.concat(comment("  ", [
    "bufif1 drives its output with its input (0 here) while its enable is 1.",
    "While it's 0, it lets the output go (z, no drive): an open-drain output."
  ]));
  L.push("  bufif1 scl_drive (scl, 1'b0, scl_low);");
  L.push("  bufif1 sda_drive (sda, 1'b0, sda_low);");
  L = L.concat(comment("  ", [
    "SCL and SDA as read, shifted in each cycle.",
    "Bit 1 is the value two cycles ago, settled in step with the clock."
  ]));
  L.push("  reg [1:0] scl_in = 2'd0;");
  L.push("  reg [1:0] sda_in = 2'd0;");
  L.push("  reg busy = 1'b0;  // 1 from go until the command ends");
  L.push("  reg [1:0] op = 2'd0;  // The command running");
  L.push("  reg [1:0] step = 2'd0;  // The quarter of SCL's period");
  L.push("  reg [3:0] bit_n = 4'd0;  // The bit of a byte, 8 for its ACK");
  L.push("  reg [8:0] bits = 9'd0;  // The bits to send: the byte, then the ACK bit");
  L.push("  reg [7:0] got = 8'd0;  // The bits read so far, the newest at bit 0");
  L = L.concat(comment("  ", [
    "count counts clock cycles, 0 to " + (byParam ? "LAST" : quarter - 1) +
      ", in each quarter of SCL's period."
  ]));
  L.push("  reg " + cRange + "count = " + zero + ";");
  L.push("  assign ready = !busy;");
  L.push("  always @(posedge clk) begin");
  L.push("    scl_in <= {scl_in[0], scl};");
  L.push("    sda_in <= {sda_in[0], sda};");
  L.push("    done   <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      // The last assignment in a cycle wins: these override the ones above.");
  L.push("      scl_in  <= 2'd0;");
  L.push("      sda_in  <= 2'd0;");
  L.push("      busy    <= 1'b0;");
  L.push("      scl_low <= 1'b0;");
  L.push("      sda_low <= 1'b0;");
  L.push("      op      <= 2'd0;");
  L.push("      step    <= 2'd0;");
  L.push("      bit_n   <= 4'd0;");
  L.push("      bits    <= 9'd0;");
  L.push("      got     <= 8'd0;");
  L.push("      count   <= " + zero + ";");
  L.push("      rx_data <= 8'd0;");
  L.push("      acked   <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (!busy) begin");
  L.push("        if (go) begin");
  L.push("          busy  <= 1'b1;");
  L.push("          op    <= command;");
  L.push("          step  <= 2'd0;");
  L.push("          bit_n <= 4'd0;");
  L.push("          count <= " + zero + ";");
  L.push("          // A read sends 1s, which let the target drive SDA, then its ACK.");
  L.push("          bits  <= command == 2'd1 ? {tx_data, 1'b1} : {8'd255, !ack_read};");
  L.push("        end");
  L.push("      end else if (count != " + last + ") begin");
  L.push("        // In the third quarter, SCL is let go: wait while a target holds it.");
  L.push("        if (step != 2'd2 || scl_in[1]) count <= count + " + one + ";");
  L.push("      end else begin");
  L.push("        count <= " + zero + ";");
  L.push("        step  <= step + 2'd1;");
  L.push("        case (step)");
  L.push("          2'd0: begin");
  L.push("            // SCL is low: let SDA go before a start, pull it low");
  L.push("            // before a stop, else set it to the next bit.");
  L.push("            if (op == 2'd0) sda_low <= 1'b0;");
  L.push("            else if (op == 2'd3) sda_low <= 1'b1;");
  L.push("            else sda_low <= !bits[8];");
  L.push("          end");
  L.push("          2'd1: scl_low <= 1'b0;");
  L.push("          2'd2: begin");
  L.push("            // Start: SDA falls while SCL is high. Stop: SDA rises.");
  L.push("            if (op == 2'd0) sda_low <= 1'b1;");
  L.push("            if (op == 2'd3) sda_low <= 1'b0;");
  L.push("            if (op == 2'd1 && bit_n == 4'd8) acked <= !sda_in[1];");
  L.push("            if (op == 2'd2 && bit_n != 4'd8) got <= {got[6:0], sda_in[1]};");
  L.push("          end");
  L.push("          default: begin");
  L.push("            if (op != 2'd3) scl_low <= 1'b1;");
  L.push("            // Shift the next bit to send into bit 8.");
  L.push("            bits  <= {bits[7:0], 1'b0};");
  L.push("            bit_n <= bit_n + 4'd1;");
  L.push("            if (op == 2'd0 || op == 2'd3 || bit_n == 4'd8) begin");
  L.push("              busy <= 1'b0;");
  L.push("              done <= 1'b1;");
  L.push("              if (op == 2'd2) rx_data <= got;");
  L.push("            end");
  L.push("          end");
  L.push("        endcase");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");

  var overrides = [];
  if (s.cMode === "required") overrides.push(["CLOCK_HZ", s.hz]);
  if (s.sMode === "required") overrides.push(["SCL_HZ", asked]);
  var as = byParam ? ", as instantiated" : "";
  var r = {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, overrides),
    results: unknown ? [] : [
      { id: "scl_hz", label: "SCL, at most" + as, value: Number(fmt(real, 1)), unit: "Hz" },
      { id: "quarter", label: "Clock cycles per quarter period" + as, value: quarter }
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
