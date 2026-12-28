// ---------- The multiplier Wizard ----------

// The iCE40s with SB_MAC16 DSP blocks (the UltraPlus and the iCE5LP). The
// engine builds iCE40 designs without yosys's -dsp, so the code places the
// block itself.
var MAC16_DEVICES = ["up3k", "up5k", "u1k", "u2k", "u4k"];
// What yosys makes of a multiply on each family, by the cell it infers.
var DSP_CELLS = {
  ecp5: "MULT18X18D", gw1n: "MULT18X18", gw2a: "MULT18X18", artix7: "DSP48E1",
  spartan7: "DSP48E1", zynq7000: "DSP48E1"
};

function hasMac16(context) {
  return context.fpga.family === "ice40" && MAC16_DEVICES.indexOf(context.fpga.nextpnr_device) >= 0;
}

class DspWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    // WIDTH_A and WIDTH_B, as parameters, set the sizes where the module is
    // instantiated; a required one shows 16 there.
    var aMode = params.width_a_mode || "hard_coded", bMode = params.width_b_mode || "hard_coded";
    var aParam = aMode !== "hard_coded", bParam = bMode !== "hard_coded", byParam = aParam || bParam;
    var exA = aMode === "required" ? 16 : params.width_a;
    var exB = bMode === "required" ? 16 : params.width_b;
    var exP = exA + exB;
    // Each width, a number or the parameter's name.
    var wa = aParam ? "WIDTH_A" : exA, wb = bParam ? "WIDTH_B" : exB;
    var wp = byParam ? wa + "+" + wb : exP;
    var signed = params.numbers === "signed";
    var mac = hasMac16(context);
    var most = mac ? 16 : 18;
    if (mac && (exA > 16 || exB > 16)) {
      return { error: "The " + context.fpga.part_number + "'s DSP blocks multiply " +
        "up to 16 by 16 bits. Make A and B 16 bits or less." };
    }
    var family = context.fpga.family;
    var cell = mac ? "SB_MAC16" : DSP_CELLS[family];
    var warnings = [];
    if (!cell) {
      warnings.push(family === "gw5a" ?
        "The open source tools don't put a multiply in the GW5A's DSP blocks yet: it's built " +
          "in logic, which takes many LUTs." :
        "The " + context.fpga.part_number + " has no DSP blocks: the multiply is built in " +
          "logic, which takes many LUTs.");
    }
    var s = signed ? " signed" : "";
    var points = [];
    [["WIDTH_A", "A's bits", aMode, exA], ["WIDTH_B", "B's bits", bMode, exB]].forEach(function (x) {
      if (x[2] === "optional") points.push(x[0] + ", " + x[1] + ", is " + x[3] + " unless the instantiation sets it.");
      if (x[2] === "required") points.push(x[0] + ", " + x[1] + ", has no default: the instantiation sets it.");
      if (x[2] !== "hard_coded") points.push(x[0] + " must be 2 to " + most + ".");
    });
    var L = Wizard.describe("Multiplier: P = A * B, " + (signed ? "signed" : "unsigned") + ", " + wa + " by " + wb +
      " bits.", points.concat([
      "P comes 2 clock cycles after A and B.",
      "A new multiply can start every cycle.",
      "While reset is 1, and for one cycle after, p is 0, as at power-up."
    ].concat(cell ? (mac ? [
      "On this FPGA the build doesn't put a multiply in a DSP block by itself.",
      "So the code places one."
    ] : [
      "The build puts the multiply and its registers in a DSP block of the FPGA."
    ]) : [
      "This FPGA has no DSP blocks the open source tools use.",
      "So the multiply is built in logic."
    ])));
    if (byParam) {
      L.push("module " + name + " #(");
      var hp = [];
      [["WIDTH_A", aMode, exA], ["WIDTH_B", bMode, exB]].forEach(function (x) {
        if (x[1] === "optional") hp.push("parameter integer " + x[0] + " = " + x[2]);
        if (x[1] === "required") hp.push("parameter integer " + x[0]);
      });
      hp.forEach(function (h, i) {
        var r = h.indexOf("=") < 0;
        L.push("    " + h + (i < hp.length - 1 ? "," : "") + "  // " + (r ? "required, " : "") + "2 to " + most);
      });
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    var p = [
      ["input", "wire", 1, "clk", "Works at its rising edge"],
      ["input", "wire", 1, "reset", "1: stop, p back to 0"],
      ["input", "wire" + s, wa, "a", "The first number"],
      ["input", "wire" + s, wb, "b", "The second number"],
      ["output", "wire" + s, wp, "p", byParam ? "a * b, 2 cycles later" : "a * b, 2 cycles after them"]
    ];
    L = L.concat(Wizard.ports(p));
    L.push(");");
    [["WIDTH_A", aParam], ["WIDTH_B", bParam]].forEach(function (x) {
      if (!x[1]) return;
      L.push("  // A " + x[0] + " outside 2 to " + most + " stops the build.");
      L.push("  if (" + x[0] + " < 2 || " + x[0] + " > " + most + ") begin : g_" + x[0].toLowerCase() + "_check");
      L.push("    $error(\"" + x[0] + " must be 2 to " + most + ".\");");
      L.push("  end");
    });
    var plain = function () {
      var G = [];
      // Verible pads the ranges of a run of regs to the widest.
      var msb = function (w) { return typeof w === "string" ? w + "-1" : String(w - 1); };
      var hw = Math.max(msb(wa).length, msb(wb).length, msb(wp).length);
      var rg = function (w) {
        var hi = msb(w);
        while (hi.length < hw) hi = " " + hi;
        return "[" + hi + ":0] ";
      };
      // '0 is 0 at any width, for one set by a parameter.
      var zero = function (w) { return byParam ? "'0" : w + (signed ? "'sd0" : "'d0"); };
      G.push("  reg" + s + " " + rg(wa) + "ra = " + zero(wa) + ";");
      G.push("  reg" + s + " " + rg(wb) + "rb = " + zero(wb) + ";");
      G.push("  reg" + s + " " + rg(wp) + "rp = " + zero(wp) + ";");
      // One short sentence per line (docs/wizards.md).
      G = G.concat(Wizard.comment("  ", [
        "ra and rb hold a and b, and rp their product.",
        "They're 0 at the start and while reset is 1.",
        "At each rising edge of clk, ra and rb take a and b, and rp takes ra * rb.",
        "So p comes 2 cycles after a and b."
      ].concat(signed ? ["signed makes * multiply them as signed numbers (two's complement)."] : [])
        .concat(cell && !mac ? ["The DSP blocks hold these registers."] : [])));
      G.push("  always @(posedge clk) begin");
      G.push("    if (reset) begin");
      G = G.concat(Wizard.alignAssignments(["      ra <= " + zero(wa) + ";", "      rb <= " + zero(wb) + ";",
        "      rp <= " + zero(wp) + ";"]));
      G.push("    end else begin");
      G = G.concat(Wizard.alignAssignments(["      ra <= a;", "      rb <= b;", "      rp <= ra * rb;"]));
      G.push("    end");
      G.push("  end");
      G.push("  assign p = rp;");
      return G;
    };
    if (mac) {
      // The inputs narrower than the block's 16 bits, or that may be.
      var widened = [["a", wa], ["b", wb]].filter(function (x) {
        return typeof x[1] === "string" || x[1] < 16;
      }).map(function (x) { return x[0]; });
      var ext = function (n, w) {
        // 16'(x) widens x to 16 bits: with its sign bit if signed, with 0s if not.
        if (typeof w === "string") return "16'(" + n + ")";
        if (w === 16) return n;
        return signed ? "{{" + (16 - w) + "{" + n + "[" + (w - 1) + "]}}, " + n + "}" :
          "{" + Wizard.dec(0, 16 - w) + ", " + n + "}";
      };
      L = L.concat(Wizard.comment("  ", [
        "A build defines SYNTHESIZE and uses the DSP block.",
        "A simulation takes the plain code after `else."
      ]));
      L.push("`ifdef SYNTHESIZE");
      L.push("  wire [31:0] o;");
      if (byParam) L.push("  assign p = o[" + wp + "-1:0];");
      else if (wp < 32) L.push("  assign p = o[" + (wp - 1) + ":0];");
      else L.push("  assign p = o;");
      var sg = signed ? "1'b1" : "1'b0";
      // The product goes through the block's adders, adding 0, to its output
      // registers, which load 0 at a clock edge: a reset in step with clk
      // (docs/wizards.md). The block's own resets act at once.
      var prm = [
        ["A_REG", "1'b1"], ["B_REG", "1'b1"],
        ["TOPOUTPUT_SELECT", "2'b01"], ["TOPADDSUB_LOWERINPUT", "2'b10"], ["TOPADDSUB_UPPERINPUT", "1'b1"],
        ["BOTOUTPUT_SELECT", "2'b01"], ["BOTADDSUB_LOWERINPUT", "2'b10"], ["BOTADDSUB_UPPERINPUT", "1'b1"]
      ];
      // A_SIGNED and B_SIGNED are 0 unless set.
      if (signed) prm.push(["A_SIGNED", sg], ["B_SIGNED", sg]);
      var pw = 0;
      prm.forEach(function (x) { pw = Math.max(pw, x[0].length); });
      L = L.concat(Wizard.comment("  ", [
        "reset_d is reset one cycle late.",
        "While reset or reset_d is 1, clear is 1."
      ]));
      L.push("  reg  reset_d = 1'b0;");
      L.push("  wire clear = reset || reset_d;");
      L.push("  always @(posedge clk) reset_d <= reset;");
      L = L.concat(Wizard.comment("  ", [
        "The block keeps a and b in registers, and their product in another.",
        "That one's 32 bits are o" + (byParam ? ", and p is its low " + wa + " + " + wb + " bits." :
          wp < 32 ? ", and p is its low " + wp + " bits." : ", and p."),
        "While clear is 1, it takes 0 at each rising edge of clk.",
        "So p is 0 for the cycle after reset too, as in the plain code.",
        "The a and b registers needn't be cleared then."
      ].concat(byParam ? [
        widened.join(" and ") + (widened.length > 1 ? " are" : " is") + " widened to the block's 16 bits.",
        "16'(x) widens x: with copies of its sign bit if signed, with 0s if not."
      ] : wa < 16 || wb < 16 ? [
        "a and b are widened to the block's 16 bits.",
        signed ? "Copies of their sign bit go in front ({n{x}} repeats x n times)." : "0s go in front."
      ] : [])));
      L.push("  SB_MAC16 #(");
      prm.forEach(function (x, i) {
        L.push("      ." + Wizard.pad(x[0], pw) + "(" + x[1] + ")" + (i < prm.length - 1 ? "," : ""));
      });
      L.push("  ) mac (");
      var con = [
        ["CLK", "clk"], ["CE", "1'b1"], ["A", ext("a", wa)], ["B", ext("b", wb)], ["C", "16'd0"],
        ["D", "16'd0"], ["AHOLD", "1'b0"], ["BHOLD", "1'b0"], ["CHOLD", "1'b0"], ["DHOLD", "1'b0"],
        ["IRSTTOP", "1'b0"], ["IRSTBOT", "1'b0"], ["ORSTTOP", "1'b0"], ["ORSTBOT", "1'b0"],
        ["OLOADTOP", "clear"], ["OLOADBOT", "clear"], ["ADDSUBTOP", "1'b0"], ["ADDSUBBOT", "1'b0"],
        ["OHOLDTOP", "1'b0"], ["OHOLDBOT", "1'b0"], ["CI", "1'b0"], ["ACCUMCI", "1'b0"],
        ["SIGNEXTIN", "1'b0"], ["O", "o"], ["CO", ""], ["ACCUMCO", ""], ["SIGNEXTOUT", ""]
      ];
      var cw = 0;
      con.forEach(function (x) { cw = Math.max(cw, x[0].length); });
      con.forEach(function (x, i) {
        L.push("      ." + Wizard.pad(x[0], cw) + "(" + x[1] + ")" + (i < con.length - 1 ? "," : ""));
      });
      L.push("  );");
      L.push("`else");
      L.push("  // In simulation, the same multiply in plain code.");
      L = L.concat(plain());
      L.push("`endif");
    } else {
      L = L.concat(plain());
    }
    L.push("endmodule");
    var out = {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      // The instantiation's wires have the example's widths.
      instantiation: Wizard.wiring(name, p.map(function (q) {
        var w = { WIDTH_A: exA, WIDTH_B: exB }[q[2]];
        if (q[3] === "p") w = exP;
        return typeof q[2] === "string" ? [q[0], q[1], w, q[3], q[4]] : q;
      }), null, null, [["WIDTH_A", exA, aMode], ["WIDTH_B", exB, bMode]].filter(function (x) {
        return x[2] === "required";
      }).map(function (x) { return [x[0], x[1]]; })),
      // The name suggested says its sizes: multiplier_16x16_signed. With a
      // parameter, it says none.
      module_name: "multiplier" + (byParam ? "" : "_" + wa + "x" + wb) + (signed ? "_signed" : ""),
      // A width without a default has no value here (the instantiation's is
      // only an example), so the product's bits are left out.
      results: (aMode === "required" || bMode === "required" ? [] : [
        { id: "product_bits", label: byParam ? "Product, as instantiated" : "Product", value: exP, unit: "bits" }
      ]).concat([
        { id: "latency", label: "Latency", value: 2, unit: "cycles" },
        { id: "cell", label: "Built in", value: cell || "logic", emphasize: !cell }
      ])
    };
    if (warnings.length) out.warnings = warnings;
    return out;
  }
}

var wizard = new DspWizard();
