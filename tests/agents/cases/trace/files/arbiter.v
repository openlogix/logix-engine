// Gives the link to one producer at a time; a wins when both ask at once.
module arbiter (
    input  wire clk,
    input  wire req_a,
    input  wire req_b,
    output wire gnt_a,
    output wire gnt_b
);
  reg own_a = 1'b0, own_b = 1'b0;
  always @(posedge clk) begin
    if (own_a) own_a <= req_a;
    else if (own_b) own_b <= req_b;
    else if (req_a) own_a <= 1'b1;
    else if (req_b) own_b <= 1'b1;
  end
  assign gnt_a = own_a & req_a;
  assign gnt_b = own_b & req_b;
endmodule
