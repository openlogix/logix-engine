// Tests the FIFO Wizard's module: every word written comes out once, in
// order, and full and empty are right in every cycle.
//
// Macros (cases.json): WIDTH and DEPTH, the size the module must have;
// SET_WIDTH and SET_DEPTH, when the instantiation sets its parameter.
`timescale 1ns / 1ps

module fifo_tb;
  localparam integer Width = `WIDTH;
  localparam integer Depth = `DEPTH;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [Width-1:0] write_data = 0;
  reg write = 1'b0;
  wire full;
  wire [Width-1:0] read_data;
  wire empty;
  reg read = 1'b0;

  fifo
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
      .clk       (clk),
      .reset     (reset),
      .write_data(write_data),
      .write     (write),
      .full      (full),
      .read_data (read_data),
      .empty     (empty),
      .read      (read)
  );

  // ---- Random writes and reads, checked in every cycle ----

  // The step, for messages.
  string step = "start";
  // How often it writes and reads, in percent of the cycles.
  integer write_percent = 0;
  integer read_percent = 0;
  // The words taken in and given out, and the writes and reads that the
  // module had to ignore.
  integer written = 0;
  integer taken = 0;
  integer writes_ignored = 0;
  integer reads_ignored = 0;
  // The words in the FIFO, the oldest first.
  reg [Width-1:0] expected[$];
  // 1 when the last cycle stored a word, which shows a cycle later.
  reg stored = 1'b0;
  // A fixed seed, so every run is the same.
  integer seed = 1;
  // What this cycle must show, and does.
  reg want_full, want_empty, put, take;

  // It looks at the module's outputs at the rising edge, as a design does,
  // before the edge changes them.
  always @(posedge clk) begin
    want_full  = expected.size() == Depth;
    want_empty = expected.size() == (stored ? 1 : 0);
    if (full !== want_full)
      $error("%s: full is %b with %0d words of %0d", step, full, expected.size(), Depth);
    if (empty !== want_empty)
      $error("%s: empty is %b with %0d words, the last one stored %0s", step, empty,
             expected.size(), stored ? "just now" : "earlier");
    if (!want_empty && read_data !== expected[0])
      $error("%s: word %0d is %h, expected %h (it must show while empty is 0, before read)", step,
             taken, read_data, expected[0]);
    put  = write && !want_full && !reset;
    take = read && !want_empty && !reset;
    if (write && want_full && !reset) writes_ignored = writes_ignored + 1;
    if (read && want_empty && !reset) reads_ignored = reads_ignored + 1;
    if (take) begin
      void'(expected.pop_front());
      taken = taken + 1;
    end
    if (put) begin
      expected.push_back(write_data);
      written = written + 1;
    end
    stored = put;
    if (reset) expected.delete();
    write <= $unsigned($random(seed)) % 100 < write_percent;
    read <= $unsigned($random(seed)) % 100 < read_percent;
    write_data <= $random(seed);
  end

  // ---- The steps ----

  task cycles(input integer count);
    repeat (count) @(negedge clk);
  endtask

  task rates(input integer to_write, input integer to_read);
    begin
      write_percent = to_write;
      read_percent  = to_read;
    end
  endtask

  integer i, before_words, before_ignored;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, fifo_tb);

    // The first round starts without a reset, from the values the FPGA
    // loads, and the second after one.
    for (i = 0; i < 2; i = i + 1) begin
      step = "fill, then write while full";
      before_ignored = writes_ignored;
      rates(100, 0);
      cycles(Depth + 10);
      if (writes_ignored == before_ignored) $error("%s: no write while full", step);

      step = "write and read while full";
      rates(100, 100);
      cycles(Depth + 10);

      step = "drain, then read while empty";
      before_ignored = reads_ignored;
      rates(0, 100);
      cycles(Depth + 10);
      if (reads_ignored == before_ignored) $error("%s: no read while empty", step);
      if (expected.size() != 0) $error("%s: %0d words left", step, expected.size());

      step = "write and read while empty";
      rates(100, 100);
      cycles(Depth + 10);

      // A word in and a word out in every cycle.
      step = "a read in every cycle";
      rates(100, 0);
      cycles(Depth / 2 + 2);
      rates(100, 100);
      cycles(4);
      before_words = taken;
      if (Depth > 2) begin
        cycles(3 * Depth);
        if (taken - before_words != 3 * Depth)
          $error("%s: %0d words in %0d cycles", step, taken - before_words, 3 * Depth);
      end

      // Rates that change now and then, a pause (0) included, until the
      // addresses have wrapped several times.
      step = "random writes and reads";
      before_words = written;
      while (written - before_words < 6 * Depth + 500) begin
        rates(25 * ($unsigned($random(seed)) % 5), 25 * ($unsigned($random(seed)) % 5));
        cycles(40);
      end

      // Writes and reads go on during the reset, and are ignored.
      step = "reset while full";
      rates(100, 0);
      cycles(Depth + 10);
      rates(100, 100);
      reset = 1'b1;
      cycles(3);
      reset = 1'b0;
      step = "after reset";
      cycles(2 * Depth);
      rates(0, 100);
      cycles(Depth + 10);
    end
    $display("%0d words written, %0d writes and %0d reads ignored", written, writes_ignored,
             reads_ignored);
    $finish;
  end
endmodule
