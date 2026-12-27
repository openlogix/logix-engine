`timescale 1ns / 1ns
// Checks that the rainbow starts red and moves toward green.
module rainbow_tb;
  reg clk = 1'b0;
  wire [7:0] red, green, blue;

  rainbow #(.SPEED(4096)) dut (.clk(clk), .red(red), .green(green), .blue(blue));

  always #41 clk = ~clk;

  initial begin
    repeat (3) @(negedge clk);
    if (red < 8'd250) $fatal(1, "It doesn't start red: %0d", red);
    repeat (2048) @(negedge clk);
    if (green < 8'd100) $fatal(1, "It doesn't move to green: %0d", green);
    $finish;
  end
endmodule
