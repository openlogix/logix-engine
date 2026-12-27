// Fades the RGB LED through the colors of the rainbow.
module main (
    input  clk,
    output led_red,
    output led_green,
    output led_blue
);
  wire [7:0] red, green, blue;
  reg [7:0] pwm = 8'd0;

  rainbow #(.SPEED(1)) rainbow (.clk(clk), .red(red), .green(green), .blue(blue));

  always @(posedge clk) pwm <= pwm + 8'd1;

  // The LED's pins are active low.
  assign led_red   = ~(pwm < red);
  assign led_green = ~(pwm < green);
  assign led_blue  = ~(pwm < blue);
endmodule
