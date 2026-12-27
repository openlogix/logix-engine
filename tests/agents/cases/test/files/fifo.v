// A queue of 16 bytes. `out` is the oldest byte while `empty` is low. A
// write while full, or a read while empty, is ignored. A read and a write may
// come at the same clock, also when the queue is full.
module fifo (
    input        clk,
    input        write,
    input  [7:0] in,
    input        read,
    output [7:0] out,
    output       full,
    output       empty
);
  reg [7:0] bytes[0:15];
  reg [3:0] head = 4'd0, tail = 4'd0;
  reg [4:0] used = 5'd0;
  assign full  = used == 5'd16;
  assign empty = used == 5'd0;
  assign out   = bytes[tail];
  wire put = write && !full;
  wire get = read && !empty;
  always @(posedge clk) begin
    if (put) begin
      bytes[head] <= in;
      head        <= head + 4'd1;
    end
    if (get) tail <= tail + 4'd1;
    if (write && !read && !full) used <= used + 5'd1;
    else if (get && !put) used <= used - 5'd1;
  end
endmodule
