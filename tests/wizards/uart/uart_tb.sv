// Tests the UART Wizard's module: the bytes it sends, bit by bit, and those
// it receives, at the baud rate's limits too.
//
// Macros (cases.json): CLOCK_HZ and BAUD, what the module must run at;
// HAS_TX and HAS_RX, the parts it has; TX_FIFO and RX_FIFO, a FIFO's bytes,
// when it has one; SET_CLOCK and SET_BAUD, when the instantiation sets its
// parameter.
`timescale 1ns / 1ps

module uart_tb;
  // The clock cycles of a bit, rounded, and a bit's exact time.
  localparam integer Cycles = $rtoi(1.0 * `CLOCK_HZ / `BAUD + 0.5);
  localparam real BitNs = 1.0e9 / `BAUD;
`ifdef TX_FIFO
  localparam integer TxFifo = `TX_FIFO;
`else
  localparam integer TxFifo = 0;
`endif
`ifdef RX_FIFO
  localparam integer RxFifo = `RX_FIFO;
`else
  localparam integer RxFifo = 0;
`endif

  reg clk = 1'b0;
  always #(0.5e9 / `CLOCK_HZ) clk = ~clk;

  reg reset = 1'b0;
  reg [7:0] tx_data = 8'd0;
  reg tx_valid = 1'b0;
  wire tx_ready;
  wire tx;
  reg rx = 1'b1;
  wire [7:0] rx_data;
  wire rx_valid;
  reg rx_read = 1'b0;
  wire rx_lost;
  wire rx_error;

  uart
`ifdef SET_CLOCK
`ifdef SET_BAUD
  #(.CLOCK_HZ(`CLOCK_HZ), .BAUD(`BAUD))
`else
  #(.CLOCK_HZ(`CLOCK_HZ))
`endif
`else
`ifdef SET_BAUD
  #(.BAUD(`BAUD))
`endif
`endif
  dut (
`ifdef HAS_TX
      .tx_data (tx_data),
      .tx_valid(tx_valid),
      .tx_ready(tx_ready),
      .tx      (tx),
`endif
`ifdef HAS_RX
      .rx      (rx),
      .rx_data (rx_data),
      .rx_valid(rx_valid),
      .rx_error(rx_error),
`ifdef RX_FIFO
      .rx_read (rx_read),
      .rx_lost (rx_lost),
`endif
`endif
      .clk     (clk),
      .reset   (reset)
  );

  // The step, for messages, and fixed seeds, so every run is the same.
  string step = "start";
  integer tx_seed = 1;
  integer rx_seed = 2;
  integer read_seed = 3;

`ifdef HAS_TX
  // ---- Transmitter: random bytes in, and the line checked ----

  // How often it offers a byte, in percent of the cycles, and the count of
  // bytes at which it stops.
  integer tx_percent = 0;
  integer tx_limit = 0;
  integer tx_accepted = 0;
  integer tx_sent = 0;
  // The most bytes it held at once, the one being sent included.
  integer tx_most = 0;
  // The bytes not sent yet, the oldest first.
  reg [7:0] tx_expected[$];
  // The cycle of the byte on the line, -1 while the line rests.
  integer tx_cycle = -1;
  reg [9:0] tx_frame;

  always @(posedge clk) begin
    if (tx_ready !== 1'b0 && tx_ready !== 1'b1) $error("%s: tx_ready is %b", step, tx_ready);
    if (tx_valid && tx_ready && !reset) begin
      tx_expected.push_back(tx_data);
      tx_accepted = tx_accepted + 1;
      if (tx_expected.size() > tx_most) tx_most = tx_expected.size();
    end
    tx_valid <= $unsigned($random(tx_seed)) % 100 < tx_percent && tx_accepted < tx_limit;
    tx_data  <= $random(tx_seed);
  end

  // The line in every cycle: each of a byte's 10 bits lasts exactly Cycles.
  always @(negedge clk) begin
    if (reset) begin
      tx_expected.delete();
      tx_cycle = -1;
    end else begin
      if (tx_cycle < 0 && tx !== 1'b1) begin
        if (tx_expected.size() == 0) $error("%s: tx is %b with no byte to send", step, tx);
        else begin
          tx_cycle = 0;
          tx_frame = {1'b1, tx_expected[0], 1'b0};
        end
      end
      if (tx_cycle >= 0) begin
        if (tx !== tx_frame[tx_cycle/Cycles])
          $error("%s: byte %0d (%h) sent wrong: tx is %b in cycle %0d of bit %0d (0 is the start bit)",
                 step, tx_sent, tx_expected[0], tx, tx_cycle % Cycles, tx_cycle / Cycles);
        tx_cycle = tx_cycle + 1;
        if (tx_cycle == 10 * Cycles) begin
          tx_cycle = -1;
          tx_sent  = tx_sent + 1;
          void'(tx_expected.pop_front());
        end
      end
    end
  end

  // Offers bytes until it took `count` more, and waits until they're sent.
  task send(input integer count, input integer percent);
    integer waited;
    begin
      tx_percent = percent;
      tx_limit = tx_accepted + count;
      waited = 0;
      while (tx_accepted < tx_limit || tx_expected.size() != 0) begin
        @(negedge clk);
        waited = waited + 1;
        if (waited > (count + 5) * 12 * Cycles + 500 * count)
          $fatal(1, "%s: stuck with %0d bytes to take in and %0d to send", step,
                 tx_limit - tx_accepted, tx_expected.size());
      end
      // The line rests afterwards.
      repeat (2 * Cycles) @(negedge clk);
      if (tx_ready !== 1'b1) $error("%s: tx_ready is %b with nothing to send", step, tx_ready);
    end
  endtask
`endif

`ifdef HAS_RX
  // ---- Receiver: bytes on the line, and what comes out checked ----

  // How often it reads its FIFO, in percent of the cycles.
  integer read_percent = 100;
  integer rx_taken = 0;
  integer errors = 0;
  integer lost = 0;
  // The bytes that must come out, the oldest first.
  reg [7:0] rx_expected[$];

  always @(posedge clk) begin
    if (rx_valid !== 1'b0 && rx_valid !== 1'b1) $error("%s: rx_valid is %b", step, rx_valid);
    if (rx_error !== 1'b0 && rx_error !== 1'b1) $error("%s: rx_error is %b", step, rx_error);
    if (!reset) begin
      if (rx_error === 1'b1) errors = errors + 1;
      if (rx_valid === 1'b1) begin
        if (rx_expected.size() == 0) $error("%s: byte %h received, but none was sent", step, rx_data);
        else if (rx_data !== rx_expected[0])
          $error("%s: byte %0d received is %h, expected %h", step, rx_taken, rx_data, rx_expected[0]);
        // Without a FIFO, rx_valid is 1 for one cycle per byte.
        if (RxFifo == 0 || rx_read) begin
          if (rx_expected.size() != 0) void'(rx_expected.pop_front());
          rx_taken = rx_taken + 1;
        end
      end
    end
    rx_read <= $unsigned($random(read_seed)) % 100 < read_percent;
  end
`ifdef RX_FIFO
  always @(posedge clk) begin
    if (rx_lost !== 1'b0 && rx_lost !== 1'b1) $error("%s: rx_lost is %b", step, rx_lost);
    if (!reset && rx_lost === 1'b1) lost = lost + 1;
  end
`endif

  // Puts a byte on the line, each bit `bit_ns` long, but the stop bit for
  // `stop` of one, at the level `stop_level`.
  task line(input [7:0] data, input real bit_ns, input real stop, input stop_level);
    integer b;
    begin
      rx = 1'b0;
      #(bit_ns);
      for (b = 0; b < 8; b = b + 1) begin
        rx = data[b];
        #(bit_ns);
      end
      rx = stop_level;
      #(bit_ns * stop);
      rx = 1'b1;
    end
  endtask

  // `count` bytes that must arrive, with a pause of up to `pause` bits
  // between them.
  task receive(input integer count, input real speed, input real stop, input integer pause);
    integer n;
    reg [7:0] data;
    begin
      for (n = 0; n < count; n = n + 1) begin
        data = n == 0 ? 8'h00 : n == 1 ? 8'hff : n == 2 ? 8'h55 : $random(rx_seed);
        rx_expected.push_back(data);
        line(data, BitNs / speed, stop, 1'b1);
        if (pause != 0) #(BitNs * pause * ($unsigned($random(rx_seed)) % 1000) / 1000.0);
      end
    end
  endtask

  // Waits for the bytes on their way, then checks that none is missing.
  task received(input integer want_errors, input integer want_lost);
    begin
      #(2 * BitNs);
      repeat (20 + 40 * RxFifo) @(negedge clk);
      if (rx_expected.size() != 0) $error("%s: %0d bytes missing", step, rx_expected.size());
      if (errors != want_errors) $error("%s: rx_error %0d times, expected %0d", step, errors, want_errors);
      if (lost != want_lost) $error("%s: rx_lost %0d times, expected %0d", step, lost, want_lost);
      errors = 0;
      lost = 0;
    end
  endtask
`endif

  // ---- The steps ----

  integer round;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, uart_tb);
    repeat (5) @(negedge clk);

    // The first round starts without a reset, from the values the FPGA
    // loads, and the second after one in the middle of bytes.
    for (round = 0; round < 2; round = round + 1) begin
      step = "both directions at once";
      fork
`ifdef HAS_TX
        send(TxFifo + 20, 100);
`endif
`ifdef HAS_RX
        begin
          read_percent = 20;
          receive(RxFifo + 20, 1.0, 1.0, 0);
          received(0, 0);
        end
`endif
      join

`ifdef HAS_TX
      // Offered in every cycle, the bytes wait for the line: the FIFO's,
      // and the one being sent.
      if (tx_most != TxFifo + 1)
        $error("%s: it held %0d bytes at once, expected %0d", step, tx_most, TxFifo + 1);
      step = "send with pauses";
      send(20, 1);
`endif

`ifdef HAS_RX
      step = "receive with pauses";
      receive(20, 1.0, 1.0, 3);
      received(0, 0);
      // The other end's clock may differ: the Wizard says to keep within 2%.
      step = "receive 2% fast";
      receive(20, 1.02, 1.0, 0);
      received(0, 0);
      step = "receive 2% slow";
      receive(20, 0.98, 1.0, 0);
      received(0, 0);
      // The stop bit's second check, in its middle, is for a sender slower
      // than that. With few cycles per bit, their rounding takes the margin.
      if (Cycles >= 24) begin
        step = "receive 4% slow";
        receive(20, 0.96, 1.0, 0);
        received(0, 0);
      end
      step = "receive with half a stop bit";
      receive(20, 1.0, 0.5, 0);
      received(0, 0);

      step = "a byte without its stop bit";
      line(8'ha5, BitNs, 1.0, 1'b0);
      #(2 * BitNs);
      received(1, 0);
      receive(3, 1.0, 1.0, 0);
      received(0, 0);

      step = "a glitch shorter than half a bit";
      rx = 1'b0;
      #(BitNs / 4);
      rx = 1'b1;
      #(12 * BitNs);
      received(0, 0);

`ifdef RX_FIFO
      // Nobody reads: the FIFO keeps its first bytes and loses the rest.
      step = "receive with the FIFO full";
      read_percent = 0;
      repeat (3) @(negedge clk);
      receive(RxFifo, 1.0, 1.0, 0);
      line(8'h11, BitNs, 1.0, 1'b1);
      line(8'h22, BitNs, 1.0, 1'b1);
      #(2 * BitNs);
      if (rx_expected.size() != RxFifo)
        $error("%s: it holds %0d bytes, expected %0d", step, rx_expected.size(), RxFifo);
      read_percent = 100;
      received(0, 2);
`endif
`endif

      step = "reset in the middle of bytes";
`ifdef HAS_TX
      tx_percent = 100;
      tx_limit   = tx_accepted + TxFifo + 1;
`endif
`ifdef HAS_RX
      read_percent = 0;
      repeat (3) @(negedge clk);
      if (RxFifo != 0) receive(2, 1.0, 1.0, 0);
      rx = 1'b0;
`endif
      #(3.3 * BitNs);
      // Off its edge, and long enough for the line to rest again.
      @(posedge clk) reset <= 1'b1;
      rx = 1'b1;
      repeat (2) @(negedge clk);
`ifdef HAS_TX
      tx_percent = 0;
      if (tx !== 1'b1) $error("%s: tx is %b during reset", step, tx);
`endif
`ifdef HAS_RX
      if (rx_valid !== 1'b0) $error("%s: rx_valid is %b during reset", step, rx_valid);
      rx_expected.delete();
      read_percent = 100;
`endif
      repeat (5) @(negedge clk);
      @(posedge clk) reset <= 1'b0;
      // Nothing of the old bytes may come out: the checks above see it.
      #(12 * BitNs);
`ifdef HAS_RX
      received(0, 0);
`endif
    end

`ifdef HAS_TX
    $display("%0d bytes sent", tx_sent);
`endif
`ifdef HAS_RX
    $display("%0d bytes received", rx_taken);
`endif
    $finish;
  end
endmodule
