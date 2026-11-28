// The modules main.v uses.

// A 16-bit Galois LFSR that steps on each rising edge of step. Its state
// starts at 0 like every register, so a 1 is fed in while it is 0.
module lfsr #(
    parameter [15:0] TAPS = 16'hB400
) (
    input  wire        clk,
    input  wire        step,
    output wire [15:0] value
);
  reg [15:0] state = 16'd0;
  reg last = 1'b0;
  always @(posedge clk) begin
    last <= step;
    if (step && !last) state <= (state >> 1) ^ (state[0] ? TAPS : 16'd0) ^ {15'd0, state == 16'd0};
  end
  assign value = state;
endmodule

// Multiplies the low 12 bits of din by COEF and adds the product to a
// saturating accumulator, through two pipeline registers.
module mac #(
    parameter [11:0] COEF = 12'd37
) (
    input  wire        clk,
    input  wire [23:0] din,
    output wire [23:0] dout
);
  reg [11:0] a = 12'd0;
  reg [11:0] b = 12'd0;
  reg [23:0] product = 24'd0;
  reg [23:0] acc = 24'd0;
  wire [24:0] sum = {1'b0, acc} + {1'b0, product};
  always @(posedge clk) begin
    a <= din[11:0] ^ din[23:12];
    b <= COEF ^ din[19:8];
    product <= a * b;
    acc <= sum[24] ? 24'd0 : sum[23:0];
  end
  assign dout = acc;
endmodule

// A FIFO in a RAM block, filled on push and drained by a state machine
// that takes a word, holds it for 4 clocks, then waits for the next.
module drainer (
    input  wire        clk,
    input  wire        push,
    input  wire [15:0] data,
    output wire [15:0] out,
    output wire        busy
);
  reg [15:0] mem[0:255];
  integer i;
  initial for (i = 0; i < 256; i = i + 1) mem[i] = 16'd0;
  reg [7:0] wp = 8'd0;
  reg [7:0] rp = 8'd0;
  reg [15:0] word = 16'd0;
  reg [15:0] held = 16'd0;
  always @(posedge clk) begin
    if (push) begin
      mem[wp] <= data;
      wp <= wp + 1'b1;
    end
    word <= mem[rp];
  end

  localparam [1:0] IDLE = 2'd0, READ = 2'd1, HOLD = 2'd2;
  reg [1:0] state = IDLE;
  reg [1:0] wait_count = 2'd0;
  always @(posedge clk) begin
    case (state)
      IDLE: if (rp != wp) state <= READ;
      READ: begin
        held <= word;
        rp <= rp + 1'b1;
        state <= HOLD;
      end
      HOLD: begin
        wait_count <= wait_count + 1'b1;
        if (wait_count == 2'd3) state <= IDLE;
      end
      default: state <= IDLE;
    endcase
  end
  assign out  = held;
  assign busy = state != IDLE;
endmodule

// One CRC-16-CCITT step over 16 bits of data.
module crc16 (
    input  wire [15:0] crc,
    input  wire [15:0] data,
    output reg  [15:0] next
);
  integer k;
  always @* begin
    next = crc;
    for (k = 15; k >= 0; k = k - 1)
      next = {next[14:0], 1'b0} ^ ((next[15] ^ data[k]) ? 16'h1021 : 16'd0);
  end
endmodule

// Rotates din left by amount.
module rotator (
    input  wire [31:0] din,
    input  wire [ 4:0] amount,
    output wire [31:0] dout
);
  wire [63:0] twice = {din, din} << amount;
  assign dout = twice[63:32];
endmodule
