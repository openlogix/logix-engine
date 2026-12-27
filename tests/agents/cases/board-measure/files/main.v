// Counts the FPGA's own oscillator during one second of the crystal.
module main (
    input  clk,       // 12 MHz crystal
    output led_green
);
  wire osc;
  SB_HFOSC #(.CLKHF_DIV("0b01")) oscillator (.CLKHFPU(1'b1), .CLKHFEN(1'b1), .CLKHF(osc));

  // Changes once per second.
  reg [23:0] count = 24'd0;
  reg gate = 1'b0;
  always @(posedge clk)
    if (count == 24'd11999999) begin
      count <= 24'd0;
      gate  <= ~gate;
    end else count <= count + 24'd1;

  // The oscillator's cycles between two changes of gate.
  reg [ 2:0] sync = 3'd0;
  reg [31:0] cycles = 32'd0;
  reg [31:0] measured = 32'd0;
  always @(posedge osc) begin
    sync <= {sync[1:0], gate};
    if (sync[2] != sync[1]) begin
      measured <= cycles + 32'd1;
      cycles   <= 32'd0;
    end else cycles <= cycles + 32'd1;
  end

  // Lit when the oscillator is within 10% of its 24 MHz.
  assign led_green = ~(measured > 32'd21600000 && measured < 32'd26400000);
endmodule
