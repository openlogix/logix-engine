// ---------- The Test Pattern Wizard ----------

// Maximal-length taps of an n-bit LFSR, its bits numbered from 1 (n is the
// first): with XNOR feedback it goes through every value but all 1s, and
// starts at 0.
var TAPS = {
  2: [2, 1], 3: [3, 2], 4: [4, 3], 5: [5, 3], 6: [6, 5], 7: [7, 6], 8: [8, 6, 5, 4],
  9: [9, 5], 10: [10, 7], 11: [11, 9], 12: [12, 6, 4, 1], 13: [13, 4, 3, 1],
  14: [14, 5, 3, 1], 15: [15, 14], 16: [16, 15, 13, 4], 17: [17, 14], 18: [18, 11],
  19: [19, 6, 2, 1], 20: [20, 17], 21: [21, 19], 22: [22, 21], 23: [23, 18],
  24: [24, 23, 22, 17], 25: [25, 22], 26: [26, 6, 2, 1], 27: [27, 5, 2, 1],
  28: [28, 25], 29: [29, 27], 30: [30, 6, 4, 1], 31: [31, 28], 32: [32, 22, 2, 1],
  33: [33, 20], 34: [34, 27, 2, 1], 35: [35, 33], 36: [36, 25], 37: [37, 5, 4, 3, 2, 1],
  38: [38, 6, 5, 1], 39: [39, 35], 40: [40, 38, 21, 19], 41: [41, 38],
  42: [42, 41, 20, 19], 43: [43, 42, 38, 37], 44: [44, 43, 18, 17],
  45: [45, 44, 42, 41], 46: [46, 45, 26, 25], 47: [47, 42], 48: [48, 47, 21, 20],
  49: [49, 40], 50: [50, 49, 24, 23], 51: [51, 50, 36, 35], 52: [52, 49],
  53: [53, 52, 38, 37], 54: [54, 53, 18, 17], 55: [55, 31], 56: [56, 55, 35, 34],
  57: [57, 50], 58: [58, 39], 59: [59, 58, 38, 37], 60: [60, 59],
  61: [61, 60, 46, 45], 62: [62, 61, 6, 5], 63: [63, 62], 64: [64, 63, 61, 60]
};

class TestPatternWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var w = params.bits;
    if (!(w >= 2 && w <= 64 && w === Math.floor(w))) {
      return { error: "The values have 2 to 64 bits. Choose a number in that range." };
    }
    var lfsr = params.pattern === "lfsr";
    var gen = params.parts !== "checker";
    var chk = params.parts !== "generator";
    var top = w - 1;
    var values = lfsr ? (w <= 53 ? Math.pow(2, w) - 1 : "2^" + w + " - 1") :
      (w <= 53 ? Math.pow(2, w) : "2^" + w);
    var what = gen && chk ? "a generator and a checker" : gen ? "a generator" : "a checker";
    // "an 8-bit", "a 16-bit": the article follows how the number is said.
    var article = /^(8|11|18|8\d)$/.test(String(w)) ? "an " : "a ";
    var L = Wizard.describe("Test pattern: " + what + " of " + article + w + "-bit " +
      (lfsr ? "pseudo-random pattern." : "count."), [
      lfsr ? "It's an LFSR, which goes through every value but all 1s, then repeats." :
        "It goes through every value, then repeats."
    ].concat(chk ? [
      "The checker takes the first value it gets as its start.",
      "Then it expects each value to follow the one before.",
      "A wrong value counts twice: itself, and the value after it.",
      "The checker then carries on from the wrong value."
    ] : []).concat([
      "While reset is 1, it stops and goes back to its start, as at power-up."
    ]).concat(gen ? ["At its start, pattern is 0."] : []).concat(chk ? [
      "At its start, the checker has no errors and no value to follow."
    ] : []));

    var p = [
      ["input", "wire", 1, "clk", "The clock"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"]
    ];
    if (gen) {
      p.push(["input", "wire", 1, "step", "1: move to the next value"]);
      p.push(["output", "reg", w, "pattern = " + Wizard.dec(0, w), "The pattern's value"]);
    }
    if (chk) {
      p.push(["input", "wire", 1, "check_valid", "1: check check_data"]);
      p.push(["input", "wire", w, "check_data", "The value to check"]);
      p.push(["output", "reg", 1, "checking = 1'b0", "1 once it has a value to follow"]);
      p.push(["output", "reg", 1, "mismatch = 1'b0", "1 for a cycle after a wrong value"]);
      p.push(["output", "reg", 16, "errors = 16'd0", "Wrong values, up to 65535"]);
    }
    L.push("module " + name + " (");
    L = L.concat(Wizard.ports(p));
    L.push(");");
    var bitList = function (list) {
      return list.slice(0, -1).join(", ") + " and " + list[list.length - 1];
    };
    L = L.concat(Wizard.comment("  ", lfsr ? [
      "next(v) is the value that follows v in the pattern.",
      "{v[" + (top - 1) + ":0], b} moves v's bits up one place and puts b in bit 0.",
      "b is the XNOR (~^) of bits " + bitList(TAPS[w].map(function (t) { return String(t - 1); })) + ".",
      "It's 1 when an even number of them are 1."
    ] : [
      "next(v) is the value that follows v: v + 1.",
      "After all 1s it's 0, since the sum keeps only " + w + " bits."
    ]));
    L.push("  function " + Wizard.range(w).trim() + " next;");
    L.push("    input " + Wizard.range(w).trim() + " v;");
    if (lfsr) {
      var taps = TAPS[w].map(function (t) { return "v[" + (t - 1) + "]"; });
      var fb = taps.length === 2 ? taps[0] + " ~^ " + taps[1] : "~^{" + taps.join(", ") + "}";
      L.push("    next = {v[" + (top - 1) + ":0], " + fb + "};");
    } else {
      L.push("    next = v + " + Wizard.dec(1, w) + ";");
    }
    L.push("  endfunction");
    if (gen) {
      L.push("");
      L = L.concat(Wizard.comment("  ", [
        "pattern holds the generator's value, 0 at the start and on reset.",
        "At each rising edge of clk where step is 1, it moves to the next value."
      ]));
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) pattern <= " + Wizard.dec(0, w) + ";");
      L.push("    else if (step) pattern <= next(pattern);");
      L.push("  end");
    }
    if (chk) {
      L.push("");
      L.push("  reg " + Wizard.range(w) + "last = " + Wizard.dec(0, w) + ";  // The value checked last");
      L = L.concat(Wizard.comment("  ", [
        "At each rising edge of clk where check_valid is 1, it checks check_data.",
        "It keeps check_data in last, as the value to follow.",
        "checking turns 1, until a reset.",
        "From the second value on, a value other than next(last) sets mismatch.",
        "It also adds 1 to errors, which stops at 65535.",
        "mismatch <= 1'b0 comes first: the last assignment in a cycle wins.",
        "So mismatch is 0 in every cycle where the lines after it don't set it."
      ]));
      L.push("  always @(posedge clk) begin");
      L.push("    mismatch <= 1'b0;");
      L.push("    if (reset) begin");
      L.push("      // Reset: back to the start, with no value to follow and no errors.");
      L.push("      checking <= 1'b0;");
      L.push("      last <= " + Wizard.dec(0, w) + ";");
      L.push("      errors <= 16'd0;");
      L.push("    end else if (check_valid) begin");
      L.push("      checking <= 1'b1;");
      L.push("      last     <= check_data;");
      L.push("      if (checking && check_data != next(last)) begin");
      L.push("        mismatch <= 1'b1;");
      L.push("        if (errors != 16'd65535) errors <= errors + 16'd1;");
      L.push("      end");
      L.push("    end");
      L.push("  end");
    }
    L.push("endmodule");

    return {
      text: Wizard.verible(L), file: name + ".v", instantiation: Wizard.wiring(name, p),
      results: [{ id: "values", label: "Values before it repeats", value: values }],
      // The name that says the values, such as test_lfsr_8bit or test_count_16bit_check.
      module_name: "test_" + params.pattern + "_" + w + "bit" +
        (gen && chk ? "" : gen ? "_gen" : "_check")
    };
  }
}

var wizard = new TestPatternWizard();
