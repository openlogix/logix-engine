`timescale 1ns / 1ps
module adder_tb;
  reg clk = 0;
  wire [23:0] total;
  wire done;
  adder #(.LIMIT(24'd5000)) dut (.clk(clk), .step(8'd37), .total(total), .done(done));
  always #42 clk = ~clk;
  initial begin
    $dumpvars(0, adder_tb);
    repeat (100) @(posedge clk);
    if (!done) $error("done is %b, expected 1", done);
    $finish;
  end
endmodule
