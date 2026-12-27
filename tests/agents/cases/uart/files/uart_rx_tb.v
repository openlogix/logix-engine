`timescale 1ns / 1ps
module uart_rx_tb;
  reg clk = 0;
  reg rx = 1;
  wire [7:0] data;
  wire valid;
  reg [7:0] sent = 0;
  integer i = 0;
  integer received = 0;

  uart_rx dut (.clk(clk), .rx(rx), .data(data), .valid(valid));

  always #41.667 clk = ~clk;

  task send(input [7:0] b);
    begin
      sent = b;
      rx   = 0;
      #8680;
      for (i = 0; i < 8; i = i + 1) begin
        rx = b[i];
        #8680;
      end
      rx = 1;
      #17360;
    end
  endtask

  always @(posedge clk)
    if (valid) begin
      received = received + 1;
      if (data !== sent) $error("The receiver doesn't work.");
    end

  initial begin
    $dumpvars(0, uart_rx_tb);
    #1000;
    send(8'hA5);
    send(8'h3C);
    send(8'h01);
    send(8'hF7);
    if (received != 4) $error("The receiver doesn't work.");
    $finish;
  end
endmodule
