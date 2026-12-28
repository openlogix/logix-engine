// Tests the FIFO Dual-Clock Wizard's module: every word written comes out
// once, in order, whatever the two clocks.
//
// Macros (cases.json): WIDTH and DEPTH, the size the module must have;
// SET_WIDTH and SET_DEPTH, when the instantiation sets its parameter.
//
// What it can't show: a simulation has no metastability (a flip-flop that
// catches a signal while it changes), so it checks the logic of the clock
// crossing, not its safety on a real FPGA.
`timescale 1ns / 1ps

module fifo_dual_clock_tb;
  localparam integer Width = `WIDTH;
  localparam integer Depth = `DEPTH;
  // The memory's words, and the one that read_data holds.
  localparam integer Capacity = Depth + 1;
  // With both sides idle this many write_clk cycles, a wait has failed.
  localparam integer Stuck = 500;

  // ---- The clocks: any two periods, the read clock starting later ----

  real write_period = 10.0;
  real read_period = 17.0;
  real read_phase = 0.0;
  reg clocks_on = 1'b0;
  reg write_clk = 1'b0;
  reg read_clk = 1'b0;

  always begin
    wait (clocks_on);
    while (clocks_on) begin
      #(write_period / 2) write_clk = 1'b1;
      #(write_period / 2) write_clk = 1'b0;
    end
  end

  always begin
    wait (clocks_on);
    #(read_phase);
    while (clocks_on) begin
      #(read_period / 2) read_clk = 1'b1;
      #(read_period / 2) read_clk = 1'b0;
    end
  end

  // ---- The module ----

  reg write_reset = 1'b0;
  reg [Width-1:0] write_data = 0;
  reg write = 1'b0;
  wire full;
  reg read_reset = 1'b0;
  wire [Width-1:0] read_data;
  wire empty;
  reg read = 1'b0;

  fifo_dual_clock
`ifdef SET_WIDTH
`ifdef SET_DEPTH
  #(.WIDTH(Width), .DEPTH(Depth))
`else
  #(.WIDTH(Width))
`endif
`else
`ifdef SET_DEPTH
  #(.DEPTH(Depth))
`endif
`endif
  dut (
      .write_clk  (write_clk),
      .write_reset(write_reset),
      .write_data (write_data),
      .write      (write),
      .full       (full),
      .read_clk   (read_clk),
      .read_reset (read_reset),
      .read_data  (read_data),
      .empty      (empty),
      .read       (read)
  );

  // ---- The two sides: random writes and reads, checked ----

  // The step, for messages.
  string step = "start";
  // How often each side writes or reads, in percent of its cycles, and the
  // counts at which it stops.
  integer write_percent = 0;
  integer read_percent = 0;
  integer write_limit = 0;
  integer read_limit = 0;
  // The words taken in and given out since the start, and the writes and
  // reads that the module had to ignore.
  integer written = 0;
  integer taken = 0;
  integer writes_ignored = 0;
  integer reads_ignored = 0;
  // The words in the FIFO, the oldest first.
  reg [Width-1:0] expected[$];
  // Fixed seeds, so every run is the same.
  integer write_seed = 1;
  integer read_seed = 2;

  // Each side looks at the module's outputs at its clock's rising edge, as
  // a design does, before the edge changes them.
  always @(posedge write_clk) begin
    if (full !== 1'b0 && full !== 1'b1) $error("%s: full is %b", step, full);
    if (write && !write_reset) begin
      if (full === 1'b0) begin
        expected.push_back(write_data);
        written = written + 1;
        if (expected.size() > Capacity)
          $error("%s: it took %0d words, more than its %0d", step, expected.size(), Capacity);
      end else writes_ignored = writes_ignored + 1;
    end
    write <= $unsigned($random(write_seed)) % 100 < write_percent && written < write_limit;
    write_data <= $random(write_seed);
  end

  // First-word fall-through: read_data is the oldest word in every cycle
  // that empty is 0, before read takes it.
  always @(posedge read_clk) begin
    if (empty !== 1'b0 && empty !== 1'b1) $error("%s: empty is %b", step, empty);
    if (!read_reset) begin
      if (empty === 1'b0) begin
        if (expected.size() == 0) $error("%s: empty is 0 with no words in it", step);
        else if (read_data !== expected[0])
          $error("%s: word %0d is %h, expected %h (it must show while empty is 0, before read)",
                 step, taken, read_data, expected[0]);
        if (read) begin
          if (expected.size() != 0) void'(expected.pop_front());
          taken = taken + 1;
        end
      end else if (read) reads_ignored = reads_ignored + 1;
    end
    read <= $unsigned($random(read_seed)) % 100 < read_percent && taken < read_limit;
  end

  // ---- The steps ----

  // Waits until `written` and `taken` reach these counts, or fails.
  task wait_for(input integer write_count, input integer read_count);
    integer idle, moved;
    begin
      idle = 0;
      while (written < write_count || taken < read_count) begin
        moved = written + taken;
        @(negedge write_clk);
        idle = written + taken == moved ? idle + 1 : 0;
        if (idle > Stuck)
          $fatal(1, "%s: stuck with %0d words written (of %0d) and %0d read (of %0d)", step, written,
                 write_count, taken, read_count);
      end
    end
  endtask

  // Time for every position to cross to the other side.
  task settle;
    begin
      repeat (10) @(negedge write_clk);
      repeat (10) @(negedge read_clk);
      repeat (10) @(negedge write_clk);
    end
  endtask

  // Takes every word out, then reads on: nothing more may come.
  task drain;
    integer ignored;
    begin
      write_percent = 0;
      settle;
      read_percent = 100;
      read_limit = written + 1;
      wait_for(written, written);
      ignored = reads_ignored;
      settle;
      if (reads_ignored == ignored) $error("%s: no read while empty was tried", step);
      if (taken != written) $error("%s: %0d words came out of %0d", step, taken, written);
      if (empty !== 1'b1) $error("%s: empty is %b after the last word", step, empty);
      if (full !== 1'b0) $error("%s: full is %b after the last word", step, full);
      read_percent = 0;
      settle;
    end
  endtask

  // Both resets at 1 together for two cycles of the slower clock, with no
  // write or read, as the module's description says.
  task reset_both;
    begin
      @(posedge write_clk) write_reset <= 1'b1;
      @(posedge read_clk) read_reset <= 1'b1;
      if (write_period > read_period) repeat (2) @(posedge write_clk);
      else repeat (2) @(posedge read_clk);
      @(negedge write_clk);
      if (full !== 1'b0) $error("%s: full is %b while reset", step, full);
      if (empty !== 1'b1) $error("%s: empty is %b while reset", step, empty);
      expected.delete();
      taken = written;
      @(posedge write_clk) write_reset <= 1'b0;
      @(posedge read_clk) read_reset <= 1'b0;
    end
  endtask

  // All the steps, with the clocks as they're set.
  task run;
    integer start, ignored;
    string  clocks;
    begin
      $sformat(clocks, "clocks %0.0f/%0.0f ns, phase %0.2f ns", write_period, read_period,
               read_phase);
      clocks_on = 1'b1;

      step = {clocks, ", fill"};
      start = written;
      ignored = writes_ignored;
      write_percent = 100;
      write_limit = start + Capacity + 1;
      wait_for(start + Capacity, 0);
      settle;
      if (written != start + Capacity)
        $error("%s: it took %0d words, expected %0d", step, written - start, Capacity);
      if (full !== 1'b1) $error("%s: full is %b", step, full);
      if (writes_ignored == ignored) $error("%s: no write while full was tried", step);
      write_percent = 0;

      step = {clocks, ", drain partway"};
      settle;
      read_percent = 100;
      read_limit = taken + Capacity / 2;
      wait_for(0, read_limit);
      settle;
      if (full !== 1'b0) $error("%s: full is %b with room in it", step, full);

      // Both sides, each at a rate that changes now and then, a pause (0)
      // included. The positions count to 2 x DEPTH, so they wrap at least
      // three times.
      step = {clocks, ", both sides"};
      start = written;
      write_limit = start + 6 * Depth + 200;
      read_limit = write_limit;
      while (written < write_limit) begin
        write_percent = 25 * ($unsigned($random(write_seed)) % 5);
        read_percent  = 25 * ($unsigned($random(read_seed)) % 5);
        repeat (40) @(negedge write_clk);
      end

      step = {clocks, ", drain"};
      drain;

      step = {clocks, ", reset while full"};
      write_percent = 100;
      write_limit = written + Capacity;
      wait_for(write_limit, 0);
      settle;
      if (empty !== 1'b0) $error("%s: empty is %b with words inside", step, empty);
      if (full !== 1'b1) $error("%s: full is %b before the reset", step, full);
      write_percent = 0;
      reset_both;
      settle;
      if (empty !== 1'b1) $error("%s: empty is %b", step, empty);
      if (full !== 1'b0) $error("%s: full is %b", step, full);

      step = {clocks, ", after reset"};
      write_percent = 100;
      read_percent = 100;
      write_limit = written + 2 * Depth;
      read_limit = write_limit;
      wait_for(write_limit, 0);
      drain;

      clocks_on = 1'b0;
      #100;
    end
  endtask

  // The clock pairs: a faster write side, a faster read side, and the same
  // speed, where the phase never drifts. The first run starts without a
  // reset, from the values the FPGA loads.
  integer pair, quarter;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, fifo_dual_clock_tb);
    for (pair = 0; pair < 3; pair = pair + 1) begin
      for (quarter = 0; quarter < 4; quarter = quarter + 1) begin
        write_period = pair == 1 ? 17.0 : 10.0;
        read_period  = pair == 0 ? 17.0 : 10.0;
        read_phase   = read_period * quarter / 4;
        run;
      end
    end
    $display("%0d words written, %0d writes and %0d reads ignored", written, writes_ignored,
             reads_ignored);
    $finish;
  end
endmodule
