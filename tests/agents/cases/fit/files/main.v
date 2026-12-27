// Records a changing byte and shows two of its older bits on the LEDs.
module main (
    input  clk,
    output led_red,
    output led_green
);
  reg [23:0] count = 24'd0;
  wire [7:0] out;
  wire [8:0] writes;
  always @(posedge clk) count <= count + 24'd1;
  history history (.clk(clk), .write(count[12:0] == 13'd0), .in(count[20:13]),
                   .back(count[23:13]), .out(out), .writes(writes));
  assign led_red   = ~out[7];
  assign led_green = ~(out[3] ^ writes[8]);
endmodule
