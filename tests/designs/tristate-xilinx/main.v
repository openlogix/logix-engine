// Open-drain lines driven from a submodule, as an I2C controller drives SCL
// and SDA: each tristate buffer must reach the pin's I/O buffer.
module main (
  input clk,
  inout scl,
  inout sda
);
  open_drain u_scl (.clk(clk), .line(scl));
  open_drain u_sda (.clk(clk), .line(sda));
endmodule

module open_drain (
  input clk,
  inout line
);
  reg low = 1'b0;
  reg [1:0] seen = 2'd0;
  bufif1 drive (line, 1'b0, low);
  always @(posedge clk) begin
    seen <= {seen[0], line};
    low <= !seen[1];
  end
endmodule
