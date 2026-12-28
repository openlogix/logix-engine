// ---------- Sizes that may be parameters (the FIFO Wizards) ----------

// The example sizes, which the instantiation sets and the results count
// when a size is a parameter without a default: the form's defaults.
var EXAMPLE_WIDTH = 8;
var EXAMPLE_DEPTH = 16;

function oneOf(w) { return isNum(w) ? Wizard.dec(1, w) : w + "'(1)"; }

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

// A FIFO module with one clock, first-word fall-through: read_data shows
// the oldest word whenever empty is 0, and read takes it. `depth` is a
// power of 2. The width and depth may be parameters' names (WIDTH, DEPTH).
function fifoPorts(width, depth, noCount) {
  var c = isNum(depth) ? Wizard.bitsFor(depth) : "CW";
  var list = [
    ["input", "wire", 1, "clk", "Acts on its rising edges"],
    ["input", "wire", 1, "reset", "1: empty it"],
    ["input", "wire", width, "write_data", "The word to store"],
    ["input", "wire", 1, "write", "1: store write_data"],
    ["output", "reg", 1, "full = 1'b0", "1: no room, write is ignored"],
    ["output", "reg", width, "read_data = " + zeroOf(width), "The oldest word, unless empty"],
    ["output", "wire", 1, "empty", "1: nothing to read"],
    ["input", "wire", 1, "read", "1: take read_data"]
  ];
  if (!noCount) list.push(["output", "reg", c, "count = " + zeroOf(c), "The words it holds"]);
  return list;
}

// Its lines, from the ports to "endmodule", after the module's first lines.
// With `noCount`, count is kept inside, not a port (the FIFO and UART Wizards').
function fifoModule(width, depth, noCount) {
  var a = isNum(depth) ? Wizard.bitsFor(depth - 1) : "AW";
  var c = isNum(depth) ? Wizard.bitsFor(depth) : "CW";
  var L = Wizard.ports(fifoPorts(width, depth, noCount));
  L.push(");");
  L = L.concat(fifoMemoryDecl(width, depth));
  if (noCount) {
    L.push("  // The words it holds, read_data's included.");
    L.push("  reg " + rangeOf(c) + "count = " + zeroOf(c) + ";");
  }
  L.push("  // write_addr: where the next word written goes in mem.");
  L.push("  // read_addr: where read_data's next word comes from.");
  L.push("  // Each moves on by one a word, and wraps from the last word to 0 by itself.");
  L.push("  reg " + rangeOf(a) + "write_addr = " + zeroOf(a) + ";");
  L.push("  reg " + rangeOf(a) + "read_addr = " + zeroOf(a) + ";");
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
  if (isNum(c)) {
    L.push("  // {" + (c - 1) + "'d0, read_valid} widens read_valid to count's " + c + " bits.");
    L.push("  wire load = (!read_valid || take) && count > {" + Wizard.dec(0, c - 1) + ", read_valid} && !reset;");
  } else {
    L.push("  // CW'(read_valid) widens read_valid to count's CW bits.");
    L.push("  wire load = (!read_valid || take) && count > CW'(read_valid) && !reset;");
  }
  L.push("  assign empty = !read_valid;");
  L.push("  // The memory and read_data, which reset leaves as they are.");
  L.push("  always @(posedge clk) begin");
  L.push("    if (put) mem[write_addr] <= write_data;");
  L.push("    if (load) read_data <= mem[read_addr];");
  L.push("  end");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      write_addr <= " + zeroOf(a) + ";");
  L.push("      read_addr <= " + zeroOf(a) + ";");
  L.push("      read_valid <= 1'b0;");
  L.push("      count <= " + zeroOf(c) + ";");
  L.push("      full <= 1'b0;");
  L.push("    end else begin");
  L.push("      if (put) write_addr <= write_addr + " + oneOf(a) + ";");
  L.push("      if (load) read_addr <= read_addr + " + oneOf(a) + ";");
  L.push("      if (load) read_valid <= 1'b1;");
  L.push("      else if (take) read_valid <= 1'b0;");
  L.push("      // count goes up by one when a word goes in, and down when one goes out.");
  L.push("      // It stays when both happen in the same cycle.");
  L.push("      if (put && !take) count <= count + " + oneOf(c) + ";");
  L.push("      else if (take && !put) count <= count - " + oneOf(c) + ";");
  L.push("      // full turns on as a word fills the last free place.");
  L.push("      // It turns off as a word goes out.");
  L.push("      if (put && !take && count == " + (isNum(depth) ? Wizard.dec(depth - 1, c) : "CW'(DEPTH - 1)") + ") full <= 1'b1;");
  L.push("      else if (take) full <= 1'b0;");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  return L;
}

// ---------- The FIFO Wizard (one clock) ----------

class FifoWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = fifoChecks(params, 2);
    if (bad) return { error: bad };
    var s = fifoSizes(params), w = s.w, depth = s.d;
    // What it holds, how to write and read, the limits, reset, then the
    // parameters, in short lines (docs/wizards.md).
    var L = Wizard.describe("FIFO: words come out in the order they went in.", [
      "It holds up to " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
      "write stores write_data at a rising edge of clk.",
      "read_data shows the oldest word when empty is 0 (first-word fall-through).",
      "read takes that word at a rising edge, and the next one shows after it.",
      "So a read in every cycle takes a word in every cycle.",
      "A write while full is ignored, even with a read in the same cycle.",
      "A read while empty is ignored, even with a write in the same cycle.",
      "A word written while empty shows on read_data a cycle after it's stored.",
      "While reset is 1, it empties, and write and read are ignored.",
      "Reset leaves read_data as it was: empty says there's no word."
    ].concat(fifoParamPoints(s, 2, "AW and CW, the address's and count's widths,")));
    L = L.concat(fifoHeader(name, s, 2, [
      ["AW = $clog2(DEPTH)", "the address's width"],
      ["CW = $clog2(DEPTH + 1)", "count's width"]
    ]));
    var body = fifoModule(w, depth, true);
    L = L.concat(body.slice(0, body.indexOf(");") + 1), depthCheck(s, 2), body.slice(body.indexOf(");") + 1));
    var out = fifoCode(name, s, L, fifoPorts(s.exW, s.exD, true), "clk", context, params);
    // A name that says its size, such as fifo_8x16 (width x depth), when
    // both are fixed.
    out.module_name = s.byParam ? "fifo" : "fifo_" + w + "x" + depth;
    return out;
  }
}

var wizard = new FifoWizard();
