// Tests the Seven Segment Wizard's module: which digit is on in each cycle,
// for how long, and the segments lit for it.
//
// Macros (cases.json): CLOCK_HZ and REFRESH_HZ, what the module must run at;
// DIGITS, the digits it has; HAS_DOTS, when it drives the decimal points;
// SEGMENTS_LOW and DIGITS_LOW, when a 0 lights them; SET_PARAMETERS, when the
// instantiation sets the clock and the refresh rate.
`timescale 1ns / 1ps

module seven_segment_tb;
  localparam integer Digits = `DIGITS;
  // The cycles each digit is lit, rounded.
  localparam integer Cycles = $rtoi(`CLOCK_HZ / `REFRESH_HZ / Digits + 0.5);

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [4*Digits-1:0] value = 0;
  wire [Digits-1:0] digits;
`ifdef HAS_DOTS
  localparam integer Segments = 8;
  reg [Digits-1:0] dots = 0;
`else
  localparam integer Segments = 7;
`endif
  wire [Segments-1:0] segments;

  seven_segment
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ($rtoi(`CLOCK_HZ)), .REFRESH_HZ($rtoi(`REFRESH_HZ)))
`endif
  dut (
`ifdef HAS_DOTS
      .dots(dots),
`endif
      .clk(clk),
      .reset(reset),
      .value(value),
      .segments(segments),
      .digits(digits)
  );

`ifdef SEGMENTS_LOW
  wire [Segments-1:0] lit = ~segments;
`else
  wire [Segments-1:0] lit = segments;
`endif
`ifdef DIGITS_LOW
  wire [Digits-1:0] on = ~digits;
`else
  wire [Digits-1:0] on = digits;
`endif

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- What the display must show ----

  // The segments of a hex digit, one segment at a time. Bit h of each number is
  // 1 when the segment is lit for h: 0 to 9, A, b, C, d, E and F.
  function automatic [6:0] shape(input [3:0] h);
    reg [15:0] a, b, c, d, e, f, g;
    begin
      a = 16'hd7ed;  // All but 1, 4, b and d
      b = 16'h279f;  // All but 5, 6, b, C, E and F
      c = 16'h2ffb;  // All but 2, C, E and F
      d = 16'h7b6d;  // All but 1, 4, 7, A and F
      e = 16'hfd45;  // All but 1, 3, 4, 5, 7 and 9
      f = 16'hdf71;  // All but 1, 2, 3, 7 and d
      g = 16'hef7c;  // All but 0, 1, 7 and C
      shape = {g[h], f[h], e[h], d[h], c[h], b[h], a[h]};
    end
  endfunction

  integer place = 0;  // The cycle in a round of the digits
  integer now = 0;  // The digit
  reg [Segments-1:0] want_lit = 0;
  reg [Digits-1:0] want_on = Digits == 1 ? 1 : 0;
  always @(posedge clk) begin
    now = place / Cycles;
    if (reset) begin
      want_lit = 0;
      // A lone digit is always on: its segments are dark.
      want_on  = Digits == 1 ? 1 : 0;
    end else begin
`ifdef HAS_DOTS
      want_lit = {dots[now], shape(value[4*now+:4])};
`else
      want_lit = shape(value[4*now+:4]);
`endif
      want_on = 1 << now;
    end
    place = reset || place == Digits * Cycles - 1 ? 0 : place + 1;
  end
  always @(negedge clk) begin
    if (on !== want_on) $error("%s: the digits on are %b, expected %b", step, on, want_on);
    if (lit !== want_lit)
      $error("%s: the segments lit are %b, expected %b", step, lit, want_lit);
  end

  integer h;
  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, seven_segment_tb);
    // Without a reset first, from the values the FPGA loads. Each digit shows
    // every value once, or with a slow display, all of them together do.
    for (h = 0; h < (Cycles > 2500 ? 4 : 16); h = h + 1) begin
      step = "every value";
      for (i = 0; i < Digits; i = i + 1) value[4*i+:4] <= h + 4 * i;
`ifdef HAS_DOTS
      dots <= 1 << (h % (Digits + 1));
`endif
      repeat (Digits * Cycles) @(posedge clk);
    end
    step = "values that change at any time";
    repeat (200) begin
      value <= {$urandom(seed), $urandom(seed)};
`ifdef HAS_DOTS
      dots <= $urandom(seed);
`endif
      repeat (1 + $urandom(seed) % (Cycles > 100 ? Cycles / 10 : Cycles)) @(posedge clk);
    end
    step = "reset at random moments";
    for (i = 0; i < 10; i = i + 1) begin
      repeat (1 + $urandom(seed) % (Digits * Cycles)) @(posedge clk);
      reset <= 1'b1;
      repeat (1 + i % 3) @(posedge clk);
      reset <= 1'b0;
    end
    repeat (Digits * Cycles + 5) @(posedge clk);
    $display("each digit is lit for %0d cycles", Cycles);
    $finish;
  end
endmodule
