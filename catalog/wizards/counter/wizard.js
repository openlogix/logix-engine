// ---------- The Counter Wizard ----------

// The number of values and Lowest, each a number or a parameter, from
// their modes: n and lo are their values (undefined when required),
// exN and exLo the instantiation's.
function counterValues(params, bounce) {
  var mMode = params.modulus_mode || "hard_coded";
  var lMode = bounce ? params.lowest_mode || "hard_coded" : "hard_coded";
  var s = { mMode: mMode, lMode: lMode, mParam: mMode !== "hard_coded", lParam: lMode !== "hard_coded" };
  // As a port, its largest value, for Lowest's limits: as a parameter,
  // Lowest is an integer, which goes to 2147483647.
  if (mMode === "port") s.mParam = false;
  var n = mMode === "required" ? undefined : mMode !== "port" ? params.modulus :
    Math.min(Math.pow(2, params.modulus_bits) - 1, s.lParam ? 2147483647 : Infinity);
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
  var hi = function (v, param) { return s.mParam ? param + "[W-1:0]" : Wizard.dec(v, w); };
  var lw = function (v, param) {
    return s.lParam ? param + "[" + msb + ":0]" : s.mParam ? "W'(" + v + ")" : Wizard.dec(v, w);
  };
  var one = s.mParam ? "1'b1" : Wizard.dec(1, w);
  var names = [];
  if (s.mParam) names.push("LAST is the count's top value, BEFORE_LAST the one before it.");
  if (s.lParam) names.push("AFTER_LOWEST is the one after LOWEST.");
  if (names.length) L.push.apply(L, Wizard.comment("  ", names));
  if (s.mParam) {
    L.push("  localparam integer LAST = MODULUS - 1;");
    L.push("  localparam integer BEFORE_LAST = LAST - 1;");
  }
  if (s.lParam) L.push("  localparam integer AFTER_LOWEST = LOWEST + 1;");
  L.push.apply(L, Wizard.comment("  ", [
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

// The module with modulus, how many values it counts, as an input, for every
// direction. It compares with >=, not ==, so a count already past a modulus
// that got smaller still turns or wraps around, and wrap is worked out from
// count and modulus, not a cycle early, since modulus may change in between.
function portCounter(params, s, name) {
  var dir = params.direction, bounce = dir === "bounce";
  var w = params.modulus_bits, zero = Wizard.dec(0, w), one = Wizard.dec(1, w);
  var low = s.lParam ? "LOWEST" : String(s.lo);
  var lowV = s.lParam ? "LOWEST[" + (w - 1) + ":0]" : Wizard.dec(s.lo, w);
  // Lowest is 0 in the code: nothing is below it.
  var from0 = !s.lParam && s.lo === 0;
  var plus = function (net, add) { return "{1'b0, " + net + "} + " + Wizard.dec(add, w + 1) + " >= {1'b0, modulus}"; };
  var u = ["modulus, how many values, is " + (bounce ? "2" : "1") + " to " + (Math.pow(2, w) - 1) + "."];
  u.push("It can change at any time, in step with clk.");
  if (bounce) {
    u.push("If the top falls below count, count comes back down from there.");
    u.push("If the top isn't above " + low + ", it goes between " + (s.lParam ? "LOWEST and LOWEST + 1" :
      s.lo + " and " + (s.lo + 1)) + ".");
  } else {
    if (dir !== "down") u.push("If modulus drops to count or below, the next step up goes to 0.");
    if (dir !== "up") u.push("Counting down, it takes the new modulus when it wraps around.");
  }
  u = counterPoints(s, bounce).concat(u, bounce ? bounceUsage(params, low, "modulus - 1") : usage(params, dir, "modulus", "modulus - 1"));
  var L = Wizard.describe(summaryLine(params, dir, "modulus - 1", low), u);
  var p = [
    ["input", "wire", 1, "clk", "The clock"],
    ["input", "wire", 1, "reset", bounce ? "1: back to " + low + ", counting up" : "1: back to 0, before counting"],
    ["input", "wire", w, "modulus", "How many values it counts"]
  ];
  if (params.enable) p.push(["input", "wire", 1, "enable", "1: count this cycle"]);
  if (dir === "up_down") p.push(["input", "wire", 1, "down", "1: count down, 0: up"]);
  if (params.load) {
    p.push(["input", "wire", 1, "load", "1: take load_value, before counting"]);
    p.push(["input", "wire", w, "load_value", "At most modulus - 1"]);
  }
  p.push(["output", "reg", w, "count = " + zero, "The count, " + (bounce ? low : 0) + " to modulus - 1"]);
  if (bounce) p.push(["output", "reg", 1, "down = 1'b0", "1 while counting down"]);
  else p.push(["output", "wire", 1, "wrap", "1 in a step that wraps around"]);
  L = L.concat(counterHeader(name, s), Wizard.ports(p));
  L.push(");");
  L = L.concat(counterChecks(s));
  var body = function (step) {
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) begin");
    L.push("      count <= " + (bounce ? lowV : zero) + ";");
    if (bounce) L.push("      down <= 1'b0;");
    if (params.load) {
      L.push("    end else if (load) begin");
      L.push("      count <= load_value;");
      if (bounce) L.push("      down <= load_top && load_value > " + lowV + ";");
    }
    L.push("    end else " + (params.enable ? "if (enable) " : "") + "begin");
    step.forEach(function (x) { L.push("      " + x); });
    L.push("    end");
    L.push("  end");
  };
  var order = params.load ? "reset comes first, then load, then counting." : "reset comes before counting.";
  var each = "count takes a step each cycle" + (params.enable ? " while enable is 1" : "") + ".";
  if (bounce) {
    L = L.concat(Wizard.comment("  ", [
      "near_top is 1 when the next step up reaches the top, modulus - 1.",
      "The sum has one more bit, so it can't overflow.",
      ">= rather than == turns it too if modulus got smaller than count."
    ].concat(from0 ? [] : ["While count is below " + low + ", it goes on up."])));
    L.push("  wire near_top = " + plus("count", 2) + ";");
    if (params.load) {
      L = L.concat(Wizard.comment("  ", ["load_top is 1 if load_value is the top value, or above it."]));
      L.push("  wire load_top = " + plus("load_value", 1) + ";");
    }
    L = L.concat(Wizard.comment("  ", [each, order]));
    body(["if (down) begin", "  count <= count - " + one + ";",
      "  if (count == " + (s.lParam ? "LOWEST[" + (w - 1) + ":0] + " + one : Wizard.dec(s.lo + 1, w)) + ") down <= 1'b0;",
      "end else begin", "  count <= count + " + one + ";", "  if (" + (from0 ? "near_top" : "near_top && count >= " + lowV) + ") down <= 1'b1;", "end"]);
  } else {
    var c = [];
    if (dir !== "down") {
      c = ["at_last is 1 while count is the last value, modulus - 1.", "The sum has one more bit, so it can't overflow.",
        ">= rather than == wraps it too if modulus got smaller than count."];
      L = L.concat(Wizard.comment("  ", c));
      L.push("  wire at_last = " + plus("count", 1) + ";");
    }
    if (dir !== "up") {
      L = L.concat(Wizard.comment("  ", ["at_0 is 1 while count is 0, the last value counting down."]));
      L.push("  wire at_0 = count == " + zero + ";");
    }
    L.push("  assign wrap = " + (params.enable ? "enable && " : "") +
      (dir === "up" ? "at_last" : dir === "down" ? "at_0" : "(down ? at_0 : at_last)") + ";");
    L = L.concat(Wizard.comment("  ", [each, order]));
    var up = "count <= at_last ? " + zero + " : count + " + one + ";";
    var dn = "count <= at_0 ? modulus - " + one + " : count - " + one + ";";
    body(dir === "up" ? [up] : dir === "down" ? [dn] : ["if (down) " + dn, "else " + up]);
  }
  L.push("endmodule");
  return {
    text: Wizard.verible(L), file: name + (s.lParam ? ".sv" : ".v"),
    instantiation: Wizard.wiring(name, p, null, null, s.lMode === "required" ? [["LOWEST", s.exLo]] : []),
    results: [], module_name: "counter"
  };
}

class CounterWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var dir = params.direction;  // up, down, up_down or bounce
    var bounce = dir === "bounce";
    var s = counterValues(params, bounce);
    if (s.error) return { error: s.error };
    if (s.mMode === "port") return portCounter(params, s, name);
    var mParam = s.mParam, lParam = s.lParam, byParam = mParam || lParam;
    var n = s.n, lo = s.lo;
    // The values' names in comments, and the code's constants: numbers, or
    // MODULUS's localparams in a module that takes it as a parameter.
    var N = mParam ? "MODULUS" : String(n), LASTV = mParam ? "LAST" : String(n - 1);
    var w = mParam ? "W" : Wizard.bitsFor(n - 1);
    var full = !mParam && Math.pow(2, w) === n;
    var last = mParam ? "LAST[W-1:0]" : Wizard.dec(n - 1, w), zero = mParam ? "'0" : Wizard.dec(0, w);
    var one = mParam ? "1'b1" : Wizard.dec(1, w);
    var low = lParam ? "LOWEST" : String(lo);
    var L = Wizard.describe(summaryLine(params, dir, LASTV, low), counterPoints(s, bounce)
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
    L = L.concat(Wizard.ports(p));
    L.push(");");
    L = L.concat(counterChecks(s));
    // The instantiation's wires have the example's width.
    var exW = Wizard.bitsFor(s.exN - 1);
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
        text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
        instantiation: Wizard.wiring(name, ex, null, null, overrides),
        results: results,
        module_name: mParam ? "counter" :
          "counter_" + n + "_bounce" + (!lParam && lo ? "_from_" + lo : "")
      };
    }
    if (mParam) {
      var consts = [];
      if (dir !== "down" || params.load) consts.push("LAST is the count's last value");
      if (dir !== "down") consts.push("BEFORE_LAST the one before it");
      L = L.concat(Wizard.comment("  ", [consts.join(", ") + "."]));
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
      L = L.concat(Wizard.comment("  ", [
        "wrap is set a cycle early, in the step to " + LASTV + ".",
        "So it comes straight from a register."
      ]));
    } else {
      var what = [];
      if (useLast) what.push("at_last is 1 while count is " + LASTV + ".");
      if (useAbove) what.push("above_0 is 1 while count isn't 0.", "It's that way round so that it starts at 0.");
      what.push((what.length > 1 ? "They're" : "It's") + " set a cycle early, in the same steps as count.",
        "So wrap needs no comparison of count.");
      L = L.concat(Wizard.comment("  ", what));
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
    var lastM1 = mParam ? "BEFORE_LAST[W-1:0]" : Wizard.dec(n - 2, w);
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
    L = L.concat(Wizard.comment("  ", [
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
      text: Wizard.verible(L), file: name + (byParam ? ".sv" : ".v"),
      instantiation: Wizard.wiring(name, ex, null, null, overrides),
      results: results,
      module_name: mParam ? "counter" : "counter_" + n + "_" + dir
    };
  }
}

var wizard = new CounterWizard();
