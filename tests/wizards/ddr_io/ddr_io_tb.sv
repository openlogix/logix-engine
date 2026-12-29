// Tests the DDR I/O Wizard's module: every bit is on its pin, or read from
// it, on the right half of the right clk cycle.
//
// Macros (cases.json): PINS; DELAY, the clk cycles the module's comment
// gives; IS_INPUT, for a module that reads the pins.
`timescale 1ns / 1ps

module ddr_io_tb;
  localparam integer W = `PINS;
  localparam integer Cycles = 400;

  reg clk = 1'b0;
  always #5 clk = !clk;  // Rises at 5, 15, 25...
  reg reset = 1'b0;
  integer cycle = 0;  // The rising edges so far
  always @(posedge clk) cycle <= cycle + 1;

  // What each cycle's bits should be, by the number of the edge that takes
  // or reads them.
  reg [W-1:0] rise_at[0:Cycles+15];
  reg [W-1:0] fall_at[0:Cycles+15];
  integer k;
  initial begin
    for (k = 0; k < Cycles + 16; k = k + 1) begin
      rise_at[k] = {W{1'b0}};
      fall_at[k] = {W{1'b0}};
    end
  end
  integer checks = 0;
  integer seed = 7;

  task check(input [W-1:0] got, input [W-1:0] want, input [8*10-1:0] what);
    begin
      checks = checks + 1;
      if (got !== want) begin
        $error("%0s in cycle %0d: got %h, expected %h", what, cycle, got, want);
      end
    end
  endtask

`ifdef IS_INPUT
  reg  [W-1:0] pins = {W{1'b0}};
  wire [W-1:0] pins_wire = pins;  // An inout port (iCE40) takes only a wire
  wire [W-1:0] rise_data;
  wire [W-1:0] fall_data;
  ddr_input ddr_i (
      .clk      (clk),
      .reset    (reset),
      .pins     (pins_wire),
      .rise_data(rise_data),
      .fall_data(fall_data)
  );

  integer n;
  initial begin
    #1 check(rise_data, {W{1'b0}}, "start");
    check(fall_data, {W{1'b0}}, "start");
    for (n = 1; n <= Cycles; n = n + 1) begin
      // The pins change a quarter of a cycle before each edge.
      if (n > 1) @(negedge clk);
      #2.5 pins = $random(seed);
      reset = n > 200 && n < 220;
      if (n % 7 == 0) pins = {W{1'b1}};
      rise_at[n] = pins;
      #5 pins = $random(seed);
      if (n % 7 == 0) pins = {W{1'b0}};
      fall_at[n] = pins;
    end
    if (checks < 2 * Cycles - 10) $error("only %0d checks", checks);
    $display("%0d checks", checks);
    $finish;
  end
  // After edge n, the pair read from edge n - DELAY.
  always @(negedge clk) begin
    if (cycle > 201 && cycle < 220) begin
      check(rise_data, {W{1'b0}}, "reset");
      check(fall_data, {W{1'b0}}, "reset");
    end else if (cycle > `DELAY && cycle != 201 && cycle != 220) begin
      check(rise_data, rise_at[cycle-`DELAY], "rise_data");
      check(fall_data, fall_at[cycle-`DELAY], "fall_data");
    end
  end
`else
  reg  [W-1:0] rise_data = {W{1'b0}};
  reg  [W-1:0] fall_data = {W{1'b0}};
  wire [W-1:0] pins;
  ddr_output ddr_i (
      .clk      (clk),
      .reset    (reset),
      .rise_data(rise_data),
      .fall_data(fall_data),
      .pins     (pins)
  );

  // Random bits, then clk itself, then bits with a reset.
  integer n;
  initial begin
    for (n = 1; n <= Cycles; n = n + 1) begin
      @(negedge clk);
      reset = n > 300 && n < 320;
      rise_data = $random(seed);
      fall_data = $random(seed);
      if (n > 200 && n <= 300) begin
        rise_data = {W{1'b1}};
        fall_data = {W{1'b0}};
      end
      // Taken on the next rising edge.
      rise_at[cycle+1] = reset ? {W{1'b0}} : rise_data;
      fall_at[cycle+1] = reset ? {W{1'b0}} : fall_data;
    end
    if (checks < 2 * Cycles - 20) $error("only %0d checks", checks);
    $display("%0d checks", checks);
    $finish;
  end
  // The pair taken on edge n starts on the pins on edge n + DELAY.
  always @(posedge clk) #2.5 check(pins, cycle > `DELAY ? rise_at[cycle-`DELAY] : {W{1'b0}}, "clk = 1");
  always @(negedge clk) #2.5 check(pins, cycle > `DELAY ? fall_at[cycle-`DELAY] : {W{1'b0}}, "clk = 0");

  // The pins change only with clk, once at most, or a clock sent out has
  // extra edges.
  realtime last = -1.0;
  always @(pins) begin
    if ($realtime > 0.0) begin
      if ($realtime == last) $error("the pins changed twice at %0t", $realtime);
      if (($rtoi($realtime * 1000.0) % 5000) != 0) $error("the pins changed at %0t, between clk's edges", $realtime);
      last = $realtime;
    end
  end
`endif
endmodule
