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

// ---------- The Shift Register Wizard ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  // BITS, as a parameter, sets the size where the module is instantiated;
  // a required one shows 8 there.
  var mode = params.bits_mode || "hard_coded";
  var byParam = mode !== "hard_coded";
  var exW = mode === "required" ? 8 : params.bits;
  if (!(exW >= 2 && exW <= 1024 && exW === Math.floor(exW))) {
    return { error: "A shift register holds 2 to 1024 bits. Choose a number in that range." };
  }
  var w = byParam ? "BITS" : exW;
  var msb = params.order === "msb_first";
  // The top bit's number, in code (BITS-1) and in words (BITS - 1).
  var top = byParam ? "BITS-1" : w - 1, topW = byParam ? "BITS - 1" : top;
  var inBit = msb ? 0 : topW;
  var outBit = msb ? topW : 0;
  var points = [];
  if (mode === "optional") points.push("BITS, the bits it holds, is " + exW + " unless the instantiation sets it.");
  if (mode === "required") points.push("BITS, the bits it holds, has no default: the instantiation sets it.");
  if (byParam) points.push("BITS must be 2 or more.");
  // How it shifts, load, what data shows, then reset, in short lines
  // (docs/wizards.md).
  var L = describe("Shift register: " + w + " bits that shift toward bit " + outBit + ".", points.concat([
    "The bits move one place at each rising edge of clk" + (params.enable ? " where shift is 1" : "") + ".",
    "serial_in enters at bit " + inBit + " and serial_out is bit " + outBit + ".",
    "The first bit in reaches bit " + outBit + " after " + w + " shifts."
  ]).concat(params.load ? [
    "load takes data_in all at once, to send it out bit by bit.",
    params.enable ? "load wins over shift: a cycle with both loads." : "A cycle with load 1 loads, and doesn't shift."
  ] : []).concat([
    "data shows every bit, so bits taken in one by one can be read at once.",
    "While reset is 1, every bit is 0" + (params.load || params.enable ? ", whatever the other inputs." : ".")
  ]));
  var zero = byParam ? "'0" : dec(0, w);
  var p = [
    ["input", "wire", 1, "clk", "Shifts at its rising edge"],
    ["input", "wire", 1, "reset", "1: every bit back to 0"]
  ];
  if (params.enable) p.push(["input", "wire", 1, "shift", "1: shift this cycle"]);
  p.push(["input", "wire", 1, "serial_in", "The bit that enters at bit " + inBit]);
  if (params.load) {
    p.push(["input", "wire", 1, "load", "1: take data_in, not shift"]);
    p.push(["input", "wire", w, "data_in", "The bits load takes"]);
  }
  p.push(["output", "reg", w, "data = " + zero, "Every bit, bit " + inBit + " the newest"]);
  p.push(["output", "wire", 1, "serial_out", "Bit " + outBit + ", the next to leave"]);
  if (mode === "optional") {
    L.push("module " + name + " #(");
    L.push("    parameter integer BITS = " + exW + "  // 2 or more");
    L.push(") (");
  } else if (mode === "required") {
    L.push("module " + name + " #(");
    L.push("    parameter integer BITS  // required, 2 or more");
    L.push(") (");
  } else {
    L.push("module " + name + " (");
  }
  L = L.concat(ports(p));
  L.push(");");
  if (byParam) {
    L.push("  // A BITS below 2 stops the build.");
    L.push("  if (BITS < 2) begin : g_bits_check");
    L.push("    $error(\"BITS must be 2 or more.\");");
    L.push("  end");
  }
  L.push("  assign serial_out = data[" + (msb ? top : 0) + "];");
  var below = byParam ? "BITS-2" : top - 1;
  var shifted = msb ? "{data[" + below + ":0], serial_in}" : "{serial_in, data[" + top + ":1]}";
  var rest = w === 2 ? "bit " + (msb ? 0 : 1) :
    msb ? "bits " + (byParam ? "BITS - 2" : top - 1) + " to 0" : "bits " + topW + " to 1";
  var joins = msb ? rest + " and serial_in" : "serial_in and " + rest;
  // One sentence a line (docs/wizards.md).
  L.push("  // data holds the bits, 0 at the start and while reset is 1.");
  if (params.load) L.push("  // Where load is 1, it takes data_in.");
  L.push("  // " + (params.load ? "Otherwise" : "At each rising edge of clk") +
    (params.enable ? ", where shift is 1" : "") + ", every bit moves one place.");
  L = L.concat(comment("  ", ["They move toward bit " + outBit + ": bit " + outBit + " leaves, and serial_in enters at bit " + inBit + "."]));
  L.push("  // " + shifted + " is data shifted by one.");
  L.push("  // It joins " + joins + " into " + w + " bits.");
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) data <= " + zero + ";");
  if (params.load) {
    L.push("    else if (load) data <= data_in;");
    L.push("    else " + (params.enable ? "if (shift) " : "") + "data <= " + shifted + ";");
  } else if (params.enable) {
    L.push("    else if (shift) data <= " + shifted + ";");
  } else {
    L.push("    else data <= " + shifted + ";");
  }
  L.push("  end");
  L.push("endmodule");
  // The instantiation's wires have the example's width.
  var ex = p.map(function (q) { return q[2] === "BITS" ? [q[0], q[1], exW, q[3], q[4]] : q; });
  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, ex, null, null, mode === "required" ? [["BITS", exW]] : null),
    // A name that says its size, such as shift_register_8bit.
    module_name: byParam ? "shift_register" : "shift_register_" + w + "bit"
  };
}
