// Tests the PWM Wizard's module: each channel's output in every cycle, for
// steady duties and for ones that change at any time.
//
// Macros (cases.json): CLOCK_HZ and FREQUENCY_HZ, what the module must run at;
// BITS, a duty's bits; DIM_BITS, the bits a period has more, for dimming (0
// without it); CHANNELS_2 or CHANNELS_3, for more channels than one;
// ACTIVE_LOW, when a 0 is on; SET_PARAMETERS, when the instantiation sets the
// clock, frequency and bits.
`timescale 1ns / 1ps

`ifndef DIM_BITS
`define DIM_BITS 0
`endif
`ifdef CHANNELS_3
`define CHANNELS 3
`elsif CHANNELS_2
`define CHANNELS 2
`else
`define CHANNELS 1
`endif

module pwm_tb;
  localparam integer Channels = `CHANNELS;
  localparam integer Steps = 1 << (`BITS + `DIM_BITS);  // In a period
  // A step's clock cycles, rounded, 1 at least.
  localparam integer Nearest = $rtoi(`CLOCK_HZ / `FREQUENCY_HZ / Steps + 0.5);
  localparam integer Cycles = Nearest > 1 ? Nearest : 1;
  localparam integer Period = Steps * Cycles;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [`BITS-1:0] duty[3];
  wire [Channels-1:0] out;

  pwm
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ($rtoi(`CLOCK_HZ)), .FREQUENCY_HZ($rtoi(`FREQUENCY_HZ)), .BITS(`BITS))
`endif
  dut (
      .clk  (clk),
      .reset(reset),
`ifdef CHANNELS_3
      .duty0(duty[0]),
      .duty1(duty[1]),
      .duty2(duty[2]),
`elsif CHANNELS_2
      .duty0(duty[0]),
      .duty1(duty[1]),
`else
      .duty (duty[0]),
`endif
      .out  (out)
  );

`ifdef ACTIVE_LOW
  wire [Channels-1:0] on = ~out;
`else
  wire [Channels-1:0] on = out;
`endif

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- What each channel must do ----

  integer place = 0;  // The cycle in the period, 0 to Period - 1
  reg [Channels-1:0] want = 0;
  integer c;
  always @(posedge clk) begin
    // On for the period's first duty steps. A duty acts from the next cycle.
    for (c = 0; c < Channels; c = c + 1) want[c] = !reset && place / Cycles < duty[c];
    place = reset || place == Period - 1 ? 0 : place + 1;
  end
  integer high = 0;  // Channel 0's cycles on
  always @(negedge clk) begin
    if (on !== want)
      $error("%s: on is %b in cycle %0d of the period, expected %b", step, on, place, want);
    if (on[0]) high = high + 1;
  end

  // Starts again with these duties, and checks channel 0's time on in a whole
  // period.
  task steady(input [`BITS-1:0] d0, input [`BITS-1:0] d1, input [`BITS-1:0] d2);
    integer high_before;
    begin
      @(posedge clk);
      reset <= 1'b1;
      duty[0] <= d0;
      duty[1] <= d1;
      duty[2] <= d2;
      repeat (2) @(posedge clk);
      reset <= 1'b0;
      repeat (2) @(negedge clk);
      high_before = high;
      repeat (Period) @(negedge clk);
      #1;
      if (high - high_before != d0 * Cycles)
        $error("%s: a duty of %0d is on for %0d cycles of a period, expected %0d", step, d0,
               high - high_before, d0 * Cycles);
    end
  endtask

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, pwm_tb);
    duty[0] = (1 << `BITS) - 1;
    duty[1] = 1;
    duty[2] = 1 << (`BITS - 1);
    // Without a reset first, from the values the FPGA loads.
    step = "from the start";
    repeat (Period + Period / 2) @(posedge clk);
    step = "steady";
    steady(0, {`BITS{1'b1}}, 1);
    steady({`BITS{1'b1}}, 0, 0);
    steady(1, 1 << (`BITS - 1), {`BITS{1'b1}});
    steady($urandom(seed), $urandom(seed), $urandom(seed));
    step = "changing duties";
    repeat (100) begin
      duty[$urandom(seed) % 3] <= $urandom(seed);
      repeat (1 + $urandom(seed) % (Period / 25 + 2)) @(posedge clk);
    end
    step = "reset at random moments";
    for (i = 0; i < 10; i = i + 1) begin
      duty[0] <= {`BITS{1'b1}};
      repeat (1 + $urandom(seed) % (Period / 5 + 2)) @(posedge clk);
      reset <= 1'b1;
      repeat (1 + i % 3) @(posedge clk);
      reset <= 1'b0;
    end
    repeat (Period / 4 + 5) @(posedge clk);
    $display("a period is %0d steps of %0d cycles", Steps, Cycles);
    $finish;
  end
endmodule
