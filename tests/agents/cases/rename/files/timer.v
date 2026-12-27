// Counts down from `start` when `load` is high; `done` is high at 0.
module timer (
    input        clk,
    input        load,
    input  [7:0] start,
    output       done,
    output [7:0] cnt_out
);
  reg [7:0] cnt = 8'd0;
  always @(posedge clk)
    if (load) cnt <= start;
    else if (cnt != 8'd0) cnt <= cnt - 8'd1;
  assign done    = cnt == 8'd0;
  assign cnt_out = cnt;
endmodule
