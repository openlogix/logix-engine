// A dimmer: the green LED's brightness goes up and down slowly. The red LED
// lights when the brightness is over half.
module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [15:0] tick = 16'd0;
  reg [7:0] level = 8'd0;
  reg down = 1'b0;

  always @(posedge clk) begin
    tick <= tick + 16'd1;
    if (tick == 16'hFFFF) begin
      if (down) level <= level - 8'd1;
      else level <= level + 8'd1;
      if (level == 8'd254 && !down) down <= 1'b1
      if (level == 8'd1 && down) down <= 1'b0;
    end
  end

  pwm pwm (.clock(clk), .level(level), .out(on));

  always @(posedge clk) led_red <= ~(level > 8'd127);
  assign led_green = ~on;
endmodule
