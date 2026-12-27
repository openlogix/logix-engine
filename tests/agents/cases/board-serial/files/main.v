// Answers every small letter with its capital, 115200 baud.
module main (
    input  clk,
    input  rx,
    output tx
);
  wire [7:0] received;
  wire       valid;
  wire       is_small = received >= "a" && received <= "z";
  receiver receiver (.clk(clk), .rx(rx), .data(received), .valid(valid));
  sender sender (.clk(clk), .data(is_small ? received - 8'd32 : received), .start(valid && is_small), .tx(tx));
endmodule
