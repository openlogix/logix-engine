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
// aligned. `conns` is a list of [port, net]; `overrides`, optional, a list
// of [parameter, value].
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
// input starts tied to 0, so the module runs as it is. `overrides`,
// optional, sets the module's parameters ([parameter, value]).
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

// ---------- The Button Debounce Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) {
    out.clock_mhz = c[0].mhz;
  }
  var b = resource(context, "buttons") || resource(context, "switches");
  if (b) {
    out.inputs = b.r.pins.length;
    out.active = b.r.active || "high";
  }
  return out;
}

// A time in a module name: 10ms, 0_5ms.
function timeName(ms) {
  return (fmt(ms, 3) + "ms").replace(".", "_");
}

function run(params, context) {
  var name = params.module_name;
  var n = params.inputs;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  if (!(n >= 1 && n <= 32 && n === Math.floor(n))) return { error: "The buttons must be 1 to 32." };
  // Parameter: the number of cycles is the module's CYCLES, set where
  // it's instantiated. CYCLES has no default, so an instantiation without
  // it is an error. The instantiation shows an example: 10 ms at 12 MHz.
  var byParam = params.time_by === "parameter";
  var mhz = byParam ? 12 : params.clock_mhz;
  var ms = byParam ? 10 : params.time_ms;
  var cycles = Math.round(mhz * 1000 * ms);
  if (!(cycles >= 2)) return { error: "The debounce time must last at least 2 clock cycles." };
  var cw = bitsFor(cycles - 1);
  var low = params.active === "low";
  var pulses = params.pulses;
  var one = n === 1;
  var at = function (s) { return one ? s : s + "[i]"; };
  var pin = one ? "the pin" : "a pin";
  var time = byParam ? "CYCLES cycles" : fmt(ms, 3) + " ms";

  var points = [
    "pressed changes only after " + pin + " keeps its new level for " + time + ".",
    "So a button's bounces count as one press, and a shorter press is ignored."
  ];
  if (byParam) {
    points.push("CYCLES (2 or more) has no default: set it where you instantiate it.");
    points.push("CYCLES is the time in ms times the clock in kHz: 10 ms at 12 MHz is 120000.");
  } else {
    points.push("The " + fmt(ms, 3) + " ms are " + cycles + " cycles of the " + fmt(mhz, 6) + " MHz clock.");
  }
  points.push("The pins first go through two flip-flops, which adds 2 cycles.");
  if (pulses) {
    points.push("on_press and on_release are 1 for one cycle when pressed changes.");
  }
  points.push("While reset is 1, every button counts as released (pressed is 0).");
  points.push("That is as at power-up" + (pulses ? ", with no pulses." : "."));
  var L = describe("Button debounce: " + (one ? "a button's state, without its bounces." :
    n + " buttons' state, without their bounces."), points);
  var w = n;
  var p = [
    ["input", "wire", 1, "clk", byParam ? "The clock" : fmt(mhz, 6) + " MHz"],
    ["input", "wire", 1, "reset", "1: stop, all released"],
    ["input", "wire", w, "buttons", (one ? "The pin, " : "The pins, ") + (low ? "0" : "1") + " while pressed"],
    ["output", "reg", w, "pressed = " + dec(0, w), "1 while pressed"]
  ];
  if (pulses) {
    p.push(["output", "reg", w, "on_press = " + dec(0, w), "1 for a cycle when pressed"]);
    p.push(["output", "reg", w, "on_release = " + dec(0, w), "1 for a cycle when released"]);
  }
  if (byParam) {
    L.push("module " + name + " #(");
    L.push("    parameter integer CYCLES  // required, 2 to 2147483647");
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  L = L.concat(ports(p));
  L.push(");");
  L = L.concat(comment("  ", [
    "sync0 and sync1 hold the pins, one cycle apart."
  ].concat(low ? ["They're inverted: 1 means pressed."] : []).concat([
    "A pin can change at any time.",
    "So it goes through two flip-flops before the logic uses it."
  ])));
  L.push("  reg " + range(w) + "sync0 = " + dec(0, w) + ";");
  L.push("  reg " + range(w) + "sync1 = " + dec(0, w) + ";");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      sync0 <= " + dec(0, w) + ";");
  L.push("      sync1 <= " + dec(0, w) + ";");
  L.push("    end else begin");
  L.push("      sync0 <= " + (low ? "~buttons" : "buttons") + ";");
  L.push("      sync1 <= sync0;");
  L.push("    end");
  L.push("  end");
  var z = byParam ? "{W{1'b0}}" : dec(0, cw);
  if (byParam) {
    L = L.concat(comment("  ", [
      "W is the count's width in bits, enough for the counts 0 to CYCLES - 1.",
      "LAST is the count's last value, CYCLES - 1."
    ]));
    L.push("  localparam W = $clog2(CYCLES);");
    L.push("  localparam integer LAST = CYCLES - 1;");
  }
  var body = function (ind) {
    var B = [];
    B = B.concat(comment(ind, [
      "count counts the cycles " + (one ? "the pin has" : "this button's pin has") + " differed from pressed.",
      "It starts again when they agree.",
      "After " + (byParam ? "CYCLES" : String(cycles)) + " cycles in a row, pressed takes the pin's level."
    ].concat(byParam ? [
      "{W{1'b0}} is W bits of 0.",
      "[W-1:0] takes the low W bits of a number, the count's width."
    ] : [])));
    B.push(ind + "reg " + (byParam ? "[W-1:0] " : range(cw)) + "count = " + z + ";");
    B.push(ind + "always @(posedge clk) begin");
    if (pulses) {
      B = B.concat(comment(ind + "  ", [
        "on_press and on_release are 0 unless set below.",
        "In an always block, the last value given wins."
      ]));
      B.push(ind + "  " + at("on_press") + " <= 1'b0;");
      B.push(ind + "  " + at("on_release") + " <= 1'b0;");
    }
    B = B.concat(comment(ind + "  ", ["Reset: back to the start, released."]));
    B.push(ind + "  if (reset) begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "    " + at("pressed") + " <= 1'b0;");
    B.push(ind + "  end else if (" + at("sync1") + " == " + at("pressed") + ") begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "  end else if (count == " + (byParam ? "LAST[W-1:0]" : dec(cycles - 1, cw)) + ") begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "    " + at("pressed") + " <= " + at("sync1") + ";");
    if (pulses) {
      B.push(ind + "    " + at("on_press") + " <= " + at("sync1") + ";");
      B.push(ind + "    " + at("on_release") + " <= !" + at("sync1") + ";");
    }
    B.push(ind + "  end else begin");
    B.push(ind + "    count <= count + " + (byParam ? "1'b1" : dec(1, cw)) + ";");
    B.push(ind + "  end");
    B.push(ind + "end");
    return B;
  };
  if (one) {
    L = L.concat(body("  "));
  } else {
    L.push("  // The generate loop makes a copy of this logic for each button, i.");
    L.push("  genvar i;");
    L.push("  generate");
    L.push("    for (i = 0; i < " + n + "; i = i + 1) begin : button");
    L = L.concat(body("      "));
    L.push("    end");
    L.push("  endgenerate");
  }
  L.push("endmodule");

  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, p, null, null, byParam ? [["CYCLES", cycles]] : null),
    results: byParam ? [] : [{ id: "cycles", label: "Clock cycles", value: cycles }],
    module_name: byParam ? "debounce" : "debounce_" + timeName(ms)
  };
}
