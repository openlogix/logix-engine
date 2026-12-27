// Mixes two samples with their gains, adds an offset, and tells whether the
// result is over the limit.
module calc (
    input             clk,
    input             valid,
    input      [15:0] a,
    input      [15:0] b,
    input      [15:0] gain_a,
    input      [15:0] gain_b,
    input      [31:0] offset,
    output reg [32:0] result       = 33'd0,
    output reg        over         = 1'b0,
    output reg        result_valid = 1'b0
);
  reg [15:0] a1 = 16'd0, b1 = 16'd0, ga1 = 16'd0, gb1 = 16'd0;
  reg [31:0] offset1 = 32'd0;
  reg valid1 = 1'b0;

  wire [32:0] sum = a1 * ga1 + b1 * gb1 + offset1;

  always @(posedge clk) begin
    a1           <= a;
    b1           <= b;
    ga1          <= gain_a;
    gb1          <= gain_b;
    offset1      <= offset;
    valid1       <= valid;
    result       <= sum;
    over         <= sum > 33'h0_8000_0000;
    result_valid <= valid1;
  end
endmodule
