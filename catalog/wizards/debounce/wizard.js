// ---------- The Button Debounce Wizard ----------

// A time in a module name: 10ms, 0_5ms.
function timeName(ms) {
  return (Wizard.fmt(ms, 3) + "ms").replace(".", "_");
}

// The values the instantiation and the results use for a parameter
// without a default: the board's clock and buttons, and 10 ms.
var EXAMPLE_MS = 10;

// The clock cycles in a time, as the module rounds them: CYCLES, from the
// clock in Hz and the time in microseconds (or nanoseconds, for a fixed
// time that isn't whole in microseconds).
function cyclesLines(mhz, ms) {
  var clk = mhz === null ? "64'(CLOCK_HZ)" : "64'd" + Math.round(mhz * 1e6);
  var t = "TIME_US", half = "500000", div = "1000000";
  if (ms !== null && whole(ms * 1000)) t = String(Math.round(ms * 1000));
  if (ms !== null && !whole(ms * 1000)) {
    t = String(Math.round(ms * 1e6));
    half = "500000000";
    div = "1000000000";
  }
  var rhs = "(" + clk + " * " + t + " + " + half + ") / " + div + ";";
  var line = "  localparam [63:0] CYCLES = " + rhs;
  return line.length <= 80 ? [line] : ["  localparam [63:0] CYCLES =", "      " + rhs];
}

class DebounceWizard extends Wizard {
  defaults(context) {
    var out = {};
    var c = Wizard.clocks(context);
    if (c.length) {
      out.clock_mhz = c[0].mhz;
    }
    var b = Wizard.resource(context, "buttons") || Wizard.resource(context, "switches");
    if (b) {
      out.inputs = b.r.pins.length;
      out.active = b.r.active || "high";
    }
    return out;
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var outPressed = params.pressed !== false;
    var onPress = params.on_press === true, onRelease = params.on_release === true;
    if (!outPressed && !onPress && !onRelease) {
      return { error: "The module needs at least one output. Choose Pressed state, Pressed event or Released event." };
    }
    var given = params.inputs;
    if (given !== undefined && !(given >= 1 && given <= 32 && given === Math.floor(given))) {
      return { error: "The buttons must be 1 to 32." };
    }
    var d = this.defaults(context);
    var mhz = params.clock_mhz, ms = params.time_ms;
    var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
    var exMs = ms !== undefined ? ms : EXAMPLE_MS;
    var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
      mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
      "the clock in Hz", "the clock in Hz");
    var inputsP = param(params.inputs_mode, "INPUTS", given, given !== undefined ? given : d.inputs || 1,
      "the buttons", "the buttons, 1 or more");
    var timeP = param(params.time_ms_mode, "TIME_US",
      ms === undefined ? undefined : Math.round(ms * 1000), Math.round(exMs * 1000),
      "the debounce time", "the debounce time in microseconds");
    var list = [clockP, inputsP, timeP];
    if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
      return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
    }
    if (timeP.mode === "optional" && !whole(ms * 1000)) {
      return { error: "TIME_US takes the time in whole microseconds: give the time in at most 3 decimals of ms." };
    }
    var byParam = list.some(function (p) { return !p.fixed; });
    var cyclesFixed = clockP.fixed && timeP.fixed;
    // The cycles: a number, or CYCLES, from the clock and time parameters.
    var exCycles = Math.round(exMhz * 1000 * exMs);
    if (!(exCycles >= 2)) return { error: "The debounce time must last at least 2 clock cycles." };
    var cycles = cyclesFixed ? exCycles : "CYCLES";
    var cw = cyclesFixed ? Wizard.bitsFor(cycles - 1) : "W";
    var n = inputsP.fixed ? given : "INPUTS";
    var low = params.active === "low";
    var pulses = onPress || onRelease;
    var one = n === 1;
    var at = function (s) { return one ? s : s + "[i]"; };
    var pin = one ? "the pin" : "a pin";
    var time = timeP.fixed ? Wizard.fmt(ms, 3) + " ms" : "TIME_US microseconds";

    var points = [
      timeP.fixed ? "pressed changes only after " + pin + " keeps its new level for " + time + "."
        : "pressed changes once " + pin + " keeps its new level for " + time + ".",
      "So a button's bounces count as one press, and a shorter press is ignored."
    ].concat(paramPoints(list));
    if (cyclesFixed) {
      points.push("The " + Wizard.fmt(ms, 3) + " ms are " + cycles + " cycles of the " + Wizard.fmt(mhz, 6) + " MHz clock.");
    } else {
      points.push("CYCLES, the time in clock cycles, comes from the clock and the time.");
      points.push("A time under 2 clock cycles stops the build.");
    }
    if (!inputsP.fixed) points.push("INPUTS under 1 stops the build.");
    points.push("The pins first go through two flip-flops, which adds 2 cycles.");
    if (!outPressed) points.push("pressed is the state inside the module, not an output.");
    if (onPress && onRelease) {
      points.push("on_press and on_release are 1 for one cycle when pressed changes.");
    } else if (onPress) {
      points.push("on_press is 1 for one cycle when pressed changes to 1.");
    } else if (onRelease) {
      points.push("on_release is 1 for one cycle when pressed changes to 0.");
    }
    points.push("While reset is 1, every button counts as released (pressed is 0).");
    points.push("That is as at power-up" + (pulses ? ", with no pulses." : "."));
    var L = Wizard.describe("Button debounce: " + (one ? "a button's state, without its bounces." :
      (isNum(n) ? n + " buttons'" : "the buttons'") + " state, without their bounces."), points);
    var portsFor = function (w) {
      var p = [
        ["input", "wire", 1, "clk", clockP.fixed ? Wizard.fmt(mhz, 6) + " MHz" : "CLOCK_HZ Hz"],
        ["input", "wire", 1, "reset", "1: stop, all released"],
        ["input", "wire", w, "buttons", (one ? "The pin, " : "The pins, ") + (low ? "0" : "1") + " while pressed"]
      ];
      if (outPressed) p.push(["output", "reg", w, "pressed = " + zeroOf(w), "1 while pressed"]);
      if (onPress) p.push(["output", "reg", w, "on_press = " + zeroOf(w), "1 for a cycle when pressed"]);
      if (onRelease) p.push(["output", "reg", w, "on_release = " + zeroOf(w), "1 for a cycle when released"]);
      return p;
    };
    var w = n;
    L = L.concat(paramHeader(name, list));
    L = L.concat(Wizard.ports(portsFor(w)));
    L.push(");");
    if (!outPressed) {
      L = L.concat(Wizard.comment("  ", ["pressed is 1 while " + (one ? "the button is" : "a button is") + " pressed."]));
      L.push("  reg " + rangeOf(w) + "pressed = " + zeroOf(w) + ";");
    }
    L = L.concat(Wizard.comment("  ", [
      "sync0 and sync1 hold the pins, one cycle apart."
    ].concat(low ? ["They're inverted: 1 means pressed."] : []).concat([
      "A pin can change at any time.",
      "So it goes through two flip-flops before the logic uses it."
    ])));
    L.push("  reg " + rangeOf(w) + "sync0 = " + zeroOf(w) + ";");
    L.push("  reg " + rangeOf(w) + "sync1 = " + zeroOf(w) + ";");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      sync0 <= " + zeroOf(w) + ";");
    L.push("      sync1 <= " + zeroOf(w) + ";");
    L.push("    end else begin");
    L.push("      sync0 <= " + (low ? "~buttons" : "buttons") + ";");
    L.push("      sync1 <= sync0;");
    L.push("    end");
    L.push("  end");
    var z = zeroOf(cw);
    if (!cyclesFixed) {
      L = L.concat(Wizard.comment("  ", [
        "CYCLES is the time in clock cycles, rounded.",
        "64'(x) makes x 64 bits wide, so the product can't overflow.",
        "W is the count's width in bits, enough for the counts 0 to CYCLES - 1.",
        "LAST is the count's last value, CYCLES - 1."
      ]));
      L = L.concat(cyclesLines(clockP.fixed ? mhz : null, timeP.fixed ? ms : null));
      L.push("  localparam integer W = CYCLES > 1 ? $clog2(CYCLES) : 1;");
      L.push("  localparam [63:0] LAST = CYCLES - 1;");
      L.push("  // A time under 2 clock cycles stops the build.");
      L = L.concat(buildCheck("time", "CYCLES < 2", "The debounce time must last at least 2 clock cycles."));
    }
    if (!inputsP.fixed) {
      L.push("  // INPUTS under 1 stops the build.");
      L = L.concat(buildCheck("inputs", "INPUTS < 1", "INPUTS must be 1 or more."));
    }
    var body = function (ind) {
      var B = [];
      B = B.concat(Wizard.comment(ind, [
        "count counts the cycles " + (one ? "the pin has" : "this button's pin has") + " differed from pressed.",
        "It starts again when they agree.",
        "After " + cycles + " cycles in a row, pressed takes the pin's level."
      ].concat(cyclesFixed ? [] : [
        "'0 is 0 in every bit.",
        "[W-1:0] takes the low W bits of a number, the count's width."
      ])));
      B.push(ind + "reg " + rangeOf(cw) + "count = " + z + ";");
      B.push(ind + "always @(posedge clk) begin");
      if (pulses) {
        B = B.concat(Wizard.comment(ind + "  ", [
          (onPress && onRelease ? "on_press and on_release are" : (onPress ? "on_press is" : "on_release is")) +
            " 0 unless set below.",
          "In an always block, the last value given wins."
        ]));
        if (onPress) B.push(ind + "  " + at("on_press") + " <= 1'b0;");
        if (onRelease) B.push(ind + "  " + at("on_release") + " <= 1'b0;");
      }
      B = B.concat(Wizard.comment(ind + "  ", ["Reset: back to the start, released."]));
      B.push(ind + "  if (reset) begin");
      B.push(ind + "    count <= " + z + ";");
      B.push(ind + "    " + at("pressed") + " <= 1'b0;");
      B.push(ind + "  end else if (" + at("sync1") + " == " + at("pressed") + ") begin");
      B.push(ind + "    count <= " + z + ";");
      B.push(ind + "  end else if (count == " + (cyclesFixed ? Wizard.dec(cycles - 1, cw) : "LAST[W-1:0]") + ") begin");
      B.push(ind + "    count <= " + z + ";");
      B.push(ind + "    " + at("pressed") + " <= " + at("sync1") + ";");
      if (onPress) B.push(ind + "    " + at("on_press") + " <= " + at("sync1") + ";");
      if (onRelease) B.push(ind + "    " + at("on_release") + " <= !" + at("sync1") + ";");
      B.push(ind + "  end else begin");
      B.push(ind + "    count <= count + " + (cyclesFixed ? Wizard.dec(1, cw) : "1'b1") + ";");
      B.push(ind + "  end");
      B.push(ind + "end");
      return B;
    };
    if (one) {
      L = L.concat(body("  "));
    } else {
      L.push("  // The generate loop makes a copy of this logic for each button, i.");
      L.push("  genvar i;");
      L.push("  generate");
      L.push("    for (i = 0; i < " + n + "; i = i + 1) begin : button");
      L = L.concat(body("      "));
      L.push("    end");
      L.push("  endgenerate");
    }
    L.push("endmodule");

    return {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, portsFor(inputsP.example), null, null, paramOverrides(list)),
      // A clock or time without a default has no value here (the
      // instantiation's is only an example), so the cycles are left out.
      results: clockP.mode === "required" || timeP.mode === "required" ? [] : [{
        id: "cycles", label: cyclesFixed ? "Clock cycles" : "Clock cycles, as instantiated", value: exCycles
      }],
      module_name: timeP.fixed ? "debounce_" + timeName(ms) : "debounce"
    };
  }
}

var wizard = new DebounceWizard();
