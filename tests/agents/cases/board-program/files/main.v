// Blinks the green LED once per second, from the board's 12 MHz clock.
module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [22:0] count = 23'd0;
  reg on = 1'b0;
  always @(posedge clk)
    if (count == 23'd5999999) begin
      count <= 23'd0;
      on    <= ~on;
    end else count <= count + 23'd1;
  assign led_red   = 1'b1;
  assign led_green = ~on;
endmodule
