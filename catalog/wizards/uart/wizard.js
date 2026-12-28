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
    "  reg " + Wizard.range(width) + "mem[0:" + (depth - 1) + "];"
  ];
}

// A FIFO module with one clock, first-word fall-through: read_data shows
// the oldest word whenever empty is 0, and read takes it. `depth` is a
// power of 2. Its lines, from "module" to "endmodule".
function fifoPorts(width, depth, noCount) {
  var c = Wizard.bitsFor(depth);
  var list = [
    ["input", "wire", 1, "clk", "Acts on its rising edges"],
    ["input", "wire", 1, "reset", "1: empty it"],
    ["input", "wire", width, "write_data", "The word to store"],
    ["input", "wire", 1, "write", "1: store write_data"],
    ["output", "reg", 1, "full = 1'b0", "1: no room, write is ignored"],
    ["output", "reg", width, "read_data = " + Wizard.dec(0, width), "The oldest word, unless empty"],
    ["output", "wire", 1, "empty", "1: nothing to read"],
    ["input", "wire", 1, "read", "1: take read_data"]
  ];
  if (!noCount) list.push(["output", "reg", c, "count = " + Wizard.dec(0, c), "The words it holds"]);
  return list;
}

// With `noCount`, count is kept inside, not a port (the FIFO and UART Wizards').
function fifoModule(name, width, depth, noCount) {
  var a = Wizard.bitsFor(depth - 1);
  var c = Wizard.bitsFor(depth);
  var L = ["module " + name + " ("];
  L = L.concat(Wizard.ports(fifoPorts(width, depth, noCount)));
  L.push(");");
  L = L.concat(memoryDecl(width, depth));
  if (noCount) {
    L.push("  // The words it holds, read_data's included.");
    L.push("  reg " + Wizard.range(c) + "count = " + Wizard.dec(0, c) + ";");
  }
  L.push("  // write_addr: where the next word written goes in mem.");
  L.push("  // read_addr: where read_data's next word comes from.");
  L.push("  // Each moves on by one a word, and wraps from the last word to 0 by itself.");
  L.push("  reg " + Wizard.range(a) + "write_addr = " + Wizard.dec(0, a) + ";");
  L.push("  reg " + Wizard.range(a) + "read_addr = " + Wizard.dec(0, a) + ";");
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
  L.push("  wire load = (!read_valid || take) && count > {" + Wizard.dec(0, c - 1) + ", read_valid} && !reset;");
  L.push("  assign empty = !read_valid;");
  L.push("  // The memory and read_data, which reset leaves as they are.");
  L.push("  always @(posedge clk) begin");
  L.push("    if (put) mem[write_addr] <= write_data;");
  L.push("    if (load) read_data <= mem[read_addr];");
  L.push("  end");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      write_addr <= " + Wizard.dec(0, a) + ";");
  L.push("      read_addr <= " + Wizard.dec(0, a) + ";");
  L.push("      read_valid <= 1'b0;");
  L.push("      count <= " + Wizard.dec(0, c) + ";");
  L.push("      full <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (put) write_addr <= write_addr + " + Wizard.dec(1, a) + ";");
  L.push("      if (load) read_addr <= read_addr + " + Wizard.dec(1, a) + ";");
  L.push("      if (load) read_valid <= 1'b1;");
  L.push("      else if (take) read_valid <= 1'b0;");
  L.push("      // count goes up by one when a word goes in, and down when one goes out.");
  L.push("      // It stays when both happen in the same cycle.");
  L.push("      if (put && !take) count <= count + " + Wizard.dec(1, c) + ";");
  L.push("      else if (take && !put) count <= count - " + Wizard.dec(1, c) + ";");
  L.push("      // full turns on as a word fills the last free place.");
  L.push("      // It turns off as a word goes out.");
  L.push("      if (put && !take && count == " + Wizard.dec(depth - 1, c) + ") full <= 1'b1;");
  L.push("      else if (take) full <= 1'b0;");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  return L;
}

// ---------- The UART Wizard ----------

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
  var c = Wizard.clocks(context);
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

// An instance's connections, as Verible lines them up: [port, net].
function connections(ind, list) {
  var width = 0;
  list.forEach(function (c) { width = Math.max(width, c[0].length); });
  return list.map(function (c, i) {
    return ind + "." + Wizard.pad(c[0], width) + "(" + c[1] + ")" + (i < list.length - 1 ? "," : "");
  });
}

class UartWizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  run(params, context) {
    var name = params.module_name;
    var hasTx = params.parts !== "rx";
    var hasRx = params.parts !== "tx";
    var s = uartRates(params, context);
    var byParam = s.byParam;
    if (s.cMode === "optional" && Math.abs(params.clock_mhz * 1e6 - s.hz) > 1e-6) {
      return { error: "CLOCK_HZ's default must be a whole number of Hz, and " +
        Wizard.fmt(params.clock_mhz, 9) + " MHz isn't." };
    }
    if (s.bMode === "optional" && params.baud !== Math.floor(params.baud)) {
      return { error: "BAUD's default must be a whole number, and " + params.baud + " isn't." };
    }
    var clockHz = s.mhz * 1e6;
    var baud = s.baud;
    var depths = fifoDepths(params);
    var txFifo = depths.tx > 0;
    var rxFifo = depths.rx > 0;

    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    if (!(clockHz > 0) || !(baud > 0)) return { error: "The clock and the baud rate must be more than 0." };

    // A clock or baud rate without a default has no value here (the
    // instantiation's is only an example), so nothing is said of the rate.
    var unknown = s.cMode === "required" || s.bMode === "required";
    var cycles = Math.round(clockHz / baud);
    if (cycles < 8 && !unknown) {
      return { error: "A " + Wizard.fmt(s.mhz, 6) + " MHz clock can't make " + baud +
        " baud. The clock must be at least 8 times the baud rate." };
    }
    var real = clockHz / cycles;
    // Rounded to 0.01%, and never -0 (a baud rate a bit slow that rounds to 0).
    var errorPct = Math.round((real - baud) / baud * 10000) / 100 || 0;
    var tooFar = Math.abs(errorPct) > 2;
    var warnings = [];
    if (tooFar && !unknown) {
      warnings.push("The baud rate" + (byParam ? ", as instantiated," : "") + " is " +
        Wizard.fmt(Math.abs(errorPct), 2) + "% off " + baud +
        ", and more than 2% may lose bytes. Choose a baud rate that divides the clock better.");
    }

    var cw = Wizard.bitsFor(cycles - 1);
    // The cycle counts: W bits, its zero, one, a bit's last cycle, half a bit
    // and a quarter (rounded up), as numbers or from CYCLES.
    var cwRange = byParam ? "[W-1:0] " : Wizard.range(cw);
    var zero = byParam ? "{W{1'b0}}" : Wizard.dec(0, cw);
    var one = byParam ? "1'b1" : Wizard.dec(1, cw);
    var last = byParam ? "LAST[W-1:0]" : Wizard.dec(cycles - 1, cw);
    var half = byParam ? "HALF[W-1:0]" : Wizard.dec(Math.floor(cycles / 2) - 1, cw);
    var quarter = byParam ? "QUARTER[W-1:0]" : Wizard.dec(Math.ceil(cycles / 4) - 1, cw);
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
        "Each bit lasts " + cycles + " cycles of the " + Wizard.fmt(params.clock_mhz, 6) + " MHz clock.",
        "That makes " + Wizard.fmt(real, 1) + " baud" + (real === baud ? ", exact." : errorPct === 0 ? ", less than 0.01% off." :
          ", " + Wizard.fmt(Math.abs(errorPct), 2) + "% " + (errorPct > 0 ? "fast." : "slow."))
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
    if (hasRx) {
      points.push("A byte without its stop bit is dropped: rx_error is 1 for a cycle.");
      points.push("Half a stop bit is enough: some USB serial chips send no more.");
    }
    points.push("It has no parity bit and no flow control (RTS and CTS).");
    points.push("While reset is 1, it stops, and a byte being sent or received is lost.");
    if (hasTx) points.push("tx is 1 during reset, as when the line rests.");
    if (txFifo || rxFifo) points.push("Reset empties the " + (txFifo && rxFifo ? "FIFOs." : "FIFO."));
    if (hasRx && !rxFifo) points.push("Reset sets rx_data to 0.");
    if (tooFar && !byParam) {
      points = points.concat([
        "Warning: it's " + Wizard.fmt(Math.abs(errorPct), 2) + "% off, and more than 2% may lose bytes.",
        "Choose a baud rate that divides the clock better."
      ]);
    }
    var L = Wizard.describe("UART: " + what + " at " + s.rate + " baud, 8N1.", points);

    var p = [["input", "wire", 1, "clk", s.cMode !== "hard_coded" ? "CLOCK_HZ Hz" : Wizard.fmt(s.mhz, 6) + " MHz"],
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
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (byParam) {
      L.push("");
      L = L.concat(Wizard.comment("  ", [
        "CYCLES is the clk cycles per bit: the clock over the baud rate, rounded.",
        "W is the cycle counts' width in bits, enough for 0 to CYCLES - 1.",
        "LAST is a bit's last cycle."
      ].concat(hasRx ? ["HALF is a bit's middle cycle.", "QUARTER is the cycle a quarter into a bit, rounded up."] : [],
        ["{W{1'b0}} is W bits of 0.",
          "[W-1:0] takes the low W bits of a number, the counts' width."])));
      L.push("  localparam integer CYCLES = (" + s.clock + " + " + s.rate + " / 2) / " + s.rate + ";");
      L.push("  localparam W = $clog2(CYCLES);");
      L.push("  localparam integer LAST = CYCLES - 1;");
      if (hasRx) {
        L.push("  localparam integer HALF = CYCLES / 2 - 1;");
        L.push("  localparam integer QUARTER = (CYCLES + 3) / 4 - 1;");
      }
      L.push("  // A clock less than 8 times the baud rate stops the build.");
      L.push("  if (CYCLES < 8) begin : g_cycles_check");
      L.push("    $error(\"The clock must be 8 or more times the baud rate.\");");
      L.push("  end");
    }

    if (hasTx) {
      L.push("");
      L = L.concat(Wizard.comment("  ", [
        "Transmitter: a start bit (0), 8 data bits from bit 0, then a stop bit (1).",
        "The line rests at 1."
      ]));
      var data = "tx_data", valid = "tx_valid", ready = "tx_ready";
      if (txFifo) {
        L = L.concat(Wizard.comment("  ", ["tx_fifo holds the bytes to send: tx_byte is the oldest."]));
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
      L = L.concat(Wizard.comment("  ", [
        "Receiver: it finds a start bit by the line's fall.",
        "Then it reads each bit in its middle.",
        "It checks the stop bit twice, so half a stop bit is enough:",
        "- Some USB serial chips send only half when bytes come back to back.",
        "- The next start bit then begins right at the stop bit's middle.",
        "- A check only there may miss that start bit, and lose the next byte.",
        "- So it checks a quarter in first: if the line is high, the byte is done.",
        "- If it's low, the sender may be slow, its last data bit still on the line.",
        "- So it checks again in the middle: if it's still low, there's no stop bit.",
        "rx_low is rx, inverted, shifted in each cycle.",
        "Its bit 1 has gone through two flip-flops: it has settled in step with clk.",
        "Its bit 2 is bit 1's value a cycle before.",
        "All 0 while the line rests at 1."
      ]));
      L.push("  reg [2:0] rx_low = 3'd0;");
      L.push("  wire low = rx_low[1];  // 1 while the line is low");
      L.push("  reg [3:0] rx_left = 4'd0;  // The bits left to read: 10 at the start bit");
      L.push("  reg " + cwRange + "rx_cycle = " + zero + ";  // Cycles into the bit being read");
      L.push("  reg [7:0] rx_bits = 8'd0;  // The data bits read, each in at bit 7");
      // The USB chip of the BrisbaneSilicon 9k sends half a stop bit between
      // bytes sent back to back (measured in its FPGA, 2026-12-22). Reading the
      // stop bit only in its middle met the next start bit's fall and missed
      // it, so most bytes were lost. Reading it only a quarter in halves how
      // slow a sender may be (2.8%, not 5.4%): from a slow one, the line may
      // not be high yet, so the middle still decides then.
      L.push("  // 1 in the cycle to read this bit");
      L.push("  wire rx_now = rx_cycle == " + half + " ||");
      L.push("      (rx_left == 4'd1 && rx_cycle == " + quarter + " && !low);");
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
      L.push("      rx_cycle <= " + zero + ";");
      L.push("      rx_bits <= 8'd0;");
      L.push("      " + out + " <= 8'd0;");
      L.push("    end else if (rx_left == 4'd0) begin");
      // The count only goes up from 0: a count down from a bit's cycles would
      // load its registers with 0s and 1s, whose set and reset can't share an
      // iCE40 tile, which breaks its carry chain up (91 MHz on a 100 MHz board).
      L.push("      rx_cycle <= " + zero + ";");
      L.push("      if (low && !rx_low[2]) rx_left <= 4'd10;");
      L.push("    end else begin");
      L.push("      if (rx_cycle == " + last + ") rx_cycle <= " + zero + ";");
      L.push("      else rx_cycle <= rx_cycle + " + one + ";");
      L.push("      if (rx_now) begin");
      L.push("        // Read the bit.");
      L.push("        rx_left <= rx_left - 4'd1;");
      L.push("        if (rx_left == 4'd10) begin");
      L.push("          if (!low) rx_left <= 4'd0;  // A glitch, not a start bit");
      L.push("        end else if (rx_left != 4'd1) begin");
      L.push("          rx_bits <= {!low, rx_bits[7:1]};");
      L.push("        end else if (low) begin");
      L.push("          rx_error <= 1'b1;  // No stop bit");
      L.push("        end else begin");
      L.push("          " + out + " <= rx_bits;");
      L.push("          " + got + " <= 1'b1;");
      L.push("        end");
      L.push("      end");
      L.push("    end");
      L.push("  end");
      if (rxFifo) {
        L = L.concat(Wizard.comment("  ", ["rx_fifo holds the bytes received: rx_data is the oldest."]));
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
      L = L.concat(Wizard.comment("", ["The FIFO of " + name + "."]));
      L = L.concat(fifoModule(txFifo ? txFifoName : rxFifoName, 8, depths.tx || depths.rx, true));
    } else if (txFifo && rxFifo) {
      L.push("");
      L = L.concat(Wizard.comment("", ["The TX FIFO of " + name + ": the bytes to send."]));
      L = L.concat(fifoModule(txFifoName, 8, depths.tx, true));
      L.push("");
      L = L.concat(Wizard.comment("", ["The RX FIFO of " + name + ": the bytes received."]));
      L = L.concat(fifoModule(rxFifoName, 8, depths.rx, true));
    }

    var overrides = [];
    if (s.cMode === "required") overrides.push(["CLOCK_HZ", s.hz]);
    if (s.bMode === "required") overrides.push(["BAUD", s.baud]);
    var as = byParam ? ", as instantiated" : "";
    var r = {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, p, null, null, overrides),
      results: unknown ? [] : [
        { id: "cycles", label: "Clock cycles per bit" + as, value: cycles },
        { id: "baud", label: "Baud rate" + as, value: Number(Wizard.fmt(real, 1)), unit: "baud", emphasize: tooFar },
        { id: "error", label: "Error" + as, value: errorPct, unit: "%", emphasize: tooFar }
      ],
      module_name: suggestedName(params)
    };
    if (warnings.length) r.warnings = warnings;
    return r;
  }
}

var wizard = new UartWizard();
