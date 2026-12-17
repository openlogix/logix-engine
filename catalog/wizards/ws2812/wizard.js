// ---------- Shared by every Wizard's script (each file stands alone) ----------

// Generated lines are at most 80 characters, indentation included
// (docs/wizards.md).
var WIDTH = 80;

var NET = /^[A-Za-z_][A-Za-z0-9_$]*$/;

// The board's clocks, in its order.
function clocks(context) {
  var out = [];
  var resources = context.board.resources || {};
  for (var name in resources) {
    var r = resources[name];
    if (r.type === "clock") out.push({ name: name, pin: r.pin, mhz: r.mhz });
  }
  return out;
}

// The board's first resource of a type, with its name, or null.
function resource(context, type) {
  var resources = context.board.resources || {};
  for (var name in resources) {
    if (resources[name].type === type) return { name: name, r: resources[name] };
  }
  return null;
}

// A number with up to `digits` decimals, without trailing zeros.
function fmt(x, digits) {
  var s = x.toFixed(digits);
  if (s.indexOf(".") >= 0) s = s.replace(/0+$/, "").replace(/\.$/, "");
  return s;
}

// A number, sized and in decimal.
function dec(value, width) { return width + "'d" + value; }

// The bits that hold every number from 0 to n (at least 1).
function bitsFor(n) {
  var b = 1;
  while (Math.pow(2, b) <= n) b++;
  return b;
}

// [W-1:0], or nothing for one bit.
function range(width) { return width > 1 ? "[" + (width - 1) + ":0] " : ""; }

// Comment lines at `ind`: each of `parts` starts a line, and one too long
// wraps at a space.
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

// The description above the module (docs/wizards.md): `first` says what
// it is and does, then one line per point, never wrapped.
function describe(first, points) {
  return ["// " + first].concat(points.map(function (p) { return "// - " + p; }));
}

function pad(s, n) { while (s.length < n) s += " "; return s; }

// A module's ports, as Verible formats them: direction, kind, width and
// name in columns, and the comments lined up after the longest line.
// `list` is a list of [direction, kind, width, name, comment], where name
// may carry a starting value ("rx_valid = 1'b0"), and width may be a
// parameter's text, such as "WIDTH" for [WIDTH-1:0].
function ports(list) {
  // Verible pads the ranges' left sides to one width: [ 2:0] by [29:0],
  // [   AW-1:0] by [WIDTH-1:0].
  function leftOf(p) { return typeof p[2] === "number" ? String(p[2] - 1) : p[2] + "-1"; }
  var msb = 0;
  list.forEach(function (p) { if (typeof p[2] !== "number" || p[2] > 1) msb = Math.max(msb, leftOf(p).length); });
  var rows = columns(list.map(function (p, i) {
    var left = leftOf(p);
    while (left.length < msb) left = " " + left;
    return [p[0], p[1], typeof p[2] !== "number" || p[2] > 1 ? "[" + left + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
  }), "    ");
  return withComments(rows, list.map(function (p) { return p[4]; }));
}

// Lines with their comments lined up, two spaces after the longest line.
function withComments(lines, notes) {
  var at = 0;
  lines.forEach(function (l, i) { if (notes[i]) at = Math.max(at, l.length); });
  return lines.map(function (l, i) { return notes[i] ? pad(l, at) + "  // " + notes[i] : l; });
}

// The instantiation of a module, as Verible formats it: its ports' names
// aligned. `conns` is a list of [port, net], `overrides` an optional list of
// [parameter, value].
function instantiation(decls, name, conns, overrides) {
  var width = 0;
  conns.forEach(function (c) { if (c[0].length > width) width = c[0].length; });
  var lines = decls.slice();
  if (overrides && overrides.length) {
    lines.push(name + " #(");
    overrides.forEach(function (o, i) {
      lines.push("    ." + o[0] + "(" + o[1] + ")" + (i < overrides.length - 1 ? "," : ""));
    });
    lines.push(") " + name + "_i (");
  } else {
    lines.push(name + " " + name + "_i (");
  }
  conns.forEach(function (c, i) {
    lines.push("    ." + pad(c[0], width) + "(" + c[1] + ")" + (i < conns.length - 1 ? "," : ""));
  });
  lines.push(");");
  return lines.join("\n") + "\n";
}

// The instantiation of a module from its ports (as ports() takes them):
// its clock port (clk, or the one given) on the net clk, a port in fixed
// on the board net it names, and every other port on a wire named
// <module>_<port>, declared above it, which you rename or connect. A reset
// input starts tied to 0, so the module runs as it is. `overrides` sets
// the module's parameters, as instantiation() takes them.
function wiring(name, list, clock, fixed, overrides) {
  var decls = [], conns = [];
  list.forEach(function (p) {
    var port = p[3].split(" ")[0];
    if (port === (clock || "clk")) { conns.push([port, "clk"]); return; }
    if (fixed && fixed[port]) { conns.push([port, fixed[port]]); return; }
    var net = name + "_" + port;
    decls.push("wire " + range(p[2]) + net +
      (p[0] === "input" && /reset$/.test(port) ? " = 1'b0;  // 1 resets " + name : ";"));
    conns.push([port, net]);
  });
  return instantiation(decls, name, conns, overrides);
}

// Checks names given in the form: the first problem, or null.
function badName(label, value) {
  return NET.test(value) ? null : "The " + label + ", " + value + ", isn't a Verilog name.";
}

// Lines of columns, each column padded to its widest cell, as Verible
// aligns them. A row is a list of cells; empty cells take no space.
function columns(rows, ind) {
  var widths = [];
  rows.forEach(function (row) {
    row.forEach(function (cell, i) {
      if (cell !== "" && i < row.length - 1) widths[i] = Math.max(widths[i] || 0, cell.length);
    });
  });
  return rows.map(function (row) {
    var line = "";
    var last = row.length - 1;
    while (last > 0 && row[last] === "") last--;
    for (var i = 0; i <= last; i++) {
      if (widths[i] === undefined && row[i] === "") continue;
      line += i < last ? pad(row[i], widths[i] || 0) + " " : row[i];
    }
    return ind + line.replace(/\s+$/, "");
  });
}

// Lines with each run of consecutive "<=" assignments at one indentation
// lined up, as Verible lines them up.
function alignAssignments(lines) {
  var re = /^(\s*)([A-Za-z_][A-Za-z0-9_]*(?:\[[^\]]*\])?)\s*<= (.*)$/;
  var out = lines.slice();
  var i = 0;
  while (i < out.length) {
    var m = re.exec(out[i]);
    if (!m) { i++; continue; }
    var j = i, width = 0;
    while (j < out.length) {
      var n = re.exec(out[j]);
      if (!n || n[1] !== m[1]) break;
      width = Math.max(width, n[2].length);
      j++;
    }
    for (var k = i; k < j; k++) {
      var p = re.exec(out[k]);
      out[k] = p[1] + pad(p[2], width) + " <= " + p[3];
    }
    i = j;
  }
  return out;
}

// Lines with each run of consecutive declarations at one indentation
// given ranges of one width ("[ 9:0]" next to "[13:0]") when each of them
// has a range, as Verible lines them up. Verible leaves a run with a
// declaration without a range as it is.
function alignRanges(lines) {
  var decl = /^(\s*)(reg|wire)\b/;
  var re = /^(\s*)(reg|wire) \[ *(\d+):0\] (.*)$/;
  var out = lines.slice();
  var i = 0;
  while (i < out.length) {
    var m = decl.exec(out[i]);
    if (!m) { i++; continue; }
    var j = i, width = 0, all = true;
    while (j < out.length) {
      var d = decl.exec(out[j]);
      if (!d || d[1] !== m[1]) break;
      var n = re.exec(out[j]);
      if (n) width = Math.max(width, n[3].length); else all = false;
      j++;
    }
    for (var k = i; all && k < j; k++) {
      var p = re.exec(out[k]);
      var msb = p[3];
      while (msb.length < width) msb = " " + msb;
      out[k] = p[1] + p[2] + " [" + msb + ":0] " + p[4];
    }
    i = j;
  }
  return out;
}

// The text of generated lines, lined up as Verible lines them up.
function verible(lines) { return alignRanges(alignAssignments(lines)).join("\n") + "\n"; }

// ---------- Numbers as parameters ----------

// A number the module takes as it is (fixed), or as a parameter with a
// default (optional) or without one (required), as its _mode field says.
// Each is { name, mode, value, example, what, note }: value is the number
// (undefined when required), example the one the instantiation and the
// results use, what the description's words for it, note the header's.
function isNum(x) { return typeof x === "number"; }
function whole(x) { return Math.abs(x - Math.round(x)) < 1e-6; }

// range() and a zero for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? range(w) : "[" + w + "-1:0] "; }
function zeroOf(w) { return isNum(w) ? dec(0, w) : "'0"; }

function param(mode, name, value, example, what, note) {
  mode = mode || "hard_coded";
  return {
    mode: mode, name: name, value: value, example: example, what: what,
    note: note, fixed: mode === "hard_coded"
  };
}

// The description's points on the parameters, none when all are fixed.
function paramPoints(list) {
  var out = [];
  list.forEach(function (p) {
    if (p.mode === "optional") {
      out.push(p.name + ", " + p.what + ", is " + p.value + " unless the instantiation sets it.");
    } else if (p.mode === "required") {
      out.push(p.name + ", " + p.what + ", has no default: the instantiation sets it.");
    }
  });
  return out;
}

// The module's first lines: "module name (", or with its parameters,
// then `extra`'s [declaration, note] lines, such as a localparam a port
// width needs.
function paramHeader(name, list, extra) {
  var items = [];
  list.forEach(function (p) {
    if (p.mode === "optional") items.push(["parameter integer " + p.name + " = " + p.value, p.note]);
    if (p.mode === "required") items.push(["parameter integer " + p.name, "required, " + p.note]);
  });
  if (items.length) items = items.concat(extra || []);
  if (!items.length) return ["module " + name + " ("];
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The instantiation's parameter values: every required one, its example.
function paramOverrides(list) {
  return list.filter(function (p) { return p.mode === "required"; }).map(function (p) {
    return [p.name, p.example];
  });
}

// A check that stops the build when `cond` holds, with `message`.
function buildCheck(label, cond, message) {
  return [
    "  if (" + cond + ") begin : g_" + label + "_check",
    "    $error(\"" + message + "\");",
    "  end"
  ];
}

// ---------- The WS2812 Wizard ----------

// WS2812B timing, in microseconds: a bit is 1.25 us, 1 for 0.4 us for a 0
// and 0.8 us for a 1; a frame ends with the line at 0 for 300 us (newer
// LEDs need 280 us). Each time may be 0.15 us off.
var BIT_US = 1.25, T0_US = 0.4, T1_US = 0.8, GAP_US = 300, SLACK_US = 0.15;

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  return out;
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var mhz = params.clock_mhz;
  var n = params.leds;
  var d = defaults(context);
  var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
  var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
    mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
    "the clock in Hz", "the clock in Hz");
  var ledsP = param(params.leds_mode, "LEDS", n, n !== undefined ? n : 8,
    "the LEDs on the chain", "the LEDs on the chain, 1 or more");
  var list = [clockP, ledsP];
  if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
    return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
  }
  if (!clockP.fixed) exMhz = clockP.example / 1e6;
  if (!ledsP.fixed) n = ledsP.example;
  var byClock = !clockP.fixed, byLeds = !ledsP.fixed;
  var byParam = byClock || byLeds;
  var period = Math.round(BIT_US * exMhz);
  var t0 = Math.round(T0_US * exMhz);
  var t1 = Math.round(T1_US * exMhz);
  var off = Math.max(Math.abs(period / exMhz - BIT_US), Math.abs(t0 / exMhz - T0_US), Math.abs(t1 / exMhz - T1_US));
  if (t0 < 1 || t1 <= t0 || period <= t1 || off > SLACK_US) {
    return {
      error: "A " + fmt(exMhz, 6) + " MHz clock is too slow for WS2812 timing. " +
        "Choose a faster clock, such as 4 MHz or more."
    };
  }
  var gap = Math.ceil(GAP_US * exMhz);
  // Widths and values: numbers, or the parameters' localparams.
  var pw = byClock ? "PW" : bitsFor(period - 1);
  var gw = byClock ? "GW" : bitsFor(gap - 1);
  var iw = byLeds ? "IW" : bitsFor(n - 1);
  function lit(v, w, local) { return isNum(w) ? dec(v, w) : local + "[" + w + "-1:0]"; }
  function one(w) { return isNum(w) ? dec(1, w) : "1'b1"; }
  var frameUs = n * 24 * period / exMhz + gap / exMhz;
  var fps = 1e6 / frameUs;
  var grb = params.order === "grb";
  var chain = byLeds ? "a chain of LEDS WS2812 LEDs (NeoPixels)." :
    "a chain of " + n + " WS2812 LED" + (n > 1 ? "s (NeoPixels)." : " (NeoPixel).");
  var L = describe("WS2812: sends colors to " + chain, [
    byParam ? "It sends them over one data line, many times a second." :
      "It sends them over one data line, about " + Math.round(fps) + " times a second.",
    "It asks for each LED's color by its index: 0 is the first on the chain.",
    "It reads color when it starts sending that LED.",
    "That's at least " + (byClock ? "PERIOD" : period) + " clock cycles after index shows it.",
    byClock ? "Each bit lasts PERIOD clock cycles, 1.25 us." :
      "Each bit lasts " + period + " cycles of the " + fmt(mhz, 6) + " MHz clock.",
    byClock ? "data is 1 for the first T0 cycles of a 0, and T1 of a 1." :
      "data is 1 for the first " + (t0 === 1 ? "cycle" : t0 + " cycles") + " of a 0, and " + t1 + " of a 1.",
    "A frame ends with data at 0 for 300 us.",
    "While reset is 1, data stays at 0.",
    "Then it starts again as at power-up: 300 us at 0, then LED 0.",
    "So a reset in the middle of a frame is safe."
  ].concat(paramPoints(list)).concat(byClock ? [
    "PERIOD, T0, T1 and GAP, in clock cycles, come from the clock.",
    "A clock too slow for WS2812 timing stops the build."
  ] : []));
  // index's width, IW, comes before the ports that use it.
  L = L.concat(paramHeader(name, list, byLeds ?
    [["localparam integer IW = LEDS > 1 ? $clog2(LEDS) : 1", "index's width"]] : []));
  function portList(iwidth) {
    return [
      ["input", "wire", 1, "clk", byClock ? "CLOCK_HZ Hz" : fmt(mhz, 6) + " MHz"],
      ["input", "wire", 1, "reset", "1: stop, back to its start"],
      ["input", "wire", 24, "color", "{red, green, blue}, 8 bits each"],
      ["output", "reg", iwidth, "index = " + zeroOf(iwidth), "The LED whose color it reads next"],
      ["output", "reg", 1, "data = 1'b0", "To the first LED's data input"]
    ];
  }
  L = L.concat(ports(portList(iw)));
  L.push(");");
  if (byClock) {
    L = L.concat(comment("  ", [
      "The WS2812 times in clock cycles, rounded: a bit (PERIOD, 1.25 us),",
      "data at 1 for a 0 (T0, 0.4 us) and for a 1 (T1, 0.8 us).",
      "GAP is the frame's end, 300 us, rounded up.",
      "64'(x) makes x 64 bits wide, so the products can't overflow.",
      "PW and GW are phase's and gap's widths in bits, 1 at least.",
      "PLAST and GLAST are their last values."
    ]));
    L.push("  localparam [63:0] HZ = 64'(CLOCK_HZ);");
    L.push("  localparam [63:0] PERIOD = (HZ * 10 + 4000000) / 8000000;");
    L.push("  localparam [63:0] T0 = (HZ * 4 + 5000000) / 10000000;");
    L.push("  localparam [63:0] T1 = (HZ * 8 + 5000000) / 10000000;");
    L.push("  localparam [63:0] GAP = (HZ * 3 + 9999) / 10000;");
    L.push("  localparam integer PW = PERIOD > 1 ? $clog2(PERIOD) : 1;");
    L.push("  localparam integer GW = GAP > 1 ? $clog2(GAP) : 1;");
    L.push("  localparam [63:0] PLAST = PERIOD - 1;");
    L.push("  localparam [63:0] GLAST = GAP - 1;");
    L = L.concat(comment("  ", [
      "A clock too slow for WS2812 timing stops the build.",
      "Each time must be within 0.15 us: PERIOD * 10^8 / HZ is in 1.10 to 1.40."
    ]));
    L = L.concat(buildCheck("clock",
      "T0 < 1 || T1 <= T0 || PERIOD <= T1 ||\n" +
      "      PERIOD * 100000000 < HZ * 110 || PERIOD * 100000000 > HZ * 140 ||\n" +
      "      T0 * 100000000 < HZ * 25 || T0 * 100000000 > HZ * 55 ||\n" +
      "      T1 * 100000000 < HZ * 65 ||\n      T1 * 100000000 > HZ * 95",
      "The clock is too slow for WS2812 timing."));
  }
  if (byLeds) {
    L = L.concat(comment("  ", [
      "IW, above, is index's width in bits, 1 at least.",
      "LAST is the chain's last LED, LEDS - 1."
    ]));
    L.push("  localparam [31:0] LAST = LEDS - 1;");
    L = L.concat(buildCheck("leds", "LEDS < 1", "LEDS must be 1 or more."));
  }
  L.push("  // The bits in the order the LEDs take them: " + (grb ? "green, red, blue." : "red, green, blue."));
  L.push("  wire [23:0] bits = " + (grb ? "{color[15:8], color[23:16], color[7:0]}" : "color") + ";");
  L.push("  wire last = index == " + lit(n - 1, iw, "LAST") + ";  // 1 when index is the chain's last LED");
  // One short sentence per line (docs/wizards.md).
  L = L.concat(comment("  ", [
    "sending is 1 while a frame's bits are sent.",
    "It's 0 during the gap after the last LED.",
    "data stays at 0 then, and the LEDs show their new colors."
  ]));
  L.push("  reg sending = 1'b0;");
  L = L.concat(comment("  ", [
    "ending is 1 while the chain's last LED is sent.",
    "So the gap comes after it."
  ]));
  L.push("  reg ending = 1'b0;");
  L = L.concat(comment("  ", ["gap counts the gap's clock cycles, from 0 to " + (byClock ? "GLAST" : gap - 1) + "."]));
  L.push("  reg " + rangeOf(gw) + "gap = " + zeroOf(gw) + ";");
  L = L.concat(comment("  ", [
    "phase counts a bit's clock cycles, from 0 to " + (byClock ? "PLAST" : period - 1) + ".",
    byClock ? "data is 1 for the first T0 of them for a 0, or T1 for a 1." :
      "data is 1 for the first " + t0 + " of them for a 0, or " + t1 + " for a 1."
  ].concat(byClock ? ["'0 is 0 in every bit.", "[PW-1:0] takes a value's low PW bits, phase's width."] : [])));
  L.push("  reg " + rangeOf(pw) + "phase = " + zeroOf(pw) + ";");
  L = L.concat(comment("  ", ["count counts the LED's bits sent, from 0 to 23."]));
  L.push("  reg [4:0] count = 5'd0;");
  L = L.concat(comment("  ", [
    "shift holds the LED's bits, from bits as the LED starts.",
    "The bit sent now is at the top, shift[23].",
    "After each bit, {shift[22:0], 1'b0} moves every bit up one place.",
    "A 0 comes in at the bottom."
  ]));
  L.push("  reg [23:0] shift = 24'd0;");
  var next = "last ? " + zeroOf(iw) + " : index + " + one(iw) + ";";
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      // Reset: back to the start, with data at 0, as at power-up.");
  L.push("      data <= 1'b0;");
  L.push("      index <= " + zeroOf(iw) + ";");
  L.push("      sending <= 1'b0;");
  L.push("      ending <= 1'b0;");
  L.push("      gap <= " + zeroOf(gw) + ";");
  L.push("      phase <= " + zeroOf(pw) + ";");
  L.push("      count <= 5'd0;");
  L.push("      shift <= 24'd0;");
  L.push("    end else if (!sending) begin");
  L.push("      data <= 1'b0;");
  L.push("      gap  <= gap + " + one(gw) + ";");
  L.push("      if (gap == " + lit(gap - 1, gw, "GLAST") + ") begin");
  L.push("        gap     <= " + zeroOf(gw) + ";");
  L.push("        sending <= 1'b1;");
  L.push("        shift   <= bits;");
  L.push("        ending  <= last;");
  L.push("        index   <= " + next);
  L.push("      end");
  L.push("    end else begin");
  L.push("      // 1 for the bit's first " + (byClock ? "T0 or T1" : t0 + " or " + t1) + " cycles, by the bit sent.");
  L.push("      data <= phase < (shift[23] ? " + lit(t1, pw, "T1") + " : " + lit(t0, pw, "T0") + ");");
  L.push("      phase <= phase + " + one(pw) + ";");
  L.push("      if (phase == " + lit(period - 1, pw, "PLAST") + ") begin");
  L.push("        phase <= " + zeroOf(pw) + ";");
  L.push("        count <= count + 5'd1;");
  L.push("        shift <= {shift[22:0], 1'b0};");
  L.push("        if (count == 5'd23) begin");
  L.push("          count <= 5'd0;");
  L.push("          if (ending) begin");
  L.push("            sending <= 1'b0;");
  L.push("          end else begin");
  L.push("            shift <= bits;");
  L.push("            ending <= last;");
  L.push("            index <= " + next);
  L.push("          end");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  var as = byParam ? ", as instantiated" : "";
  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, portList(bitsFor(n - 1)), null, null, paramOverrides(list)),
    // The name suggested says its LEDs: ws2812_8leds, or ws2812 with
    // the LEDs as a parameter.
    module_name: byLeds ? "ws2812" : "ws2812_" + n + (n === 1 ? "led" : "leds"),
    // A clock or LED count without a default has no value here (the
    // instantiation's is only an example), so what follows from it is left out.
    results: (clockP.mode === "required" || ledsP.mode === "required" ? [] : [
      { id: "refresh", label: "Frames per second" + as, value: Math.round(fps * 10) / 10 }
    ]).concat(clockP.mode === "required" ? [] : [
      { id: "bit_cycles", label: "Clock cycles per bit" + (byClock ? as : ""), value: period },
      { id: "bit_us", label: "Bit time" + (byClock ? as : ""), value: Math.round(period / exMhz * 1000) / 1000, unit: "us" }
    ])
  };
}
