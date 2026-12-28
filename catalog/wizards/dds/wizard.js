// ---------- The DDS sine Wizard ----------

// A number rounded to `d` decimals.
function roundTo(x, d) {
  var f = Math.pow(10, d);
  return Math.round(x * f) / f;
}

// A signed number, sized and in decimal: 8'sd127, -8'sd127.
function sdec(value, width) {
  return (value < 0 ? "-" : "") + width + "'sd" + Math.abs(value);
}

// The frequency the instantiation sets, and the results count, for a
// parameter without a default; the clock's is the board's first clock.
var EXAMPLE_FREQUENCY_HZ = 1000;

class DdsWizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  // With a port, there's no clock to show: "frequency: port, 8 bits, ...".
  summary(values, definition) {
    var line = super.summary(values, definition);
    var f = values.find(function (v) { return v.id === "frequency"; });
    return f && f.text === "port" ? "frequency: port, " + line : line;
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var p = params.phase_bits;
    var b = params.bits;
    var a = parseInt(params.table.slice(1), 10);
    var n = Math.pow(2, a);
    if (a > p) {
      return { error: "A table of " + n + " samples needs at least " + a + " phase bits. " +
        "Use more phase bits or a smaller table." };
    }
    var full = Math.pow(2, p);
    // The clock, CLOCK_HZ, and the frequency, FREQUENCY_HZ, may be the
    // module's parameters (docs/wizards.md, Modes). sym: one is, so the code
    // has STEP as a localparam that follows from them, and a required one
    // has an example value in the instantiation. A parameter's module is
    // SystemVerilog (a required parameter has no default): its file is .sv.
    var m = { c: params.clock_mhz_mode || "hard_coded", f: params.frequency_mode || "hard_coded" };
    // byPort: the frequency is an input, step, in the phase's own unit, since
    // a frequency in Hz would need a multiplier. The module then doesn't
    // depend on the clock, so the form has none; comments use the board's.
    var byPort = m.f === "port";
    if (byPort) m.c = "hard_coded";
    var sym = !byPort && (m.c !== "hard_coded" || m.f !== "hard_coded");
    var cs = Wizard.clocks(context);
    var hz = m.c === "required" || byPort ? (cs.length ? Math.round(cs[0].mhz * 1e6) : 12e6) : params.clock_mhz * 1e6;
    var want = m.f === "required" || byPort ? EXAMPLE_FREQUENCY_HZ : params.frequency;
    if (sym) {
      // STEP's 64-bit math in the module holds up to 32 phase bits.
      if (p > 32) {
        return { error: "With a parameter, the phase has 32 bits at most. Use fewer phase bits." };
      }
      // The module's code has the clock and the frequency in whole Hz.
      if (Math.abs(hz - Math.round(hz)) > 1e-6) {
        return { error: "With a parameter, the clock must be a whole number of Hz, such as " +
          Wizard.fmt(Math.round(hz) / 1e6, 6) + " MHz." };
      }
      hz = Math.round(hz);
      if (Math.abs(want - Math.round(want)) > 1e-9 || Math.round(want) < 1) {
        return { error: "With a parameter, the frequency must be a whole number of Hz, such as " +
          Math.max(1, Math.round(want)) + " Hz." };
      }
      want = Math.round(want);
    }
    var step, got, err, ppm;
    var warnings = [];
    if (!(want > 0) || want >= hz / 2) {
      return { error: "The frequency must be more than 0 and less than half the clock, " +
        Wizard.fmt(hz / 2, 6) + " Hz." };
    }
    step = Math.round(want * full / hz);
    if (step < 1 && !byPort) {
      return { error: "With " + p + " phase bits, the lowest frequency is " + Wizard.fmt(hz / full, 6) +
        " Hz. Use more phase bits." };
    }
    got = step * hz / full;
    err = got - want;
    ppm = err / want * 1e6;
    // A clock or frequency without a default has no value here (the
    // instantiation's is only an example), so nothing is said of what it gives.
    var unknown = m.c === "required" || m.f === "required" || byPort;
    if (got > hz / 8 && !unknown) {
      warnings.push((sym ? "As instantiated, it gives only " : "It gives only ") + Wizard.fmt(hz / got, 3) +
        " samples a period: a filter after it has little room to smooth them into a sine.");
    }
    // In the code: the clock and the frequency, numbers or their parameters.
    var C = m.c === "hard_coded" ? String(hz) : "CLOCK_HZ";
    var Fq = m.f === "hard_coded" ? String(want) : "FREQUENCY_HZ";
    // The description's points on the parameters, none when there are none.
    var pp = [];
    if (m.c === "optional") pp.push("CLOCK_HZ, clk's frequency, is " + hz + " unless the instantiation sets it.");
    if (m.c === "required") pp.push("CLOCK_HZ, clk's frequency, has no default: the instantiation sets it.");
    if (m.f === "optional") pp.push("FREQUENCY_HZ, the sine's, is " + want + " unless the instantiation sets it.");
    if (m.f === "required") pp.push("FREQUENCY_HZ, the sine's, has no default: the instantiation sets it.");
    var STEP = byPort ? "step" : "STEP";
    var signed = params.output === "signed";
    var half = Math.pow(2, b - 1);
    var top = "phase[" + (p - 1) + ":" + (p - a) + "]";
    // What it makes, how, what it can't do, then what reset and power-up do,
    // in short lines (docs/wizards.md).
    var L = Wizard.describe(sym || byPort ? "DDS: makes a sine, one sample a clock cycle." :
      "DDS: makes a sine of " + Wizard.fmt(got, 9) + " Hz, one sample a clock cycle.", pp.concat([
      "Each sample has " + b + " bits, " + (signed ? "signed: -" + (half - 1) + " to " + (half - 1) + ", 0" :
        "unsigned: 1 to " + (2 * half - 1) + ", " + half) + " at the middle.",
      "A " + p + "-bit phase grows by " + STEP + " each cycle: a round of it is a period.",
      "Its top " + a + " bits pick one of the " + n + " samples of a period."
    ]).concat(sym ? [
      "STEP is FREQUENCY_HZ * 2^" + p + " / CLOCK_HZ, rounded, as the code says."
    ] : byPort ? [
      "step sets the frequency: step = f * 2^" + p + " / clk's frequency, rounded."
    ].concat(step >= 1 ? [
      "For example, " + step + " makes " + Wizard.fmt(want, 6) + " Hz from a " + Wizard.fmt(hz / 1e6, 6) + " MHz clk."
    ] : []).concat([
      "Keep step below 2^" + (p - 1) + ", half the clock.",
      "It can change at any time, in step with clk.",
      "The sine goes on from where it is, without a jump.",
      "While step is 0, the sine stands still."
    ]) : []).concat([
      byPort ? "The size of the sine can't change while it runs." :
        "The frequency and the size of the sine can't change while it runs.",
      "The samples are steps: a low-pass filter after them smooths the sine.",
      "While reset is 1, sample is the middle, as at power-up.",
      "The sine starts from its start when reset goes back to 0."
    ]));
    var overrides = [];
    if (sym) {
      var items = [];
      if (m.c === "optional") items.push(["parameter integer CLOCK_HZ = " + hz, "clk's frequency in Hz"]);
      if (m.c === "required") items.push(["parameter integer CLOCK_HZ", "required, clk's frequency in Hz"]);
      if (m.f === "optional") items.push(["parameter integer FREQUENCY_HZ = " + want, "the sine's frequency"]);
      if (m.f === "required") items.push(["parameter integer FREQUENCY_HZ", "required, the sine's frequency"]);
      if (m.c === "required") overrides.push(["CLOCK_HZ", hz]);
      if (m.f === "required") overrides.push(["FREQUENCY_HZ", want]);
      L.push("module " + name + " #(");
      // Verible leaves each comment two spaces after its line.
      items.forEach(function (it, k) {
        L.push("    " + it[0] + (k < items.length - 1 ? "," : "") + "  // " + it[1]);
      });
      L.push(") (");
    } else {
      L.push("module " + name + " (");
    }
    var portList = [
      ["input", "wire", 1, "clk", byPort ? "" : m.c === "hard_coded" ? Wizard.fmt(params.clock_mhz, 6) + " MHz" : "CLOCK_HZ Hz"],
      ["input", "wire", 1, "reset", "1: stop at the sine's start, sample the middle"],
    ].concat(byPort ? [["input", "wire", p, "step", "Sets the frequency, f * 2^" + p + " / clk's"]] : []).concat([
      ["output", "wire", b, "sample",
        (signed ? "-" + (half - 1) + " to " + (half - 1) : "1 to " + (2 * half - 1)) + ", a new one each cycle"]
    ]);
    L = L.concat(Wizard.ports(portList));
    L.push(");");
    if (sym) {
      // STEP from the values, then the checks the fixed form makes in the
      // Wizard: they stop the build.
      L = L.concat(Wizard.comment("  ", [
        "STEP sets the frequency: STEP = " + Fq + " * 2^" + p + " / " + C + ", rounded.",
        "64-bit math: the numbers may not fit in 32 bits."
      ]));
      L.push("  localparam [" + (p - 1) + ":0] STEP = " + p + "'(");
      L.push("      (64'd2 * " + Fq + " * (64'd1 << " + p + ") + " + C + ") / (64'd2 * " + C + "));");
      L = L.concat(Wizard.comment("  ", ["A frequency of half the clock or more stops the build."]));
      // C64: the clock in 64 bits, for the checks' comparisons.
      var C64 = m.c === "hard_coded" ? C : "64'(CLOCK_HZ)";
      if (m.f === "hard_coded") {
        L.push("  if (64'd2 * " + Fq + " >= " + C64 + ") begin : g_frequency_check");
      } else {
        L.push("  if (FREQUENCY_HZ < 1 ||");
        L.push("      64'd2 * FREQUENCY_HZ >= " + C64 + ") begin : g_frequency_check");
      }
      L.push("    $error(\"The frequency must be less than half the clock.\");");
      L.push("  end");
      L = L.concat(Wizard.comment("  ", ["So does a frequency below the lowest the phase bits make (STEP 0)."]));
      L.push("  if (64'd2 * " + Fq + " * (64'd1 << " + p + ") < " + C64 + ") begin : g_step_check");
      L.push("    $error(\"The frequency is too low for these phase bits.\");");
      L.push("  end");
    } else if (!byPort) {
      L = L.concat(Wizard.comment("  ", [
        "STEP sets the frequency: f Hz needs STEP = f * 2^" + p + " / " + Wizard.fmt(hz, 9) + ", rounded.",
        "Each 1 of STEP adds " + Wizard.fmt(hz / full, 6) + " Hz."
      ]));
      L.push("  localparam STEP = " + Wizard.dec(step, p) + ";");
    }
    L = L.concat(Wizard.comment("  ", [
      "phase grows by " + STEP + " each cycle, and wraps around past 2^" + p + " - 1.",
      "One round of it is one period of the sine."
    ]));
    L.push("  reg " + Wizard.range(p) + "phase = " + Wizard.dec(0, p) + ";");
    L = L.concat(Wizard.comment("  ", [
      "sine is a table of " + n + " samples, one period of the sine.",
      "They're signed, 0 at the middle, so the table starts at 0.",
      "The initial block fills it as the FPGA starts.",
      "A build makes it a memory or logic."
    ]));
    L.push("  reg signed " + Wizard.range(b) + "sine[0:" + (n - 1) + "];");
    L.push("  initial begin");
    for (var i = 0; i < n; i++) {
      var v = Math.round((half - 1) * Math.sin(2 * Math.PI * i / n));
      L.push(Wizard.pad("    sine[" + i + "]", 10 + String(n - 1).length) + " = " + sdec(v, b) + ";");
    }
    L.push("  end");
    L = L.concat(Wizard.comment("  ", ["value holds the sample read from the table, 0 (the middle) at the start."]));
    L.push("  reg signed " + Wizard.range(b) + "value = " + sdec(0, b) + ";");
    L = L.concat(Wizard.comment("  ", [
      "At each rising edge of clk, phase grows by " + STEP + ".",
      "value takes the sample that phase's top " + a + " bits, " + top + ", pick.",
      "reset sets both back to 0: the sine's start, and the middle."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      phase <= " + Wizard.dec(0, p) + ";");
    L.push("      value <= " + sdec(0, b) + ";");
    L.push("    end else begin");
    L.push("      phase <= phase + " + STEP + ";");
    L.push("      value <= sine[" + top + "];");
    L.push("    end");
    L.push("  end");
    if (signed) {
      L.push("  assign sample = value;");
    } else {
      L = L.concat(Wizard.comment("  ", [
        "Flipping value's top bit (~) adds " + half + ": 0, the middle, becomes " + half + ".",
        "-" + (half - 1) + " becomes 1, and " + (half - 1) + " becomes " + (2 * half - 1) + "."
      ]));
      L.push("  assign sample = {~value[" + (b - 1) + "], value[" + (b - 2) + ":0]};");
    }
    L.push("endmodule");
    var as = sym ? ", as instantiated" : "";
    var out = {
      text: Wizard.verible(L), file: name + (sym ? ".sv" : ".v"),
      instantiation: sym ? Wizard.wiring(name, portList, null, null, overrides) : Wizard.wiring(name, portList),
      module_name: m.f === "hard_coded" ? "dds_" + freqTextName(want) : "dds",
      results: (unknown ? [] : [
        { id: "frequency", label: "Frequency" + as, value: roundTo(got, 6), unit: "Hz" },
        { id: "error", label: "Error" + as, value: roundTo(err, 6), unit: "Hz" },
        { id: "ppm", label: "Relative error" + as, value: roundTo(ppm, 3), unit: "ppm" }
      ]).concat(m.c === "required" || byPort ? [] : [
        // The step follows from the clock alone.
        { id: "resolution", label: "Frequency step" + (m.c === "hard_coded" ? "" : as), value: roundTo(hz / full, 9), unit: "Hz" }
      ]).concat(unknown ? [] : [
        { id: "step", label: "STEP" + as, value: step }
      ])
    };
    if (warnings.length) out.warnings = warnings;
    return out;
  }
}

var wizard = new DdsWizard();
