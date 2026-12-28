// Tests the DDS Wizard's module: each sample against a sine worked out here.
//
// Macros (cases.json): CLOCK_HZ and FREQUENCY_HZ, what the module must run at,
// or STEP_INPUT, when an input sets the frequency; BITS, a sample's bits;
// TABLE_BITS, for 2 ** TABLE_BITS samples in a period; PHASE_BITS, the phase's
// bits; SIGNED, when the samples are; SET_PARAMETERS, when the instantiation
// sets the clock and the frequency.
`timescale 1ns / 1ps

module dds_tb;
  localparam integer Samples = 1 << `TABLE_BITS;
  localparam integer Top = (1 << (`BITS - 1)) - 1;  // The sine's highest value
  localparam real Pi = 3.14159265358979323846;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [`PHASE_BITS-1:0] step;  // What the phase grows by in a cycle
  wire [`BITS-1:0] sample;

  dds
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ($rtoi(`CLOCK_HZ)), .FREQUENCY_HZ($rtoi(`FREQUENCY_HZ)))
`endif
  dut (
`ifdef STEP_INPUT
      .step(step),
`endif
      .clk(clk),
      .reset(reset),
      .sample(sample)
  );

  // The step of the test, for messages, and a fixed seed, so every run is the
  // same.
  string doing = "start";
  integer seed = 1;

  // ---- The sample it must give ----

  integer sine[Samples];  // One period, rounded to the nearest
  reg [`PHASE_BITS-1:0] phase = 0;
  integer want = 0;
  integer rises = 0;  // Times it went from below the middle to the middle or over
  integer last = 0;
  always @(posedge clk) begin
    // The table is read with the phase of the cycle before.
    want  = reset ? 0 : sine[phase>>(`PHASE_BITS-`TABLE_BITS)];
    phase = reset ? 0 : phase + step;
  end

  // The sample, 0 at the middle.
`ifdef SIGNED
  wire signed [31:0] got = $signed(sample);
`else
  wire signed [31:0] got = $signed({1'b0, sample}) - (1 << (`BITS - 1));
`endif
  always @(negedge clk) begin
    if (got !== want)
      $error("%s: the sample is %0d from the middle, expected %0d (phase %h)", doing, got, want,
             phase);
    if (last < 0 && got >= 0) rises = rises + 1;
    last = got;
  end

  integer i;
  integer cycles;
  real x;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, dds_tb);
    for (i = 0; i < Samples; i = i + 1) begin
      x = Top * $sin(2.0 * Pi * i / Samples);
      sine[i] = x < 0 ? -$rtoi(0.5 - x) : $rtoi(x + 0.5);
    end
    // Without a reset first, from the values the FPGA loads.
`ifdef STEP_INPUT
    doing = "a table's sample per cycle";
    step  = 1;
    step  = step << (`PHASE_BITS - `TABLE_BITS);
    repeat (2 * Samples + 10) @(posedge clk);
    if (rises < 1) $error("%s: it went around %0d times", doing, rises);
    doing = "standing still";
    step <= 0;
    repeat (20) @(posedge clk);
    doing = "steps that change at any time";
    repeat (200) begin
      // From slow to near half the clock.
      step <= {$urandom(seed), $urandom(seed)} >> (1 + $urandom(seed) % (`TABLE_BITS + 1)
              + 64 - `PHASE_BITS);
      repeat (1 + $urandom(seed) % 60) @(posedge clk);
    end
`else
    // The nearest whole number: an assignment from a real rounds.
    step = `FREQUENCY_HZ * (2.0 ** `PHASE_BITS) / `CLOCK_HZ;
    doing = "the sine";
    // Two periods and a half, or some thousand cycles.
    cycles = $rtoi(2.5 * `CLOCK_HZ / `FREQUENCY_HZ);
    if (cycles < 5000) cycles = 5000;
    repeat (cycles) @(posedge clk);
    // The frequency, by counting periods.
    x = cycles * `FREQUENCY_HZ / `CLOCK_HZ;
    if (rises < x * 0.98 - 1.5 || rises > x * 1.02 + 1.5)
      $error("%s: %0d periods in %0d cycles, expected about %0.1f", doing, rises, cycles, x);
`endif
    doing = "reset at random moments";
    for (i = 0; i < 20; i = i + 1) begin
      repeat (1 + $urandom(seed) % 300) @(posedge clk);
      reset <= 1'b1;
      repeat (1 + i % 3) @(posedge clk);
      reset <= 1'b0;
    end
    repeat (300) @(posedge clk);
    $display("%0d periods", rises);
    $finish;
  end
endmodule
