// Tests the Clock Divider Wizard's module: its output in every cycle, from the
// start and after each reset.
//
// Macros (cases.json): DIVISOR, what it divides by, or CLOCK_HZ and
// FREQUENCY_HZ, which give it, or DIVISOR_BITS, when an input says it;
// CLOCK_OUT, when it makes a clock, not a tick; SET_DIVISOR and
// SET_FREQUENCIES, when the instantiation sets them.
`timescale 1ns / 1ps

module clock_divider_tb;
`ifdef DIVISOR_BITS
  reg [`DIVISOR_BITS-1:0] divisor = 5;
  integer n = 5;  // What it divides by now
`elsif DIVISOR
  integer n = `DIVISOR;
`else
  // The nearest whole number.
  integer n = $rtoi(`CLOCK_HZ / `FREQUENCY_HZ + 0.5);
`endif

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  wire out;

  clock_divider
`ifdef SET_DIVISOR
  #(.DIVISOR(`DIVISOR))
`endif
`ifdef SET_FREQUENCIES
  #(.CLOCK_HZ($rtoi(`CLOCK_HZ)), .FREQUENCY_HZ($rtoi(`FREQUENCY_HZ)))
`endif
  dut (
`ifdef DIVISOR_BITS
      .divisor(divisor),
`endif
`ifdef CLOCK_OUT
      .clk_out(out),
`else
      .tick(out),
`endif
      .clk(clk),
      .reset(reset)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The output it must have ----

  // Clock edges since the start or a reset, and the output after them: in each
  // round of n cycles, the tick is the last one, and a clock is 1 for the last
  // half, rounded down.
  integer edges = 0;
  integer pulses = 0;
  reg follow = 1'b1;  // 0 while a new divisor takes over
`ifdef CLOCK_OUT
  wire want = n > 1 && edges % n >= n - n / 2;
`else
  wire want = edges % n == n - 1;
`endif

  always @(posedge clk) edges = reset ? 0 : edges + 1;
  always @(negedge clk) begin
    if (follow && out !== want)
      $error("%s, divided by %0d: the output is %b after %0d cycles, expected %b", step, n, out,
             edges, want);
    if (out === 1'bx) $error("%s: the output is x", step);
    if (follow && out && !reset) pulses = pulses + 1;
  end

  task restart(input integer cycles);
    begin
      @(posedge clk) reset <= 1'b1;
      repeat (cycles) @(posedge clk);
      reset <= 1'b0;
    end
  endtask

`ifdef DIVISOR_BITS
  // Gives another divisor. When `now` is 1 it does so in the middle of the
  // work: the round it changes in may have another length, but from the next
  // one on, every cycle counts.
  task divide_by(input integer value, input now);
    integer waited;
    reg last;
    begin
      @(posedge clk);
      if (now) follow <= 1'b0;
      else reset <= 1'b1;
      divisor <= value[`DIVISOR_BITS-1:0];
      @(posedge clk);
`ifdef CLOCK_OUT
      n = value;
`else
      n = value < 2 ? 2 : value;  // 0 and 1 divide by 2
`endif
      reset <= 1'b0;
      if (now && n > 1) begin
        // Until the output's second rise from here, at its place in a round.
        waited = 0;
        repeat (2) begin
          last = 1'b1;
          @(negedge clk);
          while (!(out && !last)) begin
            last = out;
            @(negedge clk);
            waited = waited + 1;
            if (waited > 3 * n + 4) $fatal(1, "%s: no output after changing to %0d", step, n);
          end
        end
`ifdef CLOCK_OUT
        edges = n - n / 2;
`else
        edges = n - 1;
`endif
      end else if (now) begin
        repeat (3) @(negedge clk);
        edges = 0;
      end
      #1 follow = 1'b1;  // After this cycle's check
      repeat (4 * n + 5) @(posedge clk);
    end
  endtask
`endif

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, clock_divider_tb);
    // Without a reset first, from the values the FPGA loads.
    step = "dividing";
    repeat (4 * n + 3) @(posedge clk);
    // In each part of a round, for a short divisor in each cycle of it.
    step = "after a reset";
    for (i = 0; i < 20; i = i + 1) begin
      repeat (n < 20 ? i : i * n / 19) @(posedge clk);
      restart(1 + i % 3);
      repeat (i % 7 == 0 ? 2 * n + 2 : 1) @(posedge clk);
    end
`ifdef DIVISOR_BITS
    step = "a new divisor with a reset";
    for (i = 0; i < 20; i = i + 1) divide_by(i, 1'b0);
    divide_by((1 << `DIVISOR_BITS) - 1, 1'b0);
    divide_by((1 << `DIVISOR_BITS) - 2, 1'b0);
    step = "a new divisor at work";
    for (i = 0; i < 60; i = i + 1) begin
      divide_by(i % 5 == 4 ? 200 + $urandom(seed) % 800 : $urandom(seed) % 40, 1'b1);
      repeat ($urandom(seed) % 20) @(posedge clk);
    end
`endif
    if (pulses < 5) $error("the output was 1 in only %0d cycles", pulses);
    $display("divided by %0d, the output was 1 in %0d cycles", n, pulses);
    $finish;
  end
endmodule
