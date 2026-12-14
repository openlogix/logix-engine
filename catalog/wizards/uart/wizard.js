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

// A FIFO module with one clock, first-word fall-through: read_data shows
// the oldest word whenever empty is 0, and read takes it. `depth` is a
// power of 2. Its lines, from "module" to "endmodule".
function fifoPorts(width, depth) {
  var c = bitsFor(depth);
  return [
    ["input", "wire", 1, "clk", ""],
    ["input", "wire", 1, "reset", "1: empty it"],
    ["input", "wire", width, "write_data", ""],
    ["input", "wire", 1, "write", "1: store write_data"],
    ["output", "wire", 1, "full", ""],
    ["output", "reg", width, "read_data = " + dec(0, width), "The oldest word, unless empty"],
    ["output", "wire", 1, "empty", ""],
    ["input", "wire", 1, "read", "1: take read_data"],
    ["output", "reg", c, "count = " + dec(0, c), "The words it holds"]
  ];
}

function fifoModule(name, width, depth) {
  var a = bitsFor(depth - 1);
  var c = bitsFor(depth);
  var L = ["module " + name + " ("];
  L = L.concat(ports(fifoPorts(width, depth)));
  L.push(");");
  L.push("  reg " + range(width) + "mem[0:" + (depth - 1) + "];");
  L.push("  reg " + range(a) + "write_addr = " + dec(0, a) + ";");
  L.push("  reg " + range(a) + "read_addr = " + dec(0, a) + ";");
  L.push("  reg read_valid = 1'b0;  // read_data holds a word");
  L.push("  wire put = write && !full;");
  L.push("  wire take = read && read_valid;");
  L.push("  // read_data takes the next word from the memory when it's free.");
  L.push("  wire load = (!read_valid || take) && count > read_valid;");
  L.push("  assign full  = count == " + dec(depth, c) + ";");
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
  L.push("    end else begin");
  L.push("      if (put) write_addr <= write_addr + " + dec(1, a) + ";");
  L.push("      if (load) read_addr <= read_addr + " + dec(1, a) + ";");
  L.push("      if (load) read_valid <= 1'b1;");
  L.push("      else if (take) read_valid <= 1'b0;");
  L.push("      if (put && !take) count <= count + " + dec(1, c) + ";");
  L.push("      else if (take && !put) count <= count - " + dec(1, c) + ";");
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

function run(params, context) {
  var name = params.module_name;
  var hasTx = params.parts !== "rx";
  var hasRx = params.parts !== "tx";
  var clockHz = params.clock_mhz * 1e6;
  var baud = params.baud;
  var depth = params.fifo === "none" ? 0 : Number(params.fifo.replace("depth", ""));
  var txFifo = hasTx && depth > 0;
  var rxFifo = hasRx && depth > 0;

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
  var fifoName = name + "_fifo";
  var L = [];
  L = L.concat(comment("", [
    "UART: " + (hasTx && hasRx ? "a transmitter and a receiver" : hasTx ? "a transmitter" : "a receiver") +
      ", " + baud + " baud, 8 data bits, no parity, 1 stop bit (8N1), from a " +
      fmt(params.clock_mhz, 6) + " MHz clock.",
    "Each bit lasts " + cycles + " clock cycles: " + fmt(real, 1) + " baud, " +
      fmt(errorPct, 2) + "% off."
  ].concat(txFifo || rxFifo ? ["A " + depth + "-byte FIFO holds the bytes " +
    (txFifo && rxFifo ? "to send and those received." : txFifo ? "to send." : "received.")] : [])
    .concat(warnings.map(function (w) { return "Warning: " + w; }))));

  var p = [["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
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
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  L.push("  localparam integer CYCLES = " + cycles + ";  // Clock cycles per bit");

  if (hasTx) {
    L.push("");
    L = L.concat(comment("  ", ["Transmitter: a start bit (0), the 8 data bits from bit 0, then a stop bit (1)." +
      " The line rests at 1."]));
    var data = "tx_data", valid = "tx_valid", ready = "tx_ready";
    if (txFifo) {
      L.push("  wire [7:0] tx_byte;");
      L.push("  wire tx_empty;");
      L.push("  wire tx_full;");
      L.push("  wire tx_take;");
      L.push("  assign tx_ready = !tx_full;");
      L.push("  " + fifoName + " tx_fifo (");
      L = L.concat(connections("      ", [["clk", "clk"], ["reset", "reset"], ["write_data", "tx_data"], ["write", "tx_valid"],
        ["full", "tx_full"], ["read_data", "tx_byte"], ["empty", "tx_empty"], ["read", "tx_take"], ["count", ""]]));
      L.push("  );");
      data = "tx_byte";
      valid = "!tx_empty";
      ready = "tx_idle";
    }
    L.push("  reg [9:0] tx_bits = 10'd0;  // The bits to send, the next at bit 0");
    L.push("  reg [3:0] tx_left = 4'd0;  // The bits left to send");
    L.push("  reg " + range(cw) + "tx_cycle = " + dec(0, cw) + ";");
    if (txFifo) {
      L.push("  wire tx_idle = tx_left == 4'd0;");
      L.push("  assign tx_take = tx_idle && !tx_empty;");
    } else {
      L.push("  assign tx_ready = tx_left == 4'd0;");
    }
    L.push("  assign tx = " + ready + " ? 1'b1 : tx_bits[0];");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      tx_left  <= 4'd0;");
    L.push("      tx_cycle <= " + dec(0, cw) + ";");
    L.push("    end else if (" + ready + ") begin");
    L.push("      if (" + valid + ") begin");
    L.push("        tx_bits  <= {1'b1, " + data + ", 1'b0};");
    L.push("        tx_left  <= 4'd10;");
    L.push("        tx_cycle <= " + dec(0, cw) + ";");
    L.push("      end");
    L.push("    end else if (tx_cycle == " + dec(cycles - 1, cw) + ") begin");
    L.push("      tx_bits  <= tx_bits >> 1;");
    L.push("      tx_left  <= tx_left - 4'd1;");
    L.push("      tx_cycle <= " + dec(0, cw) + ";");
    L.push("    end else begin");
    L.push("      tx_cycle <= tx_cycle + " + dec(1, cw) + ";");
    L.push("    end");
    L.push("  end");
  }

  if (hasRx) {
    L.push("");
    L = L.concat(comment("  ", ["Receiver: it finds a start bit by the line's fall, then reads each bit" +
      " in its middle."]));
    L.push("  // The line, inverted, through two flip-flops, since it doesn't follow");
    L.push("  // clk, and its value before: 0 while the line rests.");
    L.push("  reg [2:0] rx_low = 3'd0;");
    L.push("  wire low = rx_low[1];");
    L.push("  reg [3:0] rx_left = 4'd0;  // The bits left to read: 10 at the start bit");
    L.push("  reg " + range(cw) + "rx_wait = " + dec(0, cw) + ";  // Cycles to the next bit's middle");
    L.push("  reg [7:0] rx_bits = 8'd0;");
    var out = rxFifo ? "rx_byte" : "rx_data", got = rxFifo ? "rx_got" : "rx_valid";
    if (rxFifo) {
      L.push("  reg [7:0] rx_byte = 8'd0;");
      L.push("  reg rx_got = 1'b0;");
      L.push("  wire rx_full;");
    }
    L.push("  always @(posedge clk) begin");
    L.push("    rx_low <= {rx_low[1:0], !rx};");
    L.push("    " + got + " <= 1'b0;");
    L.push("    rx_error <= 1'b0;");
    L.push("    if (reset) begin");
    L.push("      rx_left <= 4'd0;");
    L.push("    end else if (rx_left == 4'd0) begin");
    L.push("      if (low && !rx_low[2]) begin");
    L.push("        rx_left <= 4'd10;");
    L.push("        rx_wait <= " + dec(Math.floor(cycles / 2) - 1, cw) + ";");
    L.push("      end");
    L.push("    end else if (rx_wait != " + dec(0, cw) + ") begin");
    L.push("      rx_wait <= rx_wait - " + dec(1, cw) + ";");
    L.push("    end else begin");
    L.push("      rx_wait <= " + dec(cycles - 1, cw) + ";");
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
    if (rxFifo) L.push("    rx_lost <= rx_got && rx_full;");
    L.push("  end");
    if (rxFifo) {
      L.push("  wire rx_empty;");
      L.push("  assign rx_valid = !rx_empty;");
      L.push("  " + fifoName + " rx_fifo (");
      L = L.concat(connections("      ", [["clk", "clk"], ["reset", "reset"], ["write_data", "rx_byte"], ["write", "rx_got"],
        ["full", "rx_full"], ["read_data", "rx_data"], ["empty", "rx_empty"], ["read", "rx_read"], ["count", ""]]));
      L.push("  );");
    }
  }
  L.push("endmodule");
  if (txFifo || rxFifo) {
    L.push("");
    L = L.concat(comment("", ["The FIFO of " + name + "."]));
    L = L.concat(fifoModule(fifoName, 8, depth));
  }


  var results = [
    { id: "cycles", label: "Clock cycles per bit", value: cycles },
    { id: "baud", label: "Baud rate", value: Number(fmt(real, 1)), unit: "baud", emphasize: tooFar },
    { id: "error", label: "Error", value: Number(fmt(errorPct, 2)), unit: "%", emphasize: tooFar }
  ];
  var r = { text: verible(L), file: name + ".v", instantiation: wiring(name, p), results: results };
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
