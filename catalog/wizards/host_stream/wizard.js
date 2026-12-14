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
// ---------- The Host Data Stream Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

// The script for the computer, in the module's comment, ready to copy.
function hostScript(baud) {
  return [
    "import serial  # pyserial: pip install pyserial",
    "",
    "END, ESC = 192, 219",
    "",
    "",
    "def send(port, data):",
    "    out = bytearray([END])",
    "    for b in data:",
    "        if b == END:",
    "            out += bytes([ESC, 220])",
    "        elif b == ESC:",
    "            out += bytes([ESC, 221])",
    "        else:",
    "            out.append(b)",
    "    out.append(END)",
    "    port.write(out)",
    "",
    "",
    "def receive(port):",
    "    data, escaped = bytearray(), False",
    "    while True:",
    "        b = port.read(1)[0]",
    "        if b == END:",
    "            if data:",
    "                return bytes(data)",
    "        elif b == ESC:",
    "            escaped = True",
    "        else:",
    "            if escaped:",
    "                b = {220: END, 221: ESC}.get(b, b)",
    "            data.append(b)",
    "            escaped = False",
    "",
    "",
    "# The board's serial port, such as COM3 or /dev/ttyUSB1.",
    "port = serial.Serial(\"COM3\", " + baud + ")",
    "send(port, b\"Hello\")",
    "print(receive(port))"
  ];
}

function run(params, context) {
  var name = params.module_name;
  var clockHz = params.clock_mhz * 1e6;
  var baud = params.baud;

  var bad = badName("module name", name);
  if (bad) return { error: bad };
  if (!(clockHz > 0) || !(baud > 0)) return { error: "The clock and the baud rate must be more than 0." };

  var cycles = Math.round(clockHz / baud);
  if (cycles < 8) {
    return { error: "The clock must be at least 8 times the baud rate: " + fmt(params.clock_mhz, 6) +
      " MHz can't make " + baud + " baud." };
  }
  var real = clockHz / cycles;
  var errorPct = (real - baud) / baud * 100;
  var tooFar = Math.abs(errorPct) > 2;
  var warnings = [];
  if (tooFar) {
    warnings.push("The baud rate is " + fmt(Math.abs(errorPct), 2) + "% off " + baud +
      ": more than 2% may lose bytes. Choose a baud rate that divides the clock better.");
  }

  var cw = bitsFor(cycles - 1);
  var L = [];
  L = L.concat(comment("", [
    "Host data stream: frames of bytes to and from the computer over a serial line, " +
      baud + " baud, 8N1, from a " + fmt(params.clock_mhz, 6) + " MHz clock.",
    "Each bit lasts " + cycles + " clock cycles: " + fmt(real, 1) + " baud, " +
      fmt(errorPct, 2) + "% off.",
    "Frames are SLIP's (RFC 1055): a frame ends with byte 192 (END), and a 192 or a 219 (ESC) in its" +
      " data is sent as 219 220 or 219 221. Empty frames are ignored."
  ].concat(warnings.map(function (w) { return "Warning: " + w; }))));
  L.push("//");
  L.push("// A Python script for the computer that sends and receives frames:");
  L.push("//");
  hostScript(String(baud)).forEach(function (s) { L.push(s ? "//   " + s : "//"); });

  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, drop what it holds"],
    ["input", "wire", 8, "tx_data", "A byte to send"],
    ["input", "wire", 1, "tx_end", "1: tx_data is its frame's last byte"],
    ["input", "wire", 1, "tx_valid", "1: send tx_data, if tx_ready"],
    ["output", "wire", 1, "tx_ready", "1: it can take a byte"],
    ["output", "wire", 1, "tx", "The serial line out"],
    ["input", "wire", 1, "rx", "The serial line in"],
    ["output", "reg", 8, "rx_data = 8'd0", "A byte of a frame received"],
    ["output", "reg", 1, "rx_valid = 1'b0", "1 for a cycle: rx_data is new"],
    ["output", "reg", 1, "rx_end = 1'b0", "1 for a cycle: the frame ended"],
    ["output", "reg", 1, "rx_error = 1'b0", "1 for a cycle: no stop bit"]
  ];
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  L.push("  localparam integer CYCLES = " + cycles + ";  // Clock cycles per bit");
  L.push("  localparam [7:0] END = 8'd192;  // Ends a frame");
  L.push("  localparam [7:0] ESC = 8'd219;  // 219 220 is a 192, 219 221 a 219");

  L.push("");
  L = L.concat(comment("  ", ["Sending: each byte taken becomes up to 3 bytes in the queue (219 and" +
    " its code for a 192 or a 219, then END after a frame's last byte), sent from bit 0 of the" +
    " queue: a start bit (0), the 8 data bits from bit 0, then a stop bit (1). The line rests at 1."]));
  L.push("  reg [23:0] tx_queue = 24'd0;");
  L.push("  reg [1:0] tx_count = 2'd0;  // The bytes in tx_queue");
  L.push("  reg [9:0] tx_bits = 10'd0;  // The bits to send, the next at bit 0");
  L.push("  reg [3:0] tx_left = 4'd0;  // The bits left to send");
  L.push("  reg " + range(cw) + "tx_cycle = " + dec(0, cw) + ";");
  L.push("  wire tx_idle = tx_left == 4'd0;");
  L.push("  wire tx_escape = tx_data == END || tx_data == ESC;");
  L.push("  wire [7:0] tx_code = tx_data == END ? 8'd220 : 8'd221;");
  L.push("  wire [1:0] tx_kind = {tx_escape, tx_end};");
  L.push("  assign tx_ready = tx_count == 2'd0;");
  L.push("  assign tx = tx_idle ? 1'b1 : tx_bits[0];");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      tx_count <= 2'd0;");
  L.push("      tx_left  <= 4'd0;");
  L.push("    end else begin");
  L.push("      if (tx_ready) begin");
  L.push("        if (tx_valid) begin");
  L.push("          case (tx_kind)");
  L.push("            2'b00:   tx_queue <= {16'd0, tx_data};");
  L.push("            2'b01:   tx_queue <= {8'd0, END, tx_data};");
  L.push("            2'b10:   tx_queue <= {8'd0, tx_code, ESC};");
  L.push("            default: tx_queue <= {END, tx_code, ESC};");
  L.push("          endcase");
  L.push("          tx_count <= 2'd1 + {1'b0, tx_escape} + {1'b0, tx_end};");
  L.push("        end");
  L.push("      end else if (tx_idle) begin");
  L.push("        tx_bits  <= {1'b1, tx_queue[7:0], 1'b0};");
  L.push("        tx_queue <= tx_queue >> 8;");
  L.push("        tx_count <= tx_count - 2'd1;");
  L.push("        tx_left  <= 4'd10;");
  L.push("        tx_cycle <= " + dec(0, cw) + ";");
  L.push("      end");
  L.push("      if (!tx_idle) begin");
  L.push("        if (tx_cycle == " + dec(cycles - 1, cw) + ") begin");
  L.push("          tx_bits  <= tx_bits >> 1;");
  L.push("          tx_left  <= tx_left - 4'd1;");
  L.push("          tx_cycle <= " + dec(0, cw) + ";");
  L.push("        end else begin");
  L.push("          tx_cycle <= tx_cycle + " + dec(1, cw) + ";");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");

  L.push("");
  L = L.concat(comment("  ", ["Receiving: it finds a start bit by the line's fall, reads each bit" +
    " in its middle, then undoes SLIP's codes."]));
  L.push("  // The line, inverted, through two flip-flops, since it doesn't follow");
  L.push("  // clk, and its value before: 0 while the line rests.");
  L.push("  reg [2:0] rx_low = 3'd0;");
  L.push("  wire low = rx_low[1];");
  L.push("  reg [3:0] rx_left = 4'd0;  // The bits left to read: 10 at the start bit");
  L.push("  reg " + range(cw) + "rx_wait = " + dec(0, cw) + ";  // Cycles to the next bit's middle");
  L.push("  reg [7:0] rx_bits = 8'd0;");
  L.push("  reg rx_escaped = 1'b0;  // 1: the last byte was ESC");
  L.push("  reg rx_any = 1'b0;  // 1: the frame has bytes");
  L.push("  always @(posedge clk) begin");
  L.push("    rx_low   <= {rx_low[1:0], !rx};");
  L.push("    rx_valid <= 1'b0;");
  L.push("    rx_end   <= 1'b0;");
  L.push("    rx_error <= 1'b0;");
  L.push("    if (reset) begin");
  L.push("      rx_left    <= 4'd0;");
  L.push("      rx_escaped <= 1'b0;");
  L.push("      rx_any     <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (rx_left == 4'd0) begin");
  L.push("        if (low && !rx_low[2]) begin");
  L.push("          rx_left <= 4'd10;");
  L.push("          rx_wait <= " + dec(Math.floor(cycles / 2) - 1, cw) + ";");
  L.push("        end");
  L.push("      end else if (rx_wait != " + dec(0, cw) + ") begin");
  L.push("        rx_wait <= rx_wait - " + dec(1, cw) + ";");
  L.push("      end else begin");
  L.push("        rx_wait <= " + dec(cycles - 1, cw) + ";");
  L.push("        rx_left <= rx_left - 4'd1;");
  L.push("        if (rx_left == 4'd10) begin");
  L.push("          if (!low) rx_left <= 4'd0;  // A glitch, not a start bit");
  L.push("        end else if (rx_left != 4'd1) begin");
  L.push("          rx_bits <= {!low, rx_bits[7:1]};");
  L.push("        end else if (low) begin");
  L.push("          rx_error <= 1'b1;  // No stop bit");
  L.push("        end else if (rx_bits == END) begin");
  L.push("          rx_end     <= rx_any;");
  L.push("          rx_any     <= 1'b0;");
  L.push("          rx_escaped <= 1'b0;");
  L.push("        end else if (rx_bits == ESC) begin");
  L.push("          rx_escaped <= 1'b1;");
  L.push("        end else begin");
  L.push("          if (!rx_escaped) rx_data <= rx_bits;");
  L.push("          else if (rx_bits == 8'd220) rx_data <= END;");
  L.push("          else if (rx_bits == 8'd221) rx_data <= ESC;");
  L.push("          else rx_data <= rx_bits;");
  L.push("          rx_valid   <= 1'b1;");
  L.push("          rx_any     <= 1'b1;");
  L.push("          rx_escaped <= 1'b0;");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");


  var results = [
    { id: "cycles", label: "Clock cycles per bit", value: cycles },
    { id: "baud", label: "Baud rate", value: Number(fmt(real, 1)), unit: "baud", emphasize: tooFar },
    { id: "error", label: "Error", value: Number(fmt(errorPct, 2)), unit: "%", emphasize: tooFar }
  ];
  var r = { text: verible(L), file: name + ".v", instantiation: wiring(name, p), results: results };
  if (warnings.length) r.warnings = warnings;
  return r;
}
