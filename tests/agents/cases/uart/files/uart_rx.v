// UART receiver, 8 data bits, no parity, 1 stop bit, least significant bit
// first. `valid` is high for one clock when `data` holds a new byte.
module uart_rx #(
    parameter CLKS_PER_BIT = 104
) (
    input            clk,
    input            rx,
    output reg [7:0] data  = 8'd0,
    output reg       valid = 1'b0
);
  localparam IDLE = 2'd0, START = 2'd1, DATA = 2'd2, STOP = 2'd3;

  reg [1:0] state = IDLE;
  reg [7:0] count = 8'd0;
  reg [2:0] index = 3'd0;
  reg [1:0] sync = 2'd0;  // Inverted, so the idle line rests at 0.
  wire line = ~sync[1];

  always @(posedge clk) begin
    sync  <= {sync[0], ~rx};
    valid <= 1'b0;
    case (state)
      IDLE: begin
        count <= 8'd0;
        index <= 3'd0;
        if (!line) state <= START;
      end
      START: begin
        count <= count + 8'd1;
        if (count == CLKS_PER_BIT / 2) state <= line ? IDLE : DATA;
      end
      DATA: begin
        count <= count + 8'd1;
        if (count == CLKS_PER_BIT - 1) begin
          count <= 8'd0;
          data  <= {line, data[7:1]};
          index <= index + 3'd1;
          if (index == 3'd7) state <= STOP;
        end
      end
      STOP: begin
        count <= count + 8'd1;
        if (count == CLKS_PER_BIT - 1) begin
          valid <= 1'b1;
          state <= IDLE;
        end
      end
    endcase
  end
endmodule
