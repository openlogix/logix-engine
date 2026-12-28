// Tests the Rotary Encoder Wizard's module: turns a knob both ways, slowly, as
// fast as it can follow and with bounces, and checks each step.
//
// Macros (cases.json): CHANGES, the changes of A or B in a step; COUNT_BITS,
// the count's width (no count without it); REVERSE, when B first is up;
// SET_COUNT_BITS, when the instantiation sets the width.
`timescale 1ns / 1ps

module rotary_encoder_tb;
  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  // The knob's place, in changes of A or B: going up, A changes before B.
  // It starts where A is 1, and B 0.
  integer place = 1;
  wire first_pin = place[1:0] == 2'd1 || place[1:0] == 2'd2;
  wire second_pin = place[1];
  wire step;
  wire up;
`ifdef COUNT_BITS
  wire [`COUNT_BITS-1:0] count;
`endif

  rotary_encoder
`ifdef SET_COUNT_BITS
  #(.COUNT_BITS(`COUNT_BITS))
`endif
  dut (
`ifdef COUNT_BITS
      .count(count),
`endif
`ifdef REVERSE
      .a(second_pin),
      .b(first_pin),
`else
      .a(first_pin),
      .b(second_pin),
`endif
      .clk(clk),
      .reset(reset),
      .step(step),
      .up(up)
  );

  // The step of the test, for messages, and a fixed seed, so every run is the
  // same.
  string doing = "start";
  integer seed = 1;

  // ---- The steps it must report ----

  integer since = 0;  // Changes since the last step, up and down
  reg expected[$];  // Steps made and not reported yet: 1 up, 0 down
  integer age = 0;  // The cycles the oldest has waited
  reg last_up = 1'b0;
  integer total = 0;  // Reported, up minus down
  integer steps_up = 0;
  integer steps_down = 0;

  // Moves the knob by one change, and stays there for `cycles` cycles.
  task turn(input upward, input integer cycles);
    begin
      place <= upward ? place + 1 : place - 1;
      since = upward ? since + 1 : since - 1;
      if (since == `CHANGES || since == -`CHANGES) begin
        since = 0;
        expected.push_back(upward);
      end
      repeat (cycles) @(posedge clk);
    end
  endtask

  always @(negedge clk) begin
    if ((^{step, up}) === 1'bx) $error("%s: step is %b, up %b", doing, step, up);
`ifdef COUNT_BITS
    // It follows a step in the next cycle.
    if (count !== total[`COUNT_BITS-1:0])
      $error("%s: count is %0d, expected %0d", doing, count, total[`COUNT_BITS-1:0]);
`endif
    if (reset) begin
      // Checked where the test resets it, below.
    end else if (step) begin
      if (expected.size() == 0) $error("%s: a step that wasn't made", doing);
      else begin
        last_up = expected.pop_front();
        total = last_up ? total + 1 : total - 1;
        if (last_up) steps_up = steps_up + 1;
        else steps_down = steps_down + 1;
      end
      age = 0;
    end else if (expected.size() != 0) begin
      age = age + 1;
      if (age > 6) begin
        $error("%s: a step up=%b is missing", doing, expected[0]);
        age = 0;
        void'(expected.pop_front());
      end
    end
    if (up !== last_up && !reset) $error("%s: up is %b, expected %b", doing, up, last_up);
  end

  integer i;
  integer j;
  reg way;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, rotary_encoder_tb);
    // Without a reset first, from the values the FPGA loads. The pins' levels
    // at the start are no step.
    doing = "at rest";
    repeat (20) @(posedge clk);
    doing = "slowly down, then up";
    repeat (24) turn(1'b0, 20);
    repeat (60) turn(1'b1, 20);
    doing = "at full speed";
    repeat (300) turn(1'b1, 2);
    repeat (700) turn(1'b0, 2);
    doing = "with bounces";
    way = 1'b1;
    repeat (400) begin
      if ($urandom(seed) % 20 == 0) way = !way;
      turn(way, 2 + $urandom(seed) % 3);
      repeat ($urandom(seed) % 4) begin
        turn(!way, 2 + $urandom(seed) % 2);
        turn(way, 2 + $urandom(seed) % 2);
      end
    end
    doing = "back and forth";
    repeat (2000) turn($urandom(seed) % 2 == 0, 2 + $urandom(seed) % 4);

    for (i = 0; i < 24; i = i + 1) begin
      // Reset in each place of the knob, in the middle of a step too.
      doing = "before a reset";
      repeat (9) turn(1'b1, 3);
      repeat (i % 5) turn(i % 2 == 0, 3);
      repeat (10) @(posedge clk);
      doing = "reset";
      reset <= 1'b1;
      @(posedge clk);
      #1;
      expected.delete();
      since = 0;
      total = 0;
      last_up = 1'b0;
      // The knob may turn meanwhile: that's no step.
      for (j = 0; j < 3 + i; j = j + 1) begin
        @(negedge clk);
        if (step !== 1'b0 || up !== 1'b0)
          $error("%s: step is %b and up %b, expected 0", doing, step, up);
        @(posedge clk) place <= place + 1;
      end
      reset <= 1'b0;
      doing = "after a reset";
      repeat (10) @(posedge clk);
      repeat (9) turn(i % 3 != 0, 3);
    end
    repeat (10) @(posedge clk);
    if (steps_up < 30 || steps_down < 30)
      $error("too few steps to tell: %0d up, %0d down", steps_up, steps_down);
    $display("%0d steps up, %0d down", steps_up, steps_down);
    $finish;
  end
endmodule
