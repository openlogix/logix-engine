// The base of every Wizard: the class Wizard, which each Wizard's script
// extends, and helpers that a few Wizards share. Logix Engine runs this file,
// then the Wizard's script, in a sandbox (QuickJS) with no files or network
// (docs/wizards.md, The script API).
//
// A change here changes every Wizard: compare the code they all make before
// and after it. A script defines no name that this file has
// (tools/test_wizards.mjs checks it).

// Generated lines are at most 80 characters, indentation included
// (docs/wizards.md).
var WIDTH = 80;
var NET = /^[A-Za-z_][A-Za-z0-9_$]*$/;

// A Wizard. Its script extends it and defines `wizard`, an object of its
// class, whose methods Logix Engine calls:
//
//   class PllWizard extends Wizard {
//     run(parameters, context) { ... }
//   }
//
//   var wizard = new PllWizard();
//
// The first five methods are the ones the engine calls. A Wizard writes run()
// and only those of the others that differ for it. The static ones are helpers
// for run(), such as Wizard.ports(). Wizards extend this class only, never one
// another, so a change to one never changes another.
class Wizard {
  // Why the Wizard can't be used on this board, or null.
  available(context) {
    return null;
  }

  // Better starting values for this board than wizard.json's, by ID.
  defaults(context) {
    return {};
  }

  // Makes the module, or gives { error }.
  run(parameters, context) {
    throw new Error("The Wizard has no run().");
  }

  // Values saved by an older version of the Wizard's parameters, as the
  // current version has them, or { error }.
  upgrade(parameters, version, context) {
    return parameters;
  }

  // A module's values for people, from the values its code was made with:
  // { values: [{ id, label, text }], summary }, the summary in one short
  // line. `definition` is the Wizard's wizard.json.
  describe(parameters, definition) {
    var values = this.values(parameters, definition);
    return { values: values, summary: this.summary(values, definition) };
  }

  // describe()'s values, in the form's order: a choice's label, or a number
  // with its unit. A number's mode isn't one of its own but part of the
  // number's text: "8 bits", "WIDTH (8 bits)" for a parameter with a default,
  // "WIDTH" for one without, or "port". Values the Wizard no longer has come
  // last, as they are.
  values(parameters, definition) {
    var list = definition.parameters || [];
    var out = [];
    list.forEach(function (p) {
      if (p.mode_for) return;
      var text = p.id in parameters ? Wizard.valueText(p, parameters) : null;
      var mode = list.find(function (m) { return m.mode_for === p.id; });
      var name = p.id.toUpperCase();
      switch (mode && parameters[mode.id]) {
        case "optional": if (text !== null) text = name + " (" + text + ")"; break;
        case "required": text = name; break;
        case "port": text = "port"; break;
      }
      if (text !== null) out.push({ id: p.id, label: p.label, text: text });
    });
    Object.keys(parameters).forEach(function (id) {
      if (list.some(function (p) { return p.id === id; })) return;
      out.push({ id: id, label: id, text: String(parameters[id]) });
    });
    return out;
  }

  // describe()'s summary: wizard.json's `summary` parts with the values'
  // texts in place of their {id}s, leaving out a part whose value the module
  // hasn't. Without parts, every value but the module's name, with its label.
  summary(values, definition) {
    if (!definition.summary) {
      return values.filter(function (v) { return v.id !== "module_name"; })
        .map(function (v) { return v.label + ": " + v.text; }).join(", ");
    }
    return definition.summary.map(function (part) {
      var missing = false;
      var text = part.replace(/\{([^{}]*)\}/g, function (all, id) {
        var v = values.find(function (v) { return v.id === id; });
        if (!v) missing = true;
        return v ? v.text : "";
      });
      return missing ? null : text;
    }).filter(function (text) { return text !== null; }).join(", ");
  }

  // ---------- Helpers ----------

  // A value as text for people: a choice's label, a number with its unit
  // (its unit_when's first that holds, or its unit).
  static valueText(p, parameters) {
    var v = parameters[p.id];
    if (typeof v === "boolean") return v ? "yes" : "no";
    var choice = (p.choices || []).find(function (c) { return c.value === v; });
    if (choice) return choice.label;
    if (typeof v !== "number") return String(v);
    var by = (p.unit_when || []).find(function (u) {
      return Object.keys(u.when).every(function (id) { return u.when[id].includes(parameters[id]); });
    });
    var unit = by ? by.unit : p.unit;
    return unit ? v + " " + unit : String(v);
  }

  // The usual defaults() of a Wizard with a clock_mhz: the board's clock.
  static clockDefaults(context) {
    var c = Wizard.clocks(context);
    return c.length ? { clock_mhz: c[0].mhz } : {};
  }

  // The board's clocks, in its order.
  static clocks(context) {
    var out = [];
    var resources = context.board.resources || {};
    for (var name in resources) {
      var r = resources[name];
      if (r.type === "clock") out.push({ name: name, pin: r.pin, mhz: r.mhz });
    }
    return out;
  }

  // The board's first resource of a type, with its name, or null.
  static resource(context, type) {
    var resources = context.board.resources || {};
    for (var name in resources) {
      if (resources[name].type === type) return { name: name, r: resources[name] };
    }
    return null;
  }

  // A number with up to `digits` decimals, without trailing zeros.
  static fmt(x, digits) {
    var s = x.toFixed(digits);
    if (s.indexOf(".") >= 0) s = s.replace(/0+$/, "").replace(/\.$/, "");
    return s;
  }

  // A number, sized and in decimal.
  static dec(value, width) { return width + "'d" + value; }

  // The bits that hold every number from 0 to n (at least 1).
  static bitsFor(n) {
    var b = 1;
    while (Math.pow(2, b) <= n) b++;
    return b;
  }

  // [W-1:0], or nothing for one bit.
  static range(width) { return width > 1 ? "[" + (width - 1) + ":0] " : ""; }

  // Comment lines at `ind`: each of `parts` starts a line, and one too long
  // wraps at a space.
  static comment(ind, parts) {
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
  static describe(first, points) {
    return ["// " + first].concat(points.map(function (p) { return "// - " + p; }));
  }

  static pad(s, n) { while (s.length < n) s += " "; return s; }

  // A module's ports, as Verible formats them: direction, kind, width and
  // name in columns, and the comments lined up after the longest line.
  // `list` is a list of [direction, kind, width, name, comment], where name
  // may carry a starting value ("rx_valid = 1'b0"), and width may be a
  // parameter's text, such as "WIDTH" for [WIDTH-1:0].
  static ports(list) {
    // Verible pads the ranges' left sides to one width: [ 2:0] by [29:0],
    // [   AW-1:0] by [WIDTH-1:0].
    function leftOf(p) { return typeof p[2] === "number" ? String(p[2] - 1) : p[2] + "-1"; }
    var msb = 0;
    list.forEach(function (p) { if (typeof p[2] !== "number" || p[2] > 1) msb = Math.max(msb, leftOf(p).length); });
    var rows = Wizard.columns(list.map(function (p, i) {
      var left = leftOf(p);
      while (left.length < msb) left = " " + left;
      return [p[0], p[1], typeof p[2] !== "number" || p[2] > 1 ? "[" + left + ":0]" : "", p[3] + (i < list.length - 1 ? "," : "")];
    }), "    ");
    return Wizard.withComments(rows, list.map(function (p) { return p[4]; }));
  }

  // Lines with their comments lined up, two spaces after the longest line.
  static withComments(lines, notes) {
    var at = 0;
    lines.forEach(function (l, i) { if (notes[i]) at = Math.max(at, l.length); });
    return lines.map(function (l, i) { return notes[i] ? Wizard.pad(l, at) + "  // " + notes[i] : l; });
  }

  // The instantiation of a module, as Verible formats it: its ports' names
  // aligned. `conns` is a list of [port, net], `overrides` an optional list of
  // [parameter, value].
  static instantiation(decls, name, conns, overrides) {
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
      lines.push("    ." + Wizard.pad(c[0], width) + "(" + c[1] + ")" + (i < conns.length - 1 ? "," : ""));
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
  static wiring(name, list, clock, fixed, overrides) {
    var decls = [], conns = [];
    list.forEach(function (p) {
      var port = p[3].split(" ")[0];
      if (port === (clock || "clk")) { conns.push([port, "clk"]); return; }
      if (fixed && fixed[port]) { conns.push([port, fixed[port]]); return; }
      var net = name + "_" + port;
      decls.push("wire " + Wizard.range(p[2]) + net +
        (p[0] === "input" && /reset$/.test(port) ? " = 1'b0;  // 1 resets " + name : ";"));
      conns.push([port, net]);
    });
    return Wizard.instantiation(decls, name, conns, overrides);
  }

  // Checks names given in the form: the first problem, or null.
  static badName(label, value) {
    return NET.test(value) ? null : "The " + label + ", " + value + ", isn't a Verilog name.";
  }

  // Lines of columns, each column padded to its widest cell, as Verible
  // aligns them. A row is a list of cells; empty cells take no space.
  static columns(rows, ind) {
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
        line += i < last ? Wizard.pad(row[i], widths[i] || 0) + " " : row[i];
      }
      return ind + line.replace(/\s+$/, "");
    });
  }

  // Lines with each run of consecutive "<=" assignments at one indentation
  // lined up, as Verible lines them up.
  static alignAssignments(lines) {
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
        out[k] = p[1] + Wizard.pad(p[2], width) + " <= " + p[3];
      }
      i = j;
    }
    return out;
  }

  // Lines with each run of consecutive declarations at one indentation
  // given ranges of one width ("[ 9:0]" next to "[13:0]") when each of them
  // has a range, as Verible lines them up. Verible leaves a run with a
  // declaration without a range as it is.
  static alignRanges(lines) {
    var decl = /^(\s*)(reg|wire)\b/;
    var re = /^(\s*)(reg|wire) \[ *(\d+):0\] (.*)$/;
    var out = lines.slice();
    var i = 0;
    while (i < out.length) {
      var m = decl.exec(out[i]);
      if (!m) { i++; continue; }
      var j = i, width = 0, all = true;
      while (j < out.length) {
        // Verible lines up a group across its comment lines.
        if (/^\s*\/\//.test(out[j])) { j++; continue; }
        var d = decl.exec(out[j]);
        if (!d || d[1] !== m[1]) break;
        var n = re.exec(out[j]);
        if (n) width = Math.max(width, n[3].length); else all = false;
        j++;
      }
      for (var k = i; all && k < j; k++) {
        var p = re.exec(out[k]);
        if (!p) continue;
        var msb = p[3];
        while (msb.length < width) msb = " " + msb;
        out[k] = p[1] + p[2] + " [" + msb + ":0] " + p[4];
      }
      i = j;
    }
    return out;
  }

  // The text of generated lines, lined up as Verible lines them up.
  static verible(lines) { return Wizard.alignRanges(Wizard.alignAssignments(lines)).join("\n") + "\n"; }
}

// ---------- Widths that may be a parameter's name ----------

// True for a number, false for the name of a parameter that holds one.
function isNum(x) { return typeof x === "number"; }

// True for a whole number, but for a rounding error.
function whole(x) { return Math.abs(x - Math.round(x)) < 1e-6; }

// range() and a zero for a width that may be a parameter's name.
function rangeOf(w) { return isNum(w) ? Wizard.range(w) : "[" + w + "-1:0] "; }

function zeroOf(w) { return isNum(w) ? Wizard.dec(0, w) : "'0"; }

// ---------- Frequencies ----------

// A frequency for people, in Hz, kHz or MHz.
function freqText(hz) {
  if (hz >= 1e6) return Wizard.fmt(hz / 1e6, 6) + " MHz";
  if (hz >= 1e3) return Wizard.fmt(hz / 1e3, 6) + " kHz";
  return Wizard.fmt(hz, 6) + " Hz";
}

// A frequency in a module name: 1khz, 2_5mhz, 0_5hz.
function freqTextName(hz) {
  return freqText(hz).replace(" ", "").replace(".", "_").toLowerCase();
}

// A frequency for people: 1.5 MHz, 400 kHz or 50 Hz.
function fmtHz(hz) {
  if (hz >= 1e6) return Wizard.fmt(hz / 1e6, 6) + " MHz";
  if (hz >= 1e3) return Wizard.fmt(hz / 1e3, 3) + " kHz";
  return Wizard.fmt(hz, 1) + " Hz";
}

// A frequency for a name: 1mhz, 2_5mhz or 100khz.
function freqName(hz) {
  var t = hz >= 1e6 ? Wizard.fmt(hz / 1e6, 3) + "mhz" : hz >= 1e3 ? Wizard.fmt(hz / 1e3, 3) + "khz" : Wizard.fmt(hz, 3) + "hz";
  return t.replace(".", "_");
}

// ---------- Numbers as parameters (their modes: hard-coded, optional or required) ----------

// A number the module takes as it is (fixed), or as a parameter with a
// default (optional) or without one (required), as its _mode field says.
// Each is { name, mode, value, example, what, note }: value is the number
// (undefined when required), example the one the instantiation and the
// results use, what the description's words for it, note the header's.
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

// ---------- Block RAM sizes (the memory Wizards) ----------

// The block RAM of each FPGA, in kbit, from the vendors' datasheets: the
// first pattern that matches its part number. iCE40 UltraPlus's SPRAM isn't
// counted: a RAM is put in it only when the design asks for it by name.
var BLOCK_RAM_KBIT = [
  [/^ICE40LP384/, 0], [/^ICE40(HX|LP)1K|^ICE5LP1K/, 64], [/^ICE5LP2K/, 80],
  [/^ICE40(HX|LP)4K|^ICE5LP4K/, 80], [/^ICE40(HX|LP)8K/, 128], [/^ICE40UP3K/, 80],
  [/^ICE40UP5K/, 120],
  [/^LFE5UM?5?G?-12F/, 576], [/^LFE5UM?5?G?-25F/, 1008], [/^LFE5UM?5?G?-45F/, 1944],
  [/^LFE5UM?5?G?-85F/, 3744],
  [/^GW1NZ?-[LUZ]V1/, 72], [/^GW1N(SR)?-[LU]V4/, 180], [/^GW1NR?-[LU]V9/, 468],
  [/^GW2AR?-LV18/, 828], [/^GW5A-[LE]V25/, 1008], [/^GW5AST-LV138/, 6120],
  [/^XC7A35T/, 1800], [/^XC7A50T/, 2700], [/^XC7A100T/, 4860], [/^XC7A200T/, 13140],
  [/^XC7S25/, 1620], [/^XC7S50/, 2700], [/^XC7S75/, 3240], [/^XC7S100/, 4320],
  [/^XC7Z007S/, 1800], [/^XC7Z010/, 2160], [/^XC7Z020/, 5040], [/^XC7Z030/, 9540],
  [/^XC7Z035/, 18000], [/^XC7Z045/, 19620], [/^XC7Z100/, 27180]
];

// The FPGA's block RAM in bits, or null when it isn't known.
function blockRamBits(context) {
  var part = context.fpga.part_number || "";
  for (var i = 0; i < BLOCK_RAM_KBIT.length; i++) {
    if (BLOCK_RAM_KBIT[i][0].test(part)) return BLOCK_RAM_KBIT[i][1] * 1024;
  }
  return null;
}

// A number of bits for people: "4 kbit", "1.5 kbit", "96 bits".
function bitsText(bits) {
  return bits < 1024 ? bits + " bits" : Wizard.fmt(bits / 1024, 1) + " kbit";
}

// A warning when `bits` of memory won't fit in the FPGA's block RAM, or null.
function fitWarning(context, bits) {
  var have = blockRamBits(context);
  if (have === null || bits <= have) return null;
  return "It needs " + bitsText(bits) + " of memory, and the " + context.fpga.part_number +
    " has " + bitsText(have) + " of block RAM in all, so it won't fit. Make it smaller.";
}

// The results and warnings of a memory of `bits`.
function memoryResults(context, params, bits) {
  var results = [{ id: "bits", label: "Memory", value: bits, unit: "bits" }];
  var have = blockRamBits(context);
  var warning = fitWarning(context, bits);
  if (have) {
    results.push({ id: "share", label: "Share of the block RAM", value: Math.round(bits / have * 1000) / 10,
      unit: "%", emphasize: !!warning });
  }
  return { results: results, warnings: warning ? [warning] : [] };
}

// ---------- The RAM and ROM Wizards ----------

// The checks the RAM and ROM Wizards share: names, sizes and the data file.
// A size without a value (a parameter without a default) has none.
function memoryChecks(params, file) {
  var bad = Wizard.badName("module name", params.module_name);
  if (bad) return bad;
  var w = params.width, d = params.depth;
  if (w !== undefined && !(w >= 1 && w <= 128 && w === Math.floor(w))) {
    return "The width must be 1 to 128 bits.";
  }
  if (d !== undefined && !(d >= 2 && d === Math.floor(d))) {
    return "The depth must be 2 words or more.";
  }
  if (file && !/^[A-Za-z0-9_.\/-]+$/.test(file)) {
    return "The file, " + file + ", must be a path in the project made of letters, digits, " +
      "and . _ - / only.";
  }
  return null;
}

// The lines that fill `mem` at the start: the file, or zeros. In a
// simulation, every word the file doesn't give starts at 0, as on the FPGA,
// not x; a build leaves the loop out (Logix Engine defines SYNTHESIZE), since
// the FPGA's block RAM starts at 0 by itself and yosys would unroll it.
function memoryInit(params, file, aw) {
  var zeros = "for (i = 0; i < " + params.depth + "; i = i + 1) mem[i] = " +
    zeroOf(params.width) + ";";
  if (file) {
    var binary = params.file_format === "binary";
    // A long file name may wrap its line; the other lines fit.
    return Wizard.comment("  ", [
      "mem's words at the start are in the project's file " + file + ".",
      "$readmem" + (binary ? "b" : "h") + " reads them into mem, one word per line in " +
        (binary ? "binary" : "hexadecimal") + ".",
      "In a build, they go into the FPGA's block RAM."
    ]).concat([
      "`ifndef SYNTHESIZE",
      "  integer i;",
      "`endif",
      "  initial begin",
      "`ifndef SYNTHESIZE",
      "    // In a simulation, words the file leaves out start at 0, not unknown (x).",
      "    // They start at 0 on the FPGA too.",
      "    " + zeros,
      "`endif",
      "    $readmem" + (binary ? "b" : "h") + "(\"" + file + "\", mem);",
      "  end"
    ]);
  }
  return [
    "`ifndef SYNTHESIZE",
    "  // In a simulation, every word starts at 0, as it does on the FPGA.",
    "  // A build leaves this loop out: the block RAM starts at 0 by itself.",
    "  integer i;",
    "  initial " + zeros,
    "`endif"
  ];
}

// The usage points every memory shares: its words at the start, the
// addresses it has. `addr` names its address input(s); `writable` says
// whether its words can change after the start.
function memoryPoints(s, file, binary, addr, writable) {
  var pts = [];
  if (file) {
    pts.push("Its words" + (writable ? " at the start" : "") + " come from " + file + ".");
    pts.push("The file has a word per line in " + (binary ? "binary" : "hexadecimal") +
      ", mem[0] first.");
    pts.push("Words the file leaves out start at 0.");
  } else {
    pts.push("Every word starts at 0.");
  }
  if (!isNum(s.depth)) {
    pts.push("Keep " + addr + " below DEPTH, unless DEPTH is a power of two.");
  } else if ((s.depth & (s.depth - 1)) !== 0) {
    pts.push("Keep " + addr + " below " + s.depth + ": the others aren't words.");
  }
  return pts;
}

// The module's first lines: its description (`first` and `points`, with
// the parameters' points after them) and the module's start, with its
// parameters when it has some.
function memoryStart(name, s, first, points) {
  var pp = [];
  if (s.wMode === "optional") pp.push("WIDTH, the bits in a word, is " + s.wDefault + " unless the instantiation sets it.");
  if (s.wMode === "required") pp.push("WIDTH, the bits in a word, has no default: the instantiation sets it.");
  if (s.dMode === "optional") pp.push("DEPTH, the words it holds, is " + s.dDefault + " unless the instantiation sets it.");
  if (s.dMode === "required") pp.push("DEPTH, the words it holds, has no default: the instantiation sets it.");
  if (s.depth === "DEPTH") pp.push("AW, the address's width, follows from DEPTH.");
  var L = Wizard.describe(first, points.concat(pp));
  if (!s.byParam) {
    L.push("module " + name + " (");
    return L;
  }
  var items = [];
  if (s.wMode !== "hard_coded") {
    items.push(s.wMode === "optional" ? ["parameter integer WIDTH = " + s.wDefault, "1 or more"] :
      ["parameter integer WIDTH", "required, 1 or more"]);
  }
  if (s.dMode !== "hard_coded") {
    items.push(s.dMode === "optional" ? ["parameter integer DEPTH = " + s.dDefault, "2 or more"] :
      ["parameter integer DEPTH", "required, 2 or more"]);
    items.push(["localparam integer AW = $clog2(DEPTH)", "the address's width"]);
  }
  L.push("module " + name + " #(");
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The checks that stop a build with a WIDTH or DEPTH the Wizard wouldn't
// take, right after the ports.
function memorySizeChecks(s) {
  var L = [];
  if (s.w === "WIDTH") {
    L.push("  // A WIDTH below 1 stops the build.");
    L.push("  if (WIDTH < 1) begin : g_width_check");
    L.push("    $error(\"WIDTH must be 1 or more.\");");
    L.push("  end");
  }
  if (s.depth === "DEPTH") {
    L.push("  // A DEPTH below 2 stops the build.");
    L.push("  if (DEPTH < 2) begin : g_depth_check");
    L.push("    $error(\"DEPTH must be 2 or more.\");");
    L.push("  end");
  }
  return L;
}

// The module's text, file, instantiation, results and warnings, from its
// lines and ports. A size without a default is set in the instantiation,
// and the results are for the instantiation's sizes.
function memoryCode(name, s, L, p, context, params, clock) {
  // The nets of the instantiation have the example sizes.
  var exAw = Wizard.bitsFor(s.exD - 1);
  var shown = p.map(function (q) {
    var width = q[2] === "WIDTH" ? s.exW : q[2] === "AW" ? exAw : q[2];
    return [q[0], q[1], width, q[3], q[4]];
  });
  var overrides = [];
  if (s.wMode === "required") overrides.push(["WIDTH", s.exW]);
  if (s.dMode === "required") overrides.push(["DEPTH", s.exD]);
  // A size without a default has no value here (the instantiation's is only
  // an example), so the results and warnings that count it are left out.
  var unknown = s.wMode === "required" || s.dMode === "required";
  var r = unknown ? { results: [], warnings: [] } : memoryResults(context, params, s.exW * s.exD);
  if (s.byParam && !unknown) r.results[0].label = "Memory, as instantiated";
  return {
    text: Wizard.verible(L), file: name + (s.byParam ? ".sv" : ".v"),
    instantiation: Wizard.wiring(name, shown, clock, null, overrides),
    results: r.results, warnings: r.warnings
  };
}

// ---------- The FIFO Wizards ----------

// The declaration of `mem`, the memory's words, with its comment: one
// sentence a line (docs/wizards.md). The width and depth may be parameters'
// names (WIDTH, DEPTH).
function fifoMemoryDecl(width, depth) {
  var num = typeof depth === "number";
  return [
    "  // mem holds the words: " + depth + " of " + width + (width === 1 ? " bit" : " bits") +
      ", mem[0] to mem[" + (num ? depth - 1 : depth + " - 1") + "].",
    "  // The FPGA keeps them in its block RAM.",
    "  reg " + (typeof width === "number" ? Wizard.range(width) : "[" + width + "-1:0] ") +
      "mem[0:" + (num ? depth - 1 : depth + "-1") + "];"
  ];
}

// The description's points on the parameters, none when there are none.
function fifoParamPoints(s, least, local) {
  var out = [];
  if (s.wMode === "optional") out.push("WIDTH, the bits in a word, is " + s.wDefault + " unless the instantiation sets it.");
  if (s.wMode === "required") out.push("WIDTH, the bits in a word, has no default: the instantiation sets it.");
  if (s.dMode === "optional") out.push("DEPTH, the words it holds, is " + s.dDefault + " unless the instantiation sets it.");
  if (s.dMode === "required") out.push("DEPTH, the words it holds, has no default: the instantiation sets it.");
  if (s.d === "DEPTH") {
    out.push("DEPTH must be a power of 2, " + least + " or more.");
    out.push(local + " follow from DEPTH.");
  }
  return out;
}

// The module's first lines: "module name (", or with its parameters,
// `locals` a list of [localparam, comment] that follow from them.
function fifoHeader(name, s, least, locals) {
  if (!s.byParam) return ["module " + name + " ("];
  var items = [];
  if (s.wMode !== "hard_coded") {
    items.push(s.wMode === "optional"
      ? ["parameter integer WIDTH = " + s.wDefault, "1 or more"]
      : ["parameter integer WIDTH", "required, 1 or more"]);
  }
  if (s.dMode !== "hard_coded") {
    items.push(s.dMode === "optional"
      ? ["parameter integer DEPTH = " + s.dDefault, "a power of 2, " + least + " or more"]
      : ["parameter integer DEPTH", "required, a power of 2, " + least + " or more"]);
  }
  if (s.d === "DEPTH") {
    locals.forEach(function (l) { items.push(["localparam integer " + l[0], l[1]]); });
  }
  var L = ["module " + name + " #("];
  // Verible leaves each comment two spaces after its line.
  items.forEach(function (it, i) {
    L.push("    " + it[0] + (i < items.length - 1 ? "," : "") + "  // " + it[1]);
  });
  L.push(") (");
  return L;
}

// The check that stops a build with a DEPTH that isn't a power of 2.
function depthCheck(s, least) {
  if (s.d !== "DEPTH") return [];
  return [
    "  // A DEPTH that isn't a power of 2, " + least + " or more, stops the build.",
    "  if (DEPTH < " + least + " || (DEPTH & (DEPTH - 1)) != 0) begin : g_depth_check",
    "    $error(\"DEPTH must be a power of 2, " + least + " or more.\");",
    "  end"
  ];
}

// The module's text, file, instantiation and results, from its lines and
// its ports with the example sizes. A size without a default is set in the
// instantiation.
function fifoCode(name, s, L, shownPorts, clock, context, params) {
  var overrides = [];
  if (s.wMode === "required") overrides.push(["WIDTH", s.exW]);
  if (s.dMode === "required") overrides.push(["DEPTH", s.exD]);
  // A size without a default has no value here (the instantiation's is only
  // an example), so the results and warnings that count it are left out.
  var unknown = s.wMode === "required" || s.dMode === "required";
  var r = unknown ? { results: [], warnings: [] } : memoryResults(context, params, s.exW * s.exD);
  if (s.byParam && !unknown) r.results[0].label = "Memory, as instantiated";
  return {
    text: Wizard.verible(L), file: name + (s.byParam ? ".sv" : ".v"),
    instantiation: Wizard.wiring(name, shownPorts, clock, null, overrides),
    results: r.results, warnings: r.warnings
  };
}

// The checks both FIFO Wizards share; `least` is the smallest depth. A
// size without a value (a parameter without a default) has none.
function fifoChecks(params, least) {
  var bad = Wizard.badName("module name", params.module_name);
  if (bad) return bad;
  var w = params.width;
  if (w !== undefined && !(w >= 1 && w <= 128 && w === Math.floor(w))) {
    return "The width must be 1 to 128 bits.";
  }
  var d = params.depth;
  if (d !== undefined && !(d >= least && d <= 65536 && Math.pow(2, Math.round(Math.log(d) / Math.LN2)) === d)) {
    return "The depth must be a power of 2 from " + least + " to 65536, such as 16, 512 or 4096.";
  }
  return null;
}
