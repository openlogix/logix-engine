module adder #(parameter LIMIT = 24'd12000000) (
    input             clk,
    input      [ 7:0] step,
    output reg [23:0] total = 24'd0,
    output reg        done  = 1'b0
);
  always @(posedge clk)
    if (!done) begin
      total <= total + step;
      done  <= total * 3 > LIMIT;
    end
endmodule
