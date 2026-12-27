// Counts up to a limit in steps of `step`, then rests.
module main (
    input  clk,
    output led_red,
    output led_green
);
  wire done;
  wire [23:0] total;
  adder adder (.clk(clk), .step(8'd37), .total(total), .done(done));
  assign led_red   = ~total[23];
  assign led_green = ~done;
endmodule
