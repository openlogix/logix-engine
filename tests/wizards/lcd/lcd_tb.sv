// Tests the HD44780 LCD Wizard's module against a model of the LCD's
// controller, which checks the times its datasheet asks for: what it shows
// must be the text.
//
// Macros (cases.json): CLOCK_HZ, what the module must run at; COLUMNS and
// ROWS, the LCD's size; SET_CLOCK, when the instantiation sets the clock.
`timescale 1ns / 1ps

module lcd_tb;
  localparam integer Columns = `COLUMNS;
  localparam integer Rows = `ROWS;
  localparam integer Size = Columns * Rows;
  localparam integer PositionBits = $clog2(Size);
  localparam real CycleNs = 1.0e9 / `CLOCK_HZ;

  reg clk = 1'b0;
  always #(CycleNs / 2) clk = ~clk;

  reg reset = 1'b0;
  wire [PositionBits-1:0] position;
  wire rs;
  wire e;
  wire [3:0] d;

  // The text to show, which changes after each time it's sent whole.
  reg [7:0] text[Size];
  wire [7:0] character = text[position];

  lcd
`ifdef SET_CLOCK
  #(.CLOCK_HZ(`CLOCK_HZ))
`endif
  dut (
      .clk      (clk),
      .reset    (reset),
      .character(character),
      .position (position),
      .rs       (rs),
      .e        (e),
      .d        (d)
  );

  // The step, for messages, and a fixed seed, so every run is the same.
  string step = "start";
  integer seed = 1;

  // ---- The LCD's controller ----

  // Its state, unknown to it after a reset of the FPGA alone: it goes on.
  reg four_bits = 1'b0;  // It starts in 8-bit mode, reading d as D7 to D4
  reg half = 1'b0;  // 1 when it has a byte's top half
  reg [3:0] top;
  reg [7:0] memory[128];
  reg [6:0] address = 7'd0;
  reg two_lines = 1'b0;
  reg shown = 1'b0;
  reg cursor = 1'b0;
  reg right = 1'b0;
  // How many times it was told its mode since power-up or the last reset.
  integer mode_sets = 0;
  integer written = 0;  // Characters since then
  integer halves = 0;  // Times E fell since then
  real busy_until = 40.0e6;  // The power's rise
  integer i;

  task run_command(input [7:0] c);
    begin
      busy_until = $realtime + 37.0e3;
      casez (c)
        8'b1???????: address = c[6:0];
        8'b01??????: $error("%s: it writes the LCD's own characters (%h)", step, c);
        8'b001?????: begin
          mode_sets = mode_sets + 1;
          four_bits = !c[4];
          half      = 1'b0;
          two_lines = c[3];
          if (mode_sets == 1) busy_until = $realtime + 4.1e6;
          if (mode_sets == 2) busy_until = $realtime + 100.0e3;
        end
        8'b0001????: $error("%s: it shifts the display or the cursor (%h)", step, c);
        8'b00001???: begin
          shown  = c[2];
          cursor = |c[1:0];
        end
        8'b000001??: begin
          right = c[1];
          if (c[0]) $error("%s: the display shifts with each character", step);
        end
        8'b0000001?: begin
          address = 7'd0;
          busy_until = $realtime + 1.52e6;
        end
        8'b00000001: begin
          for (i = 0; i < 128; i = i + 1) memory[i] = 8'h20;
          address = 7'd0;
          right = 1'b1;
          busy_until = $realtime + 1.52e6;
        end
        default: ;
      endcase
    end
  endtask

  task write_character(input [7:0] c);
    begin
      memory[address] = c;
      written = written + 1;
      busy_until = $realtime + 41.0e3;
      // The two lines' addresses are 0 to 39 and 64 to 103.
      address = !right ? address - 7'd1 : address == 7'h27 ? 7'h40 : address == 7'h67 ? 7'h00 : address + 7'd1;
    end
  endtask

  // ---- What it takes from the pins, and when ----

  real rise_at = -1.0e9;
  real fall_at = -1.0e9;
  real pins_at = 0;
  reg last_e = 1'b0;
  reg last_rs = 1'b0;
  reg [3:0] last_d = 4'd0;

  always @(negedge clk) begin
    if ((^{rs, e, d, position}) === 1'bx)
      $error("%s: unknown: rs %b, e %b, d %b, position %b", step, rs, e, d, position);
    if (e && !last_e) begin
      // While it runs a command it takes no other.
      if ($realtime < busy_until)
        $error("%s: E rises %0.0f ns before the LCD is ready", step, busy_until - $realtime);
      if ($realtime - rise_at < 1000)
        $error("%s: E rises %0.0f ns after the last time, expected 1000 or more", step, $realtime - rise_at);
      rise_at = $realtime;
      if (rs !== last_rs || d !== last_d || rise_at - pins_at < 60)
        $error("%s: rs or d changes less than 60 ns before E rises", step);
    end
    if (!reset && (rs !== last_rs || d !== last_d)) begin
      if (e || last_e) $error("%s: rs or d changes with E at 1", step);
      if ($realtime - fall_at < 20)
        $error("%s: rs or d changes %0.0f ns after E falls, expected 20 or more", step, $realtime - fall_at);
    end
    if (rs !== last_rs || d !== last_d) pins_at = $realtime;
    if (!e && last_e) begin
      if (!reset && $realtime - rise_at < 450)
        $error("%s: E was 1 for %0.0f ns, expected 450 or more", step, $realtime - rise_at);
      fall_at = $realtime;
      // Three 3s, then 2: from any state, they leave it in 4-bit mode.
      if (!reset) begin
        if (halves < 4 && (last_rs || last_d !== (halves < 3 ? 4'h3 : 4'h2)))
          $error("%s: start step %0d sends %h with rs %b", step, halves, last_d, last_rs);
        halves = halves + 1;
      end
      if (!four_bits) run_command({last_d, 4'd0});
      else if (!half) begin
        half = 1'b1;
        top  = last_d;
      end else begin
        half = 1'b0;
        if (last_rs) write_character({top, last_d});
        else run_command({top, last_d});
      end
    end
    last_e  = e;
    last_rs = rs;
    last_d  = d;
  end

  // ---- What it shows ----

  // The address of a character on the glass: rows 2 and 3 go on where rows 0
  // and 1 end.
  function automatic [6:0] glass(input integer p);
    integer row;
    begin
      row   = p / Columns;
      glass = (row % 2) * 64 + (row / 2) * Columns + p % Columns;
    end
  endfunction

  integer screens = 0;
  integer p;
  reg [PositionBits-1:0] last_position = 0;
  always @(negedge clk) begin
    if (reset) last_position = 0;
    else if (position !== last_position) begin
      if (position !== (last_position + 1) % Size)
        $error("%s: position goes from %0d to %0d", step, last_position, position);
      last_position = position;
      if (position === 0) begin
        // The whole text was sent.
        for (p = 0; p < Size; p = p + 1)
          if (memory[glass(p)] !== text[p])
            $error("%s: position %0d shows %h, expected %h", step, p, memory[glass(p)], text[p]);
        if (written != Size) $error("%s: %0d characters written, expected %0d", step, written, Size);
        if (!four_bits || !two_lines || !shown || cursor || !right)
          $error("%s: 4 bits %b, 2 lines %b, shown %b, cursor %b, to the right %b", step, four_bits,
                 two_lines, shown, cursor, right);
        written = 0;
        screens = screens + 1;
        for (p = 0; p < Size; p = p + 1) text[p] = $random(seed);
      end
    end
  end

  task wait_screens(input integer count);
    integer until_screen;
    real limit;
    begin
      until_screen = screens + count;
      limit = $realtime + 90.0e6 + count * 70.0e3 * (Size + Rows);
      while (screens != until_screen) begin
        @(negedge clk);
        if ($realtime > limit) $fatal(1, "%s: %0d screens missing", step, until_screen - screens);
      end
    end
  endtask

  integer round;
  initial begin
    // The waveform only when someone looks (the simulate tool): it's large.
    if (`LOGIX_SIM) $dumpvars(0, lcd_tb);
    for (p = 0; p < Size; p = p + 1) text[p] = 8'h41 + p;
    for (p = 0; p < 128; p = p + 1) memory[p] = 8'hxx;

    // Without a reset first, from the values the FPGA loads.
    step = "power-up";
    wait_screens(3);
    for (round = 0; round < 2; round = round + 1) begin
      step = round == 0 ? "reset between a character's halves" : "reset with E at 1";
      // The LCD is left with half a character, and must still start again.
      while (written != Columns + 2) @(negedge clk);
      while (!half) @(negedge clk);
      if (round == 1) while (!e) @(negedge clk);
      @(posedge clk) reset <= 1'b1;
      repeat (3) @(posedge clk);
      repeat (20) begin
        @(negedge clk);
        if (e !== 1'b0 || position !== 0) $error("%s: during reset, e is %b, position %0d", step, e, position);
      end
      @(posedge clk) reset <= 1'b0;
      mode_sets  = 0;
      written    = 0;
      halves     = 0;
      // As at power-up, it waits 50 ms.
      busy_until = $realtime + 49.9e6;
      wait_screens(2);
    end
    $display("%0d screens", screens);
    $finish;
  end
endmodule
