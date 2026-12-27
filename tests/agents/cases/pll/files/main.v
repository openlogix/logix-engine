// Counts clock cycles and blinks the LEDs.
module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [24:0] count = 25'd0;
  always @(posedge clk) count <= count + 25'd1;
  assign led_red   = ~count[24];
  assign led_green = ~count[23];
endmodule
