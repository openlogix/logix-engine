// Tests the Reset Generator Wizard's module: its reset comes at the first
// clock edge, lasts for its cycles, and never comes back.
//
// Macros (cases.json): PERIOD, the cycles; SET_PERIOD, when the instantiation
// sets them.
`timescale 1ns / 1ps

module reset_gen_tb;
  reg clk = 1'b0;
  always #5 clk = ~clk;

  wire reset;

  reset_gen
`ifdef SET_PERIOD
  #(.PERIOD(`PERIOD))
`endif
  dut (
      .clk  (clk),
      .reset(reset)
  );

  integer edges = 0;
  always @(posedge clk) edges = edges + 1;

  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, reset_gen_tb);
    #1;
    if (reset !== 1'b0) $error("reset is %b before the first clock, expected 0", reset);
    // Long enough for its count to go around, if it did.
    repeat (5 * `PERIOD + 100) begin
      @(negedge clk);
      if (reset !== (edges <= `PERIOD))
        $error("reset is %b after %0d clock edges, expected %b", reset, edges, edges <= `PERIOD);
    end
    $finish;
  end
endmodule
