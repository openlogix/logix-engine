// A busy design for the debug build tests, for the Alhambra II (iCE40
// HX8K): about 80% of its logic cells, with what a net picker meets in
// real designs: generate blocks inside generate blocks, a parameterized
// module used many times, block RAMs, an array split into words, state
// machines, and buses from 1 to 32 bits. It computes nothing useful:
// the LEDs show a checksum of everything, so yosys keeps it all.
module main (
    input  wire       sys_clk,
    output wire [7:0] leds
);
  localparam integer LANES = 4;
  localparam integer STAGES = 3;

  // A free-running count that paces everything else.
  reg [31:0] tick = 32'd0;
  always @(posedge sys_clk) tick <= tick + 1'b1;

  // Each lane: a pseudo-random source, a chain of multiply-accumulate
  // stages, a FIFO in a RAM block and a state machine that drains it.
  wire [16*LANES-1:0] lane_out;

  genvar l, s;
  generate
    for (l = 0; l < LANES; l = l + 1) begin : lane
      wire [15:0] seed;
      lfsr #(
          .TAPS(16'hB400 ^ (l * 16'h0101))
      ) source (
          .clk (sys_clk),
          .step(tick[l]),
          .value(seed)
      );

      // Stage s reads chain[s] and writes chain[s + 1].
      wire [24*(STAGES+1)-1:0] chain;
      assign chain[23:0] = {8'd0, seed};
      for (s = 0; s < STAGES; s = s + 1) begin : stage
        wire [23:0] din = chain[24*s+:24];
        wire [23:0] dout;
        mac #(
            .COEF(12'd37 + 12'd11 * s + 12'd101 * l)
        ) unit (
            .clk (sys_clk),
            .din (din),
            .dout(dout)
        );
        assign chain[24*(s+1)+:24] = dout;
        if (s % 2 == 1) begin : tap
          // Every other stage also has a small comparator of its own.
          reg over = 1'b0;
          always @(posedge sys_clk) over <= dout[23:20] > din[23:20];
        end
      end

      wire [23:0] result = chain[24*STAGES+:24];
      wire [15:0] drained;
      wire        busy;
      drainer queue (
          .clk  (sys_clk),
          .push (tick[3:0] == l),
          .data (result[23:8] ^ result[15:0]),
          .out  (drained),
          .busy (busy)
      );
      assign lane_out[16*l+:16] = drained ^ {15'd0, busy};
    end
  endgenerate

  // The last 24 checksums, an array yosys splits into words (read all at
  // once), and their sum.
  (* mem2reg *) reg [15:0] history[0:23];
  reg [19:0] history_sum = 20'd0;
  reg [15:0] crc = 16'd0;
  reg [19:0] sum_now;
  integer h, j;
  initial for (h = 0; h < 24; h = h + 1) history[h] = 16'd0;
  always @* begin
    sum_now = 20'd0;
    for (j = 0; j < 24; j = j + 1) sum_now = sum_now + history[j];
  end
  always @(posedge sys_clk) begin
    for (h = 23; h > 0; h = h - 1) history[h] <= history[h-1];
    history[0] <= crc;
    history_sum <= sum_now;
  end

  // A CRC-16 over every lane's output, 16 bits at a clock.
  wire [15:0] crc_next;
  crc16 checksum (
      .crc (crc),
      .data(lane_out[15:0] ^ lane_out[31:16] ^ lane_out[47:32] ^ lane_out[63:48]),
      .next(crc_next)
  );
  always @(posedge sys_clk) crc <= crc_next;

  // A barrel rotator, its amount from the count.
  wire [31:0] rotated;
  rotator spin (
      .din   ({crc, history_sum[15:0]}),
      .amount(tick[28:24]),
      .dout  (rotated)
  );

  reg [7:0] shown = 8'd0;
  always @(posedge sys_clk) shown <= rotated[31:24] ^ rotated[7:0] ^ history_sum[19:12];
  assign leds = shown;
endmodule
