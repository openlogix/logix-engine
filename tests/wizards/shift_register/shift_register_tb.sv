// Tests the Shift Register Wizard's module against a queue of its bits.
//
// Macros (cases.json): BITS, the bits it holds; LSB_FIRST, when they move
// toward bit 0; HAS_SHIFT and HAS_LOAD, when it has these inputs; SET_BITS,
// when the instantiation sets the bits.
`timescale 1ns / 1ps

module shift_register_tb;
  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg shift = 1'b1;
  reg load = 1'b0;
  reg serial_in = 1'b1;
  reg [`BITS-1:0] data_in = 0;
  wire [`BITS-1:0] data;
  wire serial_out;

  shift_register
`ifdef SET_BITS
  #(.BITS(`BITS))
`endif
  dut (
`ifdef HAS_SHIFT
      .shift(shift),
`endif
`ifdef HAS_LOAD
      .load(load),
      .data_in(data_in),
`endif
      .clk(clk),
      .reset(reset),
      .serial_in(serial_in),
      .data(data),
      .serial_out(serial_out)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The bits it must hold, in the order they leave ----

  reg line[$];
  reg [`BITS-1:0] want;
  integer shifts = 0;
  integer i;
  // The bit of data that leaves after n others.
  function automatic integer spot(input integer n);
`ifdef LSB_FIRST
    spot = n;
`else
    spot = `BITS - 1 - n;
`endif
  endfunction

  always @(posedge clk) begin
    if (reset) for (i = 0; i < `BITS; i = i + 1) line[i] = 1'b0;
    else if (load) for (i = 0; i < `BITS; i = i + 1) line[i] = data_in[spot(i)];
    else if (shift) begin
      void'(line.pop_front());
      line.push_back(serial_in);
      shifts = shifts + 1;
    end
  end
  always @(negedge clk) begin
    for (i = 0; i < `BITS; i = i + 1) want[spot(i)] = line[i];
    if (data !== want) $error("%s: data is %h, expected %h", step, data, want);
    if (serial_out !== line[0])
      $error("%s: serial_out is %b, expected %b", step, serial_out, line[0]);
  end

  task work(input integer cycles);
    begin
      repeat (cycles) begin
        @(posedge clk);
        serial_in <= $urandom(seed);
`ifdef HAS_SHIFT
        shift <= $urandom(seed) % 4 != 0;
`endif
`ifdef HAS_LOAD
        // With shift and without it.
        load <= $urandom(seed) % 12 == 0;
        for (integer w = 0; w < `BITS; w = w + 1) data_in[w] <= $urandom(seed);
`endif
      end
    end
  endtask

  integer n;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, shift_register_tb);
    for (n = 0; n < `BITS; n = n + 1) line.push_back(1'b0);
    // Without a reset first, from the values the FPGA loads: a 1 goes through.
    step = "a single 1";
    @(posedge clk) serial_in <= 1'b0;
    repeat (`BITS + 3) @(posedge clk);
    step = "random bits";
    work(`BITS + 500);
    step = "reset at random moments";
    for (n = 0; n < 20; n = n + 1) begin
      work(1 + $urandom(seed) % 20);
      // Reset comes before the other inputs.
      reset <= 1'b1;
      shift <= 1'b1;
      serial_in <= 1'b1;
`ifdef HAS_LOAD
      load <= n % 2 == 0;
      data_in <= {`BITS{1'b1}};
`endif
      repeat (1 + n % 3) @(posedge clk);
      reset <= 1'b0;
      load  <= 1'b0;
    end
    repeat (3) @(posedge clk);
    $display("%0d shifts", shifts);
    $finish;
  end
endmodule
