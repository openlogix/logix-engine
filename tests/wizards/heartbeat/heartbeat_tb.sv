// Tests the Heartbeat Wizard's module: whether its LED is lit in each cycle,
// from the start and after resets.
//
// Macros (cases.json): CLOCK_HZ and RATE_HZ, what the module must run at;
// BEAT, for two short flashes in place of an even blink; ACTIVE_LOW, when a 0
// lights the LED; SET_PARAMETERS, when the instantiation sets the clock and
// the rate.
`timescale 1ns / 1ps

module heartbeat_tb;
  // A blink or a beat has 16 slices, each this many cycles, rounded.
  localparam integer Slice = $rtoi(`CLOCK_HZ / (16.0 * `RATE_HZ) + 0.5);
  localparam integer Period = 16 * Slice;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  wire led;

  heartbeat
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ($rtoi(`CLOCK_HZ)), .RATE_HZ($rtoi(`RATE_HZ)))
`endif
  dut (
      .clk  (clk),
      .reset(reset),
      .led  (led)
  );

`ifdef ACTIVE_LOW
  wire lit = ~led;
`else
  wire lit = led;
`endif

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- Whether it must be lit: from the start, and in a reset ----

  integer place = 0;  // The cycle in the period
  integer slice;
  reg want = 1'b1;
  integer flashes = 0;
  reg last = 1'b1;
  always @(posedge clk) begin
    // The LED follows a cycle late.
    slice = place / Slice;
`ifdef BEAT
    want = slice == 0 || slice == 2;
`else
    want = slice < 8;
`endif
    place = reset || place == Period - 1 ? 0 : place + 1;
  end
  always @(negedge clk) begin
    if (lit !== want) $error("%s: lit is %b in cycle %0d, expected %b", step, lit, place, want);
    if (lit && !last) flashes = flashes + 1;
    last = lit;
  end

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, heartbeat_tb);
    #1;
    if (lit !== 1'b1) $error("%s: lit is %b before the first clock, expected 1", step, lit);
    // Without a reset first, from the values the FPGA loads.
    step = "from the start";
    repeat (3 * Period + 2) @(posedge clk);
`ifdef BEAT
    if (flashes != 6) $error("%s: %0d flashes in 3 beats, expected 6", step, flashes);
`else
    if (flashes != 3) $error("%s: %0d flashes in 3 blinks, expected 3", step, flashes);
`endif
    step = "reset at random moments";
    for (i = 0; i < 12; i = i + 1) begin
      repeat (1 + $urandom(seed) % Period) @(posedge clk);
      reset <= 1'b1;
      repeat (i % 3 == 0 ? 2 * Slice + 5 : 1 + i % 3) @(posedge clk);
      reset <= 1'b0;
    end
    repeat (Period + 5) @(posedge clk);
    $finish;
  end
endmodule
