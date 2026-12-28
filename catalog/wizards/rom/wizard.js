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

// ---------- The ROM Wizard ----------

class RomWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var file = params.data_file ? params.data_file.trim() : "";
    if (!file) return { error: "Name the file with the ROM's words." };
    var bad = memoryChecks(params, file);
    if (bad) return { error: bad };
    var s = memorySize(params);
    var w = s.w, depth = s.depth, aw = s.aw;
    // How to read, then what it holds and the limits, in short lines
    // (docs/wizards.md).
    var points = ["data shows addr's word after the next rising edge of clk."];
    points = points.concat(memoryPoints(s, file, params.file_format === "binary", "addr", false));
    points.push("It has no reset input, and its words never change.");
    var L = memoryStart(name, s, "ROM: " + depth + " words of " + w + (w === 1 ? " bit." : " bits."),
      points);
    var p = [
      ["input", "wire", 1, "clk", "Acts on its rising edges"],
      ["input", "wire", aw, "addr", "The word read"],
      ["output", "reg", w, "data = " + s.zero, "The word at addr, a cycle later"]
    ];
    L = L.concat(Wizard.ports(p));
    L.push(");");
    L = L.concat(memorySizeChecks(s));
    L = L.concat(memoryDecl(w, depth));
    L = L.concat(memoryInit({ width: w, depth: depth, file_format: params.file_format }, file, aw));
    L.push("  // data gets addr's word on each rising edge of clk.");
    L.push("  always @(posedge clk) data <= mem[addr];");
    L.push("endmodule");
    var code = memoryCode(name, s, L, p, context, params);
    // A name that says its size, such as rom_8x256 (width x depth); one
    // module with parameters is just rom.
    code.module_name = s.byParam ? "rom" : "rom_" + w + "x" + depth;
    return code;
  }
}

var wizard = new RomWizard();
