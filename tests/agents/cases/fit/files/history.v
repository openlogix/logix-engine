// Keeps the last 2048 bytes written. `back` picks how many bytes ago to read:
// 0 is the newest.
module history (
    input             clk,
    input             write,
    input      [ 7:0] in,
    input      [10:0] back,
    output reg [ 7:0] out = 8'd0,
    output reg [ 8:0] writes = 9'd0
);
  reg [7:0] bytes[0:2047];
  reg [10:0] next = 11'd0;

  always @(posedge clk)
    if (write) begin
      bytes[next] <= in;
      next        <= next + 11'd1;
      writes      <= writes + 9'd1;
    end

  wire [10:0] address = next - 11'd1 - back;

  always @(*) out = bytes[address];
endmodule
