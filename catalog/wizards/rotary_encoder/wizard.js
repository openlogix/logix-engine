// ---------- The Rotary Encoder Wizard ----------

class RotaryEncoderWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var per = { four: 4, two: 2, one: 1 }[params.steps_per_detent];
    // COUNT_BITS, as a parameter, sets the count's width where the module is
    // instantiated; a required one shows 8 there.
    var mode = params.count_bits_mode || "hard_coded";
    var byParam = mode !== "hard_coded";
    var exCb = mode === "required" ? 8 : params.count_bits;
    if (byParam && !(exCb >= 1 && exCb <= 32)) {
      return { error: "As a parameter, the count needs 1 to 32 bits. Choose a number in that range, or make it hard-coded." };
    }
    var cb = byParam ? "COUNT_BITS" : exCb;
    var one = byParam ? "COUNT_BITS'(1)" : Wizard.dec(1, cb);
    var zero = byParam ? "'0" : Wizard.dec(0, cb);
    var rev = params.reverse;
    var sw = Wizard.bitsFor(per) + 1;  // Signed quarter steps since the last detent
    // What it gives, how it reads the pins, then reset and power-up, in
    // short lines (docs/wizards.md).
    var L = Wizard.describe("Rotary encoder: reads a quadrature encoder's A and B pins.", [
      "step is 1 for one cycle on each " +
        (per === 1 ? "change of A or B." : "detent (" + per + " changes of A or B)."),
      "up says the step's direction."
    ].concat(cb ? ["count counts the steps: steps up minus steps down."] : []).concat(mode === "optional" ? [
      "COUNT_BITS, count's width, is " + exCb + " unless the instantiation sets it."
    ] : mode === "required" ? [
      "COUNT_BITS, count's width, has no default: the instantiation sets it."
    ] : []).concat(byParam ? ["COUNT_BITS must be 1 to 32."] : []).concat([
      "A and B are synchronized to clk.",
      "No debounce is needed: a bouncing pin only goes back and forth a change.",
      "Up is " + (rev ? "B changing before A" : "A changing before B") +
        ", which is clockwise on most encoders.",
      "Each change must last 2 clock cycles or more.",
      "It takes the pins as they are at power-up and after reset: that's no step.",
      "While reset is 1, it stops.",
      "Every output" + (cb ? ", count included," : "") + " is 0 while reset is 1 and at power-up."
    ]));
    if (mode === "optional") {
      L.push("module " + name + " #(");
      L.push("    parameter integer COUNT_BITS = " + exCb + "  // 1 to 32");
      L.push(") (");
    } else if (mode === "required") {
      L.push("module " + name + " #(");
      L.push("    parameter integer COUNT_BITS  // required, 1 to 32");
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    var list = [
      ["input", "wire", 1, "clk", "Any clock"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"],
      ["input", "wire", 1, "a", "The encoder's A pin"],
      ["input", "wire", 1, "b", "The encoder's B pin"],
      ["output", "reg", 1, "step = 1'b0", "1 for one cycle per step"],
      ["output", "reg", 1, "up = 1'b0", byParam ? "The last step: 1 up, 0 down" : "The last step's direction: 1 up, 0 down"]
    ];
    if (cb) list.push(["output", "reg", cb, "count = " + zero, byParam ? "Steps up minus down, wrapping" : "Steps up minus steps down, wrapping"]);
    L = L.concat(Wizard.ports(list));
    L.push(");");
    if (byParam) {
      L.push("  // A COUNT_BITS outside 1 to 32 stops the build.");
      L.push("  if (COUNT_BITS < 1 || COUNT_BITS > 32) begin : g_count_bits_check");
      L.push("    $error(\"COUNT_BITS must be 1 to 32.\");");
      L.push("  end");
    }
    L = L.concat(Wizard.comment("  ", [
      "A and B each pass through two registers, a synchronizer.",
      "A pin that changes close to a clock edge can leave the first undecided.",
      "The second gives it a cycle to settle.",
      "{x[0], pin} moves the pin in at the bottom on every clock cycle.",
      "So a_sync[1] and b_sync[1] are the pins' values to use.",
      "a_last and b_last are a_sync[1] and b_sync[1] one cycle earlier.",
      "They tell which pin changed.",
      "ready fills with 1s from the bottom, one a cycle.",
      "ready[2] is 1 once a_last and b_last hold the pins.",
      "That's 3 cycles after power-up or reset.",
      "Until then, a change is the pins' first values, not a step."
    ]));
    L.push("  reg [1:0] a_sync = 2'd0;");
    L.push("  reg [1:0] b_sync = 2'd0;");
    L.push("  reg       a_last = 1'b0;");
    L.push("  reg       b_last = 1'b0;");
    L.push("  reg [2:0] ready = 3'd0;");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, as at power-up.");
    L.push("      a_sync <= 2'd0;");
    L.push("      b_sync <= 2'd0;");
    L.push("      a_last <= 1'b0;");
    L.push("      b_last <= 1'b0;");
    L.push("      ready  <= 3'd0;");
    L.push("    end else begin");
    L.push("      a_sync <= {a_sync[0], " + (rev ? "b" : "a") + "};");
    L.push("      b_sync <= {b_sync[0], " + (rev ? "a" : "b") + "};");
    L.push("      a_last <= a_sync[1];");
    L.push("      b_last <= b_sync[1];");
    L.push("      ready  <= {ready[1:0], 1'b1};");
    L.push("    end");
    L.push("  end");
    L.push("  // 1 when one of A and B changed: a quarter step.");
    L.push("  // ^ is 1 when two bits differ.");
    L.push("  wire quarter = ready[2] && ((a_sync[1] ^ a_last) ^ (b_sync[1] ^ b_last));");
    L.push("  // 1 when that step is up: A before is B now.");
    L.push("  // ~^ is 1 when two bits are equal.");
    L.push("  wire forward = a_last ~^ b_sync[1];");
    if (per === 1) {
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) begin");
      L.push("      // Reset: no step, and up back to 0.");
      L.push("      step <= 1'b0;");
      L.push("      up <= 1'b0;");
      L.push("    end else begin");
      L.push("      step <= quarter;");
      L.push("      if (quarter) up <= forward;");
      L.push("    end");
    } else {
      L = L.concat(Wizard.comment("  ", [
        "quarters counts quarter steps since the last detent, up and down.",
        "It goes from -" + (per - 1) + " to " + (per - 1) + ": it's signed, so it can be below 0.",
        "One more up from " + (per - 1) + ", or down from -" + (per - 1) + ", is a detent.",
        "A detent sets step for one cycle and up to its direction.",
        "It also sets quarters back to 0."
      ]));
      L.push("  reg signed " + Wizard.range(sw) + "quarters = " + Wizard.dec(0, sw) + ";");
      L.push("  always @(posedge clk) begin");
      L.push("    step <= 1'b0;");
      L.push("    if (reset) begin");
      L.push("      // Reset: no step, and quarters and up back to 0.");
      L.push("      quarters <= " + Wizard.dec(0, sw) + ";");
      L.push("      up <= 1'b0;");
      L.push("    end else if (quarter) begin");
      L.push("      if (forward && quarters == " + Wizard.dec(per - 1, sw) + ") begin");
      L.push("        quarters <= " + Wizard.dec(0, sw) + ";");
      L.push("        step <= 1'b1;");
      L.push("        up <= 1'b1;");
      L.push("      end else if (!forward && quarters == -" + Wizard.dec(per - 1, sw) + ") begin");
      L.push("        quarters <= " + Wizard.dec(0, sw) + ";");
      L.push("        step <= 1'b1;");
      L.push("        up <= 1'b0;");
      L.push("      end else begin");
      L.push("        quarters <= forward ? quarters + " + Wizard.dec(1, sw) + " : quarters - " + Wizard.dec(1, sw) + ";");
      L.push("      end");
      L.push("    end");
    }
    L.push("  end");
    if (cb) {
      L.push("  // One more or one less after each step, by its direction.");
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) count <= " + zero + ";  // Reset: back to 0");
      if (byParam) {
        // COUNT_BITS'(1) is a 1 as wide as count: both lines fit in 80.
        L.push("    else if (step && up) count <= count + " + one + ";");
        L.push("    else if (step) count <= count - " + one + ";");
      } else {
        L.push("    else if (step) count <= up ? count + " + one + " : count - " + one + ";");
      }
      L.push("  end");
    }
    L.push("endmodule");

    return {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      // The instantiation's count has the example's width.
      instantiation: Wizard.wiring(name, list.map(function (q) {
        return q[2] === "COUNT_BITS" ? [q[0], q[1], exCb, q[3], q[4]] : q;
      }), null, null, mode === "required" ? [["COUNT_BITS", exCb]] : null),
      results: [{ id: "per_step", label: "Pin changes per step", value: per }]
    };
  }
}

var wizard = new RotaryEncoderWizard();
