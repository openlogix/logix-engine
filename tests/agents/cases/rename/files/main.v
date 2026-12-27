module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [23:0] cnt = 24'd0;  // Free running.
  wire done;
  wire [7:0] left;
  always @(posedge clk) cnt <= cnt + 24'd1;
  timer timer (.clk(clk), .load(cnt[15:0] == 16'd1), .start(cnt[23:16]), .done(done), .cnt_out(left));
  assign led_red   = ~done;
  assign led_green = ~left[7];
endmodule
