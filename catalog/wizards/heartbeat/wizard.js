// ---------- The Heartbeat LED Wizard ----------

// The rate the instantiation sets, and the results count, for a parameter
// without a default; the clock's is the board's first clock.
var EXAMPLE_RATE_HZ = 1;

class HeartbeatWizard extends Wizard {
  defaults(context) {
    var out = {};
    var c = Wizard.clocks(context);
    if (c.length) {
      out.clock_mhz = c[0].mhz;
    }
    var l = Wizard.resource(context, "leds");
    if (l) {
      out.active = l.r.active || "high";
    }
    return out;
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    // The clock, CLOCK_HZ, and the rate, RATE_HZ, may be the module's
    // parameters (docs/wizards.md, Modes). sym: one is, so the code has
    // DIVIDE, the cycles of a slice, as a localparam that follows from them.
    // A parameter's module is SystemVerilog (a required parameter has no
    // default): its file is .sv.
    var m = { c: params.clock_mhz_mode || "hard_coded", r: params.rate_hz_mode || "hard_coded" };
    var sym = m.c !== "hard_coded" || m.r !== "hard_coded";
    var cs = Wizard.clocks(context);
    var clockHz = m.c === "required" ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
    var wanted = m.r === "required" ? EXAMPLE_RATE_HZ : params.rate_hz;
    if (sym) {
      // The module's code has the clock and the rate in whole Hz.
      if (Math.abs(clockHz - Math.round(clockHz)) > 1e-6) {
        return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
          Wizard.fmt(Math.round(clockHz) / 1e6, 6) + " MHz." };
      }
      clockHz = Math.round(clockHz);
      if (Math.abs(wanted - Math.round(wanted)) > 1e-9 || Math.round(wanted) < 1) {
        return { error: "With a parameter, the rate must be a whole number of Hz, such as " +
          Math.max(1, Math.round(wanted)) + " Hz." };
      }
      wanted = Math.round(wanted);
    }
    var mhz = Wizard.fmt(clockHz / 1e6, 6);
    var beat = params.style === "beat";
    // A period is 16 slices: blink lights the first 8, beat slices 0 and 2.
    var divide = Math.round(clockHz / (wanted * 16));
    if (divide < 1) {
      return {
        error: "The rate is too high for a " + mhz + " MHz clock. The most it can make is " +
          Wizard.fmt(clockHz / 16, 3) + " Hz. Lower the rate."
      };
    }
    if (divide > 4294967296) {
      return {
        error: "The rate is too low for a " + mhz + " MHz clock. The least it can make is " +
          Wizard.fmt(clockHz / 16 / 4294967296, 3) + " Hz. Raise the rate."
      };
    }
    var actual = clockHz / (divide * 16);
    var error = Math.abs(actual - wanted) / wanted * 100;
    var low = params.active === "low";
    var cw = Wizard.bitsFor(divide - 1);
    var rate = Wizard.fmt(actual, 3);
    var what = beat ? "beat" : "blink";
    // In the code: the clock and the rate, numbers or their parameters.
    var C = m.c === "hard_coded" ? String(clockHz) : "CLOCK_HZ";
    var R = m.r === "hard_coded" ? String(wanted) : "RATE_HZ";
    // The description's points on the parameters, none when there are none.
    var pp = [];
    if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + clockHz + " unless the instantiation sets it.");
    if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
    if (m.r === "optional") pp.push("RATE_HZ, " + what + "s a second, is " + wanted + " unless the instantiation sets it.");
    if (m.r === "required") pp.push("RATE_HZ, " + what + "s a second, has no default: the instantiation sets it.");
    // What it does, then what reset does, in short lines (docs/wizards.md).
    var first = sym ?
      "Heartbeat LED: " + (beat ? "beats " : "blinks ") +
        (m.r === "hard_coded" ? (wanted === 1 ? "about once" : "about " + wanted + " times") : "RATE_HZ times") +
        " a second" + (m.c === "hard_coded" ? " on a " + mhz + " MHz clock." : ".") :
      "Heartbeat LED: " + (beat ? "beats " : "blinks ") +
        (rate === "1" ? "once" : rate + " times") + " a second on a " + mhz + " MHz clock.";
    var L = Wizard.describe(first, pp.concat([
      beat ? "Each beat is two short flashes, like a heartbeat." : "Each blink lights the LED half the time.",
      "While it " + (beat ? "beats" : "blinks") + ", the design is loaded and its clock runs.",
      "led follows the count one clk cycle late, so it comes from a register.",
      "While reset is 1, it stops with the LED lit, as at its start.",
      "It starts again when reset goes back to 0."
    ]));
    var overrides = [];
    if (sym) {
      var items = [];
      if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + clockHz, "clk's frequency in Hz"]);
      if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
      if (m.r === "optional") items.push(["parameter integer RATE_HZ = " + wanted, what + "s a second"]);
      if (m.r === "required") items.push(["parameter integer RATE_HZ", "required, " + what + "s a second"]);
      if (m.c === "required") overrides.push(["CLOCK_HZ", clockHz]);
      if (m.r === "required") overrides.push(["RATE_HZ", wanted]);
      L.push("module " + name + " #(");
      // Verible leaves each comment two spaces after its line.
      items.forEach(function (it, i) {
        L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
      });
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    var p = [
      ["input", "wire", 1, "clk", m.c === "hard_coded" ? mhz + " MHz" : "CLOCK_HZ Hz"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"],
      ["output", "wire", 1, "led", "The LED, lit when " + (low ? "0" : "1")]
    ];
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (sym) {
      // DIVIDE from the values, then the check the fixed form makes in the
      // Wizard: it stops the build.
      L = L.concat(Wizard.comment("  ", [
        "DIVIDE, the cycles of a slice, is " + C + " / (16 * " + R + "), rounded.",
        "64-bit math: the numbers may not fit in 32 bits."
      ]));
      L.push("  localparam integer DIVIDE =");
      L.push("      32'((64'd2 * " + C + " + 64'd16 * " + R + ") / (64'd32 * " + R + "));");
      L = L.concat(Wizard.comment("  ", ["A rate the clock can't make (DIVIDE below 1) stops the build."]));
      L.push("  if (" + (m.r === "hard_coded" ? "" : "RATE_HZ < 1 || ") + "64'd2 * " + C + " < 64'd16 * " + R +
        ") begin : g_rate_check");
      L.push("    $error(\"The clock is too slow for this rate.\");");
      L.push("  end");
      L = L.concat(Wizard.comment("  ", [
        "Each " + what + " is 16 slices of DIVIDE cycles.",
        "count counts a slice's cycles, 0 to LAST, DIVIDE - 1, then starts again.",
        "slice counts the slices, 0 to 15.",
        "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits.",
        "W is count's width in bits, 1 at least.",
        "[W-1:0] takes LAST's low W bits, count's width."
      ]));
      L.push("  localparam W = DIVIDE > 1 ? $clog2(DIVIDE) : 1;");
      L.push("  localparam integer LAST = DIVIDE - 1;");
      L.push("  reg [W-1:0] count = '0;");
      L.push("  reg [3:0] slice = 4'd0;");
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) begin");
      L.push("      // Reset: back to the start, the LED lit.");
      L.push("      count <= '0;");
      L.push("      slice <= 4'd0;");
      L.push("    end else if (count == LAST[W-1:0]) begin");
      L.push("      count <= '0;");
      L.push("      slice <= slice + 4'd1;");
      L.push("    end else begin");
      L.push("      count <= count + 1'b1;");
      L.push("    end");
      L.push("  end");
    } else if (divide > 1) {
      L = L.concat(Wizard.comment("  ", [
        "Each " + what + " is 16 slices of " + divide + " cycles.",
        "count counts the cycles of a slice, 0 to " + (divide - 1) + ", then starts again.",
        "slice counts the slices, 0 to 15.",
        "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits."
      ]));
      L.push("  reg " + Wizard.range(cw) + "count = " + Wizard.dec(0, cw) + ";");
      L.push("  reg [3:0] slice = 4'd0;");
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) begin");
      L.push("      // Reset: back to the start, the LED lit.");
      L.push("      count <= " + Wizard.dec(0, cw) + ";");
      L.push("      slice <= 4'd0;");
      L.push("    end else if (count == " + Wizard.dec(divide - 1, cw) + ") begin");
      L.push("      count <= " + Wizard.dec(0, cw) + ";");
      L.push("      slice <= slice + 4'd1;");
      L.push("    end else begin");
      L.push("      count <= count + " + Wizard.dec(1, cw) + ";");
      L.push("    end");
      L.push("  end");
    } else {
      L = L.concat(Wizard.comment("  ", [
        "Each " + what + " is 16 cycles.",
        "slice counts them, 0 to 15.",
        "From 15 it goes back to 0 by itself: 16 doesn't fit in 4 bits."
      ]));
      L.push("  reg [3:0] slice = 4'd0;");
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) slice <= 4'd0;  // Reset: back to the start, the LED lit.");
      L.push("    else slice <= slice + 4'd1;");
      L.push("  end");
    }
    L = L.concat(Wizard.comment("  ", [
      "dark is 1 while the LED is off, so that it starts at 0, lit.",
      beat ? "The LED is lit in slices 0 and 2, two short flashes." :
        "The LED is lit in slices 0 to 7, while bit 3 of slice is 0.",
      "dark follows slice one cycle late, so that led comes from a register."
    ]));
    L.push("  reg dark = 1'b0;");
    L.push("  always @(posedge clk) dark <= " + (beat ? "slice != 4'd0 && slice != 4'd2" : "slice[3]") + ";");
    L.push("  assign led = " + (low ? "dark" : "!dark") + ";");
    L.push("endmodule");
    // The name says the fixed values only: a parameter rate is left out.
    var parts = ["heartbeat"];
    if (beat) parts.push("beat");
    if (m.r === "hard_coded") parts.push((rate + "hz").replace(".", "_"));
    if (low) parts.push("low");
    var as = sym ? ", as instantiated" : "";
    return {
      text: Wizard.verible(L), file: name + (sym ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, p, null, null, overrides),
      module_name: parts.join("_"),
      // A clock or rate without a default has no value here (the
      // instantiation's is only an example), so the results are left out.
      results: m.c === "required" || m.r === "required" ? [] : [
        { id: "rate", label: "Rate" + as, value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 1 },
        { id: "error", label: "Error" + as, value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 1 }
      ]
    };
  }
}

var wizard = new HeartbeatWizard();
