// Tests the WS2812 LED Wizard's module: reads the colors back from its data
// line, as the LEDs do, and checks the length of each pulse.
//
// Macros (cases.json): CLOCK_HZ, what the module must run at; LEDS, the LEDs
// on the chain; RGB, when they take red first, not green; SET_PARAMETERS,
// when the instantiation sets the clock and the LEDs.
`timescale 1ns / 1ps

module ws2812_tb;
  localparam integer Leds = `LEDS;
  localparam integer IndexBits = Leds > 1 ? $clog2(Leds) : 1;
  localparam real CycleNs = 1.0e9 / `CLOCK_HZ;
  // The times in clock cycles, rounded: a bit, a 0's pulse and a 1's. The
  // gap between frames is rounded up.
  localparam integer Period = $rtoi(1250.0 / CycleNs + 0.5);
  localparam integer Pulse0 = $rtoi(400.0 / CycleNs + 0.5);
  localparam integer Pulse1 = $rtoi(800.0 / CycleNs + 0.5);
  localparam integer Gap = $rtoi($ceil(300000.0 / CycleNs - 0.001));

  reg clk = 1'b0;
  always #(CycleNs / 2) clk = ~clk;

  reg reset = 1'b0;
  wire [23:0] color;
  wire [IndexBits-1:0] index;
  wire data;

  ws2812
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ(`CLOCK_HZ), .LEDS(`LEDS))
`endif
  dut (
      .clk  (clk),
      .reset(reset),
      .color(color),
      .index(index),
      .data (data)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The colors, {red, green, blue} ----

  reg [23:0] colors[Leds];
  // The module has a bit's time to look a color up: until then it's unknown,
  // so a color read too soon shows.
  integer index_age = 1000000;
  reg [IndexBits-1:0] last_index = 0;
  assign color = index_age >= Period - 2 ? colors[index] : 24'hx;

  // ---- The chain of LEDs, which also checks the times ----

  integer cycle = 0;
  integer rise_at = 0;
  integer idle_from = 0;  // When the line last came to rest, by a reset
  integer led = 0;  // The LED and the bit on the line
  integer bit_n = 0;
  integer frames = 0;
  reg first = 1'b1;  // 1 until the first bit after the start or a reset
  reg last_data = 1'b0;
  reg [23:0] got;
  reg [23:0] want;

  // A color's bits in the order the LEDs take them.
  function automatic [23:0] on_line(input [23:0] c);
`ifdef RGB
    on_line = c;
`else
    on_line = {c[15:8], c[23:16], c[7:0]};
`endif
  endfunction

  always @(negedge clk) begin
    cycle = cycle + 1;
    if ((^{data, index}) === 1'bx) $error("%s: data is %b, index %b", step, data, index);
    if (reset) begin
      led = 0;
      bit_n = 0;
      first = 1'b1;
      idle_from = cycle;
      last_data = 1'b0;
      last_index = index;
    end else begin
      if (data && !last_data) begin
        if (first) begin
          if (cycle - idle_from < Gap || cycle - idle_from > Gap + 3)
            $error("%s: the first bit comes after %0d cycles, expected %0d", step, cycle - idle_from, Gap);
        end else if (led == 0 && bit_n == 0) begin
          if (cycle - rise_at < Period + Gap || cycle - rise_at > Period + Gap + 3)
            $error("%s: a frame starts %0d cycles after the last bit, expected %0d", step,
                   cycle - rise_at, Period + Gap);
        end else if (cycle - rise_at != Period)
          $error("%s: LED %0d, bit %0d comes after %0d cycles, expected %0d", step, led, bit_n,
                 cycle - rise_at, Period);
        first   = 1'b0;
        rise_at = cycle;
        if (bit_n == 0) begin
          // Its color was read just before: a change from now on is for the
          // next frame.
          want = on_line(colors[led]);
          colors[led] = $random(seed);
          // It asks for the next one already.
          if (index != (led + 1) % Leds)
            $error("%s: index is %0d while LED %0d is sent", step, index, led);
        end
      end
      if (!data && last_data) begin
        if (cycle - rise_at != Pulse0 && cycle - rise_at != Pulse1)
          $error("%s: LED %0d, bit %0d is 1 for %0d cycles, expected %0d or %0d", step, led, bit_n,
                 cycle - rise_at, Pulse0, Pulse1);
        got   = {got[22:0], cycle - rise_at == Pulse1};
        bit_n = bit_n + 1;
        if (bit_n == 24) begin
          if (got !== want) $error("%s: LED %0d got %h, expected %h", step, led, got, want);
          bit_n = 0;
          led   = led + 1;
          if (led == Leds) begin
            led = 0;
            frames = frames + 1;
          end
        end
      end
      index_age  = index !== last_index ? 0 : index_age + 1;
      last_index = index;
      last_data  = data;
    end
  end

  // Waits for `count` frames.
  task wait_frames(input integer count);
    integer until_frame;
    integer waited;
    begin
      until_frame = frames + count;
      waited = 0;
      while (frames != until_frame) begin
        @(negedge clk);
        waited = waited + 1;
        if (waited > (count + 1) * (Leds * 24 * Period + Gap + 10))
          $fatal(1, "%s: %0d frames missing", step, until_frame - frames);
      end
    end
  endtask

  integer i;
  integer n;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, ws2812_tb);
    // The rounded times are within what a WS2812B takes.
    if (Period * CycleNs < 1100 || Period * CycleNs > 1400 || Pulse0 * CycleNs < 250
        || Pulse0 * CycleNs > 550 || Pulse1 * CycleNs < 650 || Pulse1 * CycleNs > 950)
      $error("the case's clock is too slow for WS2812 LEDs");
    for (i = 0; i < Leds; i = i + 1)
      colors[i] = i == 0 ? 24'h800001 : i == 1 ? 24'hffffff : i == 2 ? 24'h000000 : $random(seed);

    // Without a reset first, from the values the FPGA loads.
    step = "frames";
    wait_frames(4);
    step = "reset in the middle of a frame";
    for (n = 0; n < 4; n = n + 1) begin
      // In the gap, then in the first LED's bits.
      repeat (n == 0 ? Gap / 2 : Gap + Period * (2 + 5 * n) + n) @(posedge clk);
      reset <= 1'b1;
      repeat (2) @(posedge clk);
      repeat (2 * Period) begin
        @(negedge clk);
        if (data !== 1'b0 || index !== 0)
          $error("%s: during reset, data is %b, index %0d", step, data, index);
      end
      @(posedge clk) reset <= 1'b0;
      wait_frames(2);
    end
    $display("%0d frames", frames);
    $finish;
  end
endmodule
