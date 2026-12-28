// Tests the I2C Controller Wizard's module against a target that takes and
// gives bytes, answers ACK or not and holds SCL low (clock stretching), and
// checks both lines in every clock cycle.
//
// Macros (cases.json): CLOCK_HZ and SCL_HZ, what the module must run at;
// SET_PARAMETERS, when the instantiation sets both.
`timescale 1ns / 1ps

module i2c_tb;
  // A quarter of SCL's period in clock cycles: the shortest that isn't too
  // fast, and at least 4.
  localparam integer Exact = (`CLOCK_HZ + 4 * `SCL_HZ - 1) / (4 * `SCL_HZ);
  localparam integer Quarter = Exact > 4 ? Exact : 4;
  // The commands.
  localparam [1:0] Start = 2'd0;
  localparam [1:0] Write = 2'd1;
  localparam [1:0] Read = 2'd2;
  localparam [1:0] Stop = 2'd3;

  reg clk = 1'b0;
  always #(0.5e9 / `CLOCK_HZ) clk = ~clk;

  reg reset = 1'b0;
  reg go = 1'b0;
  reg [1:0] command = 2'd0;
  reg [7:0] tx_data = 8'd0;
  reg ack_read = 1'b0;
  wire ready;
  wire done;
  wire [7:0] rx_data;
  wire acked;
  // The lines, with their pull-ups.
  tri1 scl;
  tri1 sda;
  reg target_scl_low = 1'b0;
  reg target_sda_low = 1'b0;
  assign scl = target_scl_low ? 1'b0 : 1'bz;
  assign sda = target_sda_low ? 1'b0 : 1'bz;

  i2c
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ(`CLOCK_HZ), .SCL_HZ(`SCL_HZ))
`endif
  dut (
      .clk     (clk),
      .reset   (reset),
      .go      (go),
      .command (command),
      .tx_data (tx_data),
      .ack_read(ack_read),
      .ready   (ready),
      .done    (done),
      .rx_data (rx_data),
      .acked   (acked),
      .scl     (scl),
      .sda     (sda)
  );

  // The step, for messages, and fixed seeds, so every run is the same.
  string step = "start";
  integer seed = 1;
  integer stretch_seed = 2;

  // ---- The target, which also checks the lines, between the clock's edges ----

  // What it does with the byte: gives target_byte, or takes one and answers
  // ACK if target_ack is 1.
  reg target_gives = 1'b0;
  reg [7:0] target_byte = 8'd0;
  reg target_ack = 1'b0;
  // It holds SCL low for up to this many cycles after SCL falls.
  integer stretch_most = 0;

  integer cycle = 0;
  integer starts = 0;
  integer stops = 0;
  integer bytes = 0;
  reg [7:0] target_got = 8'd0;  // The byte it took last
  reg controller_ack = 1'b0;  // 1: the controller ACKed the last byte given
  integer bit_n = 0;  // The bit on the lines, 8 for the ACK
  reg started = 1'b0;  // 1 from a start until SCL falls after it
  integer stretch_left = 0;
  reg last_scl = 1'b1;
  reg last_sda = 1'b1;
  // The cycles these last happened in.
  integer rise_at = -1000000;
  integer fall_at = -1000000;
  integer sda_at = -1000000;
  integer start_at = -1000000;
  integer stop_at = -1000000;

  // Sets SDA for the bit on the lines.
  task target_drive;
    begin
      if (target_gives) target_sda_low = bit_n < 8 && !target_byte[7-bit_n];
      else target_sda_low = bit_n == 8 && target_ack;
    end
  endtask

  always @(negedge clk) begin
    cycle = cycle + 1;
    if ((^{scl, sda, ready, done, acked, rx_data}) === 1'bx)
      $error("%s: unknown: scl %b, sda %b, ready %b, done %b, acked %b, rx_data %b", step, scl, sda,
             ready, done, acked, rx_data);
    if (reset) begin
      bit_n = 0;
      started = 1'b0;
      target_scl_low = 1'b0;
      target_sda_low = 1'b0;
      stretch_left = 0;
      rise_at = -1000000;
      fall_at = -1000000;
      start_at = -1000000;
      stop_at = -1000000;
    end else begin
      if (sda !== last_sda) begin
        if (scl && last_scl) begin
          // SDA changes while SCL is 1 only for a start or a stop. Half of
          // SCL's period before and after is what the I2C standard needs:
          // up to 4.7 us at 100 kHz.
          if (cycle - rise_at < 2 * Quarter)
            $error("%s: a start or stop %0d cycles after SCL rises, expected %0d or more", step,
                   cycle - rise_at, 2 * Quarter);
          if (sda) begin
            stops   = stops + 1;
            stop_at = cycle;
          end else begin
            if (cycle - stop_at < 2 * Quarter)
              $error("%s: a start %0d cycles after a stop, expected %0d or more", step,
                     cycle - stop_at, 2 * Quarter);
            starts   = starts + 1;
            started  = 1'b1;
            start_at = cycle;
          end
          // In a byte, it breaks the byte.
          if (bit_n != 0) $error("%s: a start or stop in the middle of a byte, at bit %0d", step, bit_n);
        end else if (scl !== last_scl) $error("%s: SCL and SDA change together", step);
        sda_at = cycle;
      end
      if (scl && !last_scl) begin
        if (cycle - fall_at < 2 * Quarter)
          $error("%s: SCL was 0 for %0d cycles, expected %0d or more", step, cycle - fall_at, 2 * Quarter);
        // SDA is in place a quarter before, whoever drives it.
        if (cycle - sda_at < Quarter)
          $error("%s: SDA changes %0d cycles before SCL rises, expected %0d or more", step,
                 cycle - sda_at, Quarter);
        rise_at = cycle;
      end
      // The bit is read once SCL has been 1 for a while, not at its edge.
      if (!scl && last_scl) begin
        if (cycle - rise_at < 2 * Quarter)
          $error("%s: SCL was 1 for %0d cycles, expected %0d or more", step, cycle - rise_at, 2 * Quarter);
        // Without stretching, it isn't much slower than asked either.
        if (bit_n != 0 && stretch_most == 0 && cycle - fall_at > 4 * Quarter + 4)
          $error("%s: SCL's period is %0d cycles, expected about %0d", step, cycle - fall_at, 4 * Quarter);
        if (started) begin
          if (cycle - start_at < 2 * Quarter)
            $error("%s: SCL falls %0d cycles after a start, expected %0d or more", step,
                   cycle - start_at, 2 * Quarter);
          started = 1'b0;
          bit_n   = 0;
          target_sda_low = 1'b0;
        end else begin
          // The bit has gone: last_sda is its value.
          if (bit_n < 8) target_got = {target_got[6:0], last_sda};
          else controller_ack = !last_sda;
          bit_n = bit_n + 1;
          if (bit_n == 9) begin
            bit_n = 0;
            bytes = bytes + 1;
            target_sda_low = 1'b0;
          end else target_drive;
        end
        fall_at = cycle;
        if (stretch_most != 0) stretch_left = $unsigned($random(stretch_seed)) % (stretch_most + 1);
      end
      target_scl_low = stretch_left != 0;
      if (stretch_left != 0) stretch_left = stretch_left - 1;
    end
    last_scl = scl;
    last_sda = sda;
  end

  integer dones = 0;
  always @(negedge clk) if (!reset && done) dones = dones + 1;

  // ---- The steps ----

  // Sets go for a cycle once it's ready. The inputs change right after, and
  // go is set again while the command runs: neither may matter.
  task give(input [1:0] what, input [7:0] data, input ack);
    begin
      while (ready !== 1'b1) @(posedge clk);
      go       <= 1'b1;
      command  <= what;
      tx_data  <= data;
      ack_read <= ack;
      @(posedge clk);
      go <= 1'b0;
      repeat (3 * Quarter) begin
        @(posedge clk);
        go       <= $random(seed);
        command  <= $random(seed);
        tx_data  <= $random(seed);
        ack_read <= $random(seed);
      end
      go <= 1'b0;
    end
  endtask

  // One command, checked at both ends.
  task run(input [1:0] what, input [7:0] data, input ack);
    integer was_starts;
    integer was_stops;
    integer was_bytes;
    integer was_dones;
    integer waited;
    begin
      @(negedge clk);
      #1;
      was_starts = starts;
      was_stops = stops;
      was_bytes = bytes;
      was_dones = dones;
      // What the target will do, from the first bit on.
      target_gives = what == Read;
      target_byte = data;
      target_ack = ack;
      if (what == Read) target_drive;
      give(what, data, ack);
      waited = 0;
      while (dones == was_dones) begin
        @(negedge clk);
        #1;
        waited = waited + 1;
        if (waited > 60 * Quarter + 12 * stretch_most) $fatal(1, "%s: command %0d never ends", step, what);
      end
      if (ready !== 1'b1) $error("%s: ready is %b with done", step, ready);
      repeat (3) @(negedge clk);
      #1;
      if (dones != was_dones + 1) $error("%s: done was 1 for %0d cycles", step, dones - was_dones);
      if (starts - was_starts != (what == Start ? 1 : 0) || stops - was_stops != (what == Stop ? 1 : 0)
          || bytes - was_bytes != (what == Write || what == Read ? 1 : 0))
        $error("%s: command %0d made %0d starts, %0d stops and %0d bytes", step, what,
               starts - was_starts, stops - was_stops, bytes - was_bytes);
      if (what == Write) begin
        if (target_got !== data) $error("%s: the target got %h, expected %h", step, target_got, data);
        if (acked !== ack) $error("%s: acked is %b, expected %b", step, acked, ack);
      end
      if (what == Read) begin
        if (rx_data !== data) $error("%s: read %h, expected %h", step, rx_data, data);
        if (controller_ack !== ack)
          $error("%s: the controller's ACK is %b, expected %b", step, controller_ack, ack);
      end
      // Between commands it keeps SCL low, and after a stop both are free.
      if (what == Stop) begin
        if (scl !== 1'b1 || sda !== 1'b1) $error("%s: scl %b, sda %b after a stop", step, scl, sda);
      end else if (scl !== 1'b0) $error("%s: scl is %b after command %0d", step, scl, what);
    end
  endtask

  // A write, a repeated start and a read, as reading a sensor's registers.
  task conversation(input integer count);
    integer n;
    begin
      run(Start, 8'd0, 1'b0);
      run(Write, 8'ha0, 1'b1);
      for (n = 0; n < count; n = n + 1) run(Write, n == 0 ? 8'hff : n == 1 ? 8'h00 : $random(seed), $random(seed));
      run(Start, 8'd0, 1'b0);
      run(Write, 8'ha1, 1'b1);
      for (n = 0; n < count; n = n + 1) run(Read, n == 0 ? 8'h00 : n == 1 ? 8'hff : $random(seed), n != count - 1);
      run(Stop, 8'd0, 1'b0);
    end
  endtask

  integer round;
  integer n;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, i2c_tb);
    repeat (5) @(posedge clk);
    if (scl !== 1'b1 || sda !== 1'b1 || ready !== 1'b1)
      $error("at the start: scl %b, sda %b, ready %b", scl, sda, ready);

    // The first round starts without a reset, from the values the FPGA
    // loads, and the second after one in the middle of a byte.
    for (round = 0; round < 2; round = round + 1) begin
      step = "no stretching";
      stretch_most = 0;
      conversation(8);
      step = "one conversation after another";
      repeat (3) conversation(2);
      step = "short clock stretching";
      stretch_most = 3 * Quarter;
      conversation(8);
      step = "long clock stretching";
      stretch_most = 40 * Quarter;
      conversation(4);
      stretch_most = 0;
      repeat (41 * Quarter) @(posedge clk);

      step = "reset in the middle of a byte";
      for (n = 0; n < 8; n = n + 1) begin
        run(Start, 8'd0, 1'b0);
        run(Write, 8'h5a, 1'b1);
        run(Read, 8'h3c, 1'b1);
        target_gives = 1'b0;
        target_ack = 1'b1;
        give(Write, 8'h00, 1'b0);
        repeat (n * 5 * Quarter) @(posedge clk);
        reset <= 1'b1;
        repeat (2) @(posedge clk);
        @(negedge clk);
        #1;
        if (scl !== 1'b1 || sda !== 1'b1 || done !== 1'b0 || rx_data !== 8'd0 || acked !== 1'b0)
          $error("%s: during reset, scl %b, sda %b, done %b, rx_data %h, acked %b", step, scl, sda,
                 done, rx_data, acked);
        repeat (4 * Quarter) @(posedge clk);
        reset <= 1'b0;
        repeat (3) @(posedge clk);
        if (ready !== 1'b1) $error("%s: ready is %b afterwards", step, ready);
        repeat (50 * Quarter) @(posedge clk);
        if (scl !== 1'b1 || sda !== 1'b1) $error("%s: scl %b, sda %b afterwards", step, scl, sda);
      end
    end
    $display("%0d bytes, %0d starts, %0d stops", bytes, starts, stops);
    $finish;
  end
endmodule
