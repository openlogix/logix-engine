`timescale 1ns / 1ps
module timer_tb;
  reg clk = 0, load = 0;
  integer cnt = 0;
  wire done;
  wire [7:0] cnt_out;
  timer dut (.clk(clk), .load(load), .start(8'd5), .done(done), .cnt_out(cnt_out));
  always #5 clk = ~clk;
  initial begin
    $dumpvars(0, timer_tb);
    @(negedge clk) load = 1;
    @(negedge clk) load = 0;
    while (!done) begin
      if (dut.cnt !== cnt_out) $error("cnt is %d, expected %d", dut.cnt, cnt_out);
      cnt = cnt + 1;
      @(negedge clk);
    end
    if (cnt != 5) $error("Took %0d clocks, expected 5", cnt);
    $finish;
  end
endmodule
