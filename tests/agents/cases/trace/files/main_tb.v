`timescale 1ns / 1ns
module main_tb;
  reg clk = 1'b0;
  wire link_valid;
  wire [7:0] link_data;
  main dut (.clk(clk), .link_valid(link_valid), .link_data(link_data));
  always #10 clk = ~clk;
  initial begin
    $dumpvars(0, main_tb);
    #400000;
    $finish;
  end
endmodule
