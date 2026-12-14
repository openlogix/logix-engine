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

// ---------- The Counter Wizard ----------

function available(context) { return null; }

function defaults(context) {
  var out = {};
  var c = clocks(context);
  if (c.length) out.clock_net = c[0].name;
  return out;
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name) || badName("clock net", params.clock_net);
  if (bad) return { error: bad };
  var n = params.modulus;
  if (!(n >= 2 && n <= 4294967296 && n === Math.floor(n))) {
    return { error: "The counter must count 2 to 4294967296 values." };
  }
  var dir = params.direction;  // up, down or up_down
  var w = bitsFor(n - 1);
  var full = Math.pow(2, w) === n;
  var last = dec(n - 1, w), zero = dec(0, w), one = dec(1, w);
  var L = comment("", [
    "Counter: " + (dir === "up" ? "counts up" : dir === "down" ? "counts down" : "counts up or down") +
      " through " + n + " values, 0 to " + (n - 1) + ", one step a cycle" +
      (params.enable ? " while enable is 1" : "") + ", and wraps around.",
    "wrap is 1 in the cycles where the count steps from its last value back to its first."
  ]);
  var p = [["input", "wire", 1, "clk", "The clock"]];
  if (params.enable) p.push(["input", "wire", 1, "enable", "1: count this cycle"]);
  if (dir === "up_down") p.push(["input", "wire", 1, "down", "1: count down, 0: up"]);
  if (params.clear) p.push(["input", "wire", 1, "clear", "1: back to 0, before counting"]);
  if (params.load) {
    p.push(["input", "wire", 1, "load", "1: take load_value, before counting"]);
    p.push(["input", "wire", w, "load_value", "At most " + (n - 1)]);
  }
  p.push(["output", "reg", w, "count = " + zero, "0 to " + (n - 1)]);
  p.push(["output", "wire", 1, "wrap", "1 when the count wraps around"]);
  L.push("module " + name + " (");
  L = L.concat(ports(p));
  L.push(");");
  var en = params.enable ? "enable && " : "";
  var up = "count == " + last, down = "count == " + zero;
  var upNext = full ? "count + " + one : "(" + up + ") ? " + zero + " : count + " + one;
  var downNext = full ? "count - " + one : "(" + down + ") ? " + last + " : count - " + one;
  if (dir === "up") L.push("  assign wrap = " + en + up + ";");
  else if (dir === "down") L.push("  assign wrap = " + en + down + ";");
  else L.push("  assign wrap = " + en + "(down ? " + down + " : " + up + ");");
  L.push("  always @(posedge clk) begin");
  var kw = "if";
  if (params.clear) {
    L.push("    if (clear) count <= " + zero + ";");
    kw = "else if";
  }
  if (params.load) {
    L.push("    " + kw + " (load) count <= load_value;");
    kw = "else if";
  }
  var head = params.enable ? (kw + " (enable)") : (kw === "if" ? "" : "else");
  if (dir === "up_down") {
    L.push("    " + (head ? head + " " : "") + "begin");
    L.push("      if (down) count <= " + downNext + ";");
    L.push("      else count <= " + upNext + ";");
    L.push("    end");
  } else {
    L.push("    " + (head ? head + " " : "") + "count <= " + (dir === "up" ? upNext : downNext) + ";");
  }
  L.push("  end");
  L.push("endmodule");
  var decls = [], conns = [["clk", params.clock_net]];
  var sig = function (port, width) {
    decls.push("wire " + range(width) + name + "_" + port + ";");
    conns.push([port, name + "_" + port]);
  };
  if (params.enable) sig("enable", 1);
  if (dir === "up_down") sig("down", 1);
  if (params.clear) sig("clear", 1);
  if (params.load) { sig("load", 1); sig("load_value", w); }
  sig("count", w);
  sig("wrap", 1);
  return {
    text: verible(L), file: name + ".v", instantiation: instantiation(decls, name, conns),
    results: [{ id: "bits", label: "Bits", value: w }]
  };
}
