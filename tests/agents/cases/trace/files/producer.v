// Asks for the link at uneven times, for items of 1 to 8 clock cycles.
module producer #(
    parameter SEED = 16'h1,
    parameter TAG  = 1'b0
) (
    input  wire       clk,
    output wire       req,
    input  wire       gnt,
    output wire [7:0] data
);
  reg [15:0] mix = 16'd0;
  reg [5:0] pause = 6'd0;
  reg [2:0] left = 3'd0;
  reg asking = 1'b0;
  wire [15:0] value = mix ^ SEED;
  always @(posedge clk) begin
    mix <= {mix[14:0], ~(mix[15] ^ mix[14] ^ mix[12] ^ mix[3])};
    if (!asking) begin
      if (pause == 6'd0) begin
        asking <= 1'b1;
        left   <= value[2:0] ^ value[9:7];
      end else pause <= pause - 6'd1;
    end else if (gnt) begin
      if (left == 3'd0) begin
        asking <= 1'b0;
        pause  <= value[9:4];
      end else left <= left - 3'd1;
    end
  end
  assign req  = asking;
  assign data = {TAG, 4'd0, left};
endmodule
