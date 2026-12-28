// ---------- The WS2812 Wizard ----------

// WS2812B timing, in microseconds: a bit is 1.25 us, 1 for 0.4 us for a 0
// and 0.8 us for a 1; a frame ends with the line at 0 for 300 us (newer
// LEDs need 280 us). Each time may be 0.15 us off.
var BIT_US = 1.25, T0_US = 0.4, T1_US = 0.8, GAP_US = 300, SLACK_US = 0.15;

class Ws2812Wizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var mhz = params.clock_mhz;
    var n = params.leds;
    var d = this.defaults(context);
    var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
    var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
      mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
      "the clock in Hz", "the clock in Hz");
    var ledsP = param(params.leds_mode, "LEDS", n, n !== undefined ? n : 8,
      "the LEDs on the chain", "the LEDs on the chain, 1 or more");
    var list = [clockP, ledsP];
    if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
      return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
    }
    if (!clockP.fixed) exMhz = clockP.example / 1e6;
    if (!ledsP.fixed) n = ledsP.example;
    var byClock = !clockP.fixed, byLeds = !ledsP.fixed;
    var byParam = byClock || byLeds;
    var period = Math.round(BIT_US * exMhz);
    var t0 = Math.round(T0_US * exMhz);
    var t1 = Math.round(T1_US * exMhz);
    var off = Math.max(Math.abs(period / exMhz - BIT_US), Math.abs(t0 / exMhz - T0_US), Math.abs(t1 / exMhz - T1_US));
    if (t0 < 1 || t1 <= t0 || period <= t1 || off > SLACK_US) {
      return {
        error: "A " + Wizard.fmt(exMhz, 6) + " MHz clock is too slow for WS2812 timing. " +
          "Choose a faster clock, such as 4 MHz or more."
      };
    }
    var gap = Math.ceil(GAP_US * exMhz);
    // Widths and values: numbers, or the parameters' localparams.
    var pw = byClock ? "PW" : Wizard.bitsFor(period - 1);
    var gw = byClock ? "GW" : Wizard.bitsFor(gap - 1);
    var iw = byLeds ? "IW" : Wizard.bitsFor(n - 1);
    function lit(v, w, local) { return isNum(w) ? Wizard.dec(v, w) : local + "[" + w + "-1:0]"; }
    function one(w) { return isNum(w) ? Wizard.dec(1, w) : "1'b1"; }
    var frameUs = n * 24 * period / exMhz + gap / exMhz;
    var fps = 1e6 / frameUs;
    var grb = params.order === "grb";
    var chain = byLeds ? "a chain of LEDS WS2812 LEDs (NeoPixels)." :
      "a chain of " + n + " WS2812 LED" + (n > 1 ? "s (NeoPixels)." : " (NeoPixel).");
    var L = Wizard.describe("WS2812: sends colors to " + chain, [
      byParam ? "It sends them over one data line, many times a second." :
        "It sends them over one data line, about " + Math.round(fps) + " times a second.",
      "It asks for each LED's color by its index: 0 is the first on the chain.",
      "It reads color when it starts sending that LED.",
      "That's at least " + (byClock ? "PERIOD" : period) + " clock cycles after index shows it.",
      byClock ? "Each bit lasts PERIOD clock cycles, 1.25 us." :
        "Each bit lasts " + period + " cycles of the " + Wizard.fmt(mhz, 6) + " MHz clock.",
      byClock ? "data is 1 for the first T0 cycles of a 0, and T1 of a 1." :
        "data is 1 for the first " + (t0 === 1 ? "cycle" : t0 + " cycles") + " of a 0, and " + t1 + " of a 1.",
      "A frame ends with data at 0 for 300 us.",
      "While reset is 1, data stays at 0.",
      "Then it starts again as at power-up: 300 us at 0, then LED 0.",
      "So a reset in the middle of a frame is safe."
    ].concat(paramPoints(list)).concat(byClock ? [
      "PERIOD, T0, T1 and GAP, in clock cycles, come from the clock.",
      "A clock too slow for WS2812 timing stops the build."
    ] : []));
    // index's width, IW, comes before the ports that use it.
    L = L.concat(paramHeader(name, list, byLeds ?
      [["localparam integer IW = LEDS > 1 ? $clog2(LEDS) : 1", "index's width"]] : []));
    function portList(iwidth) {
      return [
        ["input", "wire", 1, "clk", byClock ? "CLOCK_HZ Hz" : Wizard.fmt(mhz, 6) + " MHz"],
        ["input", "wire", 1, "reset", "1: stop, back to its start"],
        ["input", "wire", 24, "color", "{red, green, blue}, 8 bits each"],
        ["output", "reg", iwidth, "index = " + zeroOf(iwidth), "The LED whose color it reads next"],
        ["output", "reg", 1, "data = 1'b0", "To the first LED's data input"]
      ];
    }
    L = L.concat(Wizard.ports(portList(iw)));
    L.push(");");
    if (byClock) {
      L = L.concat(Wizard.comment("  ", [
        "The WS2812 times in clock cycles, rounded: a bit (PERIOD, 1.25 us),",
        "data at 1 for a 0 (T0, 0.4 us) and for a 1 (T1, 0.8 us).",
        "GAP is the frame's end, 300 us, rounded up.",
        "64'(x) makes x 64 bits wide, so the products can't overflow.",
        "PW and GW are phase's and gap's widths in bits, 1 at least.",
        "PLAST and GLAST are their last values."
      ]));
      L.push("  localparam [63:0] HZ = 64'(CLOCK_HZ);");
      L.push("  localparam [63:0] PERIOD = (HZ * 10 + 4000000) / 8000000;");
      L.push("  localparam [63:0] T0 = (HZ * 4 + 5000000) / 10000000;");
      L.push("  localparam [63:0] T1 = (HZ * 8 + 5000000) / 10000000;");
      L.push("  localparam [63:0] GAP = (HZ * 3 + 9999) / 10000;");
      L.push("  localparam integer PW = PERIOD > 1 ? $clog2(PERIOD) : 1;");
      L.push("  localparam integer GW = GAP > 1 ? $clog2(GAP) : 1;");
      L.push("  localparam [63:0] PLAST = PERIOD - 1;");
      L.push("  localparam [63:0] GLAST = GAP - 1;");
      L = L.concat(Wizard.comment("  ", [
        "A clock too slow for WS2812 timing stops the build.",
        "Each time must be within 0.15 us: PERIOD * 10^8 / HZ is in 1.10 to 1.40."
      ]));
      L = L.concat(buildCheck("clock",
        "T0 < 1 || T1 <= T0 || PERIOD <= T1 ||\n" +
        "      PERIOD * 100000000 < HZ * 110 || PERIOD * 100000000 > HZ * 140 ||\n" +
        "      T0 * 100000000 < HZ * 25 || T0 * 100000000 > HZ * 55 ||\n" +
        "      T1 * 100000000 < HZ * 65 ||\n      T1 * 100000000 > HZ * 95",
        "The clock is too slow for WS2812 timing."));
    }
    if (byLeds) {
      L = L.concat(Wizard.comment("  ", [
        "IW, above, is index's width in bits, 1 at least.",
        "LAST is the chain's last LED, LEDS - 1."
      ]));
      L.push("  localparam [31:0] LAST = LEDS - 1;");
      L = L.concat(buildCheck("leds", "LEDS < 1", "LEDS must be 1 or more."));
    }
    L.push("  // The bits in the order the LEDs take them: " + (grb ? "green, red, blue." : "red, green, blue."));
    L.push("  wire [23:0] bits = " + (grb ? "{color[15:8], color[23:16], color[7:0]}" : "color") + ";");
    L.push("  wire last = index == " + lit(n - 1, iw, "LAST") + ";  // 1 when index is the chain's last LED");
    // One short sentence per line (docs/wizards.md).
    L = L.concat(Wizard.comment("  ", [
      "sending is 1 while a frame's bits are sent.",
      "It's 0 during the gap after the last LED.",
      "data stays at 0 then, and the LEDs show their new colors."
    ]));
    L.push("  reg sending = 1'b0;");
    L = L.concat(Wizard.comment("  ", [
      "ending is 1 while the chain's last LED is sent.",
      "So the gap comes after it."
    ]));
    L.push("  reg ending = 1'b0;");
    L = L.concat(Wizard.comment("  ", ["gap counts the gap's clock cycles, from 0 to " + (byClock ? "GLAST" : gap - 1) + "."]));
    L.push("  reg " + rangeOf(gw) + "gap = " + zeroOf(gw) + ";");
    L = L.concat(Wizard.comment("  ", [
      "phase counts a bit's clock cycles, from 0 to " + (byClock ? "PLAST" : period - 1) + ".",
      byClock ? "data is 1 for the first T0 of them for a 0, or T1 for a 1." :
        "data is 1 for the first " + t0 + " of them for a 0, or " + t1 + " for a 1."
    ].concat(byClock ? ["'0 is 0 in every bit.", "[PW-1:0] takes a value's low PW bits, phase's width."] : [])));
    L.push("  reg " + rangeOf(pw) + "phase = " + zeroOf(pw) + ";");
    L = L.concat(Wizard.comment("  ", ["count counts the LED's bits sent, from 0 to 23."]));
    L.push("  reg [4:0] count = 5'd0;");
    L = L.concat(Wizard.comment("  ", [
      "shift holds the LED's bits, from bits as the LED starts.",
      "The bit sent now is at the top, shift[23].",
      "After each bit, {shift[22:0], 1'b0} moves every bit up one place.",
      "A 0 comes in at the bottom."
    ]));
    L.push("  reg [23:0] shift = 24'd0;");
    var next = "last ? " + zeroOf(iw) + " : index + " + one(iw) + ";";
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: back to the start, with data at 0, as at power-up.");
    L.push("      data <= 1'b0;");
    L.push("      index <= " + zeroOf(iw) + ";");
    L.push("      sending <= 1'b0;");
    L.push("      ending <= 1'b0;");
    L.push("      gap <= " + zeroOf(gw) + ";");
    L.push("      phase <= " + zeroOf(pw) + ";");
    L.push("      count <= 5'd0;");
    L.push("      shift <= 24'd0;");
    L.push("    end else if (!sending) begin");
    L.push("      data <= 1'b0;");
    L.push("      gap  <= gap + " + one(gw) + ";");
    L.push("      if (gap == " + lit(gap - 1, gw, "GLAST") + ") begin");
    L.push("        gap     <= " + zeroOf(gw) + ";");
    L.push("        sending <= 1'b1;");
    L.push("        shift   <= bits;");
    L.push("        ending  <= last;");
    L.push("        index   <= " + next);
    L.push("      end");
    L.push("    end else begin");
    L.push("      // 1 for the bit's first " + (byClock ? "T0 or T1" : t0 + " or " + t1) + " cycles, by the bit sent.");
    L.push("      data <= phase < (shift[23] ? " + lit(t1, pw, "T1") + " : " + lit(t0, pw, "T0") + ");");
    L.push("      phase <= phase + " + one(pw) + ";");
    L.push("      if (phase == " + lit(period - 1, pw, "PLAST") + ") begin");
    L.push("        phase <= " + zeroOf(pw) + ";");
    L.push("        count <= count + 5'd1;");
    L.push("        shift <= {shift[22:0], 1'b0};");
    L.push("        if (count == 5'd23) begin");
    L.push("          count <= 5'd0;");
    L.push("          if (ending) begin");
    L.push("            sending <= 1'b0;");
    L.push("          end else begin");
    L.push("            shift <= bits;");
    L.push("            ending <= last;");
    L.push("            index <= " + next);
    L.push("          end");
    L.push("        end");
    L.push("      end");
    L.push("    end");
    L.push("  end");
    L.push("endmodule");
    var as = byParam ? ", as instantiated" : "";
    return {
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, portList(Wizard.bitsFor(n - 1)), null, null, paramOverrides(list)),
      // The name suggested says its LEDs: ws2812_8leds, or ws2812 with
      // the LEDs as a parameter.
      module_name: byLeds ? "ws2812" : "ws2812_" + n + (n === 1 ? "led" : "leds"),
      // A clock or LED count without a default has no value here (the
      // instantiation's is only an example), so what follows from it is left out.
      results: (clockP.mode === "required" || ledsP.mode === "required" ? [] : [
        { id: "refresh", label: "Frames per second" + as, value: Math.round(fps * 10) / 10 }
      ]).concat(clockP.mode === "required" ? [] : [
        { id: "bit_cycles", label: "Clock cycles per bit" + (byClock ? as : ""), value: period },
        { id: "bit_us", label: "Bit time" + (byClock ? as : ""), value: Math.round(period / exMhz * 1000) / 1000, unit: "us" }
      ])
    };
  }
}

var wizard = new Ws2812Wizard();
