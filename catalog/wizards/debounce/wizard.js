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

// The module's first lines: "module name (", or with its parameters.
function paramHeader(name, list) {
  var items = [];
  list.forEach(function (p) {
    if (p.mode === "optional") items.push(["parameter integer " + p.name + " = " + p.value, p.note]);
    if (p.mode === "required") items.push(["parameter integer " + p.name, "required, " + p.note]);
  });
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

// The values the instantiation and the results use for a parameter
// without a default: the board's clock and buttons, and 10 ms.
var EXAMPLE_MS = 10;

// The clock cycles in a time, as the module rounds them: CYCLES, from the
// clock in Hz and the time in microseconds (or nanoseconds, for a fixed
// time that isn't whole in microseconds).
function cyclesLines(mhz, ms) {
  var clk = mhz === null ? "64'(CLOCK_HZ)" : "64'd" + Math.round(mhz * 1e6);
  var t = "TIME_US", half = "500000", div = "1000000";
  if (ms !== null && whole(ms * 1000)) t = String(Math.round(ms * 1000));
  if (ms !== null && !whole(ms * 1000)) {
    t = String(Math.round(ms * 1e6));
    half = "500000000";
    div = "1000000000";
  }
  var rhs = "(" + clk + " * " + t + " + " + half + ") / " + div + ";";
  var line = "  localparam [63:0] CYCLES = " + rhs;
  return line.length <= 80 ? [line] : ["  localparam [63:0] CYCLES =", "      " + rhs];
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var outPressed = params.pressed !== false;
  var onPress = params.on_press === true, onRelease = params.on_release === true;
  if (!outPressed && !onPress && !onRelease) {
    return { error: "The module needs at least one output. Choose Pressed state, Pressed event or Released event." };
  }
  var given = params.inputs;
  if (given !== undefined && !(given >= 1 && given <= 32 && given === Math.floor(given))) {
    return { error: "The buttons must be 1 to 32." };
  }
  var d = defaults(context);
  var mhz = params.clock_mhz, ms = params.time_ms;
  var exMhz = mhz !== undefined ? mhz : d.clock_mhz || 12;
  var exMs = ms !== undefined ? ms : EXAMPLE_MS;
  var clockP = param(params.clock_mhz_mode, "CLOCK_HZ",
    mhz === undefined ? undefined : Math.round(mhz * 1e6), Math.round(exMhz * 1e6),
    "the clock in Hz", "the clock in Hz");
  var inputsP = param(params.inputs_mode, "INPUTS", given, given !== undefined ? given : d.inputs || 1,
    "the buttons", "the buttons, 1 or more");
  var timeP = param(params.time_ms_mode, "TIME_US",
    ms === undefined ? undefined : Math.round(ms * 1000), Math.round(exMs * 1000),
    "the debounce time", "the debounce time in microseconds");
  var list = [clockP, inputsP, timeP];
  if (clockP.mode === "optional" && !whole(mhz * 1e6)) {
    return { error: "CLOCK_HZ takes the clock in whole Hz: give the clock in at most 6 decimals of MHz." };
  }
  if (timeP.mode === "optional" && !whole(ms * 1000)) {
    return { error: "TIME_US takes the time in whole microseconds: give the time in at most 3 decimals of ms." };
  }
  var byParam = list.some(function (p) { return !p.fixed; });
  var cyclesFixed = clockP.fixed && timeP.fixed;
  // The cycles: a number, or CYCLES, from the clock and time parameters.
  var exCycles = Math.round(exMhz * 1000 * exMs);
  if (!(exCycles >= 2)) return { error: "The debounce time must last at least 2 clock cycles." };
  var cycles = cyclesFixed ? exCycles : "CYCLES";
  var cw = cyclesFixed ? bitsFor(cycles - 1) : "W";
  var n = inputsP.fixed ? given : "INPUTS";
  var low = params.active === "low";
  var pulses = onPress || onRelease;
  var one = n === 1;
  var at = function (s) { return one ? s : s + "[i]"; };
  var pin = one ? "the pin" : "a pin";
  var time = timeP.fixed ? fmt(ms, 3) + " ms" : "TIME_US microseconds";

  var points = [
    timeP.fixed ? "pressed changes only after " + pin + " keeps its new level for " + time + "."
      : "pressed changes once " + pin + " keeps its new level for " + time + ".",
    "So a button's bounces count as one press, and a shorter press is ignored."
  ].concat(paramPoints(list));
  if (cyclesFixed) {
    points.push("The " + fmt(ms, 3) + " ms are " + cycles + " cycles of the " + fmt(mhz, 6) + " MHz clock.");
  } else {
    points.push("CYCLES, the time in clock cycles, comes from the clock and the time.");
    points.push("A time under 2 clock cycles stops the build.");
  }
  if (!inputsP.fixed) points.push("INPUTS under 1 stops the build.");
  points.push("The pins first go through two flip-flops, which adds 2 cycles.");
  if (!outPressed) points.push("pressed is the state inside the module, not an output.");
  if (onPress && onRelease) {
    points.push("on_press and on_release are 1 for one cycle when pressed changes.");
  } else if (onPress) {
    points.push("on_press is 1 for one cycle when pressed changes to 1.");
  } else if (onRelease) {
    points.push("on_release is 1 for one cycle when pressed changes to 0.");
  }
  points.push("While reset is 1, every button counts as released (pressed is 0).");
  points.push("That is as at power-up" + (pulses ? ", with no pulses." : "."));
  var L = describe("Button debounce: " + (one ? "a button's state, without its bounces." :
    (isNum(n) ? n + " buttons'" : "the buttons'") + " state, without their bounces."), points);
  var portsFor = function (w) {
    var p = [
      ["input", "wire", 1, "clk", clockP.fixed ? fmt(mhz, 6) + " MHz" : "CLOCK_HZ Hz"],
      ["input", "wire", 1, "reset", "1: stop, all released"],
      ["input", "wire", w, "buttons", (one ? "The pin, " : "The pins, ") + (low ? "0" : "1") + " while pressed"]
    ];
    if (outPressed) p.push(["output", "reg", w, "pressed = " + zeroOf(w), "1 while pressed"]);
    if (onPress) p.push(["output", "reg", w, "on_press = " + zeroOf(w), "1 for a cycle when pressed"]);
    if (onRelease) p.push(["output", "reg", w, "on_release = " + zeroOf(w), "1 for a cycle when released"]);
    return p;
  };
  var w = n;
  L = L.concat(paramHeader(name, list));
  L = L.concat(ports(portsFor(w)));
  L.push(");");
  if (!outPressed) {
    L = L.concat(comment("  ", ["pressed is 1 while " + (one ? "the button is" : "a button is") + " pressed."]));
    L.push("  reg " + rangeOf(w) + "pressed = " + zeroOf(w) + ";");
  }
  L = L.concat(comment("  ", [
    "sync0 and sync1 hold the pins, one cycle apart."
  ].concat(low ? ["They're inverted: 1 means pressed."] : []).concat([
    "A pin can change at any time.",
    "So it goes through two flip-flops before the logic uses it."
  ])));
  L.push("  reg " + rangeOf(w) + "sync0 = " + zeroOf(w) + ";");
  L.push("  reg " + rangeOf(w) + "sync1 = " + zeroOf(w) + ";");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      sync0 <= " + zeroOf(w) + ";");
  L.push("      sync1 <= " + zeroOf(w) + ";");
  L.push("    end else begin");
  L.push("      sync0 <= " + (low ? "~buttons" : "buttons") + ";");
  L.push("      sync1 <= sync0;");
  L.push("    end");
  L.push("  end");
  var z = zeroOf(cw);
  if (!cyclesFixed) {
    L = L.concat(comment("  ", [
      "CYCLES is the time in clock cycles, rounded.",
      "64'(x) makes x 64 bits wide, so the product can't overflow.",
      "W is the count's width in bits, enough for the counts 0 to CYCLES - 1.",
      "LAST is the count's last value, CYCLES - 1."
    ]));
    L = L.concat(cyclesLines(clockP.fixed ? mhz : null, timeP.fixed ? ms : null));
    L.push("  localparam integer W = CYCLES > 1 ? $clog2(CYCLES) : 1;");
    L.push("  localparam [63:0] LAST = CYCLES - 1;");
    L.push("  // A time under 2 clock cycles stops the build.");
    L = L.concat(buildCheck("time", "CYCLES < 2", "The debounce time must last at least 2 clock cycles."));
  }
  if (!inputsP.fixed) {
    L.push("  // INPUTS under 1 stops the build.");
    L = L.concat(buildCheck("inputs", "INPUTS < 1", "INPUTS must be 1 or more."));
  }
  var body = function (ind) {
    var B = [];
    B = B.concat(comment(ind, [
      "count counts the cycles " + (one ? "the pin has" : "this button's pin has") + " differed from pressed.",
      "It starts again when they agree.",
      "After " + cycles + " cycles in a row, pressed takes the pin's level."
    ].concat(cyclesFixed ? [] : [
      "'0 is 0 in every bit.",
      "[W-1:0] takes the low W bits of a number, the count's width."
    ])));
    B.push(ind + "reg " + rangeOf(cw) + "count = " + z + ";");
    B.push(ind + "always @(posedge clk) begin");
    if (pulses) {
      B = B.concat(comment(ind + "  ", [
        (onPress && onRelease ? "on_press and on_release are" : (onPress ? "on_press is" : "on_release is")) +
          " 0 unless set below.",
        "In an always block, the last value given wins."
      ]));
      if (onPress) B.push(ind + "  " + at("on_press") + " <= 1'b0;");
      if (onRelease) B.push(ind + "  " + at("on_release") + " <= 1'b0;");
    }
    B = B.concat(comment(ind + "  ", ["Reset: back to the start, released."]));
    B.push(ind + "  if (reset) begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "    " + at("pressed") + " <= 1'b0;");
    B.push(ind + "  end else if (" + at("sync1") + " == " + at("pressed") + ") begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "  end else if (count == " + (cyclesFixed ? dec(cycles - 1, cw) : "LAST[W-1:0]") + ") begin");
    B.push(ind + "    count <= " + z + ";");
    B.push(ind + "    " + at("pressed") + " <= " + at("sync1") + ";");
    if (onPress) B.push(ind + "    " + at("on_press") + " <= " + at("sync1") + ";");
    if (onRelease) B.push(ind + "    " + at("on_release") + " <= !" + at("sync1") + ";");
    B.push(ind + "  end else begin");
    B.push(ind + "    count <= count + " + (cyclesFixed ? dec(1, cw) : "1'b1") + ";");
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
    instantiation: wiring(name, portsFor(inputsP.example), null, null, paramOverrides(list)),
    // A clock or time without a default has no value here (the
    // instantiation's is only an example), so the cycles are left out.
    results: clockP.mode === "required" || timeP.mode === "required" ? [] : [{
      id: "cycles", label: cyclesFixed ? "Clock cycles" : "Clock cycles, as instantiated", value: exCycles
    }],
    module_name: timeP.fixed ? "debounce_" + timeName(ms) : "debounce"
  };
}
