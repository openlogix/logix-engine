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
  // A width may also be a parameter's name, such as W: [W-1:0].
  var wide = function (p) { return typeof p[2] === "string" || p[2] > 1; };
  var left = function (p) { return typeof p[2] === "string" ? p[2] + "-1" : String(p[2] - 1); };
  list.forEach(function (p) { if (wide(p)) msb = Math.max(msb, left(p).length); });
  var rows = columns(list.map(function (p, i) {
    var l = left(p);
    while (l.length < msb) l = " " + l;
    return [p[0], p[1], wide(p) ? "[" + l + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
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
// input starts tied to 0, so the module runs as it is.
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
// ---------- The Rotary Encoder Wizard ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var per = { four: 4, two: 2, one: 1 }[params.steps_per_detent];
  // COUNT_BITS, as a parameter, sets the count's width where the module is
  // instantiated; a required one shows 8 there.
  var mode = params.count_bits_mode || "hard_coded";
  var byParam = mode !== "hard_coded";
  var exCb = mode === "required" ? 8 : params.count_bits;
  if (byParam && !(exCb >= 1 && exCb <= 32)) {
    return { error: "As a parameter, the count needs 1 to 32 bits. Choose a number in that range, or make it hard-coded." };
  }
  var cb = byParam ? "COUNT_BITS" : exCb;
  var one = byParam ? "COUNT_BITS'(1)" : dec(1, cb);
  var zero = byParam ? "'0" : dec(0, cb);
  var rev = params.reverse;
  var sw = bitsFor(per) + 1;  // Signed quarter steps since the last detent
  // What it gives, how it reads the pins, then reset and power-up, in
  // short lines (docs/wizards.md).
  var L = describe("Rotary encoder: reads a quadrature encoder's A and B pins.", [
    "step is 1 for one cycle on each " +
      (per === 1 ? "change of A or B." : "detent (" + per + " changes of A or B)."),
    "up says the step's direction."
  ].concat(cb ? ["count counts the steps: steps up minus steps down."] : []).concat(mode === "optional" ? [
    "COUNT_BITS, count's width, is " + exCb + " unless the instantiation sets it."
  ] : mode === "required" ? [
    "COUNT_BITS, count's width, has no default: the instantiation sets it."
  ] : []).concat(byParam ? ["COUNT_BITS must be 1 to 32."] : []).concat([
    "A and B are synchronized to clk.",
    "No debounce is needed: a bouncing pin only goes back and forth a change.",
    "Up is " + (rev ? "B changing before A" : "A changing before B") +
      ", which is clockwise on most encoders.",
    "Each change must last 2 clock cycles or more.",
    "It takes the pins as they are at power-up and after reset: that's no step.",
    "While reset is 1, it stops.",
    "Every output" + (cb ? ", count included," : "") + " is 0 while reset is 1 and at power-up."
  ]));
  if (mode === "optional") {
    L.push("module " + name + " #(");
    L.push("    parameter integer COUNT_BITS = " + exCb + "  // 1 to 32");
    L.push(") (");
  } else if (mode === "required") {
    L.push("module " + name + " #(");
    L.push("    parameter integer COUNT_BITS  // required, 1 to 32");
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  var list = [
    ["input", "wire", 1, "clk", "Any clock"],
    ["input", "wire", 1, "reset", "1: stop, back to its start"],
    ["input", "wire", 1, "a", "The encoder's A pin"],
    ["input", "wire", 1, "b", "The encoder's B pin"],
    ["output", "reg", 1, "step = 1'b0", "1 for one cycle per step"],
    ["output", "reg", 1, "up = 1'b0", byParam ? "The last step: 1 up, 0 down" : "The last step's direction: 1 up, 0 down"]
  ];
  if (cb) list.push(["output", "reg", cb, "count = " + zero, byParam ? "Steps up minus down, wrapping" : "Steps up minus steps down, wrapping"]);
  L = L.concat(ports(list));
  L.push(");");
  if (byParam) {
    L.push("  // A COUNT_BITS outside 1 to 32 stops the build.");
    L.push("  if (COUNT_BITS < 1 || COUNT_BITS > 32) begin : g_count_bits_check");
    L.push("    $error(\"COUNT_BITS must be 1 to 32.\");");
    L.push("  end");
  }
  L = L.concat(comment("  ", [
    "A and B each pass through two registers, a synchronizer.",
    "A pin that changes close to a clock edge can leave the first undecided.",
    "The second gives it a cycle to settle.",
    "{x[0], pin} moves the pin in at the bottom on every clock cycle.",
    "So a_sync[1] and b_sync[1] are the pins' values to use.",
    "a_last and b_last are a_sync[1] and b_sync[1] one cycle earlier.",
    "They tell which pin changed.",
    "ready fills with 1s from the bottom, one a cycle.",
    "ready[2] is 1 once a_last and b_last hold the pins.",
    "That's 3 cycles after power-up or reset.",
    "Until then, a change is the pins' first values, not a step."
  ]));
  L.push("  reg [1:0] a_sync = 2'd0;");
  L.push("  reg [1:0] b_sync = 2'd0;");
  L.push("  reg       a_last = 1'b0;");
  L.push("  reg       b_last = 1'b0;");
  L.push("  reg [2:0] ready = 3'd0;");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      // Reset: back to the start, as at power-up.");
  L.push("      a_sync <= 2'd0;");
  L.push("      b_sync <= 2'd0;");
  L.push("      a_last <= 1'b0;");
  L.push("      b_last <= 1'b0;");
  L.push("      ready  <= 3'd0;");
  L.push("    end else begin");
  L.push("      a_sync <= {a_sync[0], " + (rev ? "b" : "a") + "};");
  L.push("      b_sync <= {b_sync[0], " + (rev ? "a" : "b") + "};");
  L.push("      a_last <= a_sync[1];");
  L.push("      b_last <= b_sync[1];");
  L.push("      ready  <= {ready[1:0], 1'b1};");
  L.push("    end");
  L.push("  end");
  L.push("  // 1 when one of A and B changed: a quarter step.");
  L.push("  // ^ is 1 when two bits differ.");
  L.push("  wire quarter = ready[2] && ((a_sync[1] ^ a_last) ^ (b_sync[1] ^ b_last));");
  L.push("  // 1 when that step is up: A before is B now.");
  L.push("  // ~^ is 1 when two bits are equal.");
  L.push("  wire forward = a_last ~^ b_sync[1];");
  if (per === 1) {
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      // Reset: no step, and up back to 0.");
    L.push("      step <= 1'b0;");
    L.push("      up <= 1'b0;");
    L.push("    end else begin");
    L.push("      step <= quarter;");
    L.push("      if (quarter) up <= forward;");
    L.push("    end");
  } else {
    L = L.concat(comment("  ", [
      "quarters counts quarter steps since the last detent, up and down.",
      "It goes from -" + (per - 1) + " to " + (per - 1) + ": it's signed, so it can be below 0.",
      "One more up from " + (per - 1) + ", or down from -" + (per - 1) + ", is a detent.",
      "A detent sets step for one cycle and up to its direction.",
      "It also sets quarters back to 0."
    ]));
    L.push("  reg signed " + range(sw) + "quarters = " + dec(0, sw) + ";");
    L.push("  always @(posedge clk) begin");
    L.push("    step <= 1'b0;");
    L.push("    if (reset) begin");
    L.push("      // Reset: no step, and quarters and up back to 0.");
    L.push("      quarters <= " + dec(0, sw) + ";");
    L.push("      up <= 1'b0;");
    L.push("    end else if (quarter) begin");
    L.push("      if (forward && quarters == " + dec(per - 1, sw) + ") begin");
    L.push("        quarters <= " + dec(0, sw) + ";");
    L.push("        step <= 1'b1;");
    L.push("        up <= 1'b1;");
    L.push("      end else if (!forward && quarters == -" + dec(per - 1, sw) + ") begin");
    L.push("        quarters <= " + dec(0, sw) + ";");
    L.push("        step <= 1'b1;");
    L.push("        up <= 1'b0;");
    L.push("      end else begin");
    L.push("        quarters <= forward ? quarters + " + dec(1, sw) + " : quarters - " + dec(1, sw) + ";");
    L.push("      end");
    L.push("    end");
  }
  L.push("  end");
  if (cb) {
    L.push("  // One more or one less after each step, by its direction.");
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) count <= " + zero + ";  // Reset: back to 0");
    if (byParam) {
      // COUNT_BITS'(1) is a 1 as wide as count: both lines fit in 80.
      L.push("    else if (step && up) count <= count + " + one + ";");
      L.push("    else if (step) count <= count - " + one + ";");
    } else {
      L.push("    else if (step) count <= up ? count + " + one + " : count - " + one + ";");
    }
    L.push("  end");
  }
  L.push("endmodule");

  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    // The instantiation's count has the example's width.
    instantiation: wiring(name, list.map(function (q) {
      return q[2] === "COUNT_BITS" ? [q[0], q[1], exCb, q[3], q[4]] : q;
    }), null, null, mode === "required" ? [["COUNT_BITS", exCb]] : null),
    results: [{ id: "per_step", label: "Pin changes per step", value: per }]
  };
}
