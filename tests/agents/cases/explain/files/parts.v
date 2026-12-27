module div (input clk, output slow);
  reg [15:0] c = 16'd0;
  always @(posedge clk) c <= c + 16'd1;
  assign slow = c[15];
endmodule

module edges (input clk, input in, output pulse);
  reg last = 1'b0;
  always @(posedge clk) last <= in;
  assign pulse = in & ~last;
endmodule

module cnt (input clk, input up, input clr, output reg [7:0] n = 8'd0);
  always @(posedge clk)
    if (clr) n <= 8'd0;
    else if (up) n <= n + 8'd1;
endmodule
