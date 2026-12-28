// Tests the ROM Wizard's module: each word is the file's, a clock cycle after
// its address.
//
// Macros (cases.json): WIDTH, a word's bits; DEPTH, the words; FILE_WORDS, the
// words in its file, FILE_FIRST, the first one, and FILE_STEP, what each adds
// to the one before (the other words are 0); SET_WIDTH and SET_DEPTH, when the
// instantiation sets them.
`timescale 1ns / 1ps

module rom_tb;
  localparam integer AddrBits = $clog2(`DEPTH);

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg [AddrBits-1:0] addr = 0;
  wire [`WIDTH-1:0] data;

  rom
`ifdef SET_WIDTH
  #(.WIDTH(`WIDTH), .DEPTH(`DEPTH))
`endif
  dut (
      .clk (clk),
      .addr(addr),
      .data(data)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // The word it must show: the address's at the last clock edge.
  reg [`WIDTH-1:0] want = 0;
  integer asked = 0;
  always @(posedge clk) begin
    asked = addr;
    want  = asked < `FILE_WORDS ? `FILE_FIRST + asked * `FILE_STEP : 0;
  end
  always @(negedge clk)
    if (data !== want) $error("%s: word %0d is %h, expected %h", step, asked, data, want);

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, rom_tb);
    if (data !== 0) $error("%s: data is %h before the first clock", step, data);
    step = "every word";
    for (i = 0; i < `DEPTH; i = i + 1) @(posedge clk) addr <= i;
    step = "words in any order";
    repeat (1000) @(posedge clk) addr <= $urandom(seed) % `DEPTH;
    repeat (2) @(posedge clk);
    $finish;
  end
endmodule
