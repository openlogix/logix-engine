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
// may carry a starting value ("rx_valid = 1'b0").
function ports(list) {
  // Verible pads the ranges' left numbers to one width: [ 2:0] by [29:0].
  var msb = 0;
  list.forEach(function (p) { if (p[2] > 1) msb = Math.max(msb, String(p[2] - 1).length); });
  var rows = columns(list.map(function (p, i) {
    var left = String(p[2] - 1);
    while (left.length < msb) left = " " + left;
    return [p[0], p[1], p[2] > 1 ? "[" + left + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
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
// aligned. `conns` is a list of [port, net].
function instantiation(decls, name, conns) {
  var width = 0;
  conns.forEach(function (c) { if (c[0].length > width) width = c[0].length; });
  var lines = decls.slice();
  lines.push(name + " " + name + "_i (");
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
// input starts tied to 0, so the module runs as it is.
function wiring(name, list, clock, fixed) {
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
  return instantiation(decls, name, conns);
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
  var period = Math.round(BIT_US * mhz);
  var t0 = Math.round(T0_US * mhz);
  var t1 = Math.round(T1_US * mhz);
  var off = Math.max(Math.abs(period / mhz - BIT_US), Math.abs(t0 / mhz - T0_US), Math.abs(t1 / mhz - T1_US));
  if (t0 < 1 || t1 <= t0 || period <= t1 || off > SLACK_US) {
    return {
      error: "A " + fmt(mhz, 6) + " MHz clock is too slow for WS2812 timing. " +
        "Choose a faster clock, such as 4 MHz or more."
    };
  }
  var gap = Math.ceil(GAP_US * mhz);
  var pw = bitsFor(period - 1);
  var gw = bitsFor(gap - 1);
  var iw = bitsFor(n - 1);
  var frameUs = n * 24 * period / mhz + gap / mhz;
  var fps = 1e6 / frameUs;
  var grb = params.order === "grb";
  var L = describe("WS2812: sends colors to a chain of " + n + " WS2812 LED" + (n > 1 ? "s (NeoPixels)." : " (NeoPixel)."), [
    "It sends them over one data line, about " + Math.round(fps) + " times a second.",
    "It asks for each LED's color by its index: 0 is the first on the chain.",
    "It reads color when it starts sending that LED.",
    "That's at least " + period + " clock cycles after index shows it.",
    "Each bit lasts " + period + " cycles of the " + fmt(mhz, 6) + " MHz clock.",
    "data is 1 for the first " + (t0 === 1 ? "cycle" : t0 + " cycles") + " of a 0, and " + t1 + " of a 1.",
    "A frame ends with data at 0 for 300 us.",
    "While reset is 1, data stays at 0.",
    "Then it starts again as at power-up: 300 us at 0, then LED 0.",
    "So a reset in the middle of a frame is safe."
  ]);
  L.push("module " + name + " (");
  var p = [
    ["input", "wire", 1, "clk", fmt(mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 24, "color", "{red, green, blue}, 8 bits each"],
    ["output", "reg", iw, "index = " + dec(0, iw), "The LED whose color it reads next"],
    ["output", "reg", 1, "data = 1'b0", "To the first LED's data input"]
  ];
  L = L.concat(ports(p));
  L.push(");");
  L.push("  // The bits in the order the LEDs take them: " + (grb ? "green, red, blue." : "red, green, blue."));
  L.push("  wire [23:0] bits = " + (grb ? "{color[15:8], color[23:16], color[7:0]}" : "color") + ";");
  L.push("  wire last = index == " + dec(n - 1, iw) + ";  // 1 when index is the chain's last LED");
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
  L = L.concat(comment("  ", ["gap counts the gap's clock cycles, from 0 to " + (gap - 1) + "."]));
  L.push("  reg [" + (gw - 1) + ":0] gap = " + dec(0, gw) + ";");
  L = L.concat(comment("  ", [
    "phase counts a bit's clock cycles, from 0 to " + (period - 1) + ".",
    "data is 1 for the first " + t0 + " of them for a 0, or " + t1 + " for a 1."
  ]));
  L.push("  reg [" + (pw - 1) + ":0] phase = " + dec(0, pw) + ";");
  L = L.concat(comment("  ", ["count counts the LED's bits sent, from 0 to 23."]));
  L.push("  reg [4:0] count = 5'd0;");
  L = L.concat(comment("  ", [
    "shift holds the LED's bits, from bits as the LED starts.",
    "The bit sent now is at the top, shift[23].",
    "After each bit, {shift[22:0], 1'b0} moves every bit up one place.",
    "A 0 comes in at the bottom."
  ]));
  L.push("  reg [23:0] shift = 24'd0;");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      // Reset: back to the start, with data at 0, as at power-up.");
  L.push("      data <= 1'b0;");
  L.push("      index <= " + dec(0, iw) + ";");
  L.push("      sending <= 1'b0;");
  L.push("      ending <= 1'b0;");
  L.push("      gap <= " + dec(0, gw) + ";");
  L.push("      phase <= " + dec(0, pw) + ";");
  L.push("      count <= 5'd0;");
  L.push("      shift <= 24'd0;");
  L.push("    end else if (!sending) begin");
  L.push("      data <= 1'b0;");
  L.push("      gap  <= gap + " + dec(1, gw) + ";");
  L.push("      if (gap == " + dec(gap - 1, gw) + ") begin");
  L.push("        gap     <= " + dec(0, gw) + ";");
  L.push("        sending <= 1'b1;");
  L.push("        shift   <= bits;");
  L.push("        ending  <= last;");
  L.push("        index   <= last ? " + dec(0, iw) + " : index + " + dec(1, iw) + ";");
  L.push("      end");
  L.push("    end else begin");
  L.push("      // 1 for the bit's first " + t0 + " or " + t1 + " cycles, by the bit sent.");
  L.push("      data <= phase < (shift[23] ? " + dec(t1, pw) + " : " + dec(t0, pw) + ");");
  L.push("      phase <= phase + " + dec(1, pw) + ";");
  L.push("      if (phase == " + dec(period - 1, pw) + ") begin");
  L.push("        phase <= " + dec(0, pw) + ";");
  L.push("        count <= count + 5'd1;");
  L.push("        shift <= {shift[22:0], 1'b0};");
  L.push("        if (count == 5'd23) begin");
  L.push("          count <= 5'd0;");
  L.push("          if (ending) begin");
  L.push("            sending <= 1'b0;");
  L.push("          end else begin");
  L.push("            shift <= bits;");
  L.push("            ending <= last;");
  L.push("            index <= last ? " + dec(0, iw) + " : index + " + dec(1, iw) + ";");
  L.push("          end");
  L.push("        end");
  L.push("      end");
  L.push("    end");
  L.push("  end");
  L.push("endmodule");
  return {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, p),
    // The name suggested says its LEDs: ws2812_8leds.
    module_name: "ws2812_" + n + (n === 1 ? "led" : "leds"),
    results: [
      { id: "refresh", label: "Frames per second", value: Math.round(fps * 10) / 10 },
      { id: "bit_cycles", label: "Clock cycles per bit", value: period },
      { id: "bit_us", label: "Bit time", value: Math.round(period / mhz * 1000) / 1000, unit: "us" }
    ]
  };
}
