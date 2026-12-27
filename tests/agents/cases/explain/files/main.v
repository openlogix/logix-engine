module main (
    input  clk,
    input  btn_n,
    input  rx,
    output led_red,
    output led_green
);
  wire slow, press;
  wire [7:0] n;
  div div (.clk(clk), .slow(slow));
  edges edges (.clk(slow), .in(~btn_n), .pulse(press));
  cnt cnt (.clk(clk), .up(press), .clr(~rx), .n(n));
  assign led_red   = ~n[0];
  assign led_green = ~(n > 8'd9);
endmodule
