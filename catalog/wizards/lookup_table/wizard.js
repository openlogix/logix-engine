// ---------- The Lookup Table Wizard ----------

var LABELS = { gamma: "Gamma", sine: "Sine", cosine: "Cosine", log: "Log", exp: "Exp" };

// The function's table: f(x) for x from 0 to n - 1, as whole numbers,
// with its formula (`says`, before rounding) and what more it needs said
// (`notes`), in words.
function table(fn, g, a, b, signed) {
  var n = Math.pow(2, a), m = Math.pow(2, b) - 1, half = Math.pow(2, b - 1);
  var f, says, notes = [];
  if (fn === "gamma") {
    f = function (x) { return Math.round(m * Math.pow(x / (n - 1), g)); };
    says = "y = " + m + " * (x / " + (n - 1) + ") ^ " + Wizard.fmt(g, 6);
  } else if (fn === "sine" || fn === "cosine") {
    var trig = fn === "sine" ? Math.sin : Math.cos;
    var mid = signed ? 0 : half;
    f = function (x) { return mid + Math.round((half - 1) * trig(2 * Math.PI * x / n)); };
    says = "y = " + (signed ? "" : half + " + ") + (half - 1) + " * " + (fn === "sine" ? "sin" : "cos") +
      "(2 * pi * x / " + n + ")";
    notes = ["That's one period over the " + n + " values of x."];
  } else if (fn === "log") {
    f = function (x) { return Math.round(m * Math.log2(1 + x) / a); };
    says = "y = " + m + " * log2(1 + x) / " + a;
  } else {
    f = function (x) { return Math.round(m * (Math.pow(2, a * x / (n - 1)) - 1) / (n - 1)); };
    says = "y = " + m + " * (2 ^ (" + a + " * x / " + (n - 1) + ") - 1) / " + (n - 1);
    notes = ["It's the inverse of a log."];
  }
  var values = [];
  for (var x = 0; x < n; x++) values.push(f(x));
  return { values: values, says: says, notes: notes };
}

// A value of the table, sized and in decimal, negative ones too.
function entry(v, b, signed) {
  if (!signed) return Wizard.dec(v, b);
  return (v < 0 ? "-" : "") + b + "'sd" + Math.abs(v);
}

// The name that says the values, such as gamma_8bit or sine_8_to_12.
function suggestName(fn, g, a, b, signed) {
  var name = fn;
  if (fn === "gamma" && g !== 2.2) name += "_" + Wizard.fmt(g, 6).replace(".", "_");
  name += a === b ? "_" + a + "bit" : "_" + a + "_to_" + b;
  if (signed) name += "_signed";
  return name;
}

class LookupTableWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    var fn = params["function"];
    var g = params.gamma === undefined ? 2.2 : params.gamma;
    var a = params.input_bits, b = params.output_bits;
    var signed = (fn === "sine" || fn === "cosine") && params.output === "signed";
    if (!(a >= 2 && a <= 10 && a === Math.floor(a))) {
      return { error: "The input has " + a + " bits. Choose a whole number from 2 to 10." };
    }
    if (!(b >= 2 && b <= 16 && b === Math.floor(b))) {
      return { error: "The output has " + b + " bits. Choose a whole number from 2 to 16." };
    }
    if (fn === "gamma" && !(g >= 0.1 && g <= 10)) {
      return { error: "The exponent is " + g + ". Choose one from 0.1 to 10." };
    }
    var n = Math.pow(2, a);
    var t = table(fn, g, a, b, signed);
    var lo = Math.min.apply(null, t.values), hi = Math.max.apply(null, t.values);
    var range = lo + " to " + hi;
    // What it computes, how to use it, then what reset and power-up do, in
    // short lines (docs/wizards.md).
    var L = Wizard.describe(LABELS[fn] + ": " + t.says + ", for x from 0 to " + (n - 1) + ".",
      t.notes.concat(["y is rounded to the nearest whole number."]).concat(fn === "gamma" ? [
        "It makes brightness steps look even to the eye.",
        "Give it the brightness you want, and drive the LED with y."
      ] : []).concat([
        "y follows x one clk cycle later.",
        "So delay anything that goes with x by one clk cycle too.",
        "y is 0 at power-up and while reset is 1.",
        "The values are fixed when the FPGA starts: they can't change while it runs."
      ]));
    L.push("module " + name + " (");
    var portList = [
      ["input", "wire", 1, "clk", "The clock"],
      ["input", "wire", 1, "reset", "1: y back to 0"],
      ["input", "wire", a, "x", "0 to " + (n - 1)],
      ["output", signed ? "reg signed" : "reg", b, "y = " + (signed ? b + "'sd0" : Wizard.dec(0, b)),
        range + ", a cycle after x"]
    ];
    L = L.concat(Wizard.ports(portList));
    L.push(");");
    L = L.concat(Wizard.comment("  ", [
      "values holds y for every x.",
      "The initial block fills it as the FPGA starts.",
      "A build makes it a memory or logic."
    ]));
    L.push("  reg " + (signed ? "signed " : "") + "[" + (b - 1) + ":0] values[0:" + (n - 1) + "];");
    L.push("  initial begin");
    var w = 12 + String(n - 1).length;
    t.values.forEach(function (v, x) {
      L.push(Wizard.pad("    values[" + x + "]", w) + " = " + entry(v, b, signed) + ";");
    });
    L.push("  end");
    L = L.concat(Wizard.comment("  ", [
      "At each rising edge of clk, y takes the value for x.",
      "On reset, y goes back to 0, as at the start.",
      "values stays as it is."
    ]));
    L.push("  always @(posedge clk) begin");
    L.push("    if (reset) y <= " + (signed ? b + "'sd0" : Wizard.dec(0, b)) + ";");
    L.push("    else y <= values[x];");
    L.push("  end");
    L.push("endmodule");
    var zeros = 0;
    while (zeros < n && t.values[zeros] === 0) zeros++;
    var out = {
      text: Wizard.verible(L), file: name + ".v",
      instantiation: Wizard.wiring(name, portList),
      module_name: suggestName(fn, g, a, b, signed),
      results: [
        { id: "entries", label: "Values", value: n },
        { id: "memory_bits", label: "Memory", value: n * b, unit: "bits" },
        { id: "range", label: "Output", value: range }
      ]
    };
    if (fn === "gamma" && zeros > 1) {
      out.warnings = ["x from 0 to " + (zeros - 1) + " all give 0: use more output bits to " +
        "keep the dim end apart."];
    }
    return out;
  }
}

var wizard = new LookupTableWizard();
