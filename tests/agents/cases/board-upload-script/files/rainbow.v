// The rainbow's colors, one after the other: red to green to blue to red.
module rainbow #(
    parameter SPEED = 1
) (
    input            clk,
    output reg [7:0] red   = 8'd0,
    output reg [7:0] green = 8'd0,
    output reg [7:0] blue  = 8'd0
);
  reg  [25:0] position = 26'd0;
  wire [ 1:0] part = position[25:24];
  wire [ 7:0] level = position[23:16];

  always @(posedge clk) begin
    position <= (position[25:24] == 2'd3) ? 26'd0 : position + SPEED;
    red   <= (part == 2'd0) ? ~level : (part == 2'd2) ? level : 8'd0;
    green <= (part == 2'd1) ? ~level : (part == 2'd0) ? level : 8'd0;
    blue  <= (part == 2'd2) ? ~level : (part == 2'd1) ? level : 8'd0;
  end
endmodule
