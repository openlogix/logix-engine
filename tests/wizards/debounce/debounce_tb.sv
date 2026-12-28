// Tests the Debounce Wizard's module with buttons that bounce, each on its
// own, and stay at a level for just under, exactly and over the time it takes.
//
// Macros (cases.json): CYCLES, the clock cycles a pin must keep a new level;
// INPUTS, the buttons; ACTIVE_LOW, when a 0 is pressed; HAS_PRESSED,
// HAS_ON_PRESS and HAS_ON_RELEASE, the outputs it has; SET_CLOCK_HZ and
// SET_TIME_US, when the instantiation sets them, and the inputs.
`timescale 1ns / 1ps

module debounce_tb;
  localparam integer Inputs = `INPUTS;

  reg clk = 1'b0;
  always #5 clk = ~clk;

  reg reset = 1'b0;
  reg [Inputs-1:0] down = 0;  // 1 while a button's contact is closed
`ifdef HAS_PRESSED
  wire [Inputs-1:0] pressed;
`endif
`ifdef HAS_ON_PRESS
  wire [Inputs-1:0] on_press;
`endif
`ifdef HAS_ON_RELEASE
  wire [Inputs-1:0] on_release;
`endif

  debounce
`ifdef SET_CLOCK_HZ
  #(.CLOCK_HZ(`SET_CLOCK_HZ), .TIME_US(`SET_TIME_US), .INPUTS(`INPUTS))
`endif
  dut (
`ifdef HAS_PRESSED
      .pressed(pressed),
`endif
`ifdef HAS_ON_PRESS
      .on_press(on_press),
`endif
`ifdef HAS_ON_RELEASE
      .on_release(on_release),
`endif
`ifdef ACTIVE_LOW
      .buttons(~down),
`else
      .buttons(down),
`endif
      .clk(clk),
      .reset(reset)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- What the outputs must be ----

  // Each button's state changes at the clock edge where its pin, seen 2 cycles
  // late, has differed from it for CYCLES edges in a row.
  reg [Inputs-1:0] seen = 0;
  reg [Inputs-1:0] seen_first = 0;
  reg [Inputs-1:0] want = 0;
  reg [Inputs-1:0] want_press = 0;
  reg [Inputs-1:0] want_release = 0;
  integer differs[Inputs];
  integer presses = 0;
  integer releases = 0;
  integer ignored = 0;  // Changes that didn't last
  integer b;
  always @(posedge clk) begin
    want_press   = 0;
    want_release = 0;
    for (b = 0; b < Inputs; b = b + 1) begin
      if (reset) begin
        want[b] = 1'b0;
        differs[b] = 0;
      end else if (seen[b] == want[b]) begin
        if (differs[b] == `CYCLES - 1) ignored = ignored + 1;
        differs[b] = 0;
      end else begin
        differs[b] = differs[b] + 1;
        if (differs[b] == `CYCLES) begin
          differs[b] = 0;
          want[b] = seen[b];
          if (seen[b]) begin
            want_press[b] = 1'b1;
            presses = presses + 1;
          end else begin
            want_release[b] = 1'b1;
            releases = releases + 1;
          end
        end
      end
    end
    seen = reset ? 0 : seen_first;
    seen_first = reset ? 0 : down;
  end

  always @(negedge clk) begin
`ifdef HAS_PRESSED
    if (pressed !== want) $error("%s: pressed is %b, expected %b", step, pressed, want);
`endif
`ifdef HAS_ON_PRESS
    if (on_press !== want_press)
      $error("%s: on_press is %b, expected %b", step, on_press, want_press);
`endif
`ifdef HAS_ON_RELEASE
    if (on_release !== want_release)
      $error("%s: on_release is %b, expected %b", step, on_release, want_release);
`endif
  end

  // ---- The buttons ----

  // Each keeps its level for a number of cycles, then changes.
  integer stays[Inputs];
  integer k;
  always @(posedge clk)
    for (k = 0; k < Inputs; k = k + 1) begin
      stays[k] = stays[k] - 1;
      if (stays[k] <= 0) begin
        down[k] <= !down[k];
        case ($urandom(seed) % 8)
          0: stays[k] = `CYCLES - 1;  // Just too short
          1: stays[k] = `CYCLES;  // Just long enough
          2: stays[k] = `CYCLES + 1;
          3: stays[k] = `CYCLES + 3 + $urandom(seed) % `CYCLES;
          4: stays[k] = 1 + $urandom(seed) % `CYCLES;
          default: stays[k] = 1 + $urandom(seed) % 3;  // Bounces
        endcase
      end
    end

  integer i;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, debounce_tb);
    for (i = 0; i < Inputs; i = i + 1) begin
      differs[i] = 0;
      stays[i] = 3 + i;
    end
    // Without a reset first, from the values the FPGA loads.
    step = "presses and bounces";
    repeat (`CYCLES > 1000 ? 10 * `CYCLES : 100 * `CYCLES + 1000) @(posedge clk);
    step = "reset at random moments";
    repeat (`CYCLES > 1000 ? 3 : 30) begin
      repeat (1 + $urandom(seed) % (2 * `CYCLES)) @(posedge clk);
      reset <= 1'b1;
      repeat (1 + $urandom(seed) % 4) @(posedge clk);
      reset <= 1'b0;
    end
    repeat (2 * `CYCLES) @(posedge clk);
    if (presses < 3 || releases < 3 || ignored < 1)
      $error("too few to tell: %0d presses, %0d releases, %0d just too short", presses, releases,
             ignored);
    $display("%0d presses, %0d releases, %0d just too short", presses, releases, ignored);
    $finish;
  end
endmodule
