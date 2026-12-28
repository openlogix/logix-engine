// ---------- The Shift Register Wizard ----------

class ShiftRegisterWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    // BITS, as a parameter, sets the size where the module is instantiated;
    // a required one shows 8 there.
    var mode = params.bits_mode || "hard_coded";
    var byParam = mode !== "hard_coded";
    var exW = mode === "required" ? 8 : params.bits;
    if (!(exW >= 2 && exW <= 1024 && exW === Math.floor(exW))) {
      return { error: "A shift register holds 2 to 1024 bits. Choose a number in that range." };
    }
    var w = byParam ? "BITS" : exW;
    var msb = params.order === "msb_first";
    // The top bit's number, in code (BITS-1) and in words (BITS - 1).
    var top = byParam ? "BITS-1" : w - 1, topW = byParam ? "BITS - 1" : top;
    var inBit = msb ? 0 : topW;
    var outBit = msb ? topW : 0;
    var points = [];
    if (mode === "optional") points.push("BITS, the bits it holds, is " + exW + " unless the instantiation sets it.");
    if (mode === "required") points.push("BITS, the bits it holds, has no default: the instantiation sets it.");
    if (byParam) points.push("BITS must be 2 or more.");
    // How it shifts, load, what data shows, then reset, in short lines
    // (docs/wizards.md).
    var L = Wizard.describe("Shift register: " + w + " bits that shift toward bit " + outBit + ".", points.concat([
      "The bits move one place at each rising edge of clk" + (params.enable ? " where shift is 1" : "") + ".",
      "serial_in enters at bit " + inBit + " and serial_out is bit " + outBit + ".",
      "The first bit in reaches bit " + outBit + " after " + w + " shifts."
    ]).concat(params.load ? [
      "load takes data_in all at once, to send it out bit by bit.",
      params.enable ? "load wins over shift: a cycle with both loads." : "A cycle with load 1 loads, and doesn't shift."
    ] : []).concat([
      "data shows every bit, so bits taken in one by one can be read at once.",
      "While reset is 1, every bit is 0" + (params.load || params.enable ? ", whatever the other inputs." : ".")
    ]));
    var zero = byParam ? "'0" : Wizard.dec(0, w);
    var p = [
      ["input", "wire", 1, "clk", "Shifts at its rising edge"],
      ["input", "wire", 1, "reset", "1: every bit back to 0"]
    ];
    if (params.enable) p.push(["input", "wire", 1, "shift", "1: shift this cycle"]);
    p.push(["input", "wire", 1, "serial_in", "The bit that enters at bit " + inBit]);
    if (params.load) {
      p.push(["input", "wire", 1, "load", "1: take data_in, not shift"]);
      p.push(["input", "wire", w, "data_in", "The bits load takes"]);
    }
    p.push(["output", "reg", w, "data = " + zero, "Every bit, bit " + inBit + " the newest"]);
    p.push(["output", "wire", 1, "serial_out", "Bit " + outBit + ", the next to leave"]);
    if (mode === "optional") {
      L.push("module " + name + " #(");
      L.push("    parameter integer BITS = " + exW + "  // 2 or more");
      L.push(") (");
    } else if (mode === "required") {
      L.push("module " + name + " #(");
      L.push("    parameter integer BITS  // required, 2 or more");
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (byParam) {
      L.push("  // A BITS below 2 stops the build.");
      L.push("  if (BITS < 2) begin : g_bits_check");
      L.push("    $error(\"BITS must be 2 or more.\");");
      L.push("  end");
    }
    L.push("  assign serial_out = data[" + (msb ? top : 0) + "];");
    var below = byParam ? "BITS-2" : top - 1;
    var shifted = msb ? "{data[" + below + ":0], serial_in}" : "{serial_in, data[" + top + ":1]}";
    var rest = w === 2 ? "bit " + (msb ? 0 : 1) :
      msb ? "bits " + (byParam ? "BITS - 2" : top - 1) + " to 0" : "bits " + topW + " to 1";
    var joins = msb ? rest + " and serial_in" : "serial_in and " + rest;
    // One sentence a line (docs/wizards.md).
    L.push("  // data holds the bits, 0 at the start and while reset is 1.");
    if (params.load) L.push("  // Where load is 1, it takes data_in.");
    L.push("  // " + (params.load ? "Otherwise" : "At each rising edge of clk") +
      (params.enable ? ", where shift is 1" : "") + ", every bit moves one place.");
    L = L.concat(Wizard.comment("  ", ["They move toward bit " + outBit + ": bit " + outBit + " leaves, and serial_in enters at bit " + inBit + "."]));
    L.push("  // " + shifted + " is data shifted by one.");
    L.push("  // It joins " + joins + " into " + w + " bits.");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) data <= " + zero + ";");
    if (params.load) {
      L.push("    else if (load) data <= data_in;");
      L.push("    else " + (params.enable ? "if (shift) " : "") + "data <= " + shifted + ";");
    } else if (params.enable) {
      L.push("    else if (shift) data <= " + shifted + ";");
    } else {
      L.push("    else data <= " + shifted + ";");
    }
    L.push("  end");
    L.push("endmodule");
    // The instantiation's wires have the example's width.
    var ex = p.map(function (q) { return q[2] === "BITS" ? [q[0], q[1], exW, q[3], q[4]] : q; });
    return {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, ex, null, null, mode === "required" ? [["BITS", exW]] : null),
      // A name that says its size, such as shift_register_8bit.
      module_name: byParam ? "shift_register" : "shift_register_" + w + "bit"
    };
  }
}

var wizard = new ShiftRegisterWizard();
