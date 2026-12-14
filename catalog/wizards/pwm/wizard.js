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
      (/reset$/.test(port) ? " = 1'b0;  // 1 resets " + name : ";"));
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

// ---------- The PWM Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  var leds = resource(context, "leds");
  return out;
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var bits = params.bits;
  var n = params.channels;
  var clockHz = params.clock_mhz * 1e6;
  var steps = Math.pow(2, bits);
  var wanted = params.frequency_khz * 1000;
  var divide = Math.round(clockHz / (wanted * steps));
  if (divide < 1) {
    return {
      error: "A " + fmt(params.clock_mhz, 6) + " MHz clock can't make " + bits + "-bit PWM at " +
        fmt(params.frequency_khz, 6) + " kHz: at most " + fmt(clockHz / steps / 1000, 3) +
        " kHz. Lower the frequency or the resolution."
    };
  }
  var actual = clockHz / divide / steps;
  var error = Math.abs(actual - wanted) / wanted * 100;
  var warnings = [];
  if (error > 5) {
    warnings.push("The frequency is " + fmt(actual / 1000, 4) + " kHz, " + fmt(error, 2) +
      "% from the " + fmt(params.frequency_khz, 6) + " kHz asked for: the clock can't divide closer.");
  }
  var dw = bitsFor(divide - 1);
  var one = n === 1;
  var L = comment("", [
    "PWM: " + (one ? "an output" : n + " outputs") + " at " + fmt(actual / 1000, 4) + " kHz, each 1 for duty out of " +
      steps + " steps of a period (" + bits + "-bit resolution): 0 is always off, " + (steps - 1) +
      " is on for " + (steps - 1) + " steps of " + steps + ".",
    "From a " + fmt(params.clock_mhz, 6) + " MHz clock" + (divide > 1 ? ", each step " + divide + " cycles." : ", a step per cycle.")
  ]);
  L.push("module " + name + " (");
  var p = [
    ["input", "wire", 1, "clk", fmt(params.clock_mhz, 6) + " MHz"],
    ["input", "wire", n * bits, "duty", one ? "0 to " + (steps - 1) : n + " duty values, output 0's lowest"],
    ["output", "reg", n, "pwm = " + dec(0, n), "1 for duty steps of each period"]
  ];
  L = L.concat(ports(p));
  L.push(");");
  if (divide > 1) {
    L.push("  // A step every " + divide + " clock cycles.");
    L.push("  reg " + range(dw) + "divide = " + dec(0, dw) + ";");
    L.push("  wire step = divide == " + dec(divide - 1, dw) + ";");
    L.push("  always @(posedge clk) divide <= step ? " + dec(0, dw) + " : divide + " + dec(1, dw) + ";");
  }
  L.push("  // The step in the period.");
  L.push("  reg " + range(bits) + "count = " + dec(0, bits) + ";");
  L.push("  always @(posedge clk) begin");
  L.push(divide > 1 ? "    if (step) count <= count + " + dec(1, bits) + ";" : "    count <= count + " + dec(1, bits) + ";");
  L.push("  end");
  if (one) {
    L.push("  always @(posedge clk) pwm <= count < duty;");
  } else {
    L.push("  genvar i;");
    L.push("  generate");
    L.push("    for (i = 0; i < " + n + "; i = i + 1) begin : channel");
    L.push("      always @(posedge clk) pwm[i] <= count < duty[i*" + bits + "+:" + bits + "];");
    L.push("    end");
    L.push("  endgenerate");
  }
  L.push("endmodule");
  return {
    text: verible(L), file: name + ".v",
    instantiation: wiring(name, p),
    results: [
      { id: "frequency", label: "Frequency", value: Math.round(actual / 1000 * 1000) / 1000, unit: "kHz", emphasize: error > 5 },
      { id: "error", label: "Error", value: Math.round(error * 100) / 100, unit: "%", emphasize: error > 5 },
      { id: "divide", label: "Clock cycles per step", value: divide }
    ],
    warnings: warnings
  };
}
