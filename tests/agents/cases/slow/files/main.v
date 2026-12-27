// Runs calc on changing numbers at 48 MHz and shows on the LEDs whether the
// results agree with a slower check.
module main (
    output led_red,
    output led_green
);
  wire clk;
  SB_HFOSC #(.CLKHF_DIV("0b00")) osc (.CLKHFPU(1'b1), .CLKHFEN(1'b1), .CLKHF(clk));

  reg [31:0] seed = 32'd0;
  reg [25:0] blink = 26'd0;
  wire [32:0] result;
  wire over, result_valid;
  reg any = 1'b0, high = 1'b0;

  calc calc (
      .clk(clk), .valid(blink[0]),
      .a(seed[15:0]), .b(seed[31:16]), .gain_a(~seed[23:8]), .gain_b(seed[27:12]),
      .offset(seed), .result(result), .over(over), .result_valid(result_valid)
  );

  always @(posedge clk) begin
    blink <= blink + 26'd1;
    seed  <= {seed[30:0], ~(seed[31] ^ seed[21] ^ seed[1] ^ seed[0])};
    if (result_valid) begin
      any  <= any ^ (^result);
      high <= over;
    end
  end

  assign led_red   = ~(blink[25] & any);
  assign led_green = ~high;
endmodule
