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

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var clockHz = params.clock_mhz * 1e6, asked = params.scl_hz;
  if (!(clockHz > 0) || !(asked > 0)) return { error: "The clock and SCL's frequency must be more than 0." };
  // A quarter of SCL's period, never shorter than asked, and at least 4
  // cycles of the clock, so SCL's input can catch up after it's let go.
  var quarter = Math.max(4, Math.ceil(clockHz / (4 * asked) - 1e-9));
  var real = clockHz / (4 * quarter);
  var warnings = [];
  if (asked > clockHz / 16) {
    warnings.push("SCL can be at most a 16th of the clock: " + fmtHz(clockHz / 16) + ".");
  }
  var cw = bitsFor(quarter - 1);
  var L = comment("", [
    "I2C controller: SCL at up to " + fmtHz(real) + " from a " + fmt(params.clock_mhz, 6) +
      " MHz clock, slower while a target holds SCL low (clock stretching).",
    "Commands, one at a time: 0 start (or a repeated start), 1 write tx_data and read " +
      "the target's ACK into acked, 2 read a byte into rx_data and answer ACK if ack_read " +
      "is 1, 3 stop. SCL and SDA are only pulled low or let go: they need pull-ups."
  ].concat(warnings.map(function (w) { return "Warning: " + w; })));
  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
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
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  L.push("  localparam integer QUARTER = " + quarter + ";  // Clock cycles per quarter of SCL");
  L.push("  reg scl_low = 1'b0;  // 1: pull SCL low");
  L.push("  reg sda_low = 1'b0;  // 1: pull SDA low");
  L.push("  assign scl = scl_low ? 1'b0 : 1'bz;");
  L.push("  assign sda = sda_low ? 1'b0 : 1'bz;");
  L.push("  // SCL and SDA as read, in step with the clock.");
  L.push("  reg [1:0] scl_in = 2'd0;");
  L.push("  reg [1:0] sda_in = 2'd0;");
  L.push("  reg busy = 1'b0;");
  L.push("  reg [1:0] op = 2'd0;  // The command running");
  L.push("  reg [1:0] step = 2'd0;  // The quarter of SCL's period");
  L.push("  reg [3:0] bit_n = 4'd0;  // The bit of a byte, 8 for its ACK");
  L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
  L.push("  reg [8:0] bits = 9'd0;  // The bits to send: the byte, then the ACK bit");
  L.push("  reg [7:0] got = 8'd0;");
  L.push("  assign ready = !busy;");
  L.push("  always @(posedge clk) begin");
  L.push("    scl_in <= {scl_in[0], scl};");
  L.push("    sda_in <= {sda_in[0], sda};");
  L.push("    done   <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      busy    <= 1'b0;");
  L.push("      scl_low <= 1'b0;");
  L.push("      sda_low <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (!busy) begin");
  L.push("        if (go) begin");
  L.push("          busy  <= 1'b1;");
  L.push("          op    <= command;");
  L.push("          step  <= 2'd0;");
  L.push("          bit_n <= 4'd0;");
  L.push("          count <= " + dec(0, cw) + ";");
  L.push("          // A read sends 1s, which let the target drive SDA, then its ACK.");
  L.push("          bits  <= command == 2'd1 ? {tx_data, 1'b1} : {8'd255, !ack_read};");
  L.push("        end");
  L.push("      end else if (count != " + dec(quarter - 1, cw) + ") begin");
  L.push("        // In the third quarter, SCL is let go: wait while a target holds it.");
  L.push("        if (step != 2'd2 || scl_in[1]) count <= count + " + dec(1, cw) + ";");
  L.push("      end else begin");
  L.push("        count <= " + dec(0, cw) + ";");
  L.push("        step  <= step + 2'd1;");
  L.push("        case (step)");
  L.push("          2'd0: sda_low <= op == 2'd0 ? 1'b0 : op == 2'd3 ? 1'b1 : !bits[8];");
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

  var r = {
    text: verible(L), file: name + ".v", instantiation: wiring(name, p),
    results: [
      { id: "scl_hz", label: "SCL, at most", value: Number(fmt(real, 1)), unit: "Hz" },
      { id: "quarter", label: "Clock cycles per quarter period", value: quarter }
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
