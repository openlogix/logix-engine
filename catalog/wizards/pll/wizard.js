// PLL Wizard: makes a clock of the frequency you want from the board's
// clock, with the FPGA's PLL. Logix Engine runs this file in a sandbox
// (QuickJS): it defines the functions below and nothing else; it reads no
// files and has no network (docs/wizards.md).

// Each family's PLL: the cell, its limits and how to search its settings.
// Limits are in MHz, from the tools that build them (icepll, ecppll,
// apycula's gowin_pack and openXC7) and the vendors' datasheets.

var ICE40 = { pfdMin: 10, pfdMax: 133, vcoMin: 533, vcoMax: 1066, inMin: 10, inMax: 133, outMin: 16, outMax: 275 };
var ECP5 = { pfdMin: 3.125, pfdMax: 400, vcoMin: 400, vcoMax: 800, inMin: 8, inMax: 400, outMin: 10, outMax: 400 };
// Gowin limits by packer device: gowin_pack's get_permitted_pll_freqs
// (max PFD, max output, min output, max VCO, min VCO), which a build is checked against.
var GOWIN = {
  "GW1N-1": { cell: "rPLL", pfdMax: 400, outMax: 450, outMin: 3.125, vcoMax: 900, vcoMin: 400 },
  "GW1NZ-1": { cell: "rPLL", pfdMax: 400, outMax: 400, outMin: 3.125, vcoMax: 800, vcoMin: 400 },
  "GW1N-4": { cell: "rPLL", pfdMax: 400, outMax: 500, outMin: 3.125, vcoMax: 1000, vcoMin: 400 },
  "GW1NS-4": { cell: "PLLVR", pfdMax: 400, outMax: 600, outMin: 4.6875, vcoMax: 1200, vcoMin: 600 },
  "GW1N-9": { cell: "rPLL", pfdMax: 400, outMax: 500, outMin: 3.125, vcoMax: 1000, vcoMin: 400 },
  "GW1N-9C": { cell: "rPLL", pfdMax: 400, outMax: 600, outMin: 3.125, vcoMax: 1200, vcoMin: 400 },
  "GW2A-18": { cell: "rPLL", pfdMax: 500, outMax: 625, outMin: 3.90625, vcoMax: 1250, vcoMin: 500 },
  "GW2A-18C": { cell: "rPLL", pfdMax: 500, outMax: 625, outMin: 3.90625, vcoMax: 1250, vcoMin: 500 },
  "GW5A-25A": { cell: "PLLA", pfdMin: 19, pfdMax: 800, outMax: 1600, outMin: 6.25, vcoMax: 1600, vcoMin: 800 }
};
var GOWIN_ODIV = [2, 4, 8, 16, 32, 48, 64, 80, 96, 112, 128];
// Xilinx 7 series PLLE2 at the slowest speed grade (-1), DS181/DS187/DS189.
var XC7 = { pfdMin: 19, pfdMax: 450, vcoMin: 800, vcoMax: 1600, inMin: 19, inMax: 800, outMin: 6.25, outMax: 464 };

var FAMILY_NAMES = {
  ice40: "iCE40", ecp5: "ECP5", gw1n: "GW1N", gw2a: "GW2A", gw5a: "GW5A",
  artix7: "Artix-7", spartan7: "Spartan-7", zynq7000: "Zynq-7000"
};

function gowinLimits(context) {
  return GOWIN[context.fpga.packer_device];
}

// Says why the Wizard can't be used with this board, or null.
function available(context) {
  var f = context.family;
  if (f === "ice40" && context.fpga.nextpnr_device === "lp384") {
    return "The iCE40 LP384 has no PLL.";
  }
  if ((f === "gw1n" || f === "gw2a" || f === "gw5a") && !gowinLimits(context)) {
    return "Logix Engine can't build a PLL for the " + context.fpga.part_number + " yet.";
  }
  return null;
}

// The input frequencies a family's PLL takes, in MHz.
function inputRange(context) {
  var f = context.family;
  if (f === "ice40") return { min: ICE40.inMin, max: ICE40.inMax };
  if (f === "ecp5") return { min: ECP5.inMin, max: ECP5.inMax };
  if (f === "artix7" || f === "spartan7" || f === "zynq7000") return { min: XC7.inMin, max: XC7.inMax };
  var lim = gowinLimits(context);
  if (!lim) return null;
  return lim.cell === "PLLA" ? { min: lim.pfdMin, max: lim.pfdMax * 64 } : { min: 3, max: lim.pfdMax };
}

// The board's clock for the PLL: its first clock the PLL takes (the Arty
// S7's first clock, 12 MHz, is too slow for its PLL), or its first clock;
// null for a board without one.
function boardClock(context) {
  var range = inputRange(context);
  var clocks = context.board.clocks;
  var clock = clocks[0] || null;
  for (var i = clocks.length - 1; i >= 0; i--) {
    if (range && clocks[i].mhz >= range.min && clocks[i].mhz <= range.max) clock = clocks[i];
  }
  return clock;
}

// The form's starting values, from the board's clock.
function defaults(context) {
  var clock = boardClock(context);
  return {
    input_mhz: clock ? clock.mhz : 12,
    input_net: clock ? clock.name : "clk"
  };
}

// ---------- Numbers and text ----------

function fmt(x, digits) {
  // A number with up to `digits` decimals, without trailing zeros.
  var s = x.toFixed(digits);
  if (s.indexOf(".") >= 0) s = s.replace(/0+$/, "").replace(/\.$/, "");
  return s;
}

// A number, sized and in decimal: a divider is a number, not a bit pattern.
function dec(value, width) { return width + "'d" + value; }

function str(s) { return '"' + s + '"'; }

// Generated lines are at most 80 characters, indentation included
// (docs/wizards.md).
var WIDTH = 80;

// Comment lines at `ind`: each of `parts` starts a line, and one too long
// (a long net or board name) wraps at a space.
function comment(ind, parts) {
  var lines = [];
  parts.forEach(function (part) {
    var line = ind + "//";
    part.split(" ").forEach(function (word) {
      if (line.length > ind.length + 2 && line.length + 1 + word.length > WIDTH) {
        lines.push(line);
        line = ind + "//";
      }
      line += " " + word;
    });
    lines.push(line);
  });
  return lines;
}

function pad(s, n) { while (s.length < n) s += " "; return s; }

// Ports not used: each is listed with empty parentheses, since a port
// left out is a lint warning (Verilator's PINMISSING). Parameters left at
// the cell's defaults are left out: that's no warning.
function empty(names) { return names.map(function (n) { return [n, ""]; }); }

// One cell's instantiation, aligned as Verible formats it:
// groups of parameters and ports, each group led by its comment.
function instance(indent, cell, name, paramGroups, portGroups) {
  var lines = [];
  var all = [];
  paramGroups.concat(portGroups).forEach(function (g) { all = all.concat(g.items); });
  var width = 0;
  all.forEach(function (it) { if (it[0].length > width) width = it[0].length; });
  function group(groups) {
    var out = [];
    var items = 0;
    groups.forEach(function (g) { items += g.items.length; });
    var n = 0;
    groups.forEach(function (g) {
      if (!g.items.length) return;
      if (g.comment) out.push(indent + "    // " + g.comment);
      g.items.forEach(function (it) {
        n++;
        out.push(indent + "    ." + pad(it[0], width) + " (" + it[1] + ")" + (n < items ? "," : ""));
      });
    });
    return out;
  }
  var attrs = paramGroups.attributes || [];
  attrs.forEach(function (a) { lines.push(indent + "(* " + a + " *)"); });
  if (paramGroups.length) {
    lines.push(indent + cell + " #(");
    lines = lines.concat(group(paramGroups));
    lines.push(indent + ") " + name + " (");
  } else {
    lines.push(indent + cell + " " + name + " (");
  }
  lines = lines.concat(group(portGroups));
  lines.push(indent + ");");
  return lines;
}

// ---------- Each family's search ----------

function searchIce40(fin, fout) {
  // icepll's search: the closest output wins; on a tie, the first found.
  var best = null;
  for (var divr = 0; divr <= 15; divr++) {
    var pfd = fin / (divr + 1);
    if (pfd < ICE40.pfdMin || pfd > ICE40.pfdMax) continue;
    for (var divf = 0; divf <= 127; divf++) {
      var vco = pfd * (divf + 1);
      if (vco < ICE40.vcoMin || vco > ICE40.vcoMax) continue;
      for (var divq = 1; divq <= 6; divq++) {
        var out = vco / Math.pow(2, divq);
        var err = Math.abs(out - fout);
        if (best === null || err < best.err) {
          best = { divr: divr, divf: divf, divq: divq, pfd: pfd, vco: vco, out: out, err: err };
        }
      }
    }
  }
  if (best) {
    var p = best.pfd;
    best.filter = p < 17 ? 1 : p < 26 ? 2 : p < 44 ? 3 : p < 66 ? 4 : p < 101 ? 5 : 6;
  }
  return best;
}

function searchEcp5(fin, fout) {
  // ecppll's search, in single precision as ecppll computes it: the smallest
  // error wins; on a tie, the VCO nearest 600 MHz.
  var f = Math.fround;
  var best = null;
  for (var idiv = 1; idiv <= 128; idiv++) {
    var pfd = f(fin / idiv);
    if (pfd < ECP5.pfdMin || pfd > ECP5.pfdMax) continue;
    for (var fbdiv = 1; fbdiv <= 80; fbdiv++) {
      for (var o = 1; o <= 128; o++) {
        // CLKOP feeds back: VCO = PFD × feedback divider × output divider.
        var vco = f(f(pfd * fbdiv) * o);
        if (vco < ECP5.vcoMin || vco > ECP5.vcoMax) continue;
        var out = f(vco / o);
        var err = f(Math.abs(out - f(fout)));
        if (best === null || err < best.err ||
            (err === best.err && Math.abs(vco - 600) < Math.abs(best.vco - 600))) {
          best = { idiv: idiv, fbdiv: fbdiv, odiv: o, pfd: pfd, vco: vco, out: out, err: err };
        }
      }
    }
  }
  // Shifts the output by half its period, as Lattice's tools do, computed
  // exactly as ecppll does (float32 and double mixed), so the values match it.
  if (best) best.cphase = Math.trunc(f(1 / (best.out * 1e6) * 0.5) * (best.vco * 1e6));
  return best;
}

function searchGowin(fin, fout, lim) {
  // gowin_pll's search: the closest output wins; on a tie, the first found.
  // Output and VCO limits are exclusive, as gowin_pll's.
  var best = null;
  for (var idiv = 0; idiv <= 63; idiv++) {
    var pfd = fin / (idiv + 1);
    if (pfd < 3 || pfd > lim.pfdMax) continue;
    for (var fbdiv = 0; fbdiv <= 63; fbdiv++) {
      var out = fin * (fbdiv + 1) / (idiv + 1);
      if (out <= lim.outMin || out >= lim.outMax) continue;
      for (var i = 0; i < GOWIN_ODIV.length; i++) {
        var vco = out * GOWIN_ODIV[i];
        // Strict at both ends, as gowin_pll: a PLL at the edge of its range is marginal.
        if (vco <= lim.vcoMin || vco >= lim.vcoMax) continue;
        var err = Math.abs(out - fout);
        if (best === null || err < best.err) {
          best = { idiv: idiv, fbdiv: fbdiv, odiv: GOWIN_ODIV[i], pfd: pfd, vco: vco, out: out, err: err };
        }
      }
    }
  }
  return best;
}

function searchPlla(fin, fout, lim) {
  // GW5A PLLA: VCO = input / IDIV × FBDIV × MDIV, output = VCO / ODIV0.
  // FBDIV stays 1 and MDIV multiplies. The smallest error wins; on a tie,
  // the lowest IDIV, then the highest VCO.
  var best = null;
  for (var idiv = 1; idiv <= 64; idiv++) {
    var pfd = fin / idiv;
    if (pfd < lim.pfdMin || pfd > lim.pfdMax) continue;
    for (var mdiv = 2; mdiv <= 128; mdiv++) {
      var vco = pfd * mdiv;
      if (vco < lim.vcoMin || vco > lim.vcoMax) continue;
      var center = Math.round(vco / fout);
      for (var odiv = Math.max(1, center - 1); odiv <= Math.min(128, center + 1); odiv++) {
        var out = vco / odiv;
        if (out < lim.outMin || out > lim.outMax) continue;
        var err = Math.abs(out - fout);
        if (best === null || err < best.err - 1e-9 ||
            (Math.abs(err - best.err) <= 1e-9 && idiv === best.idiv && vco > best.vco)) {
          best = { idiv: idiv, fbdiv: 1, mdiv: mdiv, odiv: odiv, pfd: pfd, vco: vco, out: out, err: err };
        }
      }
    }
  }
  return best;
}

function searchXc7(fin, fout) {
  // PLLE2: VCO = input / DIVCLK × MULT, output = VCO / CLKOUT0_DIVIDE.
  // The smallest error wins; on a tie, the lowest DIVCLK, then the highest VCO.
  var best = null;
  for (var d = 1; d <= 56; d++) {
    var pfd = fin / d;
    if (pfd < XC7.pfdMin || pfd > XC7.pfdMax) continue;
    for (var m = 2; m <= 64; m++) {
      var vco = pfd * m;
      if (vco < XC7.vcoMin || vco > XC7.vcoMax) continue;
      var center = Math.round(vco / fout);
      for (var o = Math.max(1, center - 1); o <= Math.min(128, center + 1); o++) {
        var out = vco / o;
        if (out > XC7.outMax) continue;
        var err = Math.abs(out - fout);
        if (best === null || err < best.err - 1e-9 ||
            (Math.abs(err - best.err) <= 1e-9 && d === best.d && vco > best.vco)) {
          best = { d: d, mult: m, odiv: o, pfd: pfd, vco: vco, out: out, err: err };
        }
      }
    }
  }
  return best;
}

// ---------- Each family's cell ----------

// Returns { setup: [header lines], cell: [instance lines], extra: [lines] }.
// The header says only what the code doesn't show (how the dividers make the
// output, and the PFD and VCO with their limits): never the cell's name, its
// parameters' values or which ports are unused, which the code shows.
// for the cell that makes `out` from `inp`, with `locked` high once it's locked.
function cellIce40(s, c, inp, out, locked, indent) {
  // With Automatic, why: the comment says what the form's choice hid.
  var why = c.auto === null ? [] : [c.auto
    ? "PLL input Automatic: the board's clock, " + c.auto + ", is wired to that pin."
    : "PLL input Automatic: the board has no clock on the PLL's own pin."];
  var pad = c.pad;
  var name = pad ? "SB_PLL40_PAD" : "SB_PLL40_CORE";
  var params = [
    { comment: null, items: [
      ["DIVR", dec(s.divr, 4)], ["DIVF", dec(s.divf, 7)], ["DIVQ", dec(s.divq, 3)],
      ["FILTER_RANGE", dec(s.filter, 3)]
    ] }
  ];
  var ports = [
    { comment: null, items: [
      [pad ? "PACKAGEPIN" : "REFERENCECLK", inp], ["PLLOUTCORE", out], ["LOCK", locked],
      ["RESETB", "1'b1"], ["BYPASS", "1'b0"]
    ] },
    { comment: null, items: empty([
      "PLLOUTGLOBAL", "EXTFEEDBACK", "DYNAMICDELAY", "LATCHINPUTVALUE", "SDI", "SCLK", "SDO"
    ]) }
  ];
  return {
    setup: [
      pad ? "The input clock comes in on the PLL's own pin." : "The input clock comes through the clock network."
    ].concat(why, [
      "Output = input × (DIVF + 1) / ((DIVR + 1) × 2^DIVQ)",
      "PFD = " + fmt(s.pfd, 4) + " MHz (10 to 133), VCO = " + fmt(s.vco, 4) + " MHz (533 to 1066)"
    ]),
    cell: instance(indent, name, "pll_i", params, ports),
    extra: []
  };
}

function cellEcp5(s, c, inp, out, locked, indent, fin) {
  var params = [
    { comment: null, items: [
      ["CLKI_DIV", String(s.idiv)], ["CLKFB_DIV", String(s.fbdiv)], ["CLKOP_DIV", String(s.odiv)],
      ["CLKOP_CPHASE", String(s.cphase)]
    ] }
  ];
  params.attributes = [
    'FREQUENCY_PIN_CLKI="' + fmt(fin, 6) + '"', 'FREQUENCY_PIN_CLKOP="' + fmt(s.out, 6) + '"',
    'ICP_CURRENT="12"', 'LPF_RESISTOR="8"', 'MFG_ENABLE_FILTEROPAMP="1"', 'MFG_GMCREF_SEL="2"'
  ];
  var ports = [
    { comment: null, items: [
      ["CLKI", inp], ["CLKOP", out], ["CLKFB", out], ["LOCK", locked], ["RST", "1'b0"], ["STDBY", "1'b0"]
    ] },
    { comment: null, items: empty([
      "PHASESEL0", "PHASESEL1", "PHASEDIR", "PHASESTEP", "PHASELOADREG", "PLLWAKESYNC", "ENCLKOP", "ENCLKOS",
      "ENCLKOS2", "ENCLKOS3", "CLKOS", "CLKOS2", "CLKOS3", "CLKINTFB", "INTLOCK", "REFCLK"
    ]) }
  ];
  return {
    setup: [
      "Output = input / CLKI_DIV × CLKFB_DIV, VCO = output × CLKOP_DIV",
      "PFD = " + fmt(s.pfd, 4) + " MHz (3.125 to 400), VCO = " + fmt(s.vco, 4) + " MHz (400 to 800)"
    ],
    cell: instance(indent, "EHXPLLL", "pll_i", params, ports),
    extra: []
  };
}

function cellGowin(s, c, inp, out, locked, indent, fin, lim, device) {
  var params = [
    { comment: null, items: [
      ["FCLKIN", str(fmt(fin, 6).indexOf(".") < 0 ? fmt(fin, 6) + ".0" : fmt(fin, 6))],
      ["IDIV_SEL", String(s.idiv)], ["FBDIV_SEL", String(s.fbdiv)], ["ODIV_SEL", String(s.odiv)],
      ["DEVICE", str(device)]
    ] }
  ];
  var used = [["CLKIN", inp], ["CLKOUT", out], ["LOCK", locked], ["RESET", "1'b0"], ["RESET_P", "1'b0"]];
  if (lim.cell === "PLLVR") used.push(["VREN", "1'b1"]);
  var ports = [
    { comment: null, items: used },
    { comment: null, items: empty([
      "CLKFB", "FBDSEL", "IDSEL", "ODSEL", "PSDA", "DUTYDA", "FDLY", "CLKOUTP", "CLKOUTD", "CLKOUTD3"
    ]) }
  ];
  return {
    setup: [
      "Output = input × (FBDIV_SEL + 1) / (IDIV_SEL + 1), VCO = output × ODIV_SEL",
      "PFD = " + fmt(s.pfd, 4) + " MHz (3 to " + lim.pfdMax + "), VCO = " + fmt(s.vco, 4) +
        " MHz (" + lim.vcoMin + " to " + lim.vcoMax + ")"
    ],
    cell: instance(indent, lim.cell, "pll_i", params, ports),
    extra: []
  };
}

function cellPlla(s, c, inp, out, locked, indent, fin, lim) {
  var params = [
    { comment: null, items: [
      ["FCLKIN", str(fmt(fin, 6).indexOf(".") < 0 ? fmt(fin, 6) + ".0" : fmt(fin, 6))],
      ["IDIV_SEL", String(s.idiv)], ["FBDIV_SEL", String(s.fbdiv)], ["MDIV_SEL", String(s.mdiv)],
      ["ODIV0_SEL", String(s.odiv)]
    ] }
  ];
  var ports = [
    { comment: null, items: [
      ["CLKIN", inp], ["CLKOUT0", out], ["LOCK", locked], ["RESET", "1'b0"], ["PLLPWD", "1'b0"],
      ["RESET_I", "1'b0"], ["RESET_O", "1'b0"]
    ] },
    { comment: null, items: empty([
      "CLKFB", "PSSEL", "PSDIR", "PSPULSE", "SSCPOL", "SSCON", "SSCMDSEL", "SSCMDSEL_FRAC", "MDCLK", "MDOPC",
      "MDAINC", "MDWDI", "MDRDO", "CLKOUT1", "CLKOUT2", "CLKOUT3", "CLKOUT4", "CLKOUT5", "CLKOUT6", "CLKFBOUT"
    ]) }
  ];
  return {
    setup: [
      "VCO = input / IDIV_SEL × FBDIV_SEL × MDIV_SEL, output = VCO / ODIV0_SEL",
      "PFD = " + fmt(s.pfd, 4) + " MHz (" + lim.pfdMin + " to " + lim.pfdMax + "), VCO = " + fmt(s.vco, 4) +
        " MHz (" + lim.vcoMin + " to " + lim.vcoMax + ")"
    ],
    cell: instance(indent, "PLLA", "pll_i", params, ports),
    extra: []
  };
}

function cellXc7(s, c, inp, out, locked, indent, fin) {
  var params = [
    { comment: null, items: [
      // Real-number parameters are written as strings, as yosys reads them (a real gives a warning).
      ["CLKIN1_PERIOD", str(fmt(1000 / fin, 3).indexOf(".") < 0 ? fmt(1000 / fin, 3) + ".0" : fmt(1000 / fin, 3))],
      ["DIVCLK_DIVIDE", String(s.d)], ["CLKFBOUT_MULT", String(s.mult)], ["CLKOUT0_DIVIDE", String(s.odiv)]
    ] }
  ];
  var ports = [
    { comment: null, items: [
      ["CLKIN1", inp], ["CLKOUT0", "pll_clkout0"], ["CLKFBOUT", "pll_clkfb"], ["CLKFBIN", "pll_clkfb"],
      ["LOCKED", locked], ["PWRDWN", "1'b0"], ["RST", "1'b0"]
    ] },
    { comment: null, items: empty([
      "CLKOUT1", "CLKOUT2", "CLKOUT3", "CLKOUT4", "CLKOUT5"
    ]) }
  ];
  var lines = [indent + "wire pll_clkout0;", indent + "wire pll_clkfb;"];
  lines = lines.concat(instance(indent, "PLLE2_BASE", "pll_i", params, ports));
  lines.push(indent + "BUFG pll_bufg (");
  lines.push(indent + "    .I(pll_clkout0),");
  lines.push(indent + "    .O(" + out + ")");
  lines.push(indent + ");");
  return {
    setup: [
      "VCO = input / DIVCLK_DIVIDE × CLKFBOUT_MULT, output = VCO / CLKOUT0_DIVIDE",
      "PFD = " + fmt(s.pfd, 4) + " MHz (19 to 450), VCO = " + fmt(s.vco, 4) + " MHz (800 to 1600, speed grade -1)"
    ],
    cell: lines,
    extra: []
  };
}

// ---------- The Wizard ----------

var NET = /^[A-Za-z_][A-Za-z0-9_$]*$/;

function run(parameters, context) {
  var why = available(context);
  if (why) return { error: why };
  var fin = Number(parameters.input_mhz);
  var fout = Number(parameters.output_mhz);
  // Wrapper module hides the nets (wizard.json's shown_when): the module's
  // ports have their own names, and the lines that use it start with the
  // board clock's net and clk_pll, wizard.json's default, to rename there.
  var inp = String(parameters.input_net === undefined ? defaults(context).input_net : parameters.input_net);
  var out = String(parameters.output_net === undefined ? "clk_pll" : parameters.output_net);
  var sim = parameters.simulation || "bypass";
  var code = parameters.code || "snippet";
  if (!(fin > 0)) return { error: "The input frequency must be a number above 0 MHz." };
  if (!(fout > 0)) return { error: "The output frequency must be a number above 0 MHz." };
  if (!NET.test(inp)) return { error: "The input net, " + inp + ", isn't a Verilog name." };
  if (!NET.test(out)) return { error: "The output net, " + out + ", isn't a Verilog name." };
  if (inp === out) return { error: "The input and output nets must have different names." };
  if (out === "pll_locked" || inp === "pll_locked") return { error: "pll_locked is the PLL's locked net: give your nets other names." };

  var f = context.family;
  // iCE40 only: the PLL takes its input from its own pin (SB_PLL40_PAD) or
  // from the clock network (SB_PLL40_CORE), and each builds only for its
  // kind of pin. Automatic picks from where the board's clock is wired
  // (its pll_pad, which Logix Engine works out from the FPGA's pins),
  // whatever the input net's name; the results and the code say which.
  var clock = boardClock(context);
  var pllInput = parameters.pll_input || "auto";
  var c = { pad: pllInput === "pin" || (pllInput === "auto" && !!(clock && clock.pll_pad)) };
  // For the code's comment: why Automatic chose, by the clock's name when
  // it's on the PLL's own pin (false when it isn't; null when not Automatic).
  c.auto = pllInput !== "auto" ? null : c.pad ? clock.name : false;

  var range = inputRange(context);
  if (fin < range.min || fin > range.max) {
    return { error: "The " + FAMILY_NAMES[f] + " PLL takes " + range.min + " to " + range.max + " MHz in, and " +
      fmt(fin, 6) + " MHz is outside that range: use another clock." };
  }

  var module = code === "module";
  var cin = module ? "clk_in" : inp;
  var cout = module ? "clk_out" : out;
  var clocked = module ? "locked" : "pll_locked";
  var indent = "  ";
  var inner = sim === "none" ? indent : indent + "  ";

  var s, made, lim, limits;
  if (f === "ice40") {
    limits = ICE40;
    s = searchIce40(fin, fout);
    if (s) made = cellIce40(s, c, cin, cout, clocked, inner);
  } else if (f === "ecp5") {
    limits = ECP5;
    s = searchEcp5(fin, fout);
    if (s) made = cellEcp5(s, c, cin, cout, clocked, inner, fin);
  } else if (f === "gw1n" || f === "gw2a" || f === "gw5a") {
    lim = gowinLimits(context);
    limits = { outMin: lim.outMin, outMax: lim.outMax };
    if (lim.cell === "PLLA") {
      s = searchPlla(fin, fout, lim);
      if (s) made = cellPlla(s, c, cin, cout, clocked, inner, fin, lim);
    } else {
      s = searchGowin(fin, fout, lim);
      if (s) made = cellGowin(s, c, cin, cout, clocked, inner, fin, lim, context.fpga.packer_device);
    }
  } else if (f === "artix7" || f === "spartan7" || f === "zynq7000") {
    limits = XC7;
    s = searchXc7(fin, fout);
    if (s) made = cellXc7(s, c, cin, cout, clocked, inner, fin);
  } else {
    return { error: "The PLL Wizard doesn't know the " + f + " family." };
  }
  if (!s) {
    return { error: "The " + FAMILY_NAMES[f] + " PLL can't make " + fmt(fout, 6) + " MHz from " + fmt(fin, 6) +
      " MHz: try another frequency." };
  }

  var errPct = (s.out - fout) / fout * 100;
  // Exact as shown: the frequency people see is the one they asked for.
  var exact = fmt(s.out, 6) === fmt(fout, 6);
  var results = [
    { id: "output_mhz", label: "Frequency", value: Number(fmt(s.out, 6)), unit: "MHz", emphasize: !exact },
    { id: "error", label: "Error", value: Number(fmt(errPct, 4)), unit: "%", emphasize: !exact },
    { id: "vco_mhz", label: "VCO", value: Number(fmt(s.vco, 4)), unit: "MHz" }
  ];
  if (f === "ice40") {
    results.push({ id: "pll_input", label: "PLL input", value: c.pad ? "PLL's own pin" : "Clock network" });
  }
  var warnings = [];
  if (s.out < limits.outMin || s.out > limits.outMax) {
    warnings.push("The output, " + fmt(s.out, 6) + " MHz, is outside the PLL's range (" + limits.outMin + " to " + limits.outMax + " MHz).");
  }

  // The header: what the code doesn't say.
  var header = comment("", [
    fmt(fin, 6) + " MHz in, " + fmt(fout, 6) + " MHz wanted, " + fmt(s.out, 6) + " MHz out.",
    "FPGA: " + context.fpga.part_number + " (" + FAMILY_NAMES[f] + ")" + (context.board.name ? ", board: " + context.board.name : "") + "."
  ].concat(made.setup).concat(warnings.map(function (w) { return "Warning: " + w; })));

  var body = [];
  var halfNs = fmt(500 / s.out, 6);
  function simLines(ind) {
    if (sim === "bypass") {
      return comment(ind, ["In simulation the PLL is bypassed: its output is its input,", "and it's always locked."]).concat([
        ind + "assign " + cout + " = " + cin + ";", ind + "assign " + clocked + " = 1'b1;"]);
    }
    var lines = comment(ind, ["In simulation the output is an ideal " + fmt(s.out, 6) + " MHz clock,",
      "locked after 8 input clocks."]).concat([
      ind + "reg pll_sim_clk = 1'b0;",
      ind + "reg pll_sim_locked = 1'b0;",
      ind + "reg [2:0] pll_sim_count = 3'd0;",
      ind + "always @(posedge " + cin + ") begin",
      ind + "  if (!pll_sim_locked) begin",
      ind + "    pll_sim_count <= pll_sim_count + 3'd1;",
      ind + "    if (pll_sim_count == 3'd7) pll_sim_locked <= 1'b1;",
      ind + "  end",
      ind + "end",
      ind + "always begin",
      ind + "  #" + halfNs + "ns;",
      ind + "  pll_sim_clk = pll_sim_locked ? !pll_sim_clk : 1'b0;",
      ind + "end",
      ind + "assign " + cout + " = pll_sim_clk;",
      ind + "assign " + clocked + " = pll_sim_locked;"
    ]);
    return lines;
  }
  if (sim === "none") {
    body = made.cell;
  } else {
    body = ["`ifdef SYNTHESIZE"].concat(made.cell).concat(["`else"]).concat(simLines(indent + "  ")).concat(["`endif"]);
  }

  var text, instantiation = null, file = null;
  if (module) {
    file = "pll.v";
    var lines = [];
    if (sim === "exact") lines.push("`timescale 1ns / 1ps", "");
    lines = lines.concat(header);
    lines.push("module pll (");
    lines.push("    input  wire clk_in,   // " + fmt(fin, 6) + " MHz");
    lines.push("    output wire clk_out,  // " + fmt(s.out, 6) + " MHz");
    lines.push("    output wire locked");
    lines.push(");");
    lines = lines.concat(body);
    lines.push("endmodule");
    text = lines.join("\n") + "\n";
    instantiation = [
      "wire " + out + ";",
      "wire pll_locked;",
      "pll pll_i (",
      "    .clk_in (" + inp + "),",
      "    .clk_out(" + out + "),",
      "    .locked (pll_locked)",
      ");"
    ].join("\n") + "\n";
  } else {
    var snippet = header.slice();
    snippet = snippet.concat(comment("", ["Paste into the module that has " + inp + ".",
      "Use " + out + " for your logic, and pll_locked to wait for it."]));
    snippet.push("wire " + out + ";", "wire pll_locked;");
    // A snippet sits inside a module: indent the cell's lines one level less.
    body.forEach(function (l) { snippet.push(l.indexOf(indent) === 0 ? l.substring(indent.length) : l); });
    text = snippet.join("\n") + "\n";
  }

  var result = { text: text, results: results };
  if (file) result.file = file;
  if (instantiation) result.instantiation = instantiation;
  if (warnings.length) result.warnings = warnings;
  return result;
}
