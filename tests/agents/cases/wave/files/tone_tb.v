`timescale 1ns / 1ps
module tone_tb;
  reg clk = 0;
  wire signed [7:0] sample;
  reg signed [7:0] last = 0;
  integer errors = 0;
  tone dut (.clk(clk), .step(4'd3), .sample(sample));
  always #42 clk = ~clk;
  always @(negedge clk) begin
    if (sample - last > 4 || last - sample > 4) errors = errors + 1;
    last = sample;
  end
  initial begin
    $dumpvars(0, tone_tb);
    repeat (1100) @(posedge clk);
    if (errors != 0) $error("The sine wave isn't smooth.");
    $finish;
  end
endmodule
