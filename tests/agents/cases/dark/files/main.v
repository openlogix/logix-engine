// Blinks the red LED, and the green one at half its rate.
module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [23:0] count = 24'd0;
  wire red_blink = count[22];
  wire green_blink = count[23];

  always @(posedge clk) count <= count + 24'd1;

  // The LEDs light when their pins are low.
  assign led_red   = ~red_blink;
  assign led_green = ~grean_blink;
endmodule
