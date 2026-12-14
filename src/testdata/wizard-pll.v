// 12 MHz in, 48 MHz wanted, 48 MHz out.
// FPGA: ICE40UP5K-SG48 (iCE40), board: iCESugar v1.5.
// The input clock comes in on the PLL's own pin.
// Output = input × (DIVF + 1) / ((DIVR + 1) × 2^DIVQ)
// PFD = 12 MHz (10 to 133), VCO = 768 MHz (533 to 1066)
module pll (
    input  wire clk_in,   // 12 MHz
    output wire clk_out,  // 48 MHz
    output wire locked
);
`ifdef SYNTHESIZE
    SB_PLL40_PAD #(
        .DIVR            (4'd0),
        .DIVF            (7'd63),
        .DIVQ            (3'd4),
        .FILTER_RANGE    (3'd1)
    ) pll_i (
        .PACKAGEPIN      (clk_in),
        .PLLOUTCORE      (clk_out),
        .LOCK            (locked),
        .RESETB          (1'b1),
        .BYPASS          (1'b0),
        .PLLOUTGLOBAL    (),
        .EXTFEEDBACK     (),
        .DYNAMICDELAY    (),
        .LATCHINPUTVALUE (),
        .SDI             (),
        .SCLK            (),
        .SDO             ()
    );
`else
    // In simulation the PLL is bypassed: its output is its input,
    // and it's always locked.
    assign clk_out = clk_in;
    assign locked = 1'b1;
`endif
endmodule
