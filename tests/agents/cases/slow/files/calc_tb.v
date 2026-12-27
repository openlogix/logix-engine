`timescale 1ns / 1ps
module calc_tb;
  reg clk = 0, valid = 0;
  reg [15:0] a = 0, b = 0, ga = 0, gb = 0;
  reg [31:0] offset = 0;
  wire [32:0] result;
  wire over, result_valid;
  reg [32:0] expected[0:63];
  integer wr = 0, rd = 0, i = 0;

  calc dut (.clk(clk), .valid(valid), .a(a), .b(b), .gain_a(ga), .gain_b(gb), .offset(offset),
            .result(result), .over(over), .result_valid(result_valid));
  always #10 clk = ~clk;

  always @(posedge clk)
    if (result_valid) begin
      if (result !== expected[rd] || over !== (expected[rd] > 33'h0_8000_0000))
        $error("Result %0d: got %h, expected %h", rd, result, expected[rd]);
      rd = rd + 1;
    end

  initial begin
    $dumpvars(0, calc_tb);
    for (i = 0; i < 40; i = i + 1) begin
      @(negedge clk);
      valid = (i % 3) != 2;
      a = $random; b = $random; ga = $random; gb = $random; offset = $random;
      if (valid) begin
        expected[wr] = a * ga + b * gb + offset;
        wr = wr + 1;
      end
    end
    @(negedge clk) valid = 0;
    repeat (20) @(negedge clk);
    if (rd != wr) $error("Got %0d results, expected %0d", rd, wr);
    $finish;
  end
endmodule
