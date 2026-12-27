// A light that goes from off to dim to bright, a second each.
module main (
    input  clk,
    output led_red,
    output led_green
);
  wire [1:0] state;
  wire [23:0] counter;
  wire enable = 1'b1;
  sequencer sequencer (.clk(clk), .enable(enable), .state(state), .counter(counter));
  assign led_red   = ~(state == 2'd2 || (state == 2'd1 && counter[9:7] == 3'd0));
  assign led_green = 1'b1;
endmodule
