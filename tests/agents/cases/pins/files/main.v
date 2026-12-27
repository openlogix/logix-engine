// Shows the buttons and a counter on the LEDs, and sends the counter's top
// bit out.
module main (
    input        clk,
    input  [1:0] btn,
    output [3:0] led,
    output       tx
);
  reg [26:0] count = 27'd0;
  always @(posedge clk) count <= count + 27'd1;
  assign led = {count[26:25], btn};
  assign tx  = count[26];
endmodule
