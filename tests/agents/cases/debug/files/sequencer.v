module sequencer (
    input             clk,
    input             enable,
    output reg [ 1:0] state   = 2'd0,
    output reg [23:0] counter = 24'd0
);
  always @(posedge clk)
    if (enable) begin
      if (counter == 24'd11999999) begin
        counter <= 24'd0;
        state   <= state == 2'd2 ? 2'd0 : state + 2'd1;
      end else counter <= counter + 24'd1;
    end
endmodule
