// ---------- The Seven-Segment Display Wizard ----------

// Each hex digit's segments, g to a (bit 0 is a).
var SEGMENTS = [
  "0111111", "0000110", "1011011", "1001111", "1100110", "1101101", "1111101", "0000111",
  "1111111", "1101111", "1110111", "1111100", "0111001", "1011110", "1111001", "1110001"
];

// Lines with each run of consecutive assign statements lined up at their
// "=", as Verible lines them up.
function alignAssigns(lines) {
  var re = /^(\s*)assign (\S+) = (.*)$/;
  var out = lines.slice();
  for (var i = 0; i < out.length;) {
    var j = i, width = 0;
    while (j < out.length && re.test(out[j])) { width = Math.max(width, re.exec(out[j])[2].length); j++; }
    for (var k = i; k < j; k++) {
      var m = re.exec(out[k]);
      out[k] = m[1] + "assign " + Wizard.pad(m[2], width) + " = " + m[3];
    }
    i = j > i ? j : i + 1;
  }
  return out;
}

// The clock cycles each digit is lit, as the module rounds them: CYCLES,
// from the clock in Hz and the refresh rate in Hz (or mHz, for a fixed
// rate that isn't whole).
function cyclesLines(hz, refresh, n) {
  var clk = hz === null ? "64'(CLOCK_HZ)" : "64'd" + hz;
  var two = "2", r = "REFRESH_HZ";
  if (refresh !== null && whole(refresh)) r = String(Math.round(refresh));
  if (refresh !== null && !whole(refresh)) {
    two = "2000";
    r = String(Math.round(refresh * 1000));
  }
  var rhs = "(" + two + " * " + clk + " + " + r + " * " + n + ") / (2 * " + r + " * " + n + ");";
  var line = "  localparam [63:0] CYCLES = " + rhs;
  return line.length <= 80 ? [line] : ["  localparam [63:0] CYCLES =", "      " + rhs];
}

class SevenSegmentWizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var n = params.digits;
    var dots = params.decimal_points;
    // With one digit, it's always on: the clock and the refresh rate don't
    // matter, so they're never parameters.
    var many = n > 1;
    var mhz = params.clock_mhz, refresh = params.refresh_hz;
    var d = this.defaults(context);
    var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
    var exRefresh = refresh !== undefined ? refresh : 250;
    var clockP = param(many ? params.clock_mhz_mode : "hard_coded", "CLOCK_HZ",
      mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
      "the clock in Hz", "the clock in Hz");
    var refreshP = param(many ? params.refresh_hz_mode : "hard_coded", "REFRESH_HZ",
      refresh === undefined ? undefined : Math.round(refresh), Math.round(exRefresh),
      "the refresh rate", "the refresh rate in Hz, 1 or more");
    var list = [clockP, refreshP];
    if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
      return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
    }
    if (refreshP.mode === "optional" && !whole(refresh)) {
      return { error: "REFRESH_HZ takes the refresh rate in whole Hz: give a whole number of Hz." };
    }
    if (!refreshP.fixed) exRefresh = refreshP.example;
    var byParam = list.some(function (p) { return !p.fixed; });
    var clockHz = exMhz * 1e6;
    // Each digit is lit for `divide` cycles in turn.
    var divide = n === 1 ? 1 : Math.round(clockHz / (exRefresh * n));
    if (n > 1 && divide < 2) return { error: "The refresh rate is too high for the clock. Choose a lower rate or a faster clock." };
    if (divide > 4294967296) return { error: "The refresh rate is too low for the clock. Choose a higher rate or a slower clock." };
    var actual = clockHz / (divide * n);
    var warnings = [];
    // A clock or refresh rate without a default has no value here (the
    // instantiation's is only an example), so nothing is said of the rate.
    var unknown = clockP.mode === "required" || refreshP.mode === "required";
    if (n > 1 && actual < 60 && !unknown) {
      warnings.push("At " + Wizard.fmt(actual, 1) + " Hz the display may flicker. Choose 60 Hz or more.");
    }
    var segLow = params.segments_active === "low";
    var digLow = params.digits_active === "low";
    var sw = dots ? 8 : 7;
    var dw = Wizard.bitsFor(n - 1);
    var cycles = byParam ? "CYCLES" : divide;
    var cw = byParam ? "W" : Wizard.bitsFor(divide - 1);
    var noClock = !clockP.fixed || mhz === undefined;
    // What it shows and how, its pins, then reset and power-up, in short
    // lines (docs/wizards.md).
    var L = Wizard.describe("Seven-segment display: " + n + " digit" + (n > 1 ? "s" : "") +
      " of hex (0 to F)" + (noClock ? "." : ", from a " + Wizard.fmt(mhz, 6) + " MHz clock."), (byParam ? [
      "The digits are lit one at a time, each for CYCLES clock cycles.",
      "So the display is drawn about " + (refreshP.fixed ? Wizard.fmt(refresh, 1) : "REFRESH_HZ") + " times a second.",
      "From 60 times a second it doesn't flicker."
    ].concat(paramPoints(list)).concat([
      "CYCLES, the cycles per digit, comes from the clock and the refresh rate.",
      "A refresh rate too high or too low for the clock stops the build."
    ]) : n > 1 ? [
      "The digits are lit one at a time, each for " + divide + " clock cycles.",
      "The whole display is drawn " + Wizard.fmt(actual, 1) + " times a second."
    ] : ["The digit is always on."]).concat([
      "Segments: bit 0 is a, then b, c, d, e, f, g" + (dots ? " and the decimal point (bit 7)." : "."),
      "Each segment is lit when its bit is " + (segLow ? "0" : "1") + ".",
      (n > 1 ? "A digit" : "The digit") + " is on when its pin is " + (digLow ? "0" : "1") + "."
    ]).concat(n > 1 ? ["Digit 0 is the rightmost."] : []).concat([
      "While reset is 1, the display is dark, as at power-up."
    ]).concat(n > 1 ? ["After reset, it starts again from digit 0."] : []));
    L = L.concat(paramHeader(name, list));
    var ports_ = [
      ["input", "wire", 1, "clk", noClock ? (clockP.fixed ? "The clock" : "CLOCK_HZ Hz") : Wizard.fmt(mhz, 6) + " MHz"],
      ["input", "wire", 1, "reset", "1: stop, display dark"],
      ["input", "wire", 4 * n, "value", n > 1 ? "A hex digit each, digit 0's lowest" : "The hex digit"]
    ];
    if (dots) ports_.push(["input", "wire", n, "dots", n > 1 ? "Each digit's decimal point, lit when 1" : "The decimal point, lit when 1"]);
    ports_.push(["output", "wire", sw, "segments", "To the segments' pins"]);
    ports_.push(["output", "wire", n, "digits", "To the digits' pins"]);
    L = L.concat(Wizard.ports(ports_));
    L.push(");");
    if (byParam) {
      L = L.concat(Wizard.comment("  ", [
        "CYCLES is the clock cycles each digit is lit, rounded.",
        "64'(x) makes x 64 bits wide, so the product can't overflow.",
        "W is count's width in bits: 0 to CYCLES - 1, and 1 at least.",
        "LAST is count's last value, CYCLES - 1."
      ]));
      L = L.concat(cyclesLines(clockP.fixed ? Math.round(mhz * 1e6) : null, refreshP.fixed ? refresh : null, n));
      L.push("  localparam integer W = CYCLES > 1 ? $clog2(CYCLES) : 1;");
      L.push("  localparam [63:0] LAST = CYCLES - 1;");
      L.push("  // A refresh rate too high or too low for the clock stops the build.");
      if (!refreshP.fixed) {
        L = L.concat(buildCheck("refresh", "REFRESH_HZ < 1", "REFRESH_HZ must be 1 or more."));
      }
      L = L.concat(buildCheck("fast", "CYCLES < 2", "The refresh rate is too high for the clock."));
      L = L.concat(buildCheck("slow", "CYCLES > 64'd4294967296", "The refresh rate is too low for the clock."));
    }
    if (n > 1) {
      // One short sentence per line (docs/wizards.md).
      L = L.concat(Wizard.comment("  ", [
        "count counts clock cycles from 0 to " + (byParam ? "LAST (CYCLES - 1)" : divide - 1) + ", then starts again.",
        "So each digit is lit for " + cycles + " cycles.",
        "digit is the digit to light, 0 to " + (n - 1) + ".",
        "It moves to the next one each time count starts again.",
        Math.pow(2, dw) === n ? "After " + (n - 1) + " it overflows back to 0." : "After " + (n - 1) + " it goes back to 0."
      ].concat(byParam ? ["'0 is 0 in every bit.", "[W-1:0] takes LAST's low W bits, count's width."] : [])));
      if (byParam) {
        L.push("  reg [W-1:0] count = '0;");
      } else {
        L.push("  reg " + Wizard.range(cw) + "count = " + Wizard.dec(0, cw) + ";");
      }
      // Verible lines digit's range up with count's [W-1:0].
      var dr = byParam && dw > 1 ? "[" + ("  " + (dw - 1)).slice(-3) + ":0] " : Wizard.range(dw);
      L.push("  reg " + dr + "digit = " + Wizard.dec(0, dw) + ";");
      L.push("  always @(posedge clk) begin");
      L.push("    if (reset) begin");
      L.push("      // Reset: back to the start, with digit 0.");
      L.push("      count <= " + (byParam ? "'0" : Wizard.dec(0, cw)) + ";");
      L.push("      digit <= " + Wizard.dec(0, dw) + ";");
      L.push("    end else if (count == " + (byParam ? "LAST[W-1:0]" : Wizard.dec(divide - 1, cw)) + ") begin");
      L.push("      count <= " + (byParam ? "'0" : Wizard.dec(0, cw)) + ";");
      if (Math.pow(2, dw) === n) {
        L.push("      digit <= digit + " + Wizard.dec(1, dw) + ";");
      } else {
        L.push("      digit <= digit == " + Wizard.dec(n - 1, dw) + " ? " + Wizard.dec(0, dw) + " : digit + " + Wizard.dec(1, dw) + ";");
      }
      L.push("    end else begin");
      L.push("      count <= count + " + (byParam ? "1'b1" : Wizard.dec(1, cw)) + ";");
      L.push("    end");
      L.push("  end");
    }
    if (n > 1) {
      L = L.concat(Wizard.comment("  ", ["The digit's 4 bits of value: [digit*4+:4] is 4 bits from bit digit*4 up."]));
    }
    L.push("  wire [3:0] hex = " + (n > 1 ? "value[digit*4+:4]" : "value") + ";");
    L = L.concat(Wizard.comment("  ", [
      "pattern holds the segments that show hex, g to a, 1 for lit.",
      "A case picks them on every clock cycle, or none on reset."
    ]));
    // Two spaces after reg: Verible lines it up with the wire above.
    L.push("  reg  [6:0] pattern = 7'd0;");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      pattern <= 7'd0;");
    L.push("    end else begin");
    L.push("      case (hex)");
    SEGMENTS.forEach(function (s, i) {
      L.push("        " + Wizard.pad("4'd" + i + ":", 6) + " pattern <= 7'b" + s + ";");
    });
    L.push("      endcase");
    L.push("    end");
    L.push("  end");
    if (n > 1) {
      L = L.concat(Wizard.comment("  ", [
        "on has a 1 for the digit that pattern is for, a cycle late as pattern is.",
        "1 << digit is a 1 moved up to bit digit.",
        "On reset, and at power-up, no digit is on."
      ]));
      L.push("  reg " + Wizard.range(n) + "on = " + Wizard.dec(0, n) + ";");
      L.push("  always @(posedge clk) on <= reset ? " + Wizard.dec(0, n) + " : " + Wizard.dec(1, n) + " << digit;");
    }
    if (dots) {
      L.push("  // The digit's decimal point, 1 for lit, a cycle later as pattern is.");
      L.push("  reg dot = 1'b0;");
      L.push("  always @(posedge clk) dot <= !reset && " + (n > 1 ? "dots[digit]" : "dots") + ";");
    }
    var lit = dots ? "{dot, pattern}" : "pattern";
    var notes = [];
    if (dots) notes.push("{a, b} joins bits.");
    if (segLow || (digLow && n > 1)) notes.push("~ turns each 1 into 0 and each 0 into 1, for pins lit at 0.");
    if (notes.length) L = L.concat(Wizard.comment("  ", notes));
    L.push("  assign segments = " + (segLow ? "~" + lit : lit) + ";");
    if (n > 1) {
      L.push("  assign digits = " + (digLow ? "~on" : "on") + ";");
    } else {
      L.push("  assign digits = " + (digLow ? "1'b0" : "1'b1") + ";  // Always on");
    }
    L.push("endmodule");
    L = alignAssigns(L);

    // The name suggested says its digits: seven_segment_4digit.
    var as = byParam ? ", as instantiated" : "";
    var out = {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, ports_, null, null, paramOverrides(list)),
      module_name: "seven_segment_" + n + "digit",
      results: n === 1 || unknown ? [] : [
        { id: "refresh", label: "Refresh rate" + as, value: Math.round(actual * 10) / 10, unit: "Hz", emphasize: actual < 60 },
        { id: "cycles", label: "Clock cycles per digit" + as, value: divide }
      ]
    };
    if (warnings.length) out.warnings = warnings;
    return out;
  }
}

var wizard = new SevenSegmentWizard();
