// ---------- Sizes that may be parameters (the FIFO Wizards) ----------

// The example sizes, which the instantiation sets and the results count
// when a size is a parameter without a default: the form's defaults.
var EXAMPLE_WIDTH = 8;
var EXAMPLE_DEPTH = 16;

// The width and depth as the code uses them: each a number when it's fixed,
// or its parameter's name (WIDTH, DEPTH) when it's a parameter (width_mode
// and depth_mode: fixed, optional or required). `ex` holds the sizes the
// instantiation and the results use.
function fifoSizes(params) {
  var wMode = params.width_mode || "hard_coded", dMode = params.depth_mode || "hard_coded";
  return {
    w: wMode === "hard_coded" ? params.width : "WIDTH",
    d: dMode === "hard_coded" ? params.depth : "DEPTH",
    wMode: wMode, dMode: dMode,
    wDefault: params.width, dDefault: params.depth,
    byParam: wMode !== "hard_coded" || dMode !== "hard_coded",
    exW: params.width === undefined ? EXAMPLE_WIDTH : params.width,
    exD: params.depth === undefined ? EXAMPLE_DEPTH : params.depth
  };
}

// ---------- The FIFO Wizard (two clocks) ----------

class FifoDualClockWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = fifoChecks(params, 4);
    if (bad) return { error: bad };
    var s = fifoSizes(params), w = s.w, depth = s.d;
    // a: the address's width; p: a position's, a bit more. With DEPTH a
    // parameter, they're the localparams AW and PW.
    var sym = !isNum(depth);
    var a = sym ? "AW" : Wizard.bitsFor(depth - 1), p = sym ? "PW" : a + 1;
    var top = sym ? "[AW:AW-1]" : "[" + a + ":" + (a - 1) + "]";
    var rest = sym ? "[AW-2:0]" : a > 2 ? "[" + (a - 2) + ":0]" : "[0]";
    var low = sym ? "[AW-1:0]" : "[" + (a - 1) + ":0]";
    // x widened to a position's p bits.
    var widen = function (x) { return sym ? "PW'(" + x + ")" : "{" + a + "'d0, " + x + "}"; };
    // What it holds, how to write and read, the limits, the clocks, reset,
    // then the parameters, in short lines (docs/wizards.md).
    var L = Wizard.describe("FIFO with two clocks: words written on write_clk come out on read_clk.", [
      "It holds up to " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
      "Words come out in the order they went in.",
      "write stores write_data at a rising edge of write_clk.",
      "read_data shows the oldest word when empty is 0 (first-word fall-through).",
      "read takes that word at a rising edge of read_clk.",
      "A write while full is ignored, and so is a read while empty.",
      "A word written shows on read_data about four read_clk cycles later.",
      "A read makes room for a write about three write_clk cycles later.",
      "So full and empty may stay on a few cycles too long, but never too short.",
      "The clocks can be any two: each side reads the other's position safely.",
      "To empty it, hold both resets at 1 together, for two slower clock cycles.",
      "Reset leaves read_data as it was: empty says there's no word."
    ].concat(fifoParamPoints(s, 4, "AW and PW, the address's and a position's widths,")));
    L = L.concat(fifoHeader(name, s, 4, [
      ["AW = $clog2(DEPTH)", "the address's width"],
      ["PW = AW + 1", "a position's width"]
    ]));
    var portList = function (w) { return [
      ["input", "wire", 1, "write_clk", "The write side's clock"],
      ["input", "wire", 1, "write_reset", "1: empty it, with read_reset"],
      ["input", "wire", w, "write_data", "The word to store"],
      ["input", "wire", 1, "write", "1: store write_data"],
      ["output", "reg", 1, "full = 1'b0", "1: no room, write is ignored"],
      ["input", "wire", 1, "read_clk", "The read side's clock"],
      ["input", "wire", 1, "read_reset", "1: empty it, with write_reset"],
      ["output", "reg", w, "read_data = " + zeroOf(w), "The oldest word, unless empty"],
      ["output", "wire", 1, "empty", "1: nothing to read"],
      ["input", "wire", 1, "read", "1: take read_data"]
    ]; };
    L = L.concat(Wizard.ports(portList(w)));
    L.push(");");
    L = L.concat(depthCheck(s, 4));
    L = L.concat(fifoMemoryDecl(w, depth));
    L.push("  // write_bin: the words written since the start.");
    L.push("  // read_bin: the words taken from mem since the start.");
    L.push("  // Each has a bit more than an address, to tell full from nothing in mem.");
    L.push("  // Their low " + a + " bits are the address in mem.");
    L.push("  // write_gray and read_gray hold the same counts in Gray code.");
    L.push("  // In Gray code, one bit changes at a time, so the other side reads it safely.");
    L.push("  reg " + rangeOf(p) + "write_bin = " + zeroOf(p) + ";");
    L.push("  reg " + rangeOf(p) + "write_gray = " + zeroOf(p) + ";");
    L.push("  reg " + rangeOf(p) + "read_bin = " + zeroOf(p) + ";");
    L.push("  reg " + rangeOf(p) + "read_gray = " + zeroOf(p) + ";");
    L.push("  // The write side's copy of read_gray, through two flip-flops on write_clk.");
    L.push("  // The first may catch it while it changes.");
    L.push("  // The second gives it a whole cycle to settle.");
    L.push("  reg " + rangeOf(p) + "read_gray_w0 = " + zeroOf(p) + ";");
    L.push("  reg " + rangeOf(p) + "read_gray_w1 = " + zeroOf(p) + ";");
    L.push("  // put: write_data goes in at this rising edge of write_clk.");
    L.push("  // That's when write is 1, and full and write_reset are 0.");
    L.push("  // full: mem's places are all taken (read_data may hold one word more).");
    L.push("  // While full, write is ignored, even when a read makes room in that cycle.");
    L.push("  // full turns off about three write_clk cycles after the read.");
    L.push("  wire put = write && !full && !write_reset;");
    L.push("  // write_bin's next value: " + widen("put") + " widens put to " + p + " bits.");
    L.push("  // (x >> 1) ^ x turns a count x into Gray code.");
    L.push("  wire " + rangeOf(p) + "write_bin_next = write_bin + " + widen("put") + ";");
    L.push("  wire " + rangeOf(p) + "write_gray_next = (write_bin_next >> 1) ^ write_bin_next;");
    L.push("  // The memory, which reset leaves as it is.");
    L.push("  always @(posedge write_clk) begin");
    L.push("    if (put) mem[write_bin" + low + "] <= write_data;");
    L.push("  end");
    L.push("  always @(posedge write_clk) begin");
    L.push("    if (write_reset) begin");
    L.push("      write_bin    <= " + zeroOf(p) + ";");
    L.push("      write_gray   <= " + zeroOf(p) + ";");
    L.push("      read_gray_w0 <= " + zeroOf(p) + ";");
    L.push("      read_gray_w1 <= " + zeroOf(p) + ";");
    L.push("      full         <= 1'b0;");
    L.push("    end else begin");
    L.push("      write_bin    <= write_bin_next;");
    L.push("      write_gray   <= write_gray_next;");
    L.push("      read_gray_w0 <= read_gray;");
    L.push("      read_gray_w1 <= read_gray_w0;");
    L.push("      // Full: the write side is a whole lap ahead of the read side.");
    L.push("      // In Gray code, that's the top two bits inverted and the others equal.");
    L.push("      full         <= write_gray_next == {~read_gray_w1" + top + ", read_gray_w1" + rest + "};");
    L.push("    end");
    L.push("  end");
    L.push("  // The read side's copy of write_gray, through two flip-flops on read_clk.");
    L.push("  reg " + rangeOf(p) + "write_gray_r0 = " + zeroOf(p) + ";");
    L.push("  reg " + rangeOf(p) + "write_gray_r1 = " + zeroOf(p) + ";");
    L.push("  // 1 while mem holds words that read_data hasn't taken.");
    L.push("  // That's when read_bin, after this cycle's load, is behind write_bin.");
    L.push("  reg words = 1'b0;");
    L.push("  // 1 while read_data holds a word, the oldest; empty is its opposite.");
    L.push("  reg read_valid = 1'b0;");
    L.push("  // take: read_data's word goes out at this rising edge of read_clk.");
    L.push("  // That's when read is 1, and empty and read_reset are 0.");
    L.push("  // While empty, read is ignored, even when a word is written in that cycle.");
    L.push("  // The word shows on read_data about four read_clk cycles after the write.");
    L.push("  wire take = read && read_valid && !read_reset;");
    L.push("  // load: read_data takes the next word from mem at this edge.");
    L.push("  // It does when read_data is free or being taken, and mem holds a word.");
    L.push("  wire load = (!read_valid || take) && words && !read_reset;");
    L.push("  wire " + rangeOf(p) + "read_bin_next = read_bin + " + widen("load") + ";");
    L.push("  wire " + rangeOf(p) + "read_gray_next = (read_bin_next >> 1) ^ read_bin_next;");
    L.push("  assign empty = !read_valid;");
    L.push("  // read_data, which reset leaves as it is.");
    L.push("  always @(posedge read_clk) begin");
    L.push("    if (load) read_data <= mem[read_bin" + low + "];");
    L.push("  end");
    L.push("  always @(posedge read_clk) begin");
    L.push("    if (read_reset) begin");
    L.push("      read_valid    <= 1'b0;");
    L.push("      read_bin      <= " + zeroOf(p) + ";");
    L.push("      read_gray     <= " + zeroOf(p) + ";");
    L.push("      write_gray_r0 <= " + zeroOf(p) + ";");
    L.push("      write_gray_r1 <= " + zeroOf(p) + ";");
    L.push("      words         <= 1'b0;");
    L.push("    end else begin");
    L.push("      if (load) read_valid <= 1'b1;");
    L.push("      else if (take) read_valid <= 1'b0;");
    L.push("      read_bin      <= read_bin_next;");
    L.push("      read_gray     <= read_gray_next;");
    L.push("      write_gray_r0 <= write_gray;");
    L.push("      write_gray_r1 <= write_gray_r0;");
    L.push("      words         <= read_gray_next != write_gray_r1;");
    L.push("    end");
    L.push("  end");
    L.push("endmodule");

    var out = fifoCode(name, s, L, portList(s.exW), "write_clk", context, params);
    // A name that says its size, such as fifo_dual_clock_8x16 (width x depth),
    // when both are fixed.
    out.module_name = s.byParam ? "fifo_dual_clock" : "fifo_dual_clock_" + w + "x" + depth;
    return out;
  }
}

var wizard = new FifoDualClockWizard();
