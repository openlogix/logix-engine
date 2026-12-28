// Tests the Random Number Wizard's module: that it gives the numbers of its
// seed's sequence, each when it's asked for, and the same ones after a reset.
// With a seed from noise, that the numbers follow each other as they must, and
// are others after a reset.
//
// Macros (cases.json): BITS, a number's bits; SEED, the seed; SEED_INPUT, when
// an input gives it (SEED is the first one); SEED_NOISE, when it comes from
// noise; SET_PARAMETERS, when the instantiation sets the bits and the seed.
`timescale 1ns / 1ps

module random_tb;
  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg next = 1'b0;
  wire [`BITS-1:0] number;
`ifdef SEED_NOISE
  wire seeded;
`else
  reg [15:0] seed_now = `SEED;
`endif

  random
`ifdef SET_PARAMETERS
  #(.BITS(`BITS), .SEED(`SEED))
`endif
  dut (
`ifdef SEED_INPUT
      .seed(seed_now),
`endif
`ifdef SEED_NOISE
      .seeded(seeded),
`endif
      .clk(clk),
      .reset(reset),
      .next(next),
      .number(number)
  );

  // The step, for messages, and a fixed seed for the test's own choices, so
  // every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The generator: Marsaglia's xorshift32 ----

  function automatic [31:0] follow(input [31:0] x);
    begin
      x = x ^ (x << 13);
      x = x ^ (x >> 17);
      x = x ^ (x << 5);
      follow = x;
    end
  endfunction

  // The first state of a seed: five rounds of mixing, each with a step of the
  // generator.
  function automatic [31:0] start_of(input [15:0] from);
    reg [31:0] x;
    integer r;
    integer b;
    begin
      x = {16'h9e37, from};
      for (r = 0; r < 5; r = r + 1) begin
        // Bit b of the top half flips where bits b - 5 and b - 11 of the bottom
        // half, going around, are both 1.
        for (b = 0; b < 16; b = b + 1)
          if (x[(b+11)%16] && x[(b+5)%16]) x[16+b] = !x[16+b];
        x = follow(x);
      end
      start_of = x;
    end
  endfunction

  integer changes = 0;  // Numbers asked for
  reg check = 1'b1;

`ifndef SEED_NOISE
  // ---- The number it must give ----

`ifdef SEED_INPUT
  localparam integer FirstAfterStart = 7;  // The cycles until the first number
  localparam integer FirstAfterReset = 6;
`else
  localparam integer FirstAfterStart = 1;
  localparam integer FirstAfterReset = 0;  // It's there during the reset
`endif
  reg [31:0] state = 0;
  integer wait_first = FirstAfterStart;
  reg taken = 1'b0;  // 1 once the start took the seed
  always @(posedge clk) begin
    if (reset || !taken) state = start_of(seed_now);
    else if (next && wait_first == 0) begin
      state   = follow(state);
      changes = changes + 1;
    end
    if (reset) wait_first = FirstAfterReset;
    else if (wait_first != 0) wait_first = wait_first - 1;
    taken = 1'b1;
  end
  wire [31:0] want = wait_first == 0 && taken ? state >> (32 - `BITS) : 32'd0;
  always @(negedge clk)
    if (number !== want[`BITS-1:0])
      $error("%s: number is %h, expected %h (seed %0d)", step, number, want[`BITS-1:0], seed_now);
`else
  // ---- What it must do with a seed from noise ----

  reg last_seeded = 1'b0;
  reg last_next = 1'b0;
  reg [`BITS-1:0] last_number = 0;
  integer equal = 0;  // Numbers equal to the one before
  always @(posedge clk) last_next = next;
  always @(negedge clk) begin
    if (!seeded) begin
      if (number !== 0) $error("%s: number is %h before it's seeded", step, number);
      if (last_seeded && !reset) $error("%s: seeded went back to 0", step);
    end else if (seeded !== 1'b1 || (^number) === 1'bx) begin
      $error("%s: seeded is %b, number %h", step, seeded, number);
    end else if (last_seeded) begin
      if (!last_next) begin
        if (number !== last_number)
          $error("%s: number went from %h to %h by itself", step, last_number, number);
      end else begin
        changes = changes + 1;
        if (number === last_number) equal = equal + 1;
        // Only with every bit of the generator in the number can the next one
        // be told.
        if (`BITS == 32 && number !== follow(last_number))
          $error("%s: %h follows %h, expected %h", step, number, last_number, follow(last_number));
      end
    end
    last_seeded = seeded;
    last_number = number;
  end

  task wait_seeded;
    integer waited;
    begin
      waited = 0;
      while (!seeded) begin
        @(negedge clk);
        waited = waited + 1;
        if (waited > 20000) $fatal(1, "%s: it's never seeded", step);
      end
    end
  endtask
  reg [`BITS-1:0] firsts[$];
`endif

  integer ones = 0;
  integer total = 0;
  integer b;
  always @(negedge clk)
    if (next && !reset && changes != 0) begin
      total = total + `BITS;
      for (b = 0; b < `BITS; b = b + 1) if (number[b]) ones = ones + 1;
    end

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, random_tb);
`ifdef SEED_NOISE
    step = "waiting for the seed";
    next <= 1'b1;  // Ignored until then
    wait_seeded();
    step = "a number every cycle";
    repeat (2000) @(posedge clk);
    step = "numbers now and then";
    repeat (2000) @(posedge clk) next <= $urandom(seed) % 3 == 0;
    for (i = 0; i < 8; i = i + 1) begin
      step = "reset";
      next  <= 1'b0;
      reset <= 1'b1;
      repeat (1 + i % 3) @(posedge clk);
      @(negedge clk);
      if (seeded !== 1'b0) $error("%s: seeded is %b during a reset", step, seeded);
      @(posedge clk) reset <= 1'b0;
      // Another reset, before it's seeded.
      if (i % 2 == 0) begin
        repeat (100) @(posedge clk);
        reset <= 1'b1;
        @(posedge clk) reset <= 1'b0;
      end
      @(negedge clk);
      wait_seeded();
      firsts.push_back(number);
      for (integer k = 0; k < i; k = k + 1)
        if (firsts[k] == firsts[i])
          $error("%s: the first number is %h again", step, firsts[i]);
    end
    // About one in 2 ** BITS, by chance.
    if (equal > 5) $error("%0d numbers are equal to the one before", equal);
`else
    // Without a reset first, from the values the FPGA loads.
    step = "a number every cycle";
    next <= 1'b1;
    repeat (4000) @(posedge clk);
    step = "numbers now and then";
    repeat (4000) @(posedge clk) next <= $urandom(seed) % 3 == 0;
    step = "reset at random moments";
    for (i = 0; i < 60; i = i + 1) begin
      reset <= 1'b1;
      repeat (1 + i % 3) begin
`ifdef SEED_INPUT
        // The seed in the reset's last cycle is the one that counts.
        seed_now <= i < 4 ? i : $urandom(seed);
`endif
        @(posedge clk);
      end
      reset <= 1'b0;
      repeat (1 + $urandom(seed) % 25) begin
        @(posedge clk);
        next <= $urandom(seed) % 2;
`ifdef SEED_INPUT
        // It isn't read now. (The test's own model reads it with reset.)
        seed_now <= $urandom(seed);
`endif
      end
    end
`endif
    @(posedge clk);
    // As many 1s as 0s, within a few percent.
    if (total < 2000 || ones * 100 < total * 45 || ones * 100 > total * 55)
      $error("%0d of %0d bits are 1", ones, total);
    if (changes < 2000) $error("only %0d numbers", changes);
    $display("%0d numbers, %0d of %0d bits are 1", changes, ones, total);
    $finish;
  end
endmodule
