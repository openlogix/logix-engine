// `out` is high for `level` of every 255 clocks.
module pwm (
    input        clk,
    input  [7:0] level,
    output       out
);
  reg [7:0] count = 8'd0;
  always @(posedge clk) count <= count == 8'd254 ? 8'd0 : count + 8'd1;
  assign out = count < level;
endmodule
