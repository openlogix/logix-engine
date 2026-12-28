// Tests the Lookup Table Wizard's module: y for every x, against the function
// worked out here.
//
// Macros (cases.json): FUNCTION, "gamma" (with GAMMA), "sine", "cosine", "log"
// or "exp"; INPUT_BITS and OUTPUT_BITS, the bits of x and y; SIGNED, when y is.
`timescale 1ns / 1ps

`ifndef GAMMA
`define GAMMA 1.0
`endif

module lookup_table_tb;
  localparam integer Inputs = 1 << `INPUT_BITS;
  localparam real Highest = 1.0 * ((1 << `OUTPUT_BITS) - 1);  // Of an unsigned y
  localparam integer Middle = 1 << (`OUTPUT_BITS - 1);  // Of an unsigned sine
  localparam real Pi = 3.14159265358979323846;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [`INPUT_BITS-1:0] x = 0;
  wire [`OUTPUT_BITS-1:0] y;

  lookup_table dut (
      .clk  (clk),
      .reset(reset),
      .x    (x),
      .y    (y)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The function, rounded to the nearest whole number ----

  function automatic integer nearest(input real r);
    nearest = r < 0.0 ? -$rtoi(0.5 - r) : $rtoi(r + 0.5);
  endfunction

  function automatic integer value(input integer n);
    real part;  // x from 0 to 1
    real wave;
    begin
      part = 1.0 * n / (Inputs - 1);
      if (`FUNCTION == "gamma") value = nearest(Highest * part ** `GAMMA);
      else if (`FUNCTION == "log") value = nearest(Highest * $ln(1.0 + n) / $ln(1.0 * Inputs));
      else if (`FUNCTION == "exp")
        value = nearest(Highest * ((1.0 * Inputs) ** part - 1.0) / (Inputs - 1));
      else begin
        // One period over the values of x.
        wave = 2.0 * Pi * n / Inputs;
        wave = `FUNCTION == "sine" ? $sin(wave) : $cos(wave);
        value = nearest((Middle - 1) * wave);
`ifndef SIGNED
        value = value + Middle;
`endif
      end
    end
  endfunction

  // y is x's value a cycle later, or 0 after a reset.
  integer want = 0;
  integer asked = 0;
  always @(posedge clk) begin
    asked = x;
    want  = reset ? 0 : value(asked);
  end
  always @(negedge clk)
    if (y !== want[`OUTPUT_BITS-1:0])
      $error("%s: y is %h for x %0d, expected %h", step, y, asked, want[`OUTPUT_BITS-1:0]);

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, lookup_table_tb);
    #1;
    if (y !== 0) $error("%s: y is %h before the first clock", step, y);
    // Without a reset first, from the values the FPGA loads.
    step = "every x";
    for (i = 0; i < Inputs; i = i + 1) @(posedge clk) x <= i;
    step = "any x, and resets";
    repeat (1000) begin
      @(posedge clk);
      x <= $urandom(seed);
      reset <= $urandom(seed) % 10 == 0;
    end
    repeat (2) @(posedge clk);
    $finish;
  end
endmodule
