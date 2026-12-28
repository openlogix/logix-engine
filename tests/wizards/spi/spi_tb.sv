// Tests the SPI Controller Wizard's module against a device that sends and
// receives words, and checks SCK, MOSI and CS_N in every clock cycle.
//
// Macros (cases.json): CLOCK_HZ and SCK_HZ, what the module must run at;
// MODE, the SPI mode, 0 to 3; BITS, a transfer's bits; LSB_FIRST, when bit 0
// goes first; SET_PARAMETERS, when the instantiation sets all its parameters.
`timescale 1ns / 1ps

module spi_tb;
  localparam integer Bits = `BITS;
  localparam [1:0] Mode = `MODE;
  localparam reg Cpol = Mode[1];
  localparam reg Cpha = Mode[0];
  // SCK's half period in clock cycles: the shortest that isn't too fast.
  localparam integer Half = (`CLOCK_HZ + 2 * `SCK_HZ - 1) / (2 * `SCK_HZ);
  // The words the device sends, again and again.
  localparam integer Words = 64;

  reg clk = 1'b0;
  always #(0.5e9 / `CLOCK_HZ) clk = ~clk;

  reg reset = 1'b0;
  reg start = 1'b0;
  reg [Bits-1:0] tx_data = 0;
  reg hold = 1'b0;
  wire ready;
  wire [Bits-1:0] rx_data;
  wire rx_valid;
  wire sck;
  wire mosi;
  reg miso = 1'bx;
  wire cs_n;

  spi
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ(`CLOCK_HZ), .SCK_HZ(`SCK_HZ), .BITS(`BITS))
`endif
  dut (
      .clk     (clk),
      .reset   (reset),
      .start   (start),
      .tx_data (tx_data),
      .hold    (hold),
      .ready   (ready),
      .rx_data (rx_data),
      .rx_valid(rx_valid),
      .sck     (sck),
      .mosi    (mosi),
      .miso    (miso),
      .cs_n    (cs_n)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  function automatic [Bits-1:0] random_word(input integer unused);
    reg [63:0] r;
    begin
      r = {$random(seed), $random(seed)};
      random_word = r[Bits-1:0];
    end
  endfunction

  // ---- The device, which also checks the lines, between the clock's edges ----

  integer cycle = 0;
  reg [Bits-1:0] device_words[Words];
  integer device_word = 0;  // The word it sends now
  reg [Bits-1:0] device_got;  // The word it received last
  integer device_count = 0;  // Words received
  integer selections = 0;  // Times cs_n fell
  integer bit_n = 0;  // The bit of the word on the lines
  reg [Bits-1:0] coming;
  reg last_sck = Cpol;
  reg last_cs_n = 1'b1;
  reg last_mosi = 1'b0;
  // The cycles these last happened in.
  integer sck_at = 0;
  integer mosi_at = 0;
  integer read_at = -1000000;
  integer cs_at = -1000000;

  // Where the word's nth bit on the line belongs.
  function automatic integer place(input integer n);
`ifdef LSB_FIRST
    place = n;
`else
    place = Bits - 1 - n;
`endif
  endfunction

  function automatic bit_out(input integer n);
    bit_out = device_words[device_word%Words][place(n)];
  endfunction

  always @(negedge clk) begin
    cycle = cycle + 1;
    if ((^{sck, mosi, cs_n, ready, rx_valid}) === 1'bx)
      $error("%s: an output is unknown: sck %b, mosi %b, cs_n %b, ready %b, rx_valid %b", step, sck,
             mosi, cs_n, ready, rx_valid);
    if (reset) begin
      // Whatever was going on has stopped.
      bit_n = 0;
      miso  = 1'bx;
      cs_at = -1000000;
    end else begin
      if (mosi !== last_mosi) begin
        mosi_at = cycle;
        if (!cs_n && cycle - read_at < Half)
          $error("%s: mosi changes %0d cycles after the device read it, expected %0d or more", step,
                 cycle - read_at, Half);
      end
      if (last_cs_n && !cs_n) begin
        if (cycle - cs_at < Half)
          $error("%s: cs_n was high for %0d cycles, expected %0d or more", step, cycle - cs_at, Half);
        selections = selections + 1;
        cs_at = cycle;
        sck_at = cycle;
        bit_n = 0;
        if (!Cpha) miso = bit_out(0);
      end
      if (!last_cs_n && cs_n) begin
        if (bit_n != 0) $error("%s: cs_n rises in the middle of a word, at bit %0d", step, bit_n);
        if (cycle - sck_at < Half)
          $error("%s: cs_n rises %0d cycles after SCK's last edge, expected %0d or more", step,
                 cycle - sck_at, Half);
        cs_at = cycle;
        // Nobody drives the line now.
        miso  = 1'bx;
      end
      if (cs_n && sck !== Cpol) $error("%s: sck is %b with cs_n high", step, sck);
      if (!cs_n && sck !== last_sck) begin
        // The first edge may come later, never sooner.
        if (cycle - sck_at < Half || ((bit_n != 0 || sck === Cpol) && cycle - sck_at != Half))
          $error("%s: SCK's half period is %0d cycles in bit %0d, expected %0d", step,
                 cycle - sck_at, bit_n, Half);
        sck_at = cycle;
        if ((sck !== Cpol) != Cpha) begin
          // The edge data is read on.
          read_at = cycle;
          if (cycle - mosi_at < Half)
            $error("%s: mosi changed %0d cycles before the device reads it, expected %0d or more",
                   step, cycle - mosi_at, Half);
          coming[place(bit_n)] = mosi;
        end
        if (sck === Cpol) begin
          // The bit has gone.
          bit_n = bit_n + 1;
          if (bit_n == Bits) begin
            bit_n = 0;
            device_got = coming;
            device_count = device_count + 1;
            device_word = device_word + 1;
          end
          if (!Cpha) miso = bit_out(bit_n);
        end else if (Cpha) miso = bit_out(bit_n);
      end
    end
    last_sck  = sck;
    last_cs_n = cs_n;
    last_mosi = mosi;
  end

  // The words the module says it received.
  integer received = 0;
  reg [Bits-1:0] received_word;
  always @(negedge clk)
    if (!reset && rx_valid) begin
      received = received + 1;
      received_word = rx_data;
    end

  // ---- The steps ----

  task wait_ready;
    integer waited;
    begin
      waited = 0;
      while (ready !== 1'b1) begin
        @(posedge clk);
        waited = waited + 1;
        if (waited > (2 * Bits + 10) * Half) $fatal(1, "%s: ready stays 0", step);
      end
    end
  endtask

  // One transfer, checked at both ends. The inputs change right after it
  // starts, and start is set again while it runs: neither may matter.
  task transfer(input keep);
    reg [Bits-1:0] sent;
    reg [Bits-1:0] expected;
    integer count_before;
    integer received_before;
    integer selections_before;
    reg was_selected;
    begin
      wait_ready;
      sent = random_word(0);
      expected = device_words[device_word%Words];
      count_before = device_count;
      received_before = received;
      selections_before = selections;
      was_selected = !cs_n;
      start   <= 1'b1;
      tx_data <= sent;
      hold    <= keep;
      @(posedge clk);
      start <= 1'b0;
      repeat (Bits * Half) begin
        @(posedge clk);
        start   <= $random(seed);
        tx_data <= random_word(0);
        hold    <= $random(seed);
        if (ready !== 1'b0) $error("%s: ready is %b during a transfer", step, ready);
      end
      start <= 1'b0;
      @(posedge clk);
      wait_ready;
      @(negedge clk);
      #1;
      if (device_count != count_before + 1)
        $error("%s: the device got %0d words, expected 1", step, device_count - count_before);
      else if (device_got !== sent) $error("%s: the device got %h, expected %h", step, device_got, sent);
      if (received != received_before + 1)
        $error("%s: rx_valid was 1 for %0d cycles, expected 1", step, received - received_before);
      else if (received_word !== expected)
        $error("%s: received %h, expected %h", step, received_word, expected);
      if (rx_data !== expected) $error("%s: rx_data is %h afterwards, expected %h", step, rx_data, expected);
      if (cs_n !== !keep) $error("%s: cs_n is %b afterwards with hold %b", step, cs_n, keep);
      if (selections != selections_before + (was_selected ? 0 : 1))
        $error("%s: cs_n fell %0d times", step, selections - selections_before);
    end
  endtask

  integer i;
  integer n;
  integer round;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, spi_tb);
    for (i = 0; i < Words; i = i + 1) device_words[i] = random_word(0);
    repeat (3) @(posedge clk);
    if (cs_n !== 1'b1 || sck !== Cpol || ready !== 1'b1)
      $error("at the start: cs_n %b, sck %b, ready %b", cs_n, sck, ready);

    // The first round starts without a reset, from the values the FPGA
    // loads, and the second after one in the middle of a transfer.
    for (round = 0; round < 2; round = round + 1) begin
      step = "transfers one after another";
      repeat (30) transfer(1'b0);
      step = "transfers with pauses";
      repeat (10) begin
        repeat ($unsigned($random(seed)) % (4 * Half + 4)) @(posedge clk);
        transfer(1'b0);
      end
      step = "transfers with cs_n held";
      repeat (5) begin
        repeat (3) transfer(1'b1);
        repeat ($unsigned($random(seed)) % (4 * Half + 4)) @(posedge clk);
        if (cs_n !== 1'b0) $error("%s: cs_n is %b during a pause", step, cs_n);
        transfer(1'b1);
        transfer(1'b0);
      end

      step = "reset in the middle of a transfer";
      // At several places of it, and once with cs_n held between two.
      for (n = 0; n < 6; n = n + 1) begin
        if (n == 5) transfer(1'b1);
        else begin
          wait_ready;
          start   <= 1'b1;
          hold    <= 1'b1;
          tx_data <= {Bits{1'b1}};
          @(posedge clk);
          start <= 1'b0;
          repeat (1 + (2 * Bits + 1) * Half * n / 5) @(posedge clk);
        end
        i = received;
        reset <= 1'b1;
        repeat (2) @(posedge clk);
        @(negedge clk);
        if (cs_n !== 1'b1 || sck !== Cpol || rx_valid !== 1'b0 || rx_data !== 0)
          $error("%s: during reset, cs_n %b, sck %b, rx_valid %b, rx_data %h", step, cs_n, sck,
                 rx_valid, rx_data);
        @(posedge clk) reset <= 1'b0;
        repeat ((2 * Bits + 4) * Half) @(posedge clk);
        if (received != i || cs_n !== 1'b1 || ready !== 1'b1)
          $error("%s: after reset, %0d words received, cs_n %b, ready %b", step, received - i, cs_n,
                 ready);
        transfer(1'b0);
      end
    end
    $display("%0d words each way", received);
    $finish;
  end
endmodule
