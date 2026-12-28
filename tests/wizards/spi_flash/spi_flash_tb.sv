// Tests the SPI Flash Wizard's module against a model of the flash, which
// sleeps until it's woken, programs only erased bits, takes its time, and
// takes nothing but a status read meanwhile.
//
// Macros (cases.json): CLOCK_HZ and SCK_HZ, what the module must run at;
// ERASE_64K, when an erase is of a 64 KB block, not a 4 KB sector; HAS_SCK,
// when SCK is a port: on some FPGAs it goes through a cell of theirs, which
// a simulation leaves out; HAS_WP_HOLD, when the board wires the flash's
// write protect and hold pins; SET_PARAMETERS, when the instantiation sets
// the clock and SCK.
`timescale 1ns / 1ps

module spi_flash_tb;
  localparam real CycleNs = 1.0e9 / `CLOCK_HZ;
  // SCK's half period in clock cycles: the shortest that isn't too fast.
  localparam integer Half = (`CLOCK_HZ + 2 * `SCK_HZ - 1) / (2 * `SCK_HZ);
`ifdef ERASE_64K
  localparam integer EraseBytes = 65536;
  localparam [7:0] EraseCommand = 8'hd8;
`else
  localparam integer EraseBytes = 4096;
  localparam [7:0] EraseCommand = 8'h20;
`endif
  // The operations.
  localparam [1:0] Read = 2'd0;
  localparam [1:0] Program = 2'd1;
  localparam [1:0] Erase = 2'd2;
  // The part of the flash the model keeps: it repeats every 256 KB.
  localparam integer Kept = 262144;

  reg clk = 1'b0;
  always #(CycleNs / 2) clk = ~clk;

  reg reset = 1'b0;
  reg start = 1'b0;
  reg [1:0] op = 2'd0;
  reg [23:0] address = 24'd0;
  reg [23:0] length = 24'd0;
  reg [7:0] wr_data = 8'hxx;
  wire wr_taken;
  wire ready;
  wire [7:0] rd_data;
  wire rd_valid;
  wire cs_n;
  wire mosi;
  reg miso = 1'bz;
`ifdef HAS_SCK
  wire sck;
`else
  // What the module gives the cell.
  wire sck = dut.level;
`endif
`ifdef HAS_WP_HOLD
  wire wp_n;
  wire hold_n;
`endif

  spi_flash
`ifdef SET_PARAMETERS
  #(.CLOCK_HZ(`CLOCK_HZ), .SCK_HZ(`SCK_HZ))
`endif
  dut (
`ifdef HAS_SCK
      .sck     (sck),
`endif
`ifdef HAS_WP_HOLD
      .wp_n    (wp_n),
      .hold_n  (hold_n),
`endif
      .clk     (clk),
      .reset   (reset),
      .start   (start),
      .op      (op),
      .address (address),
      .length  (length),
      .wr_data (wr_data),
      .wr_taken(wr_taken),
      .ready   (ready),
      .rd_data (rd_data),
      .rd_valid(rd_valid),
      .cs_n    (cs_n),
      .mosi    (mosi),
      .miso    (miso)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The flash, which also checks the lines, between the clock's edges ----

  reg [7:0] memory[Kept];
  reg awake = 1'b0;
  reg write_enabled = 1'b0;
  real busy_until = 0;
  integer cycle = 0;
  integer reset_at = 0;  // When the module last started from nothing
  integer selections = 0;  // Since then
  integer programs = 0;
  integer erases = 0;
  integer status_reads = 0;
  // The command on the lines: its bits so far, and its parts.
  integer bits = 0;
  reg [7:0] coming;
  reg [7:0] flash_command;
  reg [23:0] flash_address;
  reg [7:0] page[256];
  reg page_set[256];
  integer page_bytes;
  reg [7:0] going;
  reg last_sck = 1'b0;
  reg last_cs_n = 1'b1;
  reg last_mosi = 1'b0;
  // The cycles these last happened in.
  integer sck_at = 0;
  integer cs_at = -1000000;
  integer mosi_at = 0;
  integer i;

  function automatic is_busy(input integer unused);
    is_busy = $realtime < busy_until;
  endfunction

  // A whole byte came in: `n` is its number, 0 for the command.
  task byte_in(input integer n, input [7:0] value);
    begin
      if (n == 0) begin
        flash_command = value;
        page_bytes = 0;
        for (i = 0; i < 256; i = i + 1) page_set[i] = 1'b0;
        if (value != 8'hab && !awake) $error("%s: command %h while the flash sleeps", step, value);
        if (value != 8'h05 && is_busy(0)) $error("%s: command %h while the flash is busy", step, value);
        if (value != 8'hab && value != 8'h03 && value != 8'h05 && value != 8'h06 && value != 8'h02
            && value != EraseCommand)
          $error("%s: unexpected command %h", step, value);
      end else if (flash_command == 8'h03 || flash_command == 8'h02 || flash_command == EraseCommand) begin
        if (n <= 3) flash_address = {flash_address[15:0], value};
        else if (flash_command == 8'h02) begin
          // Past the page's end it goes on at its start.
          i = (flash_address[7:0] + n - 4) % 256;
          page[i] = value;
          page_set[i] = 1'b1;
          page_bytes = page_bytes + 1;
        end else if (flash_command == EraseCommand) $error("%s: an erase with data", step);
      end else if (flash_command != 8'h05) $error("%s: command %h with data", step, flash_command);
    end
  endtask

  // The byte that goes out next, after `n` bytes came in.
  task next_out(input integer n);
    begin
      going = 8'hzz;
      if (flash_command == 8'h05) begin
        going = {6'd0, write_enabled, is_busy(0)};
        status_reads = status_reads + 1;
      end
      if (flash_command == 8'h03 && n >= 4) going = memory[(flash_address+n-4)%Kept];
    end
  endtask

  // CS_N went up: the command runs.
  task run_command;
    begin
      if (bits % 8 != 0) $error("%s: command %h ends in the middle of a byte", step, flash_command);
      case (flash_command)
        8'hab: awake = 1'b1;
        8'h06: write_enabled = 1'b1;
        8'h02:
        if (page_bytes != 0) begin
          if (!write_enabled) $error("%s: a program without its write enable", step);
          if (page_bytes > 256) $error("%s: a program of %0d bytes", step, page_bytes);
          for (i = 0; i < 256; i = i + 1)
            if (page_set[i])
              memory[{flash_address[17:8], i[7:0]}] = memory[{flash_address[17:8], i[7:0]}] & page[i];
          write_enabled = 1'b0;
          programs = programs + 1;
          busy_until = $realtime + 200.0e3;
        end
        EraseCommand: begin
          if (bits != 32) $error("%s: an erase of %0d bits", step, bits);
          if (!write_enabled) $error("%s: an erase without its write enable", step);
          for (i = 0; i < EraseBytes; i = i + 1)
            memory[(flash_address%Kept)/EraseBytes*EraseBytes+i] = 8'hff;
          write_enabled = 1'b0;
          erases = erases + 1;
          busy_until = $realtime + 1.0e6;
        end
        default: ;
      endcase
    end
  endtask

  always @(negedge clk) begin
    cycle = cycle + 1;
    if ((^{cs_n, sck, mosi, ready, rd_valid, wr_taken, rd_data}) === 1'bx)
      $error("%s: unknown: cs_n %b, sck %b, mosi %b, ready %b, rd_valid %b, wr_taken %b, rd_data %b",
             step, cs_n, sck, mosi, ready, rd_valid, wr_taken, rd_data);
`ifdef HAS_WP_HOLD
    if (wp_n !== 1'b1 || hold_n !== 1'b1) $error("%s: wp_n is %b, hold_n %b", step, wp_n, hold_n);
`endif
    if (reset) begin
      // What was on the lines is lost.
      bits = 0;
      miso = 1'bz;
      reset_at = cycle;
      selections = 0;
      cs_at = -1000000;
    end else begin
      if (last_cs_n && !cs_n) begin
        // The board's programmer may hold the lines for a while at first.
        if (selections == 0 && (cycle - reset_at) * CycleNs < 100.0e6)
          $error("%s: the first command comes after %0.0f ns", step, (cycle - reset_at) * CycleNs);
        // A byte's time, for the flash to notice.
        if (cycle - cs_at < 16 * Half)
          $error("%s: cs_n was high for %0d cycles, expected %0d or more", step, cycle - cs_at, 16 * Half);
        if (selections == 1 && (cycle - cs_at) * CycleNs < 50.0e3)
          $error("%s: a command %0.0f ns after the wake-up", step, (cycle - cs_at) * CycleNs);
        if (sck !== 1'b0) $error("%s: sck is %b as cs_n falls", step, sck);
        selections = selections + 1;
        bits = 0;
        flash_command = 8'h00;
        sck_at = cycle;
      end
      if (mosi !== last_mosi) mosi_at = cycle;
      if (!cs_n && !last_cs_n && sck !== last_sck) begin
        if (cycle - sck_at < Half || (bits % 8 != 0 && cycle - sck_at != Half))
          $error("%s: SCK's half period is %0d cycles, expected %0d", step, cycle - sck_at, Half);
        sck_at = cycle;
        if (sck) begin
          if (cycle - mosi_at < Half)
            $error("%s: mosi changes %0d cycles before SCK rises, expected %0d or more", step,
                   cycle - mosi_at, Half);
          coming = {coming[6:0], mosi};
          bits   = bits + 1;
          if (bits % 8 == 0) byte_in(bits / 8 - 1, coming);
        end else begin
          if (bits % 8 == 0) next_out(bits / 8);
          miso = going[7-bits%8];
        end
      end
      if (!last_cs_n && cs_n) begin
        if (sck !== 1'b0) $error("%s: sck is %b as cs_n rises", step, sck);
        run_command;
        miso  = 1'bz;
        cs_at = cycle;
      end
    end
    last_sck  = sck;
    last_cs_n = cs_n;
    last_mosi = mosi;
  end

  // ---- The module's user ----

  integer taken = 0;
  integer came = 0;
  reg [23:0] read_from;
  reg [7:0] to_write[512];
  // The next byte to program shows until it's taken, then the one after.
  always @(posedge clk) begin
    if (wr_taken && !reset) begin
      taken = taken + 1;
      wr_data <= to_write[taken%512];
    end
  end
  always @(negedge clk)
    if (rd_valid && !reset) begin
      if (rd_data !== memory[(read_from+came)%Kept])
        $error("%s: byte %0d read is %h, expected %h", step, came, rd_data, memory[(read_from+came)%Kept]);
      came = came + 1;
    end

  task wait_ready(input real limit_ns);
    real limit;
    begin
      limit = $realtime + limit_ns;
      while (ready !== 1'b1) begin
        @(posedge clk);
        if ($realtime > limit) $fatal(1, "%s: ready stays 0", step);
      end
    end
  endtask

  // Starts an operation. The inputs change right after, and start is set
  // again while it runs: neither may matter.
  task give(input [1:0] what, input [23:0] where, input [23:0] count);
    begin
      taken = 0;
      came = 0;
      read_from = where;
      wr_data <= to_write[0];
      start   <= 1'b1;
      op      <= what;
      address <= where;
      length  <= count;
      @(posedge clk);
      start <= 1'b0;
      repeat (50 * Half) begin
        @(posedge clk);
        start   <= $random(seed);
        op      <= $random(seed);
        address <= $random(seed);
        length  <= $random(seed);
      end
      start <= 1'b0;
      @(posedge clk);
    end
  endtask

  // One operation, whole.
  task run(input [1:0] what, input [23:0] where, input [23:0] count);
    integer was_programs;
    integer was_erases;
    begin
      wait_ready(1.0e6);
      was_programs = programs;
      was_erases = erases;
      give(what, where, count);
      wait_ready(3.0e6 + (count + 40) * 24 * Half * CycleNs);
      @(negedge clk);
      #1;
      if (is_busy(0)) $error("%s: ready is 1 while the flash is busy", step);
      if (cs_n !== 1'b1) $error("%s: cs_n is %b with ready", step, cs_n);
      if (came != (what == Read ? count : 0)) $error("%s: %0d bytes read, expected %0d", step, came, count);
      if (taken != (what == Program ? count : 0))
        $error("%s: %0d bytes taken, expected %0d", step, taken, count);
      if (programs - was_programs != (what == Program && count != 0 ? 1 : 0)
          || erases - was_erases != (what == Erase ? 1 : 0))
        $error("%s: operation %0d made %0d programs and %0d erases", step, what,
               programs - was_programs, erases - was_erases);
      if (flash_address !== where)
        $error("%s: the flash got address %h, expected %h", step, flash_address, where);
    end
  endtask

  // Programs `count` bytes of erased memory, then checks the page, and that
  // the byte before it and the one after it kept their values.
  task program_page(input [23:0] where, input integer count);
    integer n;
    integer base;
    reg [7:0] want[256];
    reg [7:0] before_it;
    reg [7:0] after_it;
    begin
      base = where % Kept / 256 * 256;
      before_it = memory[(base+Kept-1)%Kept];
      after_it = memory[(base+256)%Kept];
      for (n = 0; n < 256; n = n + 1) want[n] = memory[base+n];
      for (n = 0; n < 512; n = n + 1) to_write[n] = n == 0 ? 8'h5a : $random(seed);
      for (n = 0; n < count; n = n + 1) want[(where+n)%256] = to_write[n];
      run(Program, where, count);
      for (n = 0; n < 256; n = n + 1)
        if (memory[base+n] !== want[n])
          $error("%s: byte %0d of the page is %h, expected %h", step, n, memory[base+n], want[n]);
      if (memory[(base+Kept-1)%Kept] !== before_it || memory[(base+256)%Kept] !== after_it)
        $error("%s: it changed another page", step);
    end
  endtask

  // An erase of the sector or block that `where` is in, and only of it.
  task erase_at(input [23:0] where);
    integer n;
    integer base;
    begin
      base = where % Kept / EraseBytes * EraseBytes;
      memory[base] = 8'h00;
      memory[base+EraseBytes-1] = 8'h00;
      memory[(base+Kept-1)%Kept] = 8'h12;
      memory[(base+EraseBytes)%Kept] = 8'h34;
      run(Erase, where, $random(seed));
      for (n = 0; n < EraseBytes; n = n + 1)
        if (memory[base+n] !== 8'hff) $error("%s: byte %0d is %h after an erase", step, n, memory[base+n]);
      if (memory[(base+Kept-1)%Kept] !== 8'h12 || memory[(base+EraseBytes)%Kept] !== 8'h34)
        $error("%s: it erased more", step);
    end
  endtask

  integer round;
  integer n;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, spi_flash_tb);
    for (n = 0; n < Kept; n = n + 1) memory[n] = $random(seed);

    // The first round starts without a reset, from the values the FPGA
    // loads, the second after one in the middle of a read, and the third
    // after one in the middle of a program.
    for (round = 0; round < 3; round = round + 1) begin
      step = "start";
      wait_ready(110.0e6);
      if (!awake) $error("%s: ready is 1 with the flash asleep", step);
      if (selections != 1) $error("%s: %0d commands before ready", step, selections);

      step = "read";
      run(Read, 24'h020000, 24'd16);
      run(Read, 24'hfedcba, 24'd1);
      run(Read, 24'h0100fe, 24'd300);
      step = "read nothing";
      run(Read, 24'h020000, 24'd0);
      step = "erase";
      erase_at(24'h123456);
      step = "program a whole page";
      program_page(24'h123400, 256);
      step = "program one byte";
      program_page(24'h123501, 1);
      step = "program to the page's end";
      program_page(24'h1236f0, 16);
      step = "program past the page's end";
      program_page(24'h1237f0, 40);
      step = "program nothing";
      program_page(24'h123900, 0);
      step = "read it back";
      run(Read, 24'h1233ff, 24'd1300);
      step = "erase it again";
      erase_at(24'h123fff);

      if (round < 2) begin
        step = round == 0 ? "reset in the middle of a read" : "reset in the middle of a program";
        wait_ready(1.0e6);
        for (n = 0; n < 512; n = n + 1) to_write[n] = $random(seed);
        give(round == 0 ? Read : Program, 24'h123a00, 24'd200);
        repeat (437 * Half) @(posedge clk);
        if (round == 0 ? came == 0 : taken == 0) $error("%s: it hasn't begun", step);
        reset <= 1'b1;
        repeat (2) @(posedge clk);
        repeat (10) begin
          @(negedge clk);
          if (cs_n !== 1'b1 || sck !== 1'b0 || ready !== 1'b0 || rd_data !== 8'd0 || rd_valid !== 1'b0
              || wr_taken !== 1'b0)
            $error("%s: during reset, cs_n %b, sck %b, ready %b, rd_data %h, rd_valid %b, wr_taken %b",
                   step, cs_n, sck, ready, rd_data, rd_valid, wr_taken);
        end
        // The flash may sleep again, such as after its power went.
        awake = 1'b0;
        write_enabled = 1'b0;
        @(posedge clk) reset <= 1'b0;
      end
    end
    step = "reset while it's ready";
    wait_ready(1.0e6);
    reset <= 1'b1;
    repeat (2) @(posedge clk);
    @(negedge clk);
    if (ready !== 1'b0) $error("%s: during reset, ready is %b", step, ready);
    $display("%0d programs, %0d erases, %0d status reads", programs, erases, status_reads);
    $finish;
  end
endmodule
