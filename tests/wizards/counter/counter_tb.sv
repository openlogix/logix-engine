// Tests the Counter Wizard's module against a count kept in whole numbers.
//
// Macros (cases.json): MODULUS, how many values it counts, or MODULUS_BITS
// when an input says it; DOWN, UP_DOWN or BOUNCE, its direction (up without
// one), and LOWEST, where a bounce turns; HAS_ENABLE and HAS_LOAD, when it has
// these inputs; SET_MODULUS and SET_LOWEST, when the instantiation sets them.
`timescale 1ns / 1ps

module counter_tb;
`ifdef MODULUS_BITS
  localparam integer Bits = `MODULUS_BITS;
  reg [63:0] modulus = 64'd10;
`else
  localparam integer Bits = $clog2(`MODULUS);
  wire [63:0] modulus = `MODULUS;
`endif

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg enable = 1'b1;
  reg load = 1'b0;
  reg [Bits-1:0] load_value = 0;
  reg go_down = 1'b0;  // The direction, where an input picks it
  wire [Bits-1:0] count;

`ifdef BOUNCE
  wire down;
`else
  wire wrap;
`endif

  counter
`ifdef SET_MODULUS
  #(
      .MODULUS(`MODULUS)
`ifdef SET_LOWEST
      , .LOWEST(`LOWEST)
`endif
  )
`endif
  dut (
`ifdef MODULUS_BITS
      .modulus(modulus[Bits-1:0]),
`endif
`ifdef HAS_ENABLE
      .enable(enable),
`endif
`ifdef HAS_LOAD
      .load(load),
      .load_value(load_value),
`endif
`ifdef BOUNCE
      .down(down),
`else
`ifdef UP_DOWN
      .down(go_down),
`endif
      .wrap(wrap),
`endif
      .clk(clk),
      .reset(reset),
      .count(count)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The count it must have ----

  reg [63:0] want = 64'd0;
  reg want_down = 1'b0;  // For a bounce, 1 on its way down
  integer turns = 0;  // Wraps, or a bounce's turns
  wire [63:0] top = modulus - 64'd1;

`ifdef BOUNCE
  localparam [63:0] Rest = `LOWEST;
`else
  localparam [63:0] Rest = 64'd0;
`ifdef DOWN
  wire downward = 1'b1;
`elsif UP_DOWN
  wire downward = go_down;
`else
  wire downward = 1'b0;
`endif
  // 1 when a step taken now wraps around. An up counter also wraps when its
  // modulus fell to the count or below.
  wire want_wrap = enable && (downward ? want == 0 : want >= top);
`endif

  always @(posedge clk) begin
    if (reset) begin
      want = Rest;
      want_down = 1'b0;
    end else if (load) begin
      want = {{64 - Bits{1'b0}}, load_value};
      want_down = want >= top && want > Rest;
    end else if (enable) begin
`ifdef BOUNCE
      // It turns down at the top, but not before it's above the lowest value.
      want = want_down ? want - 64'd1 : want + 64'd1;
      if (want_down ? want == Rest : want >= top && want > Rest) begin
        want_down = !want_down;
        turns = turns + 1;
      end
`else
      if (want_wrap) turns = turns + 1;
      if (downward) want = want == 0 ? top : want - 64'd1;
      else want = want >= top ? 64'd0 : want + 64'd1;
`endif
    end
  end

  always @(negedge clk) begin
    if ({{64 - Bits{1'b0}}, count} !== want)
      $error("%s: count is %0d, expected %0d", step, count, want);
`ifdef BOUNCE
    if (down !== want_down)
      $error("%s: down is %b at %0d, expected %b", step, down, count, want_down);
`else
    // wrap ignores load and reset, as the Wizard says, so it's 1 at the last
    // value even in a cycle that takes no step.
    if (wrap !== want_wrap)
      $error("%s: wrap is %b at %0d, expected %b", step, wrap, count, want_wrap);
`endif
  end

  // Changes the inputs at random, for `cycles` cycles.
  task work(input integer cycles);
    begin
      repeat (cycles) begin
        @(posedge clk);
`ifdef HAS_ENABLE
        enable <= $urandom(seed) % 4 != 0;
`endif
`ifdef UP_DOWN
        // Mostly the same way, so that it gets around.
        if ($urandom(seed) % 40 == 0) go_down <= !go_down;
`endif
`ifdef HAS_LOAD
        load <= $urandom(seed) % 25 == 0;
        // Near the ends more often than not.
        case ($urandom(seed) % 4)
          0: load_value <= 0;
          1: load_value <= top[Bits-1:0];
          2: load_value <= top > 2 ? top[Bits-1:0] - 2'd2 : 0;
          default: load_value <= $urandom(seed) % modulus;
        endcase
`endif
`ifdef MODULUS_BITS
        if ($urandom(seed) % 60 == 0) begin
`ifdef BOUNCE
          modulus <= 2 + $urandom(seed) % ((1 << Bits) - 2);
`else
          modulus <= 1 + $urandom(seed) % ((1 << Bits) - 1);
`endif
          // load_value must fit the new one too.
          load <= 1'b0;
          load_value <= 0;
        end
`endif
      end
      @(posedge clk);
      enable <= 1'b1;
      load   <= 1'b0;
    end
  endtask

  integer n;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, counter_tb);
    // Without a reset first, from the values the FPGA loads.
    step = "counting";
    repeat (modulus > 1000 ? 1000 : 3 * modulus + 5) @(posedge clk);
`ifdef MODULUS_BITS
    step = "the largest modulus";
    modulus <= (1 << Bits) - 1;
    repeat (3 << Bits) @(posedge clk);
    step = "the smallest modulus";
`ifdef BOUNCE
    modulus <= 2;
`else
    modulus <= 1;
`endif
    repeat (3 << Bits) @(posedge clk);
    step = "a modulus";
    modulus <= 6;
    repeat (3 << Bits) @(posedge clk);
`endif
    step = "random inputs";
    work(6000);
    step = "reset at random moments";
    for (n = 0; n < 40; n = n + 1) begin
      work(1 + $urandom(seed) % 30);
      reset  <= 1'b1;
      // Reset comes before the other inputs.
      enable <= 1'b1;
`ifdef HAS_LOAD
      load <= n % 2 == 0;
`endif
      load_value <= top[Bits-1:0];
      repeat (1 + n % 3) @(posedge clk);
      reset <= 1'b0;
      load  <= 1'b0;
    end
    repeat (3) @(posedge clk);
    if (turns < 10) $error("it wrapped or turned only %0d times", turns);
    $display("%0d wraps or turns", turns);
    $finish;
  end
endmodule
