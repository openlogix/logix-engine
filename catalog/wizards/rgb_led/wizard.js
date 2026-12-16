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

// ---------- The RGB LED Wizard ----------

// The iCE40's RGB LED driver pads, by package: pin to pad (RGB0, RGB1, RGB2).
var RGB_PADS = {
  SG48: { "39": 0, "40": 1, "41": 2 },
  UWG30: { A5: 0, B5: 1, C5: 2 }
};
// The iCE40s with an RGB LED driver: SB_RGBA_DRV on the UltraPlus,
// SB_RGB_DRV and SB_LED_DRV_CUR on the iCE5LP (u1k, u2k, u4k).
var ULTRAPLUS = ["up3k", "up5k"];
var ICE5LP = ["u1k", "u2k", "u4k"];
// Currents in mA, and each driver's setting for them: [mode, bits] for
// SB_RGBA_DRV (mode "0b1" is half current), bits for SB_RGB_DRV.
var CURRENT = {
  ma2: { ma: 2, up: ["0b1", "0b000001"], lp: 4 },
  ma4: { ma: 4, up: ["0b1", "0b000011"], lp: 4 },
  ma6: { ma: 6, up: ["0b1", "0b000111"], lp: 8 },
  ma8: { ma: 8, up: ["0b1", "0b001111"], lp: 8 },
  ma12: { ma: 12, up: ["0b1", "0b111111"], lp: 12 },
  ma24: { ma: 24, up: ["0b0", "0b111111"], lp: 24 }
};
var LP_BITS = { 4: "0b000001", 8: "0b000011", 12: "0b000111", 24: "0b111111" };
var COLORS = ["red", "green", "blue"];

function rgbResources(context) {
  var out = [];
  var r = context.board.resources || {};
  Object.keys(r).forEach(function (name) {
    if (r[name].type === "rgb_led") out.push({ name: name, led: r[name] });
  });
  return out;
}

// The driver a board's RGB LED is on, or null: "up" (SB_RGBA_DRV) or "lp"
// (SB_RGB_DRV), and each color's pad.
function driverFor(context, led) {
  if (!led || context.fpga.family !== "ice40") return null;
  var dev = context.fpga.nextpnr_device;
  var kind = ULTRAPLUS.indexOf(dev) >= 0 ? "up" : ICE5LP.indexOf(dev) >= 0 ? "lp" : null;
  if (!kind) return null;
  var pkg = String(context.fpga.part_number || "").split("-").pop().toUpperCase();
  var pads = RGB_PADS[pkg];
  if (!pads) return null;
  var p = COLORS.map(function (c) { return pads[String(led[c])]; });
  if (p.some(function (x) { return x === undefined; })) return null;
  return { kind: kind, pads: p };
}

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  var leds = rgbResources(context);
  if (leds.length) {
    out.active = leds[0].led.active === "high" ? "high" : "low";
    if (leds[0].led.ultra_bright) out.current = "ma2";
  }
  return out;
}

// The colors, in the order of their ports.
var COLORS_ORDER = ["red", "green", "blue"];

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var bits = params.bits;
  var steps = Math.pow(2, bits);
  // Dimming by 2^k: the counter has more bits than the brightness, so the
  // brightest is 1/2^k of full, and every brightness keeps its own step.
  // On and off (1 bit) is full without dimming, so its counter has k bits.
  // Dimming's choices: how many times dimmer the brightest is.
  var dims = {
    none: 1, half: 2, quarter: 4, eighth: 8, sixteenth: 16, thirtysecond: 32
  };
  var dim = dims[params.dimming || "none"];
  var k = Math.round(Math.log(dim) / Math.LN2);
  var cw = bits > 1 ? bits + k : k;
  var ext = k ? cw - bits : 0;  // the 0s added on top of a brightness
  var period = Math.pow(2, cw);
  var pwm = bits > 1 || k > 0;
  var top = Math.floor((steps - 1) / period * 1000) / 10;
  // The board's first RGB LED, if it has one: the code follows its wiring.
  var found = rgbResources(context)[0] || null;
  var drv = found ? driverFor(context, found.led) : null;
  var low = found ? found.led.active !== "high" : params.active === "low";
  var cur = CURRENT[params.current] || CURRENT.ma4;
  var warnings = [];
  // A slow PWM isn't an error: its frequency is in the results.
  var pwmHz = params.clock_mhz * 1e6 / period;
  var pwmText = pwmHz < 1000 ? fmt(pwmHz, 4) + " Hz" : fmt(pwmHz / 1000, 4) + " kHz";
  var lpMa = cur.lp;
  if (drv && drv.kind === "lp" && lpMa !== cur.ma) {
    warnings.push("The iCE5LP's LED driver has no " + cur.ma + " mA current limit, so it uses " +
      lpMa + " mA.");
  }
  var mA = drv ? (drv.kind === "up" ? cur.ma : lpMa) + " mA" : "";
  // What it does and how it lights the LED, in short lines (docs/wizards.md).
  var L = describe("RGB LED: red, green and blue each " +
    (bits > 1 ? "from 0 (off) to " + (steps - 1) + (k ? " (brightest)." : " (full).") : "on (1) or off (0)."), [
    "Set red, green and blue at any time."
  ].concat(pwm ? [
    "Each color is lit by PWM at " + pwmText + (pwmHz >= 200 ? ", too fast to see." : ".")
  ] : []).concat(k ? [
    "Its brightest is 1/" + dim + " of full: " + (steps - 1) + " lights a color " +
      top + "% of the time."
  ] : []).concat([
    drv ? "The FPGA's RGB LED driver limits each color to " + mA + "." :
      "Each color drives a plain pin, lit when " + (low ? "0" : "1") + ".",
    "Every color is off at power-up and while reset is 1."
  ]));
  L.push("module " + name + " (");
  var portList = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: every color off"],
    ["input", "wire", bits, "red", bits > 1 ? "Red's brightness" : "1 lights red"],
    ["input", "wire", bits, "green", bits > 1 ? "Green's brightness" : "1 lights green"],
    ["input", "wire", bits, "blue", bits > 1 ? "Blue's brightness" : "1 lights blue"],
    ["output", "wire", 3, "led", "The LED: [0] red, [1] green, [2] blue"]
  ];
  L = L.concat(ports(portList));
  L.push(");");
  if (pwm) {
    // One short sentence per line (docs/wizards.md).
    L = L.concat(comment("  ", [
      "count counts clock cycles from 0 to " + (period - 1) + ", then overflows back to 0.",
      "Each time round is one PWM period.",
      "A color is lit while its brightness is more than count."
    ].concat(ext ? [
      "count has " + ext + " bit" + (ext > 1 ? "s" : "") + " more than a brightness, for the dimming."
    ] : []).concat(k ? [
      "So even the brightest is lit only about 1/" + dim + " of the time."
    ] : []).concat([
      "Reset brings count back to 0."
    ])));
    L.push("  reg " + range(cw) + "count = " + dec(0, cw) + ";");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) count <= " + dec(0, cw) + ";");
    L.push("    else count <= count + " + dec(1, cw) + ";");
    L.push("  end");
  }
  if (ext) {
    L = L.concat(comment("  ", [
      "Each brightness with 0s added on top, to count's width.",
      "{a, b} joins bits, b lowest."
    ]));
    COLORS_ORDER.forEach(function (c) {
      L.push("  wire " + range(cw) + c + "_wide = {" + dec(0, ext) + ", " + c + "};");
    });
  }
  L = L.concat(comment("  ", [
    "lit holds a 1 for each color that is lit: [0] red, [1] green, [2] blue.",
    pwm ? "It's set on every clock cycle, from each brightness and count." :
      "It's set on every clock cycle, from red, green and blue.",
    "{a, b, c} joins bits, c lowest."
  ].concat([
    "Reset turns every color off."
  ])));
  // Verible lines lit up with the wires above it, if there are any.
  L.push(ext ? "  reg  [" + (cw > 10 ? " 2" : "2") + ":0] lit = 3'd0;" :
    "  reg [2:0] lit = 3'd0;");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) lit <= 3'd0;");
  if (!pwm) {
    L.push("    else lit <= {blue, green, red};");
  } else if (!ext) {
    L.push("    else lit <= {blue > count, green > count, red > count};");
  } else {
    L.push("    else lit <= {blue_wide > count, green_wide > count, red_wide > count};");
  }
  L.push("  end");
  if (drv) {
    var cell = drv.kind === "up" ? "SB_RGBA_DRV" : "SB_RGB_DRV";
    var pinsBits = drv.kind === "up" ? cur.up[1] : LP_BITS[lpMa];
    var byPad = [];
    COLORS.forEach(function (c, i) { byPad[drv.pads[i]] = i; });
    L.push("`ifdef SYNTHESIZE");
    L.push("  // The LED's pads can only be driven through the FPGA's RGB LED driver.");
    L.push("  // It pulls a color's pad to 0, lighting it, while its bit of lit is 1.");
    if (drv.kind === "lp") {
      L.push("  // Turns on the current reference the LED driver needs.");
      L.push("  wire led_power;  // 1 once the current reference is up");
      L.push("  SB_LED_DRV_CUR led_current (");
      L.push("      .EN   (1'b1),");
      L.push("      .LEDPU(led_power)");
      L.push("  );");
    }
    var ma = drv.kind === "up" ? cur.ma : lpMa;
    L.push("  // It lets at most " + ma + " mA through each color.");
    L.push("  " + cell + " #(");
    var ps = [];
    // CURRENT_MODE "0b0" (full current) is the cell's default.
    if (drv.kind === "up" && cur.up[0] !== "0b0") ps.push(["CURRENT_MODE", "\"" + cur.up[0] + "\""]);
    [0, 1, 2].forEach(function (k) { ps.push(["RGB" + k + "_CURRENT", "\"" + pinsBits + "\""]); });
    var conns = [];
    if (drv.kind === "up") conns.push(["CURREN", "1'b1"]);
    conns.push(["RGBLEDEN", "1'b1"]);
    if (drv.kind === "lp") conns.push(["RGBPU", "led_power"]);
    [0, 1, 2].forEach(function (k) { conns.push(["RGB" + k + "PWM", "lit[" + byPad[k] + "]"]); });
    [0, 1, 2].forEach(function (k) { conns.push(["RGB" + k, "led[" + byPad[k] + "]"]); });
    var pw = 0;
    ps.forEach(function (c) { if (c[0].length > pw) pw = c[0].length; });
    ps.forEach(function (c, i) {
      L.push("      ." + pad(c[0], pw) + "(" + c[1] + ")" + (i < ps.length - 1 ? "," : ""));
    });
    L.push("  ) driver (");
    var w = 0;
    conns.forEach(function (c) { if (c[0].length > w) w = c[0].length; });
    conns.forEach(function (c, i) {
      L.push("      ." + pad(c[0], w) + "(" + c[1] + ")" + (i < conns.length - 1 ? "," : ""));
    });
    L.push("  );");
    L.push("`else");
    L.push("  // Simulation only: the simulator has no model of the driver.");
    L.push("  // So this gives the pads the levels the driver gives them.");
    L.push("  assign led = ~lit;");
    L.push("`endif");
  } else {
    if (low) L.push("  // ~ turns each 1 into 0 and each 0 into 1: a color is lit when its pin is 0.");
    L.push("  assign led = " + (low ? "~lit;" : "lit;  // Lit when 1"));
  }
  L.push("endmodule");
  var results = [{ id: "on", label: "Driven by", value: drv ? (drv.kind === "up" ? "SB_RGBA_DRV" : "SB_RGB_DRV") : "Pins" }];
  if (drv) results.push({ id: "current", label: "Current limit", value: drv.kind === "up" ? cur.ma : lpMa, unit: "mA" });
  if (pwm && pwmHz >= 1000) {
    results.push({ id: "pwm", label: "PWM", value: Math.round(pwmHz / 10) / 100, unit: "kHz", emphasize: pwmHz < 200 });
  } else if (pwm) {
    results.push({ id: "pwm", label: "PWM", value: Math.round(pwmHz * 10) / 10, unit: "Hz", emphasize: pwmHz < 200 });
  }
  // With dimming, how long the brightest lights a color.
  if (k) results.push({ id: "duty", label: "Lit", value: "0 to " + top, unit: "%" });
  var out = {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, portList, "clk", found ? { led: found.name } : null),
    results: results
  };
  if (warnings.length) out.warnings = warnings;
  return out;
}
