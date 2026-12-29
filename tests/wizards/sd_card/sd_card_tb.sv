// Tests the SD Card Wizard's module against a model of a card, which starts
// as a real one does, checks every checksum, and can fail in many ways.
//
// Macros (cases.json): CLOCK_HZ, the module's clock; SCK_HZ, the fastest SCK
// it may use once the card has started; WRITES, when the module writes too;
// NO_CARD, to test no card and cards that stop answering, or BAD_CARDS, slow
// cards and cards it can't use, instead of the usual reads and writes: these
// take seconds of simulated time. ALL_CARDS, when the module takes cards of 2
// GB or less too; CARD, the card used: 0, SDHC or SDXC (the default), 1, a card
// of 2 GB or less, and 2, an old one, from before SDHC.
`timescale 1ns / 1ps

`ifndef CARD
`define CARD 0
`endif

module sd_card_tb;
  localparam real CycleNs = 1.0e9 / `CLOCK_HZ;
  // SCK's half period in clock cycles: the shortest that isn't too fast.
  localparam integer Fast = (`CLOCK_HZ + 2 * `SCK_HZ - 1) / (2 * `SCK_HZ);
  localparam integer Slow = (`CLOCK_HZ + 2 * 400000 - 1) / (2 * 400000);
  // The blocks the model keeps: the block's number's low bits.
  localparam integer Kept = 8;

  reg clk = 1'b0;
  always #(CycleNs / 2) clk = ~clk;

  reg reset = 1'b0;
  reg read = 1'b0;
  reg write = 1'b0;
  reg [31:0] block = 32'd0;
  wire [7:0] rd_data;
  wire rd_valid;
  reg [7:0] wr_data = 8'hxx;
  wire ready;
  wire busy;
  wire error;
  wire cs_n;
  wire sck;
  wire mosi;
`ifdef WRITES
  wire wr_taken;
`else
  wire wr_taken = 1'b0;
`endif

  // ---- The card ----

  // What it is: these change between tests.
  reg present = 1'b1;
  reg answers_version = `CARD != 2;  // 0: an old card, before SDHC
  reg high_capacity = `CARD == 0;  // 0: a card of 2 GB or less
  reg powered = 1'b1;  // 0: it says that its power isn't up yet
  integer start_tries = 3;  // The times it's asked to start before it has
  // What goes wrong, once or while set.
  reg bad_read_checksum = 1'b0;
  reg no_data = 1'b0;
  reg error_mark = 1'b0;
  reg refuse_command = 1'b0;
  reg refuse_data = 1'b0;
  reg bad_status = 1'b0;
  reg never_written = 1'b0;
  // How long it takes before the data, and to write.
  real read_ns = 50.0e3;
  real write_ns = 80.0e3;

  reg [7:0] memory[Kept*512];
  reg card_out = 1'b1;
  // The pull-up of a real slot: no card gives 1s. A real card changes its
  // output up to 14 ns after SCK falls, and it's released with cs_n high.
  wire #14 card_line = card_out;
  wire miso = present && !cs_n ? card_line : 1'b1;

  sd_card dut (
      .clk     (clk),
      .reset   (reset),
      .read    (read),
`ifdef WRITES
      .write   (write),
      .wr_data (wr_data),
      .wr_taken(wr_taken),
`endif
      .block   (block),
      .rd_data (rd_data),
      .rd_valid(rd_valid),
      .ready   (ready),
      .busy    (busy),
      .error   (error),
      .cs_n    (cs_n),
      .sck     (sck),
      .mosi    (mosi),
      .miso    (miso)
  );

  // The test, for messages, and a fixed seed, so every run is the same.
  string test = "start";
  integer seed = 1;

  // CRC7 of a command's 5 bytes, and CRC16 of a data block, bit by bit.
  function automatic [6:0] crc7(input [39:0] bits);
    integer k;
    begin
      crc7 = 7'd0;
      for (k = 39; k >= 0; k = k - 1)
        crc7 = {crc7[5:0], 1'b0} ^ (crc7[6] ^ bits[k] ? 7'h09 : 7'h00);
    end
  endfunction
  function automatic [15:0] crc16(input [15:0] was, input [7:0] value);
    integer k;
    begin
      crc16 = was;
      for (k = 7; k >= 0; k = k - 1)
        crc16 = {crc16[14:0], 1'b0} ^ (crc16[15] ^ value[k] ? 16'h1021 : 16'h0000);
    end
  endfunction

  reg spi_mode = 1'b0;
  reg checks = 1'b0;  // It checks the checksums
  reg starting = 1'b1;
  reg sized = 1'b0;  // Its blocks are set to 512 bytes
  reg app_command = 1'b0;
  integer tries = 0;
  integer free_clocks = 0;  // SCK periods with cs_n high since it was put in
  integer gap_clocks = 0;  // The same, since the last command
  reg started = 1'b0;  // It has told its kind, so SCK may be fast
  integer commands = 0;
  integer reads = 0;
  integer writes_done = 0;
  integer refused = 0;  // Numbers it couldn't take
  reg [31:0] asked_block;  // The last block it was asked for
  // The bytes it still has to send, the next first.
  reg [7:0] queue[$];
  integer bits = 0;
  reg [7:0] coming;
  reg [47:0] frame;
  integer frame_bytes = 0;
  // Data from the module: 0 none, 1 waiting for its mark, 2 the bytes.
  integer taking = 0;
  integer taken_bytes = 0;
  reg [7:0] page[512];
  reg [15:0] page_crc;
  reg [15:0] page_sum;
  real busy_until = 0;
  reg writing = 1'b0;
  reg reading = 1'b0;
  real data_at = 0;
  reg [7:0] going = 8'hff;

  // A new card, or one whose power went.
  task put_in;
    begin
      present = 1'b1;
      spi_mode = 1'b0;
      checks = 1'b0;
      starting = 1'b1;
      app_command = 1'b0;
      tries = 0;
      free_clocks = 0;
      started = 1'b0;
      queue = {};
      taking = 0;
      reading = 1'b0;
      writing = 1'b0;
      busy_until = 0;
    end
  endtask

  task answer(input [7:0] value);
    begin
      // A card may take up to 8 bytes to answer.
      repeat ($urandom(seed) % 8) queue.push_back(8'hff);
      queue.push_back(value);
    end
  endtask

  task run_command(input [47:0] f);
    reg [5:0] number;
    reg app;
    begin
      number = f[45:40];
      app = app_command;
      app_command = 1'b0;
      commands = commands + 1;
      if (f[47:46] != 2'b01 || !f[0]) $error("%s: a command of %h", test, f);
      if (f[7:1] != crc7(f[47:8])) $error("%s: command %0d's checksum is wrong: %h", test, number, f);
      if ($realtime < busy_until) $error("%s: command %0d while the card is busy", test, number);
      if (!spi_mode && number != 6'd0) $error("%s: command %0d before command 0", test, number);
      if (gap_clocks < 8) $error("%s: command %0d, %0d clocks after the last", test, number, gap_clocks);
      gap_clocks = 0;
      if (free_clocks < 74) $error("%s: command %0d after only %0d clocks", test, number, free_clocks);
      case (number)
        6'd0: begin
          spi_mode = 1'b1;
          checks = 1'b0;
          sized = 1'b0;
          starting = 1'b1;
          started = 1'b0;
          tries = 0;
          if (f[39:8] != 0) $error("%s: command 0 with %h", test, f[39:8]);
          answer(8'h01);
        end
        6'd8:
        if (answers_version) begin
          if (f[39:8] != 32'h1aa) $error("%s: command 8 with %h", test, f[39:8]);
          answer(8'h01);
          queue.push_back(8'h00);
          queue.push_back(8'h00);
          queue.push_back(8'h01);
          queue.push_back(8'haa);
        end else answer(8'h05);
        6'd59: begin
          checks = f[8];
          answer(8'h01);
        end
        6'd55: begin
          app_command = 1'b1;
          answer({7'd0, starting});
        end
        6'd41: begin
          if (!app) $error("%s: command 41 without 55", test);
          if (!f[38]) $error("%s: command 41 doesn't say it takes SDHC", test);
          tries = tries + 1;
          if (tries >= start_tries) starting = 1'b0;
          answer({7'd0, starting});
        end
        6'd58: begin
          started = 1'b1;
          answer(8'h00);
          queue.push_back({powered, high_capacity, 6'd0});
          queue.push_back(8'hff);
          queue.push_back(8'h80);
          queue.push_back(8'h00);
        end
`ifdef ALL_CARDS
        6'd16: begin
          if (f[39:8] != 32'd512) $error("%s: command 16 with %h", test, f[39:8]);
          sized = 1'b1;
          answer(8'h00);
        end
`endif
        6'd13: begin
          answer(8'h00);
          queue.push_back(bad_status ? 8'h04 : 8'h00);
          bad_status = 1'b0;
        end
        6'd17, 6'd24: begin
          if (starting) $error("%s: command %0d before the card has started", test, number);
          if (!checks) $error("%s: command %0d without the card's checks", test, number);
          // A small card's numbers are bytes, it needs its blocks' size, and it
          // refuses a number inside a block or past its 2 GB.
          asked_block = high_capacity ? f[39:8] : f[39:8] / 512;
          if (!high_capacity && !sized) $error("%s: command %0d before command 16", test, number);
          if (!high_capacity && (f[39] || f[16:8] != 0)) begin
            refused = refused + 1;
            answer(8'h40);
          end else if (refuse_command) answer(8'h40);
          else begin
            answer(8'h00);
            if (number == 6'd17) begin
              reading = 1'b1;
              data_at = $realtime + read_ns;
            end else taking = 1;
          end
          refuse_command = 1'b0;
        end
        default: $error("%s: command %0d isn't expected", test, number);
      endcase
    end
  endtask

  // A whole byte came in.
  task byte_in(input [7:0] value);
    integer k;
    begin
      if (taking == 1 && queue.size() == 0) begin
        if (value == 8'hfe) begin
          taking = 2;
          taken_bytes = 0;
          page_crc = 16'd0;
        end else if (value != 8'hff) $error("%s: %h before the data's mark", test, value);
      end else if (taking == 2) begin
        if (taken_bytes < 512) begin
          page[taken_bytes] = value;
          page_crc = crc16(page_crc, value);
        end else page_sum = {page_sum[7:0], value};
        taken_bytes = taken_bytes + 1;
        if (taken_bytes == 514) begin
          taking = 0;
          if (page_sum != page_crc)
            $error("%s: the data's checksum is %h, expected %h", test, page_sum, page_crc);
          if (refuse_data) queue.push_back(8'heb);
          else begin
            queue.push_back(8'he5);
            for (k = 0; k < 512; k = k + 1) memory[asked_block%Kept*512+k] = page[k];
            writes_done = writes_done + 1;
            writing = 1'b1;
            busy_until = $realtime + (never_written ? 1.0e12 : write_ns);
          end
          refuse_data = 1'b0;
        end
      end else if (frame_bytes != 0 || value[7:6] == 2'b01) begin
        frame = {frame[39:0], value};
        frame_bytes = frame_bytes + 1;
        if (frame_bytes == 6) begin
          frame_bytes = 0;
          queue = {};
          run_command(frame);
        end
      end else if (value != 8'hff) $error("%s: %h between commands", test, value);
    end
  endtask

  // The byte that goes out next.
  task next_out;
    integer k;
    reg [15:0] sum;
    begin
      going = 8'hff;
      if (queue.size() != 0) going = queue.pop_front();
      else if (writing) begin
        if ($realtime < busy_until) going = 8'h00;
        else writing = 1'b0;
      end else if (reading && !no_data && $realtime >= data_at) begin
        reading = 1'b0;
        if (error_mark) going = 8'h08;
        else begin
          reads = reads + 1;
          going = 8'hfe;
          sum = 16'd0;
          for (k = 0; k < 512; k = k + 1) begin
            queue.push_back(memory[asked_block%Kept*512+k]);
            sum = crc16(sum, memory[asked_block%Kept*512+k]);
          end
          if (bad_read_checksum) sum = sum ^ 16'h0100;
          bad_read_checksum = 1'b0;
          queue.push_back(sum[15:8]);
          queue.push_back(sum[7:0]);
        end
        error_mark = 1'b0;
      end
    end
  endtask

  always @(posedge sck) begin
    if (cs_n) begin
      free_clocks = free_clocks + 1;
      gap_clocks  = gap_clocks + 1;
    end
    else if (present) begin
      coming = {coming[6:0], mosi};
      bits   = bits + 1;
      if (bits == 8) byte_in(coming);
    end
  end
  always @(negedge sck)
    if (!cs_n && present) begin
      if (bits == 8) begin
        bits = 0;
        next_out;
      end
      card_out = going[7-bits];
    end
  // After a failure the card starts again, slowly.
  always @(posedge error) started = 1'b0;
  // cs_n ends whatever was on the lines.
  always @(cs_n) begin
    if (cs_n === 1'b1 && bits != 0 && !reset) $error("%s: cs_n rises in the middle of a byte", test);
    if (sck !== 1'b0) $error("%s: sck is %b as cs_n changes", test, sck);
    bits = 0;
    frame_bytes = 0;
    card_out = 1'b1;
    queue = {};
    taking = 0;
    reading = 1'b0;
  end

  // ---- The lines' timing, between the clock's edges ----

  integer cycle = 0;
  integer sck_at = 0;
  integer mosi_at = 0;
  reg last_sck = 1'b0;
  reg last_mosi = 1'b1;
  // The shortest half period allowed now. The answer to the last command that
  // starts the card comes at the slow speed.
  integer shortest = Slow;
  always @(negedge clk) begin
    cycle = cycle + 1;
    if ((^{cs_n, sck, mosi, ready, busy, error, rd_valid, rd_data, wr_taken}) === 1'bx)
      $error("%s: unknown: cs_n %b, sck %b, mosi %b, ready %b, busy %b, error %b, rd_valid %b, rd_data %b",
             test, cs_n, sck, mosi, ready, busy, error, rd_valid, rd_data);
    if (ready && busy) $error("%s: ready and busy are both 1", test);
    if (reset) shortest = Slow;
    else if (cs_n) shortest = started ? Fast : Slow;
    if (mosi !== last_mosi) begin
      if (sck && !reset) $error("%s: mosi changes while SCK is high", test);
      mosi_at = cycle;
    end
    if (sck !== last_sck && !reset) begin
      if (cycle - sck_at < shortest)
        $error("%s: SCK's half period is %0d cycles", test, cycle - sck_at);
      if (sck && cycle - mosi_at < shortest)
        $error("%s: mosi changes %0d cycles before SCK rises", test, cycle - mosi_at);
      sck_at = cycle;
    end
    last_sck  = sck;
    last_mosi = mosi;
  end

  // ---- The module's user ----

  reg [7:0] to_write[512];
  integer taken = 0;
  integer came = 0;
  integer wrong = 0;
  reg [31:0] where = 32'd0;
  integer last_came_at = 0;
  always @(posedge clk)
    if (wr_taken) begin
      taken = taken + 1;
      wr_data <= taken < 512 ? to_write[taken] : 8'hxx;
    end
  always @(negedge clk)
    if (rd_valid) begin
      if (rd_data !== memory[where%Kept*512+came]) wrong = wrong + 1;
      if (came != 0 && cycle - last_came_at < 16 * Fast)
        $error("%s: rd_valid after only %0d cycles", test, cycle - last_came_at);
      last_came_at = cycle;
      came = came + 1;
    end

  task wait_ready(input real limit_ns);
    real limit;
    begin
      limit = $realtime + limit_ns;
      while (ready !== 1'b1) begin
        @(posedge clk);
        if ($realtime > limit) $fatal(1, "%s: ready stays 0", test);
      end
    end
  endtask

  // One read or write. The inputs change right after, and the requests are
  // set again while it runs: neither may matter.
  task run(input is_write, input both, input [31:0] n);
    real limit;
    begin
      taken = 0;
      came  = 0;
      wrong = 0;
      where = n;
      wr_data <= to_write[0];
      read    <= !is_write || both;
      write   <= is_write;
      block   <= n;
      @(posedge clk);
      read  <= 1'b0;
      write <= 1'b0;
      block <= ~n;
      @(posedge clk);
      if (busy !== 1'b1 || ready !== 1'b0 || error !== 1'b0)
        $error("%s: after a request, busy is %b, ready %b, error %b", test, busy, ready, error);
      repeat (300) begin
        @(posedge clk);
        read  <= $urandom(seed);
        write <= $urandom(seed);
      end
      read  <= 1'b0;
      write <= 1'b0;
      limit = $realtime + 2.0e9;
      while (busy !== 1'b0) begin
        @(posedge clk);
        if ($realtime > limit) $fatal(1, "%s: busy stays 1", test);
      end
      if (asked_block !== n) $error("%s: the card was asked for block %h, expected %h", test, asked_block, n);
    end
  endtask

  // A read that must go well.
  // On a small card, the block in its 2 GB with the same low bits.
  task good_read(input [31:0] any);
    reg [31:0] n;
    begin
      n = high_capacity ? any : any % 32'h0040_0000;
      wait_ready(1.0e6);
      run(1'b0, 1'b0, n);
      if (error !== 1'b0) $error("%s: reading block %h failed", test, n);
      if (ready !== 1'b1) $error("%s: ready is %b after a read", test, ready);
      if (came != 512 || wrong != 0) $error("%s: %0d bytes came, %0d of them wrong", test, came, wrong);
    end
  endtask

  // A write that must go well, and change nothing else.
  task good_write(input [31:0] any);
    reg [31:0] n;
    integer k;
    integer bad;
    reg [7:0] want[Kept*512];
    begin
      n = high_capacity ? any : any % 32'h0040_0000;
      for (k = 0; k < 512; k = k + 1) to_write[k] = $urandom(seed);
      for (k = 0; k < Kept * 512; k = k + 1) want[k] = memory[k];
      for (k = 0; k < 512; k = k + 1) want[n%Kept*512+k] = to_write[k];
      wait_ready(1.0e6);
      run(1'b1, 1'b0, n);
      if (error !== 1'b0) $error("%s: writing block %h failed", test, n);
      if (ready !== 1'b1) $error("%s: ready is %b after a write", test, ready);
      if (taken != 512 || came != 0) $error("%s: %0d bytes taken, %0d came", test, taken, came);
      bad = 0;
      for (k = 0; k < Kept * 512; k = k + 1) if (memory[k] !== want[k]) bad = bad + 1;
      if (bad != 0) $error("%s: %0d bytes of the card are wrong", test, bad);
    end
  endtask

  // A read or a write that must fail, then the card starts again, and the
  // error stays until the next good read clears it.
  task failing(input is_write);
    begin
      wait_ready(1.0e6);
      run(is_write, 1'b0, 32'd5);
      if (error !== 1'b1) $error("%s: error is %b, expected 1", test, error);
      if (ready !== 1'b0) $error("%s: ready is %b right after a failure", test, ready);
      wait_ready(100.0e6);
      if (error !== 1'b1) $error("%s: error is gone once the card has started again", test);
      good_read(32'd5);
    end
  endtask

  // A block that a small card doesn't have, which must fail, not wrap around.
  task past_the_end(input [31:0] n);
    integer earlier;
    begin
      wait_ready(1.0e6);
      earlier = refused;
      came   = 0;
      read  <= 1'b1;
      block <= n;
      @(posedge clk) read <= 1'b0;
      repeat (2) @(posedge clk);
      wait (!busy);
      if (error !== 1'b1 || came != 0 || refused != earlier + 1)
        $error("%s: block %h: error is %b, %0d bytes came", test, n, error, came);
      wait_ready(100.0e6);
      good_read(32'd5);
    end
  endtask

  integer n;
  integer round;
  real was;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, sd_card_tb);
    for (n = 0; n < Kept * 512; n = n + 1) memory[n] = $urandom(seed);
    for (n = 0; n < 512; n = n + 1) to_write[n] = $urandom(seed);

`ifdef NO_CARD
    test = "no card";
    present = 1'b0;
    was = $realtime;
    wait (error);
    if ($realtime - was < 1.0e9 || $realtime - was > 1.7e9)
      $error("%s: error after %0.0f ms", test, ($realtime - was) / 1.0e6);
    if (ready !== 1'b0 || busy !== 1'b0) $error("%s: ready is %b, busy %b", test, ready, busy);
    if (commands != 0) $error("%s: %0d commands", test, commands);
    test = "a card is put in";
    put_in;
    wait_ready(100.0e6);
    @(negedge clk);
    if (error !== 1'b0) $error("%s: error stays 1", test);
    good_read(32'd5);
    test = "the card is taken out";
    present = 1'b0;
    asked_block = 32'd5;
    run(1'b0, 1'b0, 32'd5);
    if (error !== 1'b1 || came != 0) $error("%s: error is %b, %0d bytes came", test, error, came);
    put_in;
    wait_ready(100.0e6);
    if (error !== 1'b1) $error("%s: error is gone", test);
    test = "the data never comes";
    no_data = 1'b1;
    was = $realtime;
    run(1'b0, 1'b0, 32'd5);
    if (error !== 1'b1) $error("%s: error is %b", test, error);
    if ($realtime - was < 0.5e9 || $realtime - was > 1.7e9)
      $error("%s: it gave up after %0.0f ms", test, ($realtime - was) / 1.0e6);
    no_data = 1'b0;
    wait_ready(100.0e6);
    good_read(32'd5);
    test = "a write that never ends";
    never_written = 1'b1;
    run(1'b1, 1'b0, 32'd5);
    if (error !== 1'b1) $error("%s: error is %b", test, error);
    never_written = 1'b0;
    put_in;
    wait_ready(100.0e6);
    good_write(32'd5);
`elsif BAD_CARDS
    test = "a card that takes 0.9 s to start";
    reset <= 1'b1;
    repeat (3) @(posedge clk);
    put_in;
    start_tries = 1000000;
    @(posedge clk) reset <= 1'b0;
    #(0.9e9) start_tries = 1;
    wait_ready(20.0e6);
    if (error !== 1'b0) $error("%s: error is 1", test);
    test = "a card that never starts";
    reset <= 1'b1;
    repeat (3) @(posedge clk);
    put_in;
    start_tries = 1000000;
    @(posedge clk) reset <= 1'b0;
    #(1.7e9);
    if (error !== 1'b1 || ready !== 1'b0) $error("%s: error is %b, ready %b", test, error, ready);
    start_tries = 3;
    test = "a card whose power isn't up";
    reset <= 1'b1;
    repeat (3) @(posedge clk);
    put_in;
    powered = 1'b0;
    @(posedge clk) reset <= 1'b0;
    #(1.7e9);
    if (error !== 1'b1 || ready !== 1'b0) $error("%s: error is %b, ready %b", test, error, ready);
    powered = 1'b1;
  `ifdef ALL_CARDS
    // Cards of each kind, one after the other in the slot, with no reset.
    for (n = 0; n < 6; n = n + 1) begin
      test = n % 3 == 0 ? "an SDHC card" : n % 3 == 1 ? "a card of 2 GB or less" : "an old card";
      high_capacity   = n % 3 == 0;
      answers_version = n % 3 != 2;
      put_in;
      wait_ready(100.0e6);
      good_read(32'h89abcdef);
      present = 1'b0;
      run(1'b0, 1'b0, asked_block);
      if (error !== 1'b1) $error("%s: error is %b once it's out", test, error);
    end
  `else
    for (n = 0; n < 2; n = n + 1) begin
      test = n == 0 ? "a card of 2 GB or less" : "an old card";
      reset <= 1'b1;
      repeat (3) @(posedge clk);
      put_in;
      high_capacity   = n != 0;
      answers_version = n == 0;
      @(posedge clk) reset <= 1'b0;
      #(1.0e9);
      if (error !== 1'b0) $error("%s: error too early", test);
      #(0.7e9);
      if (error !== 1'b1 || ready !== 1'b0) $error("%s: error is %b, ready %b", test, error, ready);
    end
  `endif
`else
    // The first round starts without a reset, from the values the FPGA
    // loads, the second after one in the middle of a read, and the third
    // after one in the middle of a write.
    for (round = 0; round < 3; round = round + 1) begin
      test = "start";
      @(negedge clk);
      if (ready !== 1'b0 || busy !== 1'b0 || error !== 1'b0)
        $error("%s: at first, ready is %b, busy %b, error %b", test, ready, busy, error);
      wait_ready(100.0e6);
      if (error !== 1'b0) $error("%s: error is 1", test);
      if (reads != 0 && round == 0) $error("%s: it read before it was asked", test);
      test = "read";
      good_read(32'd0);
      good_read(32'h89abcdef);
      good_read(32'hffffffff);
      test = "read a block of 1s, and one of 0s";
      for (n = 0; n < 512; n = n + 1) memory[512+n] = 8'hff;
      for (n = 0; n < 512; n = n + 1) memory[1024+n] = 8'h00;
      good_read(32'd1);
      good_read(32'd2);
      test = "a card that takes its time";
      read_ns = 3.0e6;
      good_read(32'd3);
      read_ns = 0;
      good_read(32'd4);
      read_ns = 50.0e3;
  `ifdef WRITES
      test = "write";
      good_write(32'd6);
      good_write(32'h76543210);
      good_read(32'd6);
      write_ns = 5.0e6;
      good_write(32'd7);
      write_ns = 0;
      good_write(32'd7);
      write_ns = 80.0e3;
      good_read(32'd7);
      test = "read and write at once";
      n = writes_done;
      run(1'b1, 1'b1, 32'd3);
      if (came != 512 || wrong != 0 || taken != 0 || writes_done != n || error)
        $error("%s: %0d bytes came, %0d taken", test, came, taken);
  `endif
      test = "wrong checksum in a read";
      bad_read_checksum = 1'b1;
      failing(1'b0);
      test = "an error instead of data";
      error_mark = 1'b1;
      failing(1'b0);
      test = "a read refused";
      refuse_command = 1'b1;
      failing(1'b0);
      if (!high_capacity) begin
        test = "past the card's end";
        past_the_end(32'h0040_0005);  // Just past its 2 GB
        past_the_end(32'h0080_0005);  // Its first byte needs more than 32 bits
        past_the_end(32'hffff_ffff);
      end
  `ifdef WRITES
      test = "a write refused";
      refuse_command = 1'b1;
      failing(1'b1);
      test = "the data refused";
      refuse_data = 1'b1;
      failing(1'b1);
      test = "a write that fails in the card";
      bad_status = 1'b1;
      failing(1'b1);
  `endif

      if (round < 2) begin
        test = round == 0 ? "reset in the middle of a read" : "reset in the middle of a write";
        wait_ready(1.0e6);
        read  <= round == 0;
        write <= round != 0;
        block <= 32'd4;
        came = 0;
        where = 32'd4;
        wr_data <= 8'h55;
        @(posedge clk);
        read  <= 1'b0;
        write <= 1'b0;
        repeat (4000 * Fast + 600 * $rtoi(1.0e3 / CycleNs)) @(posedge clk);
        reset <= 1'b1;
        repeat (2) @(posedge clk);
        repeat (10) begin
          @(negedge clk);
          if (cs_n !== 1'b1 || sck !== 1'b0 || mosi !== 1'b1 || ready !== 1'b0 || busy !== 1'b0
              || error !== 1'b0 || rd_data !== 8'd0 || rd_valid !== 1'b0 || wr_taken !== 1'b0)
            $error("%s: during reset, cs_n %b, sck %b, mosi %b, ready %b, busy %b, error %b, rd_data %h",
                   test, cs_n, sck, mosi, ready, busy, error, rd_data);
        end
        put_in;
        @(posedge clk) reset <= 1'b0;
      end
    end
`endif
    $display("%0d commands, %0d reads, %0d writes", commands, reads, writes_done);
    $finish;
  end
endmodule
