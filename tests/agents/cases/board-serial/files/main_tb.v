`timescale 1ns / 1ps
module main_tb;
  reg clk = 0, rx = 1;
  wire tx;
  reg [7:0] answer = 0;
  integer i = 0;
  main main (.clk(clk), .rx(rx), .tx(tx));
  always #41.667 clk = ~clk;

  task send(input [7:0] c);
    begin
      rx = 0;
      for (i = 0; i < 8; i = i + 1) #8680 rx = c[i];
      #8680 rx = 1;
    end
  endtask

  initial begin
    $dumpvars(0, main_tb);
    #20000 send("k");
    #100000 if (answer != "K") $fatal(1, "answered %h", answer);
    $finish;
  end

  integer j = 0;
  always @(negedge tx) begin
    #4340;
    for (j = 0; j < 8; j = j + 1) #8680 answer[j] = tx;
    #8680;
  end
endmodule
