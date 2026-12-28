// ---------- Block RAM sizes (memory Wizards) ----------

// The declaration of `mem`, the memory's words, with its comment: one
// sentence a line (docs/wizards.md). The width and depth may be
// parameters' names (WIDTH, DEPTH).
function memoryDecl(width, depth) {
  var bits = isNum(width) ? width + (width > 1 ? " bits" : " bit") : width + " bits";
  var lastWord = isNum(depth) ? String(depth - 1) : depth + " - 1";
  var lastIndex = isNum(depth) ? String(depth - 1) : depth + "-1";
  return [
    "  // mem holds the words: " + depth + " of " + bits + ", mem[0] to mem[" + lastWord + "].",
    "  // The FPGA keeps them in its block RAM.",
    "  reg " + rangeOf(width) + "mem[0:" + lastIndex + "];"
  ];
}

// The sizes a parameter without a default gets in the instantiation, and
// the results with them.
var EXAMPLE_WIDTH = 8, EXAMPLE_DEPTH = 256;

// The memory's size as the code writes it: the width and depth, each a
// number when it's fixed, or its parameter's name (WIDTH, DEPTH) when it's
// a parameter (width_mode and depth_mode: fixed, optional or required); AW,
// the address's width, follows from DEPTH. `exW` and `exD` are the sizes
// the instantiation and the results use.
function memorySize(params) {
  var wMode = params.width_mode || "hard_coded", dMode = params.depth_mode || "hard_coded";
  var w = wMode === "hard_coded" ? params.width : "WIDTH";
  var depth = dMode === "hard_coded" ? params.depth : "DEPTH";
  return {
    w: w, depth: depth, aw: isNum(depth) ? Wizard.bitsFor(depth - 1) : "AW", zero: zeroOf(w),
    wMode: wMode, dMode: dMode,
    wDefault: params.width, dDefault: params.depth,
    byParam: wMode !== "hard_coded" || dMode !== "hard_coded",
    exW: params.width === undefined ? EXAMPLE_WIDTH : params.width,
    exD: params.depth === undefined ? EXAMPLE_DEPTH : params.depth
  };
}

// ---------- The RAM Wizard ----------

class RamWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var file = params.init_file ? params.init_file.trim() : "";
    var bad = memoryChecks(params, file);
    if (bad) return { error: bad };
    var s = memorySize(params);
    var w = s.w, depth = s.depth, aw = s.aw;
    var dual = params.ports === "dual";
    var two = dual && params.clocks === "two";
    var kind;
    if (!dual) kind = "One port, which writes or reads.";
    else if (two) kind = "A write port and a read port, each on a clock of its own.";
    else kind = "A write port and a read port, on the same clock.";
    // What it is, how to write and read, then what it starts with and the
    // limits, in short lines (docs/wizards.md).
    var points = [kind];
    if (!dual) {
      points.push("write stores write_data at addr, at a rising edge of clk.");
      points.push("read_data shows addr's word after the next rising edge of clk.");
      points.push("While writing, it shows the word as it was before the write.");
    } else {
      points.push("write stores write_data at write_addr, at a rising edge of " +
        (two ? "write_clk." : "clk."));
      points.push("read_data shows read_addr's word after the next rising edge of " +
        (two ? "read_clk." : "clk."));
      if (two) points.push("A word read while it's written may show the old or the new word.");
      else points.push("A word read while it's written shows as it was before the write.");
    }
    points = points.concat(memoryPoints(s, file, params.file_format === "binary",
      dual ? "write_addr and read_addr" : "addr", true));
    points.push("It has no reset input: its words change only by writing.");
    var L = memoryStart(name, s, "RAM: " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
      points);
    var p;
    if (!dual) {
      p = [
        ["input", "wire", 1, "clk", "Acts on its rising edges"],
        ["input", "wire", aw, "addr", "The word written or read"],
        ["input", "wire", 1, "write", "1: write write_data at addr"],
        ["input", "wire", w, "write_data", "The word to write"],
        ["output", "reg", w, "read_data = " + s.zero, "The word at addr, a cycle later"]
      ];
    } else {
      if (two) p = [["input", "wire", 1, "write_clk", "The write port's clock"]];
      else p = [["input", "wire", 1, "clk", "Acts on its rising edges"]];
      p.push(["input", "wire", 1, "write", "1: write write_data"]);
      p.push(["input", "wire", aw, "write_addr", "The word written"]);
      p.push(["input", "wire", w, "write_data", "The word to write"]);
      if (two) p.push(["input", "wire", 1, "read_clk", "The read port's clock"]);
      p.push(["input", "wire", aw, "read_addr", "The word read"]);
      p.push(["output", "reg", w, "read_data = " + s.zero, "read_addr's word, a cycle later"]);
    }
    L = L.concat(Wizard.ports(p));
    L.push(");");
    L = L.concat(memorySizeChecks(s));
    L = L.concat(memoryDecl(w, depth));
    L = L.concat(memoryInit({ width: w, depth: depth, file_format: params.file_format }, file, aw));
    if (!dual) {
      L.push("  // On each rising edge of clk, a write stores write_data at addr.");
      L.push("  // read_data gets addr's word as it was before the write.");
      L.push("  always @(posedge clk) begin");
      L.push("    if (write) mem[addr] <= write_data;");
      L.push("    read_data <= mem[addr];");
      L.push("  end");
    } else {
      L.push("  // The write port: a write stores write_data at write_addr.");
      L.push("  always @(posedge " + (two ? "write_clk" : "clk") + ") begin");
      L.push("    if (write) mem[write_addr] <= write_data;");
      L.push("  end");
      L.push("  // The read port: read_data gets read_addr's word on each rising edge.");
      if (!two) {
        L.push("  // A word written in the same cycle reads as it was before the write.");
      }
      L.push("  always @(posedge " + (two ? "read_clk" : "clk") + ") begin");
      L.push("    read_data <= mem[read_addr];");
      L.push("  end");
    }
    L.push("endmodule");

    var code = memoryCode(name, s, L, p, context, params, two ? "write_clk" : "clk");
    // A name that says its size, such as ram_8x256 (width x depth); one
    // module with parameters is just ram.
    code.module_name = s.byParam ? "ram" : "ram_" + w + "x" + depth;
    return code;
  }
}

var wizard = new RamWizard();
