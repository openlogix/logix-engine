// Tests the RAM Wizard's module against words kept here: at the start, after
// writing each word, and with random writes and reads at once.
//
// Macros (cases.json): WIDTH, a word's bits; DEPTH, the words; TWO_PORTS, when
// it has a write port and a read port, and TWO_CLOCKS, when each has its own
// clock; FILE_WORDS, the words of the file it starts with, FILE_FIRST, the
// first one, and FILE_STEP, what each adds to the one before (every word starts
// at 0 without them); SET_WIDTH and SET_DEPTH, when the instantiation sets
// them.
`timescale 1ns / 1ps

module ram_tb;
  localparam integer AddrBits = $clog2(`DEPTH);

  reg write_clk = 1'b0;
  always #5 write_clk = ~write_clk;
`ifdef TWO_CLOCKS
  // It never has an edge together with the other clock's: there, a read could
  // give the word before the write or after it.
  reg read_clk = 1'b0;
  initial #0.05 forever #3.7 read_clk = ~read_clk;
`else
  wire read_clk = write_clk;
`endif

  reg write = 1'b0;
  reg [AddrBits-1:0] write_addr = 0;
  reg [`WIDTH-1:0] write_data = 0;
`ifdef TWO_PORTS
  reg [AddrBits-1:0] read_addr = 0;
`else
  wire [AddrBits-1:0] read_addr = write_addr;
`endif
  wire [`WIDTH-1:0] read_data;

  ram
`ifdef SET_WIDTH
  #(.WIDTH(`WIDTH), .DEPTH(`DEPTH))
`endif
  dut (
`ifdef TWO_CLOCKS
      .write_clk(write_clk),
      .read_clk(read_clk),
`else
      .clk(write_clk),
`endif
`ifdef TWO_PORTS
      .write_addr(write_addr),
      .read_addr(read_addr),
`else
      .addr(write_addr),
`endif
      .write(write),
      .write_data(write_data),
      .read_data(read_data)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  function automatic [`WIDTH-1:0] random_word;
    input dummy;
    random_word = {$urandom(seed), $urandom(seed), $urandom(seed), $urandom(seed)};
  endfunction

  // ---- The words, and the one it must show ----

  reg [`WIDTH-1:0] words[`DEPTH];
  reg [`WIDTH-1:0] want = 0;
  reg [AddrBits-1:0] asked = 0;
  integer reads = 0;
  // A read gives the word as it was before a write at the same edge.
  always @(posedge read_clk) begin
    want  = words[read_addr];
    asked = read_addr;
    reads = reads + 1;
  end
  // The write's inputs, as they are at the edge.
  reg write_was = 1'b0;
  reg [AddrBits-1:0] addr_was = 0;
  reg [`WIDTH-1:0] data_was = 0;
  always @(posedge write_clk) begin
    write_was = write;
    addr_was  = write_addr;
    data_was  = write_data;
    #0.001;  // After the read
    if (write_was) words[addr_was] = data_was;
  end
  always @(negedge read_clk)
    if (read_data !== want)
      $error("%s: word %0d reads as %h, expected %h", step, asked, read_data, want);

  // Reads every word, once each.
  task read_all;
    integer n;
    begin
      for (n = 0; n < `DEPTH; n = n + 1) begin
        @(posedge read_clk);
`ifdef TWO_PORTS
        read_addr <= n;
`else
        write_addr <= n;
`endif
      end
      repeat (2) @(posedge read_clk);
    end
  endtask

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, ram_tb);
    for (i = 0; i < `DEPTH; i = i + 1) words[i] = 0;
`ifdef FILE_WORDS
    for (i = 0; i < `FILE_WORDS; i = i + 1) words[i] = `FILE_FIRST + i * `FILE_STEP;
`endif
    if (read_data !== 0) $error("%s: read_data is %h before the first clock", step, read_data);
    step = "the words at the start";
    read_all();
    step = "every word written";
    for (i = 0; i < `DEPTH; i = i + 1) begin
      @(posedge write_clk);
      write <= 1'b1;
      write_addr <= i;
      write_data <= random_word(0);
    end
    @(posedge write_clk) write <= 1'b0;
    // Without write, write_data changes nothing.
    write_data <= random_word(0);
    read_all();
    step = "writes and reads at once";
    fork
      repeat (4000) begin
        @(posedge write_clk);
        write <= $urandom(seed) % 2;
        write_addr <= $urandom(seed) % `DEPTH;
        write_data <= random_word(0);
      end
`ifdef TWO_PORTS
      repeat (4000) begin
        @(posedge read_clk);
        // Often the word being written.
        #0.002 read_addr <= $urandom(seed) % 3 == 0 ? write_addr : $urandom(seed) % `DEPTH;
      end
`endif
    join
    @(posedge write_clk) write <= 1'b0;
    step = "every word at the end";
    read_all();
    $display("%0d reads", reads);
    $finish;
  end
endmodule
