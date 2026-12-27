// 12 MHz / 104 = 115385 baud.
module receiver (
    input            clk,
    input            rx,
    output reg [7:0] data = 8'd0,
    output reg       valid = 1'b0
);
  reg [1:0] low = 2'd0;  // rx, synchronized and inverted, so it rests at 0
  reg [7:0] timer = 8'd0;
  reg [3:0] bits = 4'd0;  // left to receive; 0 is idle
  always @(posedge clk) begin
    low   <= {low[0], ~rx};
    valid <= 1'b0;
    if (bits == 4'd0) begin
      if (low[1]) begin
        bits  <= 4'd10;
        timer <= 8'd51;
      end
    end else if (timer != 8'd0) timer <= timer - 8'd1;
    else begin
      timer <= 8'd103;
      bits  <= bits - 4'd1;
      if (bits == 4'd1) valid <= ~low[1];
      else data <= {~low[1], data[7:1]};
    end
  end
endmodule

module sender (
    input       clk,
    input [7:0] data,
    input       start,
    output      tx
);
  reg [9:0] low = 10'd0;  // the bits, inverted, so the line rests high
  reg [7:0] timer = 8'd0;
  reg [3:0] bits = 4'd0;
  assign tx = ~low[0];
  always @(posedge clk)
    if (bits == 4'd0) begin
      if (start) begin
        low   <= {1'b0, ~data, 1'b1};
        bits  <= 4'd10;
        timer <= 8'd103;
      end
    end else if (timer != 8'd0) timer <= timer - 8'd1;
    else begin
      timer <= 8'd103;
      low   <= {1'b0, low[9:1]};
      bits  <= bits - 4'd1;
    end
endmodule
