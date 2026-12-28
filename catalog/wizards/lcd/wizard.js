// ---------- The HD44780 LCD Wizard ----------

// Sizes: columns and rows.
var LCD_SIZES = {
  c8x2: [8, 2], c16x2: [16, 2], c20x2: [20, 2], c40x2: [40, 2], c16x4: [16, 4], c20x4: [20, 4]
};

class LcdWizard extends Wizard {
  defaults(context) {
    return Wizard.clockDefaults(context);
  }

  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var mhz = params.clock_mhz;
    if (mhz < 1) return { error: "The clock must be 1 MHz or more." };
    var exMhz = mhz !== undefined ? mhz : this.defaults(context).clock_mhz || 12;
    var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
      mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
      "the clock in Hz", "the clock in Hz, 1000000 or more");
    if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
      return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
    }
    var byClock = !clockP.fixed;
    // With CLOCK_HZ, the description and the results use its example.
    if (byClock) mhz = clockP.example / 1e6;
    var size = LCD_SIZES[params.size];
    var cols = size[0], rows = size[1];
    var us = Math.round(mhz);  // cycles of about 1 us
    var waits = [
      ["POWER", Math.round(50000 * mhz), "50 ms after power on"],
      ["SLOW", Math.round(5000 * mhz), "5 ms after the first 4 steps"],
      ["CLEAR", Math.round(2000 * mhz), "2 ms after the other start steps"],
      ["CHAR", Math.round(50 * mhz), "50 us after a character"],
      ["PULSE", us, "About 1 us around each E pulse"]
    ];
    var cw = byClock ? "CW" : Wizard.bitsFor(waits[0][1] - 1);
    var n = cols * rows;
    var pw = Wizard.bitsFor(n - 1);
    var colw = Wizard.bitsFor(cols - 1);
    var roww = Wizard.bitsFor(rows - 1);
    // Cycles for a byte: 5 short waits and a character's wait, each one more.
    var byteCycles = 5 * us + Math.round(50 * mhz) + 6;
    var fps = mhz * 1e6 / (byteCycles * rows * (cols + 1));
    // What it does, how it asks for characters and sends them, then what
    // reset does, in short lines (docs/wizards.md).
    var L = Wizard.describe("HD44780 LCD: shows " + rows + " rows of " + cols + " characters on a character LCD.", [
      "The LCD has an HD44780 controller, or one like it.",
      "It uses the LCD's 4-bit mode, and only writes to it.",
      "At power-up, it waits 50 ms, then starts the LCD.",
      byClock ? "Then it sends every character again and again." :
        "Then it sends every character again and again, about " + Math.round(fps) + " times a second.",
      byClock ? "That's about " + Math.round(fps) + " times a second with a " + Wizard.fmt(mhz, 6) + " MHz clock." : null,
      "position says which character it wants; character gives it.",
      "Positions 0 to " + (cols - 1) + " are the first row, " + cols + " to " + (2 * cols - 1) +
        " the second" + (rows > 2 ? ", and so on." : "."),
      "Each byte goes in two halves of 4 bits on d, the top half first.",
      "The LCD reads each half as e falls from 1 to 0.",
      "While reset is 1, it stops, with e at 0.",
      "When reset goes back to 0, it starts again as at power-up."
    ].filter(function (x) { return x !== null; }).concat(paramPoints([clockP])).concat(byClock ? [
      "Its waits, in clock cycles, come from CLOCK_HZ.",
      "A clock under 1 MHz stops the build."
    ] : []));
    L = L.concat(paramHeader(name, [clockP]));
    var p = [
      ["input", "wire", 1, "clk", byClock ? "CLOCK_HZ Hz" : Wizard.fmt(mhz, 6) + " MHz"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"],
      ["input", "wire", 8, "character", "At position, such as 8'd65 for A"],
      ["output", "reg", pw, "position = " + Wizard.dec(0, pw), "The character it wants"],
      ["output", "reg", 1, "rs = 1'b0", "LCD RS: 0 for a command"],
      ["output", "reg", 1, "e = 1'b0", "LCD E: it reads d as E falls"],
      ["output", "reg", 4, "d = 4'd0", "LCD D4 to D7"]
    ];
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (byClock) {
      L = L.concat(Wizard.comment("  ", [
        "Waits, in clock cycles from CLOCK_HZ, rounded, less 1.",
        "POWER: 50 ms after power on.",
        "SLOW: 5 ms after the first 4 steps.",
        "CLEAR: 2 ms after the other start steps.",
        "CHAR: 50 us after a character.",
        "PULSE: about 1 us around each E pulse.",
        "64'(x) makes x 64 bits wide, so the sums can't overflow.",
        "CW is count's width in bits, enough for POWER."
      ]));
      L.push("  localparam [63:0] HZ = 64'(CLOCK_HZ);");
      L.push("  localparam [63:0] POWER = (HZ + 10) / 20 - 1;");
      L.push("  localparam [63:0] SLOW = (HZ + 100) / 200 - 1;");
      L.push("  localparam [63:0] CLEAR = (HZ + 250) / 500 - 1;");
      L.push("  localparam [63:0] CHAR = (HZ + 10000) / 20000 - 1;");
      L.push("  localparam [63:0] PULSE = (HZ + 500000) / 1000000 - 1;");
      L.push("  localparam integer CW = $clog2(POWER + 1);");
      L = L.concat(Wizard.comment("  ", ["A clock under 1 MHz stops the build."]));
      L = L.concat(buildCheck("clock", "CLOCK_HZ < 1000000", "The clock must be 1 MHz or more."));
    } else {
      L.push("  // Waits, in clock cycles.");
      waits.forEach(function (w) {
        L.push("  localparam " + w[0] + " = " + Wizard.dec(w[1] - 1, cw) + ";  // " + w[2]);
      });
    }
    // One short sentence per line (docs/wizards.md).
    L = L.concat(Wizard.comment("  ", [
      "start gives the bytes that start the LCD, by step.",
      "Three 3s and a 2 (4 bits each) set 4-bit mode.",
      "Then 40 sets 2 lines, 8 turns the display off, and 1 clears it.",
      "6 moves the cursor right, and 12 turns the display on, no cursor."
    ]));
    L.push("  function [7:0] start(input [3:0] i);");
    L.push("    case (i)");
    L.push("      4'd0, 4'd1, 4'd2: start = 8'd48;");
    L.push("      4'd3: start = 8'd32;");
    L.push("      4'd4: start = 8'd40;");
    L.push("      4'd5: start = 8'd8;");
    L.push("      4'd6: start = 8'd1;");
    L.push("      4'd7: start = 8'd6;");
    L.push("      default: start = 8'd12;");
    L.push("    endcase");
    L.push("  endfunction");
    L.push("  // row_start gives where each row starts in the LCD's memory.");
    L.push("  function [6:0] row_start(input " + Wizard.range(roww) + "r);");
    L.push("    case (r)");
    var starts = [0, 64, cols, 64 + cols];
    for (var r = 0; r < rows - 1; r++) L.push("      " + Wizard.dec(r, roww) + ": row_start = " + Wizard.dec(starts[r], 7) + ";");
    L.push("      default: row_start = " + Wizard.dec(starts[rows - 1], 7) + ";");
    L.push("    endcase");
    L.push("  endfunction");
    L = L.concat(Wizard.comment("  ", ["started is 1 once the 50 ms after power on are over."]));
    L.push("  reg started = 1'b0;");
    L = L.concat(Wizard.comment("  ", [
      "step is the start's step, 0 to 8.",
      "It goes up after each step's byte.",
      "It stays at 9 once the LCD is started."
    ]));
    L.push("  reg [3:0] step = 4'd0;");
    L = L.concat(Wizard.comment("  ", [
      "in_row is 0 while a row's address is sent.",
      "It's 1 while the row's characters are."
    ]));
    L.push("  reg in_row = 1'b0;");
    L = L.concat(Wizard.comment("  ", [
      "row and col are the row and the column of the character being sent.",
      "They move on after each character, and back to 0 after the last."
    ]));
    L.push("  reg " + Wizard.range(roww) + "row = " + Wizard.dec(0, roww) + ";");
    L.push("  reg " + Wizard.range(colw) + "col = " + Wizard.dec(0, colw) + ";");
    L = L.concat(Wizard.comment("  ", ["low is 1 while the byte's low 4 bits are sent."]));
    L.push("  reg low = 1'b0;");
    L = L.concat(Wizard.comment("  ", [
      "part is the part of sending 4 bits.",
      "0 sets d, 1 raises enable, 2 lowers it.",
      "Each part lasts until count reaches wait_for."
    ]));
    L.push("  reg [1:0] part = 2'd0;");
    L = L.concat(Wizard.comment("  ", [
      "count counts clock cycles from 0 up to wait_for.",
      "It starts again at 0 as the next part begins."
    ]));
    L.push("  reg " + rangeOf(cw) + "count = " + zeroOf(cw) + ";");
    L = L.concat(Wizard.comment("  ", [
      "enable is the pulse on the LCD's E pin.",
      "e is enable a cycle later, with rs and d."
    ]));
    L.push("  reg enable = 1'b0;");
    L.push("  wire running = step == 4'd9;  // 1 once the LCD is started");
    L = L.concat(Wizard.comment("  ", [
      "The byte to send: a row's address, then its characters.",
      "{a, b} joins bits.",
      "The 1 on top makes the address a command that moves the LCD's cursor."
    ]));
    L.push("  wire [7:0] text_byte = in_row ? character : {1'b1, row_start(row)};");
    L.push("  wire [7:0] byte_out = running ? text_byte : start(step);");
    L = L.concat(Wizard.comment("  ", [
      "last is 1 while the 4 bits sent are the byte's last.",
      "That's its low half, or the top half alone in the start's first 4 steps."
    ]));
    L.push("  wire last = low || step < 4'd4;");
    L = L.concat(Wizard.comment("  ", [
      "The pins are driven by registers, for clean edges.",
      "rs, d and e take their values a cycle late, all together.",
      "So the LCD sees the same timing."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    rs <= running && in_row;");
    L.push("    d  <= low ? byte_out[3:0] : byte_out[7:4];");
    L.push("    e  <= enable;");
    L.push("  end");
    L = L.concat(Wizard.comment("  ", [
      "wait_for is how long the part being sent lasts.",
      "always @(*) makes logic, not registers.",
      "wait_for follows the values it reads at once."
    ].concat(byClock ? ["[CW-1:0] takes a wait's low CW bits, count's width."] : [])));
    L.push("  reg " + rangeOf(cw) + "wait_for;");
    L.push("  always @(*) begin");
    L.push("    if (!started) begin");
    L.push("      wait_for = POWER" + (byClock ? "[CW-1:0]" : "") + ";");
    L.push("    end else if (part != 2'd2 || !last) begin");
    L.push("      wait_for = PULSE" + (byClock ? "[CW-1:0]" : "") + ";");
    L.push("    end else if (step < 4'd4) begin");
    L.push("      wait_for = SLOW" + (byClock ? "[CW-1:0]" : "") + ";");
    L.push("    end else if (!running) begin");
    L.push("      wait_for = CLEAR" + (byClock ? "[CW-1:0]" : "") + ";");
    L.push("    end else begin");
    L.push("      wait_for = CHAR" + (byClock ? "[CW-1:0]" : "") + ";");
    L.push("    end");
    L.push("  end");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L = L.concat(Wizard.comment("      ", ["Reset: back to the start, as at power-up."]));
    L.push("      started  <= 1'b0;");
    L.push("      step     <= 4'd0;");
    L.push("      in_row   <= 1'b0;");
    L.push("      row      <= " + Wizard.dec(0, roww) + ";");
    L.push("      col      <= " + Wizard.dec(0, colw) + ";");
    L.push("      low      <= 1'b0;");
    L.push("      part     <= 2'd0;");
    L.push("      count    <= " + zeroOf(cw) + ";");
    L.push("      position <= " + Wizard.dec(0, pw) + ";");
    L.push("      enable   <= 1'b0;");
    L.push("    end else if (count != wait_for) begin");
    L.push("      count <= count + " + (byClock ? "1'b1" : Wizard.dec(1, cw)) + ";");
    L.push("    end else begin");
    L.push("      count <= " + zeroOf(cw) + ";");
    L.push("      if (!started) begin");
    L.push("        started <= 1'b1;");
    L.push("      end else if (part == 2'd0) begin");
    L.push("        enable <= 1'b1;");
    L.push("        part   <= 2'd1;");
    L.push("      end else if (part == 2'd1) begin");
    L.push("        enable <= 1'b0;");
    L.push("        part   <= 2'd2;");
    L.push("      end else begin");
    L.push("        part <= 2'd0;");
    L.push("        low  <= !last;");
    L.push("        if (last && !running) begin");
    L.push("          step <= step + 4'd1;");
    L.push("        end else if (last && !in_row) begin");
    L.push("          in_row <= 1'b1;");
    L.push("        end else if (last) begin");
    L.push("          position <= position == " + Wizard.dec(n - 1, pw) + " ? " + Wizard.dec(0, pw) + " : position + " + Wizard.dec(1, pw) + ";");
    L.push("          col <= col == " + Wizard.dec(cols - 1, colw) + " ? " + Wizard.dec(0, colw) + " : col + " + Wizard.dec(1, colw) + ";");
    L.push("          if (col == " + Wizard.dec(cols - 1, colw) + ") begin");
    L.push("            in_row <= 1'b0;");
    L.push("            row    <= row == " + Wizard.dec(rows - 1, roww) + " ? " + Wizard.dec(0, roww) + " : row + " + Wizard.dec(1, roww) + ";");
    L.push("          end");
    L.push("        end");
    L.push("      end");
    L.push("    end");
    L.push("  end");
    L.push("endmodule");
    return {
      text: Wizard.verible(L), file: name + (byClock ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, p, null, null, paramOverrides([clockP])),
      // The name suggested says its size: lcd_16x2.
      module_name: "lcd_" + cols + "x" + rows,
      // A clock without a default has no value here (the instantiation's is
      // only an example), so the screens per second are left out.
      results: (clockP.mode === "required" ? [] : [
        { id: "refresh", label: "Screens per second" + (byClock ? ", as instantiated" : ""), value: Math.round(fps) }
      ]).concat([
        { id: "characters", label: "Characters", value: n }
      ])
    };
  }
}

var wizard = new LcdWizard();
