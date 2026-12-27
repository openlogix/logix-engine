// A sine wave: `sample` goes through the 256 values of sine.hex, signed, one
// every `step` clocks.
module tone (
    input                   clk,
    input            [ 3:0] step,
    output reg signed [ 7:0] sample = 8'sd0
);
  reg [7:0] table_rom[0:255];
  initial $readmemh("sine.hex", table_rom);
  reg [7:0] phase = 8'd0;
  reg [3:0] count = 4'd0;
  always @(posedge clk) begin
    sample <= table_rom[phase];
    if (count == step) begin
      count <= 4'd0;
      phase <= phase + 8'd1;
    end else count <= count + 4'd1;
  end
endmodule
