// ---------- The Reset Generator Wizard ----------

var MAX_CLOCKS = 100000000;

class ResetGenWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    // PERIOD, as a parameter, sets the reset's length where the module is
    // instantiated; a required one shows 16 there.
    var mode = params.period_mode || "hard_coded";
    var byParam = mode !== "hard_coded";
    var n = mode === "required" ? 16 : params.period;
    if (!(n >= 1 && n <= MAX_CLOCKS && n === Math.floor(n))) {
      return {
        error: "The reset lasts 1 to " + MAX_CLOCKS + " cycles of the clock. " +
          "Choose a whole number of clocks for the period in that range."
      };
    }
    var w = byParam ? "W" : Wizard.bitsFor(n);
    var last = byParam ? "W'(PERIOD)" : Wizard.dec(n, w);
    var said = byParam ? "PERIOD" : n;
    var cycles = function (k) { return k + (k === 1 ? " cycle" : " cycles"); };
    // What it does, how to use it, then its power-up, in short lines
    // (docs/wizards.md). It has no reset input: it's the reset's source.
    var L = Wizard.describe("Power-on reset: reset is 1 while the design starts, then 0.", [
      "After power-up, reset is 1 for " + (byParam ? "PERIOD cycles" : cycles(n)) + " of clk, then 0."
    ].concat(mode === "optional" ? [
      "PERIOD, the reset's cycles, is " + n + " unless the instantiation sets it."
    ] : mode === "required" ? [
      "PERIOD, the reset's cycles, has no default: the instantiation sets it."
    ] : []).concat(byParam ? ["PERIOD must be 1 to " + MAX_CLOCKS + "."] : []).concat([
      "Wire reset to every module's reset input and to your own logic.",
      "It comes from a register, so all it resets leaves reset in the same cycle.",
      "Before clk's first edge, reset is 0, like every register."
    ]));
    var p = [
      ["input", "wire", 1, "clk", "The clock of the logic it resets"],
      ["output", "reg", 1, "reset = 1'b0", "1 while resetting"]
    ];
    if (mode === "optional") {
      L.push("module " + name + " #(");
      L.push("    parameter integer PERIOD = " + n + "  // cycles, 1 to " + MAX_CLOCKS);
      L.push(") (");
    } else if (mode === "required") {
      L.push("module " + name + " #(");
      L.push("    parameter integer PERIOD  // required, cycles, 1 to " + MAX_CLOCKS);
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (byParam) {
      L.push("  // A PERIOD outside 1 to " + MAX_CLOCKS + " stops the build.");
      L.push("  if (PERIOD < 1 || PERIOD > " + MAX_CLOCKS + ") begin : g_period_check");
      L.push("    $error(\"PERIOD must be 1 to " + MAX_CLOCKS + ".\");");
      L.push("  end");
      L.push("  localparam integer W = $clog2(PERIOD + 1);  // count's width in bits");
    }
    L = L.concat(Wizard.comment("  ", [
      "count counts the cycles of the reset, from 0.",
      "It stays at " + said + " once the reset is over."
    ]));
    L.push("  reg " + (byParam ? "[W-1:0] " : Wizard.range(w)) + "count = " + (byParam ? "'0" : Wizard.dec(0, w)) + ";");
    L = L.concat(Wizard.comment("  ", [
      "reset is 1 until count reaches " + said + ".",
      "Like every register, it starts at 0, so it rises at the first clock edge.",
      "That's before any other register has changed."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    if (count != " + last + ") count <= count + " + (byParam ? "W'(1)" : Wizard.dec(1, w)) + ";");
    L.push("    reset <= count != " + last + ";");
    L.push("  end");
    L.push("endmodule");
    return {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, p, null, null, mode === "required" ? [["PERIOD", n]] : null),
      // A period without a default has no value here (the instantiation's is
      // only an example), so it isn't given as a result.
      results: mode === "required" ? [] : [{ id: "cycles", label: byParam ? "Reset, as instantiated" : "Reset", value: n, unit: "cycles" }],
      // A name that says its period, such as reset_gen_16.
      module_name: byParam ? "reset_gen" : "reset_gen_" + n
    };
  }
}

var wizard = new ResetGenWizard();
