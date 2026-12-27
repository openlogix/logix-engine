// Two producers share one output link. Each asks with its req line and holds
// it until it's granted; a grant lasts as long as the item's length.
module main (
    input  wire       clk,
    output wire       link_valid,
    output wire [7:0] link_data
);
  wire req_a, req_b, gnt_a, gnt_b;
  wire [7:0] data_a, data_b;
  producer #(.SEED(16'h1D3B), .TAG(1'b0)) a (.clk(clk), .req(req_a), .gnt(gnt_a), .data(data_a));
  producer #(.SEED(16'h7A21), .TAG(1'b1)) b (.clk(clk), .req(req_b), .gnt(gnt_b), .data(data_b));
  arbiter arb (.clk(clk), .req_a(req_a), .req_b(req_b), .gnt_a(gnt_a), .gnt_b(gnt_b));
  assign link_valid = gnt_a | gnt_b;
  assign link_data  = gnt_a ? data_a : gnt_b ? data_b : 8'd0;
endmodule
