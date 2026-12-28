// ---------- The Clock Divider Wizard ----------

// The values that may be the module's parameters (docs/wizards.md, Modes):
// dividing by a number, the number, DIVISOR; dividing to a frequency, the
// clock, CLOCK_HZ, and the frequency, FREQUENCY_HZ. Each is fixed, optional
// or required; the number may also be a port (portDivider).
function modes(params) {
  var byNumber = params.divide_by === "number";
  return {
    d: byNumber ? params.divisor_mode || "hard_coded" : "hard_coded",
    c: byNumber ? "hard_coded" : params.clock_mhz_mode || "hard_coded",
    f: byNumber ? "hard_coded" : params.frequency_hz_mode || "hard_coded"
  };
}

// The module name for these values (docs/wizards.md, Generic and specific
// modules): the plain name for a generic module, one whose divisor or
// frequency is a parameter or a port, otherwise the name with what it divides to, or by.
function suggestedName(params) {
  var m = modes(params);
  if (m.d !== "hard_coded" || m.f !== "hard_coded") return "clock_divider";
  if (params.divide_by === "number") return "clock_divider_div" + params.divisor;
  return "clock_divider_" + freqTextName(params.frequency_hz);
}

// The values the instantiation sets, and the results count, for a parameter
// without a default; the clock's is the board's first clock.
var EXAMPLE_DIVISOR = 1000;
var EXAMPLE_FREQUENCY_HZ = 1000;

// The module with the divisor as an input. It compares with >=, not ==, so
// a count already past a divisor that got smaller ends its round at once,
// rather than running on to the end of its bits.
function portDivider(name, bits, enable) {
  var out = enable ? "tick" : "clk_out";
  var sum = function (add) { return "{1'b0, count} + " + Wizard.dec(add, bits + 1); };
  var L = Wizard.describe(enable ? "Clock divider: tick is 1 for one clk cycle out of every divisor." :
    "Clock divider: clk_out is clk divided by divisor.", (enable ? [
    "Slower logic stays on clk and does its work only when tick is 1.",
    "The rest of the logic, such as reset, runs on every clk cycle."
  ] : [
    "clk_out is made by logic, so it lags clk and its edges wander more.",
    "Use it for a slow clock or to drive a pin, not to keep time with clk."
  ]).concat([
    "divisor is 2 to " + (Math.pow(2, bits) - 1) + (enable ? "; 0 and 1 divide by 2." : "; 0 and 1 keep clk_out at 0."),
    "It can change at any time, in step with clk, and acts at once.",
    "So the round it changes in may have another length."
  ]).concat(enable ? [] : ["With an odd divisor, clk_out is 1 for one cycle less than it's 0."]).concat([
    "While reset is 1, " + out + " stays 0."
  ]).concat(enable ? ["The first tick comes divisor - 1 cycles after power-up or reset."] : []));
  var p = [
    ["input", "wire", 1, "clk", ""],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", bits, "divisor", "What to divide clk by, 2 or more"],
    ["output", "reg", 1, out + " = 1'b0", enable ? "1 for a cycle every divisor cycles" : "clk / divisor"]
  ];
  L.push("module " + name + " (");
  L = L.concat(Wizard.ports(p));
  L.push(");");
  var z = Wizard.dec(0, bits), one = Wizard.dec(1, bits);
  L = L.concat(Wizard.comment("  ", [
    "count counts clk's cycles: 0, 1, 2 and so on up to divisor - 1.",
    "Then it starts again at 0."
  ].concat(enable ? [] : ["Each round of it is one cycle of clk_out."])));
  L.push("  reg " + Wizard.range(bits) + "count = " + z + ";");
  if (enable) {
    L = L.concat(Wizard.comment("  ", [
      "ending is 1 while count is divisor - 2, just before its last value.",
      "The sum has one more bit, so it can't overflow.",
      ">= rather than == ends the round if divisor got smaller than count."
    ]));
    L.push("  wire ending = " + sum(2) + " >= {1'b0, divisor};");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset || tick) count <= " + z + ";");
    L.push("    else count <= count + " + one + ";");
    L = L.concat(Wizard.comment("    ", [
      "tick is 1 while count is at its last value, divisor - 1.",
      "It's set one cycle early, so it comes from a register (a flip-flop).",
      "!tick keeps it to one cycle, !reset keeps it at 0 after a reset."
    ]));
    L.push("    tick <= !reset && !tick && ending;");
    L.push("  end");
  } else {
    L = L.concat(Wizard.comment("  ", [
      "next is the count's next value, with one more bit, so it can't overflow.",
      "last is 1 while count is at its last value, divisor - 1.",
      ">= rather than == ends the round if divisor got smaller than count.",
      "low is how many cycles clk_out is 0: half of divisor, rounded up."
    ]));
    L.push("  wire " + Wizard.range(bits + 1) + "next = " + sum(1) + ";");
    L.push("  wire last = next >= {1'b0, divisor};");
    L.push("  wire " + Wizard.range(bits) + "low = divisor - {1'b0, divisor[" + (bits - 1) + ":1]};");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset || last) begin");
    L.push("      count   <= " + z + ";");
    L.push("      clk_out <= 1'b0;");
    L.push("    end else begin");
    L = L.concat(Wizard.comment("      ", ["clk_out comes from a register (a flip-flop), so it has no glitches."]));
    L.push("      count   <= next[" + (bits - 1) + ":0];");
    L.push("      clk_out <= next >= {1'b0, low};");
    L.push("    end");
    L.push("  end");
  }
  L.push("endmodule");
  return {
    text: Wizard.verible(L), file: name + ".v", instantiation: Wizard.wiring(name, p),
    results: [], module_name: "clock_divider"
  };
}

class ClockDividerWizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  run(params, context) {
    var name = params.module_name;
    var enable = params.output === "enable";
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var byNumber = params.divide_by === "number";
    var m = modes(params);
    if (m.d === "port") return portDivider(name, params.divisor_bits, enable);
    // freqParam: the clock or the frequency is a parameter, so DIVISOR is a
    // localparam that follows from them. sym: the code uses DIVISOR, that
    // localparam or the number's parameter. A parameter's module is
    // SystemVerilog (a required parameter has no default): its file is .sv.
    var freqParam = m.c !== "hard_coded" || m.f !== "hard_coded";
    var sym = m.d !== "hard_coded" || freqParam;
    var cs = Wizard.clocks(context);
    // Dividing by a number needs no frequencies: the code then says none.
    var clockHz = null, wanted = null, divide;
    if (byNumber) {
      divide = m.d === "required" ? EXAMPLE_DIVISOR : params.divisor;
      if (divide !== Math.floor(divide)) {
        return { error: "The divisor must be a whole number, such as " + Math.round(divide) + "." };
      }
      if (divide < 2) return { error: "The divisor must be 2 or more." };
      if (m.d !== "hard_coded" && divide > 2147483647) {
        return { error: "As a parameter, DIVISOR is 2147483647 at most. Use a smaller number." };
      }
    } else {
      clockHz = m.c === "required" ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
      wanted = m.f === "required" ? EXAMPLE_FREQUENCY_HZ : params.frequency_hz;
      if (freqParam) {
        // The module's code has the clock and the frequency in whole Hz.
        if (Math.abs(clockHz - Math.round(clockHz)) > 1e-6) {
          return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
            Wizard.fmt(Math.round(clockHz) / 1e6, 6) + " MHz." };
        }
        clockHz = Math.round(clockHz);
        if (wanted !== Math.floor(wanted)) {
          return { error: "With a parameter, the frequency must be a whole number of Hz, such as " +
            Math.max(1, Math.round(wanted)) + " Hz." };
        }
      }
      divide = Math.round(clockHz / wanted);
    }
    var most = clockHz / 2;
    if (divide < 2) {
      return {
        error: "A " + Wizard.fmt(clockHz / 1e6, 6) + " MHz clock can be divided to " + freqText(most) +
          " at most. Lower the frequency."
      };
    }
    if (divide > 4294967296) {
      return {
        error: "The frequency is too low. The clock can be divided by 4294967296 at most. " +
          "Raise the frequency."
      };
    }
    var actual = byNumber ? null : clockHz / divide;
    var error = byNumber ? 0 : Math.abs(actual - wanted) / wanted * 100;
    var warnings = [];
    // A clock or frequency without a default has no value here (the
    // instantiation's is only an example), so nothing is said of the frequency.
    var unknown = m.c === "required" || m.f === "required";
    if (!byNumber && !unknown && error > 1) {
      warnings.push((freqParam ? "As instantiated, the frequency is " : "The frequency is ") +
        freqText(actual) + ", " + Wizard.fmt(error, 2) + "% from the " +
        freqText(wanted) + " asked for: the clock can't divide closer.");
    }
    var odd = !enable && !sym && divide % 2 === 1;
    if (odd) {
      warnings.push("The clock is divided by an odd number, " + divide + ", so the output is 1 for " +
        Math.floor(divide / 2) + " cycles and 0 for " + Math.ceil(divide / 2) + ": not quite half.");
    }
    var cw = Wizard.bitsFor(divide - 1);
    var port = enable ? "tick" : "clk_out";
    var n = sym ? "DIVISOR" : String(divide);
    // In the code, the clock and the frequency: numbers, or their parameters.
    var C = m.c === "hard_coded" ? String(clockHz) : "CLOCK_HZ";
    var Fq = m.f === "hard_coded" ? String(wanted) : "FREQUENCY_HZ";
    // With a parameter, the frequency is the one asked for, give or take.
    var freq = byNumber ? "" : !freqParam ? freqText(actual) :
      m.f === "hard_coded" ? "~" + freqText(wanted) : "FREQUENCY_HZ Hz";
    var clockText = byNumber ? "" : (m.c === "hard_coded" ? Wizard.fmt(params.clock_mhz, 6) + " MHz" : "CLOCK_HZ Hz") + " clock";
    var first = sym ? (enable ? "DIVISOR - 1" : "DIVISOR - DIVISOR / 2") :
      String(enable ? divide - 1 : divide - Math.floor(divide / 2));
    // The description's points on the parameters, none when there are none.
    var pp = [];
    if (m.d === "optional") pp.push("DIVISOR, 2 or more, is " + divide + " unless the instantiation sets it.");
    if (m.d === "required") pp.push("DIVISOR, 2 or more, has no default: the instantiation sets it.");
    if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + clockHz + " unless the instantiation sets it.");
    if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
    if (m.f === "optional") pp.push("FREQUENCY_HZ, the target, is " + wanted + " unless the instantiation sets it.");
    if (m.f === "required") pp.push("FREQUENCY_HZ, the target, has no default: the instantiation sets it.");
    if (freqParam) pp.push("DIVISOR is " + C + " / " + Fq + ", rounded, and must be 2 or more.");
    if (sym && !enable) pp.push("With an odd DIVISOR, clk_out is 1 for one cycle less than it's 0.");
    // What it does, how to use it, then what reset and power-up do, in
    // short lines (docs/wizards.md).
    var L = Wizard.describe(enable ?
      (byNumber ? "Clock divider: tick is 1 for one clk cycle out of every " + n + "." :
        "Clock divider: a " + freq + " tick from a " + clockText + ".") :
      (byNumber ? "Clock divider: clk_out is clk divided by " + n + "." :
        "Clock divider: a " + freq + " clock from a " + clockText + "."),
    (byNumber ? [] : [enable ? "tick is 1 for one clk cycle out of every " + n + "." :
      "clk_out is clk divided by " + n + "."]).concat(enable ? [
      "Slower logic stays on clk and does its work only when tick is 1.",
      "The rest of the logic, such as reset, runs on every clk cycle."
    ] : [
      "clk_out is made by logic, so it lags clk and its edges wander more.",
      "Use it for a slow clock or to drive a pin, not to keep time with clk."
    ]).concat(pp).concat([
      "While reset is 1, " + port + " stays 0.",
      (enable ? "The first tick comes " : "clk_out first rises ") + first +
        (first === "1" ? " cycle" : " cycles") + " after power-up or reset."
    ]));
    var overrides = [];
    if (sym) {
      var items = [];
      if (m.d === "optional") items.push(["parameter integer DIVISOR = " + divide, "2 to 2147483647"]);
      if (m.d === "required") items.push(["parameter integer DIVISOR", "required, 2 to 2147483647"]);
      if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + clockHz, "clk's frequency in Hz"]);
      if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
      if (m.f === "optional") items.push(["parameter integer FREQUENCY_HZ = " + wanted, "the target in Hz"]);
      if (m.f === "required") items.push(["parameter integer FREQUENCY_HZ", "required, the target in Hz"]);
      if (m.d === "required") overrides.push(["DIVISOR", divide]);
      if (m.c === "required") overrides.push(["CLOCK_HZ", clockHz]);
      if (m.f === "required") overrides.push(["FREQUENCY_HZ", wanted]);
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
      ["input", "wire", 1, "clk", byNumber ? "" : m.c === "hard_coded" ? Wizard.fmt(params.clock_mhz, 6) + " MHz" : "CLOCK_HZ Hz"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"],
      enable ? ["output", "reg", 1, "tick = 1'b0", "1 for a cycle every " + n + " cycles"] :
        ["output", "reg", 1, "clk_out = 1'b0", byNumber || sym ? "clk / " + n : freqText(actual)]
    ];
    L = L.concat(Wizard.ports(p));
    L.push(");");
    // The body, with comments for beginners: what count does, when the
    // output is 1, and why it's set one cycle early (a register).
    var z = sym ? "{W{1'b0}}" : Wizard.dec(0, cw);
    var lastText = sym ? (enable ? "DIVISOR - 1" : "LAST") : String(divide - 1);
    if (freqParam) {
      L = L.concat(Wizard.comment("  ", [
        "DIVISOR is " + C + " / " + Fq + ", rounded to the nearest whole number.",
        "64-bit math: 2 * " + C + " may not fit in 32 bits."
      ]));
      L.push("  localparam integer DIVISOR =");
      L.push("      32'((64'd2 * " + C + " + " + Fq + ") / (64'd2 * " + Fq + "));");
    }
    if (sym) {
      // A value the fixed form refuses stops the build.
      if (freqParam) {
        L = L.concat(Wizard.comment("  ", ["A frequency above half the clock (DIVISOR below 2) stops the build."]));
        L.push("  if (" + (m.f === "hard_coded" ? "" : "FREQUENCY_HZ < 1 || ") + "DIVISOR < 2) begin : g_divisor_check");
        L.push("    $error(\"" + (m.f === "hard_coded" ? "The frequency must be at most" :
          "FREQUENCY_HZ must be 1 to") + " half of " + C + ".\");");
      } else {
        L = L.concat(Wizard.comment("  ", ["A DIVISOR below 2 stops the build."]));
        L.push("  if (DIVISOR < 2) begin : g_divisor_check");
        L.push("    $error(\"DIVISOR must be 2 or more.\");");
      }
      L.push("  end");
      // The counts it acts at follow DIVISOR. Cut to the count's width, they
      // compare without a width warning.
      L = L.concat(Wizard.comment("  ", ["W is the count's width in bits, enough for the counts 0 to DIVISOR - 1."]));
      L.push("  localparam W = $clog2(DIVISOR);");
      if (enable) {
        L = L.concat(Wizard.comment("  ", ["BEFORE_LAST is the count's value just before its last, DIVISOR - 1."]));
        L.push("  localparam integer BEFORE_LAST = DIVISOR - 2;");
      } else {
        L = L.concat(Wizard.comment("  ", ["LAST is the count's last value, RISE the last where clk_out stays 0."]));
        L.push("  localparam integer LAST = DIVISOR - 1;");
        L.push("  localparam integer RISE = DIVISOR - DIVISOR / 2 - 1;");
      }
    }
    // Short lines: each sentence on a line of its own (docs/wizards.md).
    L = L.concat(Wizard.comment("  ", [
      "count counts clk's cycles: " +
        (sym || divide > 3 ? "0, 1, 2 and so on up to " + lastText : divide === 2 ? "0, 1" : "0, 1, 2") + ".",
      "Then it starts again at 0."
    ].concat(enable ? [] : ["Each round of it is one cycle of clk_out."],
      sym ? ["{W{1'b0}} is W bits of 0."] : [])));
    L.push("  reg " + (sym ? "[W-1:0] " : Wizard.range(cw)) + "count = " + z + ";");
    L.push("  always @(posedge clk) begin");
    var cut = sym ? ["[W-1:0] takes the low W bits of a number, the count's width."] : [];
    if (enable) {
      L = L.concat(Wizard.comment("    ", [
        "On reset, or once count is at its last value, it starts again from 0.",
        "Its last value is " + lastText + ", and tick is 1 then."
      ]));
      L.push("    if (reset || tick) count <= " + z + ";");
      L.push("    else count <= count + " + (sym ? "1'b1" : Wizard.dec(1, cw)) + ";");
      L = L.concat(Wizard.comment("    ", [
        "tick is 1 while count is " + lastText + ".",
        "It's set one cycle early, when count is " + (sym ? "BEFORE_LAST" : String(divide - 2)) + ".",
        "So it comes from a register (a flip-flop).",
        "The logic it drives gets the whole clock cycle.",
        "!reset keeps it at 0 after a reset."
      ].concat(cut)));
      L.push("    tick <= !reset && count == " +
        (sym ? "BEFORE_LAST[W-1:0]" : Wizard.dec(divide - 2, cw)) + ";");
    } else {
      var ind = "      ";
      L.push("    if (reset) begin");
      L = L.concat(Wizard.comment("      ", ["Reset: back to the start, with clk_out at 0."]));
      L.push("      count <= " + z + ";");
      L.push("      clk_out <= 1'b0;");
      L.push("    end else begin");
      L = L.concat(Wizard.comment(ind, ["After its last value, " + lastText + ", count starts again from 0."].concat(cut)));
      if (sym) {
        L.push(ind + "if (count == LAST[W-1:0]) count <= " + z + ";");
        L.push(ind + "else count <= count + 1'b1;");
        L = L.concat(Wizard.comment(ind, [
          "clk_out is 0 while count is 0 to RISE.",
          "It's 1 while count is RISE + 1 to LAST: about half each.",
          "It's set one cycle early, from the count before.",
          "So it comes from a register (a flip-flop).",
          "It changes right on clk's rising edge.",
          "RISE == 0 || avoids a warning for DIVISOR 2.",
          "count >= 0 is always true."
        ]));
        L.push(ind + "clk_out <= (RISE == 0 || count >= RISE[W-1:0]) && count != LAST[W-1:0];");
      } else {
        var rise = divide - Math.floor(divide / 2) - 1;
        var span = function (a, b) { return a === b ? String(a) : a + " to " + b; };
        L.push(ind + "if (count == " + Wizard.dec(divide - 1, cw) + ") count <= " + z + ";");
        L.push(ind + "else count <= count + " + Wizard.dec(1, cw) + ";");
        L = L.concat(Wizard.comment(ind, [
          "clk_out is 0 while count is " + span(0, rise) + ".",
          "It's 1 while count is " + span(rise + 1, divide - 1) + ".",
          "It's set one cycle early, from the count before.",
          "So it comes from a register (a flip-flop).",
          "It changes right on clk's rising edge."
        ]));
        // Dividing by 2, rise is 0 and count >= 0 is left out, as always true.
        L.push(ind + "clk_out <= " + (rise ? "count >= " + Wizard.dec(rise, cw) + " && " : "") +
          "count != " + Wizard.dec(divide - 1, cw) + ";");
      }
      L.push("    end");
    }
    L.push("  end");
    L.push("endmodule");
    var r = {
      text: Wizard.verible(L), file: name + (sym ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, p, null, null, overrides),
      results: [],
      module_name: suggestedName(params)
    };
    if (!byNumber && !unknown) {
      var as = freqParam ? ", as instantiated" : "";
      r.results.push({ id: "frequency", label: "Frequency" + as, value: Math.round(actual * 1000) / 1000, unit: "Hz", emphasize: error > 1 });
      r.results.push({ id: "error", label: "Error" + as, value: Math.round(error * 10000) / 10000, unit: "%", emphasize: error > 1 });
      r.results.push({ id: "divide", label: "Divided by" + as, value: divide });
    }
    if (warnings.length) r.warnings = warnings;
    return r;
  }
}

var wizard = new ClockDividerWizard();
