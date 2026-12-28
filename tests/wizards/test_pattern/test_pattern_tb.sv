// Tests the Test Pattern Wizard's module: the generator's values, and the
// checker with good values, wrong ones and pauses.
//
// Macros (cases.json): BITS, a value's bits; TAPS, the bits whose XNOR is an
// LFSR's next bit (from the usual tables of the longest LFSRs), or none for a
// count; HAS_GENERATOR and HAS_CHECKER, the parts it has; TO_THE_LIMIT, to go
// past the most errors it counts.
`timescale 1ns / 1ps

module test_pattern_tb;
  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
`ifdef HAS_GENERATOR
  reg step = 1'b0;
  wire [`BITS-1:0] pattern;
`endif
`ifdef HAS_CHECKER
  reg check_valid = 1'b0;
  reg [`BITS-1:0] check_data = 0;
  wire checking;
  wire mismatch;
  wire [15:0] errors;
`endif

  test_pattern dut (
`ifdef HAS_GENERATOR
      .step(step),
      .pattern(pattern),
`endif
`ifdef HAS_CHECKER
      .check_valid(check_valid),
      .check_data(check_data),
      .checking(checking),
      .mismatch(mismatch),
      .errors(errors),
`endif
      .clk(clk),
      .reset(reset)
  );

  // The step of the test, for messages, and a fixed seed, so every run is the
  // same.
  string doing = "start";
  integer seed = 1;

  // The value after another one.
  function automatic [`BITS-1:0] follow(input [`BITS-1:0] v);
`ifdef TAPS
    follow = {v[`BITS-2:0], ~^(v & `TAPS)};
`else
    follow = v + 1'b1;
`endif
  endfunction

`ifdef HAS_GENERATOR
  // ---- The generator ----

  reg [`BITS-1:0] want = 0;
  always @(posedge clk)
    if (reset) want = 0;
    else if (step) want = follow(want);
  always @(negedge clk)
    if (pattern !== want) $error("%s: pattern is %h, expected %h", doing, pattern, want);

  // Goes through the whole pattern: each value comes once before the first one
  // comes back.
  task whole_pattern;
    reg seen[bit [15:0]];
    integer values;
    integer expected;
    begin
      expected = 1 << `BITS;
`ifdef TAPS
      expected = expected - 1;  // Every value but all 1s
      seen[{`BITS{1'b1}}] = 1'b1;
`endif
      values = 0;
      @(posedge clk) reset <= 1'b1;
      @(posedge clk);
      reset <= 1'b0;
      step  <= 1'b1;
      @(negedge clk);
      while (!seen.exists(pattern)) begin
        seen[pattern] = 1'b1;
        values = values + 1;
        @(negedge clk);
      end
      if (values != expected || pattern !== 0)
        $error("%s: %h comes back after %0d values, expected 0 after %0d", doing, pattern, values,
               expected);
      @(posedge clk) step <= 1'b0;
    end
  endtask
`endif

`ifdef HAS_CHECKER
  // ---- The checker ----

  reg want_checking = 1'b0;
  reg want_mismatch = 1'b0;
  integer want_errors = 0;
  reg [`BITS-1:0] previous = 0;
  // All 1s is never right for an LFSR, even as the first value.
`ifdef TAPS
  wire never = &check_data;
`else
  wire never = 1'b0;
`endif
  always @(posedge clk) begin
    want_mismatch = 1'b0;
    if (reset) begin
      want_checking = 1'b0;
      want_errors   = 0;
    end else if (check_valid) begin
      if (never || (want_checking && check_data != follow(previous))) begin
        want_mismatch = 1'b1;
        if (want_errors < 65535) want_errors = want_errors + 1;
      end
      want_checking = 1'b1;
      previous = check_data;
    end
  end
  always @(negedge clk)
    if (checking !== want_checking || mismatch !== want_mismatch || errors !== want_errors[15:0])
      $error("%s: checking, mismatch, errors are %b %b %0d, expected %b %b %0d", doing, checking,
             mismatch, errors, want_checking, want_mismatch, want_errors);

  // Sends `values` values of the pattern, with pauses. One in `one_in` of them
  // arrives wrong (none for 0).
  reg [`BITS-1:0] sent = 0;
  task send(input integer values, input integer one_in);
    begin
      repeat (values) begin
        // In a pause, check_data doesn't count.
        while ($urandom(seed) % 4 == 0) begin
          check_valid <= 1'b0;
          check_data  <= {$urandom(seed), $urandom(seed)};
          @(posedge clk);
        end
        sent = follow(sent);
        check_valid <= 1'b1;
        check_data  <= sent;
        if (one_in != 0 && $urandom(seed) % one_in == 0)
          check_data <= sent ^ ({{`BITS{1'b0}}, 1'b1} << ($urandom(seed) % `BITS));
        @(posedge clk);
      end
      check_valid <= 1'b0;
    end
  endtask

  // The errors so far must be this many.
  task expect_errors(input integer count);
    begin
      repeat (2) @(negedge clk);
      if (errors !== count[15:0]) $error("%s: errors is %0d, expected %0d", doing, errors, count);
      @(posedge clk);
    end
  endtask
`endif

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, test_pattern_tb);
    // Without a reset first, from the values the FPGA loads.
`ifdef HAS_GENERATOR
    doing = "values with pauses";
    repeat (1000) @(posedge clk) step <= $urandom(seed) % 3 != 0;
    @(posedge clk) step <= 1'b0;
    if (`BITS <= 16) begin
      doing = "the whole pattern";
      whole_pattern();
    end
`endif
`ifdef HAS_CHECKER
    doing = "good values";
    sent = {$urandom(seed), $urandom(seed)};
    // All 1s isn't a value of an LFSR's pattern.
    if (&sent) sent = 0;
    send(1000, 0);
    expect_errors(0);
    doing = "one wrong value";
    // It counts twice: itself, and the value after it.
    sent = follow(sent);
    check_valid <= 1'b1;
    check_data  <= ~sent;
    @(posedge clk);
    send(50, 0);
    expect_errors(2);
    doing = "wrong values now and then";
    send(2000, 10);
`ifdef TO_THE_LIMIT
    doing = "to the most errors it counts";
    check_valid <= 1'b1;
    repeat (70000) begin
      check_data <= ~follow(check_data);
      @(posedge clk);
    end
    check_valid <= 1'b0;
    expect_errors(65535);
`endif
`endif
`ifdef HAS_GENERATOR
`ifdef HAS_CHECKER
    // The generator's own values, a cycle late.
    doing = "the generator to the checker";
    @(posedge clk) reset <= 1'b1;
    @(posedge clk) reset <= 1'b0;
    repeat (2000) begin
      step <= $urandom(seed) % 2;
      @(posedge clk);
      #1;
      check_valid <= step;
      check_data  <= pattern;
    end
    @(posedge clk);
    check_valid <= 1'b0;
    expect_errors(0);
`endif
`endif
`ifdef HAS_CHECKER
    // A dead line: every value counts, but the first one, unless it's never
    // right.
    for (i = 0; i < 2; i = i + 1) begin
      doing = i == 0 ? "a line stuck at 0" : "a line stuck at 1";
      check_valid <= 1'b0;
      reset <= 1'b1;
      @(posedge clk);
      reset <= 1'b0;
      check_valid <= 1'b1;
      check_data <= {`BITS{i == 1}};
      repeat (100) @(posedge clk);
      check_valid <= 1'b0;
`ifdef TAPS
      expect_errors(i == 0 ? 99 : 100);
`else
      expect_errors(99);
`endif
    end
`endif
    doing = "reset at random moments";
    for (i = 0; i < 30; i = i + 1) begin
`ifdef HAS_GENERATOR
      step <= 1'b1;
`endif
`ifdef HAS_CHECKER
      send(1 + $urandom(seed) % 20, 3);
      // Reset comes before the other inputs.
      check_valid <= 1'b1;
      check_data  <= {$urandom(seed), $urandom(seed)};
`else
      repeat (1 + $urandom(seed) % 20) @(posedge clk);
`endif
      reset <= 1'b1;
      repeat (1 + i % 3) @(posedge clk);
      reset <= 1'b0;
`ifdef HAS_CHECKER
      check_valid <= 1'b0;
`endif
    end
    repeat (3) @(posedge clk);
    $finish;
  end
endmodule
