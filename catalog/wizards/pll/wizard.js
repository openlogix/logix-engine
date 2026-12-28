// PLL Wizard: makes a clock of the frequency you want from the board's
// clock, with the FPGA's PLL.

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

// The Output field's limits (output_mhz's min and max in wizard.json).
var OUTPUT_MHZ = { min: 1, max: 1000 };

var FAMILY_NAMES = {
  ice40: "iCE40", ecp5: "ECP5", gw1n: "GW1N", gw2a: "GW2A", gw5a: "GW5A",
  artix7: "Artix-7", spartan7: "Spartan-7", zynq7000: "Zynq-7000"
};

function gowinLimits(context) {
  return GOWIN[context.fpga.packer_device];
}

// The input frequencies a family's PLL takes, in MHz.
function inputRange(context) {
  var f = context.fpga.family;
  if (f === "ice40") return { min: ICE40.inMin, max: ICE40.inMax };
  if (f === "ecp5") return { min: ECP5.inMin, max: ECP5.inMax };
  if (f === "artix7" || f === "spartan7" || f === "zynq7000") return { min: XC7.inMin, max: XC7.inMax };
  var lim = gowinLimits(context);
  if (!lim) return null;
  return lim.cell === "PLLA" ? { min: lim.pfdMin, max: lim.pfdMax * 64 } : { min: 3, max: lim.pfdMax };
}

// Whether a pin is the iCE40 PLL's own input pin: its function in the
// FPGA's pins (context.fpga_pins) includes PLL_PAD.
function isPllPad(context, pin) {
  var pins = context.fpga_pins || [];
  for (var i = 0; i < pins.length; i++) {
    if (pins[i].pin === pin) return (pins[i].function || "").split("/").indexOf("PLL_PAD") >= 0;
  }
  return false;
}

// Whether any of the FPGA's pins is a PLL's own input pin (PLL_PAD).
function hasPllPad(context) {
  var pins = context.fpga_pins || [];
  for (var i = 0; i < pins.length; i++) {
    if ((pins[i].function || "").split("/").indexOf("PLL_PAD") >= 0) return true;
  }
  return false;
}

// The board's clock for the PLL: its first clock the PLL takes (the Arty
// S7's first clock, 12 MHz, is too slow for its PLL), or its first clock;
// null for a board without one.
function boardClock(context) {
  var range = inputRange(context);
  var list = Wizard.clocks(context);
  var clock = list[0] || null;
  for (var i = list.length - 1; i >= 0; i--) {
    if (range && list[i].mhz >= range.min && list[i].mhz <= range.max) clock = list[i];
  }
  return clock;
}

// ---------- Numbers and text ----------

function str(s) { return '"' + s + '"'; }

// Ports not used: each is listed with empty parentheses, since a port
// left out is a lint warning (Verilator's PINMISSING). Parameters left at
// the cell's defaults are left out: that's no warning.
function empty(names) { return names.map(function (n) { return [n, ""]; }); }

// One cell's instantiation, formatted as Logix IDE's Format (Verible's
// defaults) formats it, so Format changes nothing: groups of parameters
// and ports, each group led by its comment, the parameters and the ports
// each aligned on their longest name.
function instance(indent, cell, name, paramGroups, portGroups) {
  var lines = [];
  function group(groups) {
    var out = [];
    var items = 0;
    var width = 0;
    groups.forEach(function (g) {
      items += g.items.length;
      g.items.forEach(function (it) { if (it[0].length > width) width = it[0].length; });
    });
    var n = 0;
    groups.forEach(function (g) {
      if (!g.items.length) return;
      if (g.comment) out.push(indent + "    // " + g.comment);
      g.items.forEach(function (it) {
        n++;
        out.push(indent + "    ." + Wizard.pad(it[0], width) + "(" + it[1] + ")" + (n < items ? "," : ""));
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
  // Unlike icepll, only outputs in the PLL's range count (icepll makes
  // 15.938 MHz for 16 MHz from 12 MHz, below the iCE40's 16 MHz).
  var best = null;
  for (var divr = 0; divr <= 15; divr++) {
    var pfd = fin / (divr + 1);
    if (pfd < ICE40.pfdMin || pfd > ICE40.pfdMax) continue;
    for (var divf = 0; divf <= 127; divf++) {
      var vco = pfd * (divf + 1);
      if (vco < ICE40.vcoMin || vco > ICE40.vcoMax) continue;
      for (var divq = 1; divq <= 6; divq++) {
        var out = vco / Math.pow(2, divq);
        // Only outputs in the PLL's range: the closest of those wins.
        if (out < ICE40.outMin || out > ICE40.outMax) continue;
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
  // error wins; on a tie, the VCO nearest 600 MHz. Unlike ecppll, only
  // outputs in the PLL's range count.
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
        if (out < ECP5.outMin || out > ECP5.outMax) continue;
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
        if (out < XC7.outMin || out > XC7.outMax) continue;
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

// ---------- Exact frequencies near the one wanted ----------

// Calls visit(MHz) for the outputs between lo and hi that the family's PLL
// makes, with the limits its search above keeps to. An output may come more
// than once.
function eachOutput(f, fin, lim, lo, hi, visit) {
  var i, m, q, o, pfd, vco, out;
  if (f === "ice40") {
    for (i = 1; i <= 16; i++) {
      pfd = fin / i;
      if (pfd < lim.pfdMin || pfd > lim.pfdMax) continue;
      for (m = 1; m <= 128; m++) {
        vco = pfd * m;
        if (vco < lim.vcoMin || vco > lim.vcoMax) continue;
        for (q = 2; q <= 64; q *= 2) {
          if (vco / q >= lo && vco / q <= hi) visit(vco / q);
        }
      }
    }
  } else if (f === "ecp5") {
    for (i = 1; i <= 128; i++) {
      pfd = fin / i;
      if (pfd < lim.pfdMin || pfd > lim.pfdMax) continue;
      for (m = 1; m <= 80; m++) {
        out = pfd * m;
        if (out < lo || out > hi) continue;
        o = Math.ceil(lim.vcoMin / out);
        // Single precision, as the search has it, must still show the
        // output as it is (48.6 MHz would show as 48.599998).
        if (o <= 128 && out * o <= lim.vcoMax && Wizard.fmt(Math.fround(out), 6) === Wizard.fmt(out, 6)) visit(out);
      }
    }
  } else if (lim.cell === "rPLL" || lim.cell === "PLLVR") {
    for (i = 1; i <= 64; i++) {
      pfd = fin / i;
      if (pfd < 3 || pfd > lim.pfdMax) continue;
      for (m = 1; m <= 64; m++) {
        out = fin * m / i;
        if (out < lo || out > hi || out <= lim.outMin || out >= lim.outMax) continue;
        for (q = 0; q < GOWIN_ODIV.length; q++) {
          vco = out * GOWIN_ODIV[q];
          if (vco > lim.vcoMin && vco < lim.vcoMax) {
            visit(out);
            break;
          }
        }
      }
    }
  } else {
    // PLLA and PLLE2: the VCO, then a divider of 1 to 128.
    var plla = lim.cell === "PLLA";
    for (i = 1; i <= (plla ? 64 : 56); i++) {
      pfd = fin / i;
      if (pfd < lim.pfdMin || pfd > lim.pfdMax) continue;
      for (m = 2; m <= (plla ? 128 : 64); m++) {
        vco = pfd * m;
        if (vco < lim.vcoMin || vco > lim.vcoMax) continue;
        var last = Math.min(128, Math.floor(vco / lo));
        for (o = Math.max(1, Math.ceil(vco / hi)); o <= last; o++) visit(vco / o);
      }
    }
  }
}

// Frequencies near fout the PLL makes with no error, at most four, for
// people to pick from (the user's rules, 2026-12-24): whole MHz, tenths,
// .25 and .75; within 10% of fout; in the PLL's output range and the
// form's. The nearest whole MHz and the nearest of them all, on each side.
function exactNearby(f, fin, fout, lim) {
  var lo = Math.max(fout * 0.9, lim.outMin, OUTPUT_MHZ.min);
  var hi = Math.min(fout * 1.1, lim.outMax, OUTPUT_MHZ.max);
  // In kHz: [whole below, any below, any above, whole above].
  var best = [null, null, null, null];
  var want = fout * 1000;
  eachOutput(f, fin, lim, lo, hi, function (out) {
    var k = Math.round(out * 1000);
    if (Math.abs(out * 1000 - k) > 1e-6 * k / 1000) return;
    var rest = k % 1000;
    if (rest % 100 !== 0 && rest !== 250 && rest !== 750) return;
    if (k < want) {
      if (best[1] === null || k > best[1]) best[1] = k;
      if (rest === 0 && (best[0] === null || k > best[0])) best[0] = k;
    } else {
      if (best[2] === null || k < best[2]) best[2] = k;
      if (rest === 0 && (best[3] === null || k < best[3])) best[3] = k;
    }
  });
  return best.filter(function (k, i) { return k !== null && best.indexOf(k) === i; })
    .map(function (k) { return k / 1000; });
}

// ---------- Each family's cell ----------

// Returns { setup: [header lines], cell: [instance lines], extra: [lines] }.
// The header says only what the code doesn't show (how the dividers make the
// output, and the PFD and VCO with their limits): never the cell's name, its
// parameters' values or which ports are unused, which the code shows.
// for the cell that makes `out` from `inp`, with `locked` high once it's locked.
function cellIce40(s, c, inp, out, locked, indent) {
  var pad = c.pad;
  var name = pad ? "SB_PLL40_PAD" : "SB_PLL40_CORE";
  var params = [
    { comment: null, items: [
      ["DIVR", Wizard.dec(s.divr, 4)], ["DIVF", Wizard.dec(s.divf, 7)], ["DIVQ", Wizard.dec(s.divq, 3)],
      ["FILTER_RANGE", Wizard.dec(s.filter, 3)]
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
      pad ? "The input clock comes in on the PLL's own pin." : "The input clock comes through the clock network.",
      "The phase detector (PFD) runs at " + Wizard.fmt(s.pfd, 4) + " MHz (10 to 133 MHz).",
      "The oscillator (VCO) runs at " + Wizard.fmt(s.vco, 4) + " MHz (533 to 1066 MHz)."
    ],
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
    'FREQUENCY_PIN_CLKI="' + Wizard.fmt(fin, 6) + '"', 'FREQUENCY_PIN_CLKOP="' + Wizard.fmt(s.out, 6) + '"',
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
      "The phase detector (PFD) runs at " + Wizard.fmt(s.pfd, 4) + " MHz (3.125 to 400 MHz).",
      "The oscillator (VCO) runs at " + Wizard.fmt(s.vco, 4) + " MHz (400 to 800 MHz)."
    ],
    cell: instance(indent, "EHXPLLL", "pll_i", params, ports),
    extra: []
  };
}

function cellGowin(s, c, inp, out, locked, indent, fin, lim, device) {
  var params = [
    { comment: null, items: [
      ["FCLKIN", str(Wizard.fmt(fin, 6).indexOf(".") < 0 ? Wizard.fmt(fin, 6) + ".0" : Wizard.fmt(fin, 6))],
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
      "The phase detector (PFD) runs at " + Wizard.fmt(s.pfd, 4) + " MHz (3 to " + lim.pfdMax + " MHz).",
      "The oscillator (VCO) runs at " + Wizard.fmt(s.vco, 4) + " MHz (" + lim.vcoMin + " to " + lim.vcoMax + " MHz)."
    ],
    cell: instance(indent, lim.cell, "pll_i", params, ports),
    extra: []
  };
}

function cellPlla(s, c, inp, out, locked, indent, fin, lim) {
  var params = [
    { comment: null, items: [
      ["FCLKIN", str(Wizard.fmt(fin, 6).indexOf(".") < 0 ? Wizard.fmt(fin, 6) + ".0" : Wizard.fmt(fin, 6))],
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
      "The phase detector (PFD) runs at " + Wizard.fmt(s.pfd, 4) + " MHz (" + lim.pfdMin + " to " + lim.pfdMax + " MHz).",
      "The oscillator (VCO) runs at " + Wizard.fmt(s.vco, 4) + " MHz (" + lim.vcoMin + " to " + lim.vcoMax + " MHz)."
    ],
    cell: instance(indent, "PLLA", "pll_i", params, ports),
    extra: []
  };
}

function cellXc7(s, c, inp, out, locked, indent, fin) {
  var params = [
    { comment: null, items: [
      // Real-number parameters are written as strings, as yosys reads them (a real gives a warning).
      ["CLKIN1_PERIOD", str(Wizard.fmt(1000 / fin, 3).indexOf(".") < 0 ? Wizard.fmt(1000 / fin, 3) + ".0" : Wizard.fmt(1000 / fin, 3))],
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
      "The phase detector (PFD) runs at " + Wizard.fmt(s.pfd, 4) + " MHz (19 to 450 MHz).",
      "The oscillator (VCO) runs at " + Wizard.fmt(s.vco, 4) + " MHz (800 to 1600 MHz).",
      "The VCO's range is the one for speed grade -1."
    ],
    cell: lines,
    extra: []
  };
}

// ---------- The Wizard ----------

class PllWizard extends Wizard {
  // Says why the Wizard can't be used with this board, or null.
  available(context) {
    var f = context.fpga.family;
    if (f === "ice40" && context.fpga.nextpnr_device === "lp384") {
      return "The iCE40 LP384 has no PLL.";
    }
    // Some packages can't use the iCE40's PLL (icebox's chip databases lock
    // it there, such as the HX1K's VQ100 and the LP1K's CM36): Logix Engine
    // then gives none of the FPGA's pins the PLL_PAD function.
    if (f === "ice40" && (context.fpga_pins || []).length > 0 && !hasPllPad(context)) {
      return "The " + context.fpga.part_number + " can't use its PLL: its package doesn't allow it.";
    }
    if ((f === "gw1n" || f === "gw2a" || f === "gw5a") && !gowinLimits(context)) {
      return "Logix Engine can't build a PLL for the " + context.fpga.part_number + " yet.";
    }
    return null;
  }

  // The form's starting values, from the board's clock. On iCE40, the PLL
  // type follows where that clock is wired (whether its pin is the PLL's own,
  // from the FPGA's pins), never the net's name: SB_PLL40_PAD builds only
  // for a clock on the PLL's own pin, SB_PLL40_CORE only for one on another
  // pin.
  defaults(context) {
    var clock = boardClock(context);
    var values = {
      input_mhz: clock ? clock.mhz : 12
    };
    if (context.fpga.family === "ice40") values.pll_cell = clock && isPllPad(context, clock.pin) ? "SB_PLL40_PAD" : "SB_PLL40_CORE";
    return values;
  }

  run(parameters, context) {
    var why = this.available(context);
    if (why) return { error: why };
    var fin = Number(parameters.input_mhz);
    var fout = Number(parameters.output_mhz);
    var name = parameters.module_name === undefined ? "pll" : String(parameters.module_name);
    var sim = parameters.simulation || "bypass";
    if (!(fin > 0)) return { error: "The input frequency must be a number above 0 MHz." };
    if (!(fout > 0)) return { error: "The output frequency must be a number above 0 MHz." };
    if (!NET.test(name)) return { error: "The module name, " + name + ", isn't a Verilog name." };

    var f = context.fpga.family;
    // iCE40 only: the PLL cell, SB_PLL40_PAD or SB_PLL40_CORE.
    var c = { pad: parameters.pll_cell === "SB_PLL40_PAD" };

    var range = inputRange(context);
    if (fin < range.min || fin > range.max) {
      return { error: "The " + FAMILY_NAMES[f] + " PLL takes " + range.min + " to " + range.max + " MHz in, and " +
        Wizard.fmt(fin, 6) + " MHz is outside that range.\nSelect an input frequency between " + range.min + " and " + range.max + " MHz." };
    }

    // The code is always a module of its own, <module name>.v, with these
    // ports; the instantiation names the user's nets.
    var cin = "clk_in";
    var cout = "clk_out";
    // The cell's own lock output: locked is made from it (lockSync, below).
    var clocked = "pll_lock";
    var indent = "  ";
    // Verible indents the code under `ifdef as the module's own.
    var inner = indent;

    var s, made, lim, limits;
    // The output the user wants must be in the PLL's output range: the
    // search keeps to that range, so the error is about their number, not
    // the closest output (the user's request, 2026-12-18).
    if (f === "ice40") limits = ICE40;
    else if (f === "ecp5") limits = ECP5;
    else if (f === "gw1n" || f === "gw2a" || f === "gw5a") limits = gowinLimits(context);
    else if (f === "artix7" || f === "spartan7" || f === "zynq7000") limits = XC7;
    if (limits && (fout < limits.outMin || fout > limits.outMax)) {
      return { error: "The " + FAMILY_NAMES[f] + " PLL makes " + limits.outMin + " to " + limits.outMax + " MHz, and " +
        Wizard.fmt(fout, 6) + " MHz is outside that range.\nSelect an output frequency between " + limits.outMin + " and " +
        limits.outMax + " MHz." };
    }
    if (f === "ice40") {
      s = searchIce40(fin, fout);
      if (s) made = cellIce40(s, c, cin, cout, clocked, inner);
    } else if (f === "ecp5") {
      s = searchEcp5(fin, fout);
      if (s) made = cellEcp5(s, c, cin, cout, clocked, inner, fin);
    } else if (f === "gw1n" || f === "gw2a" || f === "gw5a") {
      lim = gowinLimits(context);
      if (lim.cell === "PLLA") {
        s = searchPlla(fin, fout, lim);
        if (s) made = cellPlla(s, c, cin, cout, clocked, inner, fin, lim);
      } else {
        s = searchGowin(fin, fout, lim);
        if (s) made = cellGowin(s, c, cin, cout, clocked, inner, fin, lim, context.fpga.packer_device);
      }
    } else if (f === "artix7" || f === "spartan7" || f === "zynq7000") {
      s = searchXc7(fin, fout);
      if (s) made = cellXc7(s, c, cin, cout, clocked, inner, fin);
    } else {
      return { error: "The PLL Wizard doesn't know the " + f + " family." };
    }
    if (!s) {
      return { error: "The " + FAMILY_NAMES[f] + " PLL can't make " + Wizard.fmt(fout, 6) + " MHz from " + Wizard.fmt(fin, 6) +
        " MHz. Try another output frequency." };
    }

    var errPct = (s.out - fout) / fout * 100;
    // Exact as shown: the frequency people see is the one they asked for.
    var exact = Wizard.fmt(s.out, 6) === Wizard.fmt(fout, 6);
    var results = [
      { id: "output_mhz", label: "Frequency", value: Number(Wizard.fmt(s.out, 6)), unit: "MHz", emphasize: !exact },
      { id: "error", label: "Error", value: Number(Wizard.fmt(errPct, 4)), unit: "%", emphasize: !exact },
      { id: "vco_mhz", label: "VCO", value: Number(Wizard.fmt(s.vco, 4)), unit: "MHz" }
    ];
    var warnings = [];

    // The header: what the code doesn't say, in short lines
    // (docs/wizards.md). The warning names the output's frequency, which
    // the first line gives.
    var header = Wizard.describe("PLL: " + Wizard.fmt(fin, 6) + " MHz in, " + Wizard.fmt(fout, 6) + " MHz wanted, " +
      Wizard.fmt(s.out, 6) + " MHz out.", [
      "It divides the input, multiplies it in its VCO, then divides it again."
    ].concat(made.setup).concat([
      "locked is 0 until clk_out is steady, and again if the PLL loses lock.",
      "Logic on clk_out can use !locked as its reset."
    ]));

    var body = [];
    // Half the period in ns, to the picosecond: pll.v's time precision is
    // 1 ps, and a finer delay is a lint warning (TIMEPRECTRUNC).
    var halfNs = Wizard.fmt(500 / s.out, 3);
    function simLines(ind) {
      if (sim === "bypass") {
        return Wizard.comment(ind, ["In simulation the PLL is bypassed.", "Its output is its input, and it's always locked."]).concat([
          ind + "assign " + Wizard.pad(cout, clocked.length) + " = " + cin + ";",
          ind + "assign " + Wizard.pad(clocked, cout.length) + " = 1'b1;"]);
      }
      var lines = Wizard.comment(ind, ["In simulation the output is an ideal " + Wizard.fmt(s.out, 6) + " MHz clock.",
        "It's locked after 8 input clocks."]).concat([
        ind + "reg pll_sim_clk = 1'b0;  // The ideal output clock",
        ind + "reg pll_sim_locked = 1'b0;  // 1 after 8 input clocks",
        ind + "reg [2:0] pll_sim_count = 3'd0;  // Input clocks until then",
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
        ind + "assign " + Wizard.pad(cout, clocked.length) + " = pll_sim_clk;",
        ind + "assign " + Wizard.pad(clocked, cout.length) + " = pll_sim_locked;"
      ]);
      return lines;
    }
    // locked is the PLL's lock in step with clk_out, so logic on clk_out can
    // use it as a reset: it goes low at once (the clock may stop when the PLL
    // loses lock) and high on a clk_out edge. Both registers start at 0.
    var lockSync = [""].concat(Wizard.comment(indent, [
      "locked follows the PLL's lock, in step with clk_out.",
      "It goes to 0 at once when the PLL loses lock.",
      "It goes to 1 two cycles of clk_out after the PLL locks.",
      "lock_sync shifts in a 1 on each cycle of clk_out while the PLL is locked.",
      "It's cleared at once, without waiting for clk_out, which may stop."])).concat([
      indent + "reg [1:0] lock_sync = 2'd0;",
      indent + "always @(posedge " + cout + " or negedge " + clocked + ") begin",
      indent + "  if (!" + clocked + ") lock_sync <= 2'd0;",
      indent + "  else lock_sync <= {lock_sync[0], 1'b1};",
      indent + "end",
      indent + "assign locked = lock_sync[1];"
    ]);
    var decl = [indent + "wire " + clocked + ";  // 1 while the PLL is locked"];
    if (sim === "none") {
      body = decl.concat(made.cell).concat(lockSync);
    } else {
      body = decl.concat(["`ifdef SYNTHESIZE"]).concat(made.cell).concat(["`else"]).concat(simLines(indent))
        .concat(["`endif"]).concat(lockSync);
    }

    var file = name + ".v";
    var lines = [];
    if (sim === "exact") lines.push("`timescale 1ns / 1ps", "");
    lines = lines.concat(header);
    lines.push("module " + name + " (");
    lines.push("    input  wire clk_in,   // " + Wizard.fmt(fin, 6) + " MHz");
    lines.push("    output wire clk_out,  // " + Wizard.fmt(s.out, 6) + " MHz");
    lines.push("    output wire locked    // 1 once clk_out is steady");
    lines.push(");");
    lines = lines.concat(body);
    lines.push("endmodule");
    var text = lines.join("\n") + "\n";
    // The input on the net clk, the outputs on wires named <module>_<port>,
    // which you rename or connect.
    var instantiation = [
      "wire " + name + "_clk_out;",
      "wire " + name + "_locked;",
      name + " " + name + "_i (",
      "    .clk_in (clk),",
      "    .clk_out(" + name + "_clk_out),",
      "    .locked (" + name + "_locked)",
      ");"
    ].join("\n") + "\n";

    // The name suggested says the output wanted: pll_48mhz, pll_25_175mhz.
    var result = {
      text: text, file: file, instantiation: instantiation, results: results,
      module_name: "pll_" + Wizard.fmt(fout, 6).replace(".", "_") + "mhz"
    };
    if (warnings.length) result.warnings = warnings;
    var near = exact ? [] : exactNearby(f, fin, fout, limits);
    if (near.length) {
      result.better_values = [{ parameter: "output_mhz", label: "Exact nearby", values: near, unit: "MHz" }];
    }
    return result;
  }
}

var wizard = new PllWizard();
