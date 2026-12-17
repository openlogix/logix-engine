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

// ---------- The Counter Wizard ----------

function available(context) { return null; }

function defaults(context) {
  // Nothing on the board changes this Wizard's starting values.
  return {};
}

function run(params, context) {
  var name = params.module_name;
  var bad = badName("module name", name);
  if (bad) return { error: bad };
  var dir = params.direction;  // up, down, up_down or bounce
  var bounce = dir === "bounce";
  var s = counterValues(params, bounce);
  if (s.error) return { error: s.error };
  var mParam = s.mParam, lParam = s.lParam, byParam = mParam || lParam;
  var n = s.n, lo = s.lo;
  // The values' names in comments, and the code's constants: numbers, or
  // MODULUS's localparams in a module that takes it as a parameter.
  var N = mParam ? "MODULUS" : String(n), LASTV = mParam ? "LAST" : String(n - 1);
  var w = mParam ? "W" : bitsFor(n - 1);
  var full = !mParam && Math.pow(2, w) === n;
  var last = mParam ? "LAST[W-1:0]" : dec(n - 1, w), zero = mParam ? "'0" : dec(0, w);
  var one = mParam ? "1'b1" : dec(1, w);
  var low = lParam ? "LOWEST" : String(lo);
  var L = describe(summaryLine(params, dir, LASTV, low), counterPoints(s, bounce)
    .concat(bounce ? bounceUsage(params, low, LASTV) : usage(params, dir, N, LASTV)));
  var p = [
    ["input", "wire", 1, "clk", "The clock"],
    ["input", "wire", 1, "reset", bounce ? "1: back to " + low + ", counting up" :
      "1: back to 0, before counting"]
  ];
  if (params.enable) p.push(["input", "wire", 1, "enable", "1: count this cycle"]);
  if (dir === "up_down") p.push(["input", "wire", 1, "down", "1: count down, 0: up"]);
  if (params.load) {
    p.push(["input", "wire", 1, "load", "1: take load_value, before counting"]);
    p.push(["input", "wire", w, "load_value", "At most " + LASTV]);
  }
  p.push(["output", "reg", w, "count = " + zero, "The count, " + (bounce ? low : 0) +
    " to " + LASTV]);
  // Counting up with no enable, wrap is a register itself; otherwise registers
  // that follow count make it with the inputs.
  var regWrap = dir === "up" && !params.enable;
  var atLast = regWrap ? "wrap" : "at_last";
  var useLast = dir !== "down", useAbove = dir !== "up";
  // Up, then down has no wrap: nothing wraps around, and down's changes
  // mark its turns.
  if (bounce) p.push(["output", "reg", 1, "down = 1'b0", "1 while counting down"]);
  else p.push(["output", regWrap ? "reg" : "wire", 1, regWrap ? "wrap = 1'b0" : "wrap",
    dir === "up" ? "1 in the step from " + LASTV + " to 0" :
    dir === "down" ? "1 in the step from 0 to " + LASTV : "1 in a step that wraps around"]);
  L = L.concat(counterHeader(name, s));
  L = L.concat(ports(p));
  L.push(");");
  L = L.concat(counterChecks(s));
  // The instantiation's wires have the example's width.
  var exW = bitsFor(s.exN - 1);
  var ex = p.map(function (q) { return q[2] === "W" ? [q[0], q[1], exW, q[3], q[4]] : q; });
  var overrides = [];
  if (s.mMode === "required") overrides.push(["MODULUS", s.exN]);
  if (lParam && s.lMode === "required") overrides.push(["LOWEST", s.exLo]);
  // A modulus without a default has no value here (the instantiation's is
  // only an example), so its bits are left out.
  var results = s.mMode === "required" ? [] :
    [{ id: "bits", label: mParam ? "Bits, as instantiated" : "Bits", value: mParam ? exW : w }];
  if (bounce) {
    bounceBody(L, params, s, w);
    return {
      text: verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: wiring(name, ex, null, null, overrides),
      results: results,
      module_name: mParam ? "counter" :
        "counter_" + n + "_bounce" + (!lParam && lo ? "_from_" + lo : "")
    };
  }
  if (mParam) {
    var consts = [];
    if (dir !== "down" || params.load) consts.push("LAST is the count's last value");
    if (dir !== "down") consts.push("BEFORE_LAST the one before it");
    L = L.concat(comment("  ", [consts.join(", ") + "."]));
    L.push("  localparam integer LAST = MODULUS - 1;");
    if (dir !== "down") L.push("  localparam integer BEFORE_LAST = MODULUS - 2;");
  }
  var en = params.enable ? "enable && " : "";
  var up = "count == " + last, down = "count == " + zero;
  var upNext = full ? "count + " + one : "(" + up + ") ? " + zero + " : count + " + one;
  var downNext = full ? "count - " + one : "(" + down + ") ? " + last + " : count - " + one;
  // The flags are set in the same steps as count, a cycle early, so wrap comes
  // from registers rather than from comparing count.
  if (regWrap) {
    L = L.concat(comment("  ", [
      "wrap is set a cycle early, in the step to " + LASTV + ".",
      "So it comes straight from a register."
    ]));
  } else {
    var what = [];
    if (useLast) what.push("at_last is 1 while count is " + LASTV + ".");
    if (useAbove) what.push("above_0 is 1 while count isn't 0.", "It's that way round so that it starts at 0.");
    what.push((what.length > 1 ? "They're" : "It's") + " set a cycle early, in the same steps as count.",
      "So wrap needs no comparison of count.");
    L = L.concat(comment("  ", what));
  }
  if (useLast && !regWrap) L.push("  reg at_last = 1'b0;");
  if (useAbove) L.push("  reg above_0 = 1'b0;");
  if (dir === "up" && !regWrap) L.push("  assign wrap = " + en + "at_last;");
  else if (dir === "down") L.push("  assign wrap = " + en + "!above_0;");
  else if (dir === "up_down") L.push("  assign wrap = " + en + "(down ? !above_0 : at_last);");
  // The statements of one step: count's new value and the flags that follow it.
  var step = function (cnt, lastIs, aboveIs) {
    var st = ["count <= " + cnt + ";"];
    if (useLast) st.push(atLast + " <= " + lastIs + ";");
    if (useAbove) st.push("above_0 <= " + aboveIs + ";");
    return st;
  };
  var lastM1 = mParam ? "BEFORE_LAST[W-1:0]" : dec(n - 2, w);
  var upStep = step(upNext, "count == " + lastM1, "count != " + last);
  var downStep = step(downNext, "count == " + zero, "count != " + (mParam ? "1" : one));
  // Opens a branch in begin, on the line of the end before it for an else.
  var open = function (ind, head) {
    var prev = L[L.length - 1];
    if (/^else/.test(head) && prev === ind + "end") L[L.length - 1] = prev + " " + head + " begin";
    else L.push(ind + head + " begin");
  };
  // One branch: on one line when it has one statement, else in begin and end.
  var emit = function (ind, head, st) {
    if (st.length === 1) { L.push(ind + (head ? head + " " : "") + st[0]); return; }
    if (!head) { st.forEach(function (x) { L.push(ind + x); }); return; }
    open(ind, head);
    st.forEach(function (x) { L.push(ind + "  " + x); });
    L.push(ind + "end");
  };
  // What the count does after its last value, as the code shows it.
  // One sentence per line, and a second for why it wraps by itself.
  var after = function (down) {
    if (!full) return [down ? "after 0 it goes back to " + LASTV + "." : "after " + LASTV + " it goes back to 0."];
    var b = w === 1 ? "1 bit" : w + " bits";
    return down ? ["after 0 it wraps to " + (n - 1) + " by itself.", "0 - 1 gives " + (n - 1) + " in " + b + "."] :
      ["after " + (n - 1) + " it wraps to 0 by itself.", n + " doesn't fit in " + b + "."];
  };
  var cap = function (lines, lead) {
    return [lead ? lead + lines[0] : lines[0].replace(/^a/, "A")].concat(lines.slice(1));
  };
  var steps = dir === "up_down" ? cap(after(false), "Counting up, ").concat(cap(after(true), "Counting down, ")) :
    cap(after(dir === "down"));
  L = L.concat(comment("  ", [
    "count takes a step each cycle" + (params.enable ? " while enable is 1" : "") + ".",
    params.load ? "reset comes first, then load, then counting." : "reset comes before counting."
  ].concat(steps)));
  L.push("  always @(posedge clk) begin");
  // Reset: back to 0, as at power-up.
  emit("    ", "if (reset)", step(zero, "1'b0", "1'b0"));
  var kw = "else if";
  if (params.load) {
    emit("    ", kw + " (load)", step("load_value", "load_value == " + last, "load_value != " + zero));
    kw = "else if";
  }
  var head = params.enable ? (kw + " (enable)") : "else";
  if (dir === "up_down") {
    var ind = head ? "      " : "    ";
    if (head) open("    ", head);
    emit(ind, "if (down)", downStep);
    emit(ind, "else", upStep);
    if (head) L.push("    end");
  } else {
    emit("    ", head, dir === "up" ? upStep : downStep);
  }
  L.push("  end");
  L.push("endmodule");
  return {
    text: verible(L), file: name + (byParam ? ".sv" : ".v"),
    instantiation: wiring(name, ex, null, null, overrides),
    results: results,
    module_name: mParam ? "counter" : "counter_" + n + "_" + dir
  };
}

// The number of values and Lowest, each a number or a parameter, from
// their modes: n and lo are their values (undefined when required),
// exN and exLo the instantiation's.
function counterValues(params, bounce) {
  var mMode = params.modulus_mode || "hard_coded";
  var lMode = bounce ? params.lowest_mode || "hard_coded" : "hard_coded";
  var s = { mMode: mMode, lMode: lMode, mParam: mMode !== "hard_coded", lParam: lMode !== "hard_coded" };
  var n = mMode === "required" ? undefined : params.modulus;
  var lo = !bounce ? 0 : lMode === "required" ? undefined : params.lowest;
  if (n !== undefined) {
    if (!(n >= 2 && n <= 4294967296 && n === Math.floor(n))) {
      return { error: "The counter must count 2 to 4294967296 values." };
    }
    if (mMode === "optional" && n > 2147483647) {
      return { error: "As a parameter, the number of values must be at most 2147483647." };
    }
  }
  if (bounce && lo !== undefined) {
    if (lo !== Math.floor(lo)) {
      return { error: "Lowest must be a whole number, such as " + Math.round(lo) + "." };
    }
    if (n !== undefined && !(lo >= 0 && lo <= n - 2)) {
      return {
        error: "Lowest must be below the top value, " + (n - 1) + ". Choose a Lowest of 0 to " + (n - 2) + "."
      };
    }
    if (lo < 0 || (lMode === "optional" && lo > 2147483645)) {
      return { error: "As a parameter, Lowest must be 0 to 2147483645." };
    }
  }
  s.n = n;
  s.lo = lo;
  // A required MODULUS shows 256 values, or more to fit above Lowest; a
  // required LOWEST shows 0.
  s.exN = n !== undefined ? n : Math.max(256, lo !== undefined ? lo + 2 : 0);
  s.exLo = lo !== undefined ? lo : 0;
  // A MODULUS with a fixed Lowest must leave room above it.
  s.least = bounce && !s.lParam ? Math.max(2, lo + 2) : 2;
  return s;
}

// The description's points on the parameters.
function counterPoints(s, bounce) {
  var out = [];
  var top = s.mParam ? "MODULUS - 2" : String(s.n - 2);
  if (s.mMode === "optional") out.push("MODULUS, how many values, is " + s.n + " unless the instantiation sets it.");
  if (s.mMode === "required") out.push("MODULUS, how many values, has no default: the instantiation sets it.");
  if (s.mParam) out.push("MODULUS must be " + s.least + " or more.");
  if (s.lMode === "optional") out.push("LOWEST, the lowest value, is " + s.lo + " unless the instantiation sets it.");
  if (s.lMode === "required") out.push("LOWEST, the lowest value, has no default: the instantiation sets it.");
  if (s.lParam) out.push("LOWEST must be 0 to " + top + ".");
  return out;
}

// The module's first lines: "module name (", or with its parameters.
function counterHeader(name, s) {
  if (!s.mParam && !s.lParam) return ["module " + name + " ("];
  var items = [];
  var most = "to 2147483647";
  if (s.mMode === "optional") items.push(["parameter integer MODULUS = " + s.n, s.least + " " + most]);
  if (s.mMode === "required") items.push(["parameter integer MODULUS", "required, " + s.least + " " + most]);
  var top = s.mParam ? "MODULUS - 2" : String(s.n - 2);
  if (s.lMode === "optional") items.push(["parameter integer LOWEST = " + s.lo, "0 to " + top]);
  if (s.lMode === "required") items.push(["parameter integer LOWEST", "required, 0 to " + top]);
  // W is in the parameter list, since the ports' widths use it.
  if (s.mParam) items.push(["localparam integer W = $clog2(MODULUS)", "the count's width in bits"]);
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The checks that stop a build with values the module can't count.
function counterChecks(s) {
  var L = [];
  if (s.mParam) {
    L.push("  // A MODULUS below " + s.least + " stops the build.");
    L.push("  if (MODULUS < " + s.least + ") begin : g_modulus_check");
    L.push("    $error(\"MODULUS must be " + s.least + " or more.\");");
    L.push("  end");
  }
  if (s.lParam) {
    var top = s.mParam ? "MODULUS - 2" : String(s.n - 2);
    L.push("  // A LOWEST outside 0 to " + top + " stops the build.");
    L.push("  if (LOWEST < 0 || LOWEST > " + top + ") begin : g_lowest_check");
    L.push("    $error(\"LOWEST must be 0 to " + top + ".\");");
    L.push("  end");
  }
  return L;
}

// What the counter does: its first line (docs/wizards.md, usage comments).
function summaryLine(params, dir, LASTV, low) {
  if (dir === "bounce") return "Counter: counts up to " + LASTV + ", down to " + low + ", and up again.";
  if (dir === "up") return "Counter: counts up from 0 to " + LASTV + ", then wraps around to 0.";
  if (dir === "down") return "Counter: counts down to 0, then wraps around to " + LASTV + ".";
  return "Counter: counts 0 to " + LASTV + ", up or down, and wraps around.";
}

// Its points: how it steps, how to use it, then what power-up and reset do.
function usage(params, dir, N, LASTV) {
  var u = [];
  if (dir === "down") u.push("count starts at 0, so it wraps around to " + LASTV + " first.");
  if (dir === "up_down") u.push("After " + LASTV + " counting up comes 0, after 0 counting down " + LASTV + ".");
  u.push(params.enable ? "It takes one step in each clk cycle where enable is 1." :
    "It takes one step in each clk cycle.");
  if (params.enable) u.push("Drive enable from a tick to count slowly.");
  if (dir === "up_down") u.push("down picks the direction.");
  if (params.load) {
    u.push("load sets count to load_value, at most " + LASTV + ", instead of counting.");
    if (params.enable) u.push("It does so whatever enable is.");
  }
  u.push("wrap is 1 in the step that wraps around.");
  u.push("Wire wrap to another counter's enable to count " + N + " times slower.");
  if (dir !== "down") u.push("count starts at 0.");
  u.push("While reset is 1, count goes back to 0 and stays there.");
  var others = params.enable && params.load ? "enable and load are" :
    params.enable ? "enable is" : params.load ? "load is" : "";
  if (others) u.push("This holds whatever " + others + ".");
  return u;
}

// The body of Up, then down: count and down, the direction, in one block.
// Its values are numbers, or MODULUS's and LOWEST's localparams.
function bounceBody(L, params, s, w) {
  var n = s.n, lo = s.lo;
  var top = s.mParam ? "LAST" : String(n - 1), low = s.lParam ? "LOWEST" : String(lo);
  var msb = s.mParam ? "W-1" : String(w - 1);
  // A value near the top, then one near Lowest, as the count's width.
  var hi = function (v, param) { return s.mParam ? param + "[W-1:0]" : dec(v, w); };
  var lw = function (v, param) {
    return s.lParam ? param + "[" + msb + ":0]" : s.mParam ? "W'(" + v + ")" : dec(v, w);
  };
  var one = s.mParam ? "1'b1" : dec(1, w);
  var names = [];
  if (s.mParam) names.push("LAST is the count's top value, BEFORE_LAST the one before it.");
  if (s.lParam) names.push("AFTER_LOWEST is the one after LOWEST.");
  if (names.length) L.push.apply(L, comment("  ", names));
  if (s.mParam) {
    L.push("  localparam integer LAST = MODULUS - 1;");
    L.push("  localparam integer BEFORE_LAST = LAST - 1;");
  }
  if (s.lParam) L.push("  localparam integer AFTER_LOWEST = LOWEST + 1;");
  L.push.apply(L, comment("  ", [
    "count takes a step each cycle" + (params.enable ? " while enable is 1" : "") + ".",
    params.load ? "reset comes first, then load, then counting." : "reset comes before counting.",
    "On the way up, down is set to 1 in the step to " + top + ".",
    "On the way down, down is set to 0 in the step to " + low + "."
  ].concat(params.load ? ["After a load it counts up, or down from " + top + "."] : [])));
  L.push("  always @(posedge clk) begin");
  L.push("    if (reset) begin");
  L.push("      count <= " + lw(lo, "LOWEST") + ";");
  L.push("      down  <= 1'b0;");
  if (params.load) {
    L.push("    end else if (load) begin");
    L.push("      count <= load_value;");
    L.push("      down  <= load_value == " + hi(n - 1, "LAST") + ";");
  }
  var downSt = ["count <= count - " + one + ";",
    "if (count == " + lw(lo + 1, "AFTER_LOWEST") + ") down <= 1'b0;"];
  var upSt = ["count <= count + " + one + ";",
    "if (count == " + hi(n - 2, "BEFORE_LAST") + ") down <= 1'b1;"];
  var put = function (ind, st) { st.forEach(function (x) { L.push(ind + x); }); };
  if (params.enable) {
    L.push("    end else if (enable) begin");
    L.push("      if (down) begin");
    put("        ", downSt);
    L.push("      end else begin");
    put("        ", upSt);
    L.push("      end");
    L.push("    end");
  } else {
    L.push("    end else if (down) begin");
    put("      ", downSt);
    L.push("    end else begin");
    put("      ", upSt);
    L.push("    end");
  }
  L.push("  end");
  L.push("endmodule");
}

// The first line of Up, then down, and its points: how it steps, how to
// use it, then what power-up and reset do.
function bounceUsage(params, low, top) {
  var u = [];
  u.push(low === "0" ? "count starts at 0." : "count starts at 0, so it climbs from 0 the first time.");
  u.push(params.enable ? "It takes one step in each clk cycle where enable is 1." :
    "It takes one step in each clk cycle.");
  if (params.enable) u.push("Drive enable from a tick to count slowly.");
  u.push("down is 1 while it counts down, from " + top + " back to " + low + ".");
  u.push("Each change of down is a turn.");
  if (params.load) {
    u.push("load sets count to load_value, at most " + top + ", instead of counting.");
    u.push("It counts on up from there, or down if load_value is " + top + ".");
    if (params.enable) u.push("It does so whatever enable is.");
  }
  u.push("While reset is 1, count goes to " + low + " and stays there.");
  u.push("Then it counts up from " + low + ".");
  var others = params.enable && params.load ? "enable and load are" :
    params.enable ? "enable is" : params.load ? "load is" : "";
  if (others) u.push("This holds whatever " + others + ".");
  return u;
}
