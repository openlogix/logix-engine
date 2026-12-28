// ---------- The Random Number Wizard ----------

// The generator is xorshift32 (Marsaglia, shifts 13, 17 and 5): it goes
// through all 2^32 - 1 states but 0. A one-step LFSR isn't used: read every
// cycle, its numbers are the last ones moved by a bit.
//
// The generator is linear (XOR only), so seeds that differ in a few bits
// would give numbers that stay related, however long it runs. So the seed
// is mixed first, for MIX steps, with ANDs of the state's low half XORed
// into its high half. Each such step can be undone, so two seeds never meet
// in one state, and only 0 leads to 0, so no seed leads to 0, where the
// generator would stop. Checked for every seed against its 64 neighbors:
// 4 steps still show a relation, 5 don't.
//
// With a seed port, the module mixes the seed itself, one step per cycle.
// With any other seed, the state it leads to is a constant, worked out here
// (startState) or by the build (start_state, from the parameter SEED), so
// the module has no logic for it. A seed gives the same numbers either way.
var MIX = 5;
var SEED_HIGH = 0x9E37;  // 16'b1001111000110111

// The state of the first number for a seed, as the module mixes it.
function startState(seed) {
  var x = ((SEED_HIGH << 16) | seed) >>> 0;
  function turned(v, n) { return ((v << n) | (v >>> (16 - n))) & 0xFFFF; }
  for (var i = 0; i < MIX; i++) {
    var low = x & 0xFFFF;
    x ^= (turned(low, 5) & turned(low, 11)) << 16;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
  }
  return x >>> 0;
}

function hex4(v) {
  var s = v.toString(16).toUpperCase();
  while (s.length < 4) s = "0" + s;
  return s;
}

// The module's first lines: "module name (", or with its parameters, each
// [name, default or null when required, its range], or null when it isn't one.
function header(name, list) {
  list = list.filter(function (q) { return q; });
  if (!list.length) return ["module " + name + " ("];
  return ["module " + name + " #("].concat(list.map(function (q, i) {
    return "    parameter integer " + q[0] + (q[1] === null ? "" : " = " + q[1]) +
      (i < list.length - 1 ? "," : "") + "  // " + (q[1] === null ? "required, " : "") + q[2];
  })).concat([") ("]);
}

// The check that stops a build with a parameter out of its range.
function limits(id, least, most) {
  return [
    "  // A " + id + " out of its range stops the build.",
    "  if (" + id + " < " + least + " || " + id + " > " + most + ") begin : g_" + id.toLowerCase() + "_check",
    "    $error(\"" + id + " must be " + least + " to " + most + ".\");",
    "  end"
  ];
}

// The generator's step, from the state `from`.
function steps(from) {
  return [
    "  // The state that follows: three times, XOR it with itself, shifted.",
    "  // The shifts are by fixed amounts, so they're only wires, and take no cycles.",
    "  // This goes through every 32-bit value but 0 (Marsaglia's xorshift32).",
    "  wire [31:0] step_1 = " + from + " ^ (" + from + " << 13);",
    "  wire [31:0] step_2 = step_1 ^ (step_1 >> 17);",
    "  wire [31:0] step_3 = step_2 ^ (step_2 << 5);",
    ""
  ];
}

// The module's logic when the seed is known at build time: hard-coded, or
// the parameter SEED (`seed` is null).
function constantBody(seed, top) {
  var start = seed === null ? 0 : startState(seed);
  return (seed === null ? [
    "  // The first number's state: the seed, mixed so that each of its bits changes",
    "  // them all. The build works it out, so it takes no logic.",
    "  function automatic [31:0] start_state(input [15:0] seed);",
    "    reg [31:0] x;",
    "    integer i;",
    "    begin",
    "      // The bits joined to seed only keep x from being 0.",
    "      x = {16'b" + SEED_HIGH.toString(2) + ", seed};",
    "      for (i = 0; i < " + MIX + "; i = i + 1) begin",
    "        // Bits 31 to 16 change where two of the bits 15 to 0 are both 1.",
    "        x = x ^ {{x[10:0], x[15:11]} & {x[4:0], x[15:5]}, 16'd0};",
    "        // Then a step of the generator, as below.",
    "        x = x ^ (x << 13);",
    "        x = x ^ (x >> 17);",
    "        x = x ^ (x << 5);",
    "      end",
    "      start_state = x;",
    "    end",
    "  endfunction",
    "",
    "  localparam [31:0] START = start_state(SEED[15:0]);"
  ] : [
    "  // The first number's state. The Wizard worked it out from seed " + seed + ".",
    "  localparam [31:0] START = 32'h" + hex4(start >>> 16) + "_" + hex4(start & 0xFFFF) + ";"
  ]).concat([
    "",
    "  // The generator's 32 bits. Each number is its top bits.",
    "  reg [31:0] state = 32'd0;",
    "  reg started = 1'b0;  // 0 only in the first cycle: state isn't START yet.",
    "  assign number = " + top + ";",
    ""
  ]).concat(steps("state")).concat([
    "  always @(posedge clk) begin",
    "    started <= 1'b1;",
    "    if (reset || !started) state <= START;",
    "    else if (next) state <= step_3;",
    "  end"
  ]);
}

// The module's logic with a seed port: it mixes the seed itself.
function portBody(zero, top) {
  return [
    "  // state is the generator's 32 bits. Each number is its top bits.",
    "  // phase counts the cycles from the start or a reset:",
    "  // - 0: take the seed (only at the start; a reset takes it by itself).",
    "  // - 1 to " + MIX + ": mix the seed, so that each of its bits changes them all.",
    "  // - " + (MIX + 1) + ": give the first number.",
    "  // - " + (MIX + 2) + ": running. It stays there, and next gives each number.",
    "  reg [31:0] state = 32'd0;",
    "  reg [2:0] phase = 3'd0;",
    "  wire mixing = phase < 3'd" + (MIX + 1) + ";",
    "  wire first = phase == 3'd" + (MIX + 1) + ";",
    "",
    "  // While it mixes the seed, bits 31 to 16 change where two of the bits 15",
    "  // to 0 are both 1. {a, b} joins bits: here, bits 15 to 0 rotated by 5 and",
    "  // by 11 places.",
    "  wire [15:0] both = {state[10:0], state[15:11]} & {state[4:0], state[15:5]};",
    "  wire [31:0] mixed = mixing ? state ^ {both, 16'd0} : state;",
    ""
  ].concat(steps("mixed")).concat([
    "  always @(posedge clk) begin",
    "    if (reset || phase == 3'd0) begin",
    "      // The bits joined to seed only keep state from being 0.",
    "      state  <= {16'b" + SEED_HIGH.toString(2) + ", seed};",
    "      phase  <= 3'd1;",
    "      number <= " + zero + ";",
    "    end else begin",
    "      if (mixing || first) phase <= phase + 3'd1;",
    "      if (mixing || first || next) state <= step_3;",
    "      if (first || (next && !mixing)) number <= " + top + ";",
    "    end",
    "  end"
  ]);
}

class RandomWizard extends Wizard {
  run(params, context) {
    var name = params.module_name;
    var bad = Wizard.badName("module name", name);
    if (bad) return { error: bad };
    // BITS and SEED, as parameters, are set where the module is instantiated;
    // a required one shows 8, or 1, there.
    var mode = params.bits_mode || "hard_coded";
    var byParam = mode !== "hard_coded";
    var exW = mode === "required" ? 8 : params.bits;
    if (!(exW >= 1 && exW <= 32 && exW === Math.floor(exW))) {
      return { error: "The numbers have 1 to 32 bits. Choose a number in that range." };
    }
    var seedMode = params.seed_mode || "hard_coded";
    var seedPort = seedMode === "port";
    var seedParam = seedMode === "optional" || seedMode === "required";
    var seed = seedMode === "required" || seedPort ? 1 : params.seed;
    if (!(seed >= 0 && seed <= 65535 && seed === Math.floor(seed))) {
      return { error: "The seed is 0 to 65535. Choose a number in that range." };
    }
    var w = byParam ? "BITS" : exW;
    var points = [];
    if (mode === "optional") points.push("BITS, the bits of a number, is " + exW + " unless the instantiation sets it.");
    if (mode === "required") points.push("BITS, the bits of a number, has no default: the instantiation sets it.");
    if (byParam) points.push("BITS is 1 to 32.");
    if (seedMode === "optional") points.push("SEED is " + seed + " unless the instantiation sets it.");
    if (seedMode === "required") points.push("SEED has no default: the instantiation sets it.");
    if (seedParam) points.push("SEED is 0 to 65535.");
    points = points.concat([
      "Every value of number is equally likely.",
    ].concat(byParam || exW === 32 ? [
      (byParam ? "With 32 bits, it" : "It") + " is never 0, but before the first number."
    ] : []).concat([
      "next moves to a new number, which is there in the following cycle.",
      "next can stay 1, for a new number every cycle."
    ]).concat(seedPort ? [
      "seed chooses the sequence: the same seed gives the same numbers again.",
      "seed is read when the FPGA starts and while reset is 1, at no other time.",
      "Every seed works, 0 included, and seeds next to each other are unrelated.",
      "The first number comes " + (MIX + 2) + " cycles after the start, " + (MIX + 1) + " after a reset.",
      "Until then, number is 0 and next is ignored."
    ] : [
      "The same seed gives the same numbers again, after a start or a reset.",
      seedParam ? "Every SEED works, 0 included, and SEEDs next to each other are unrelated." :
        "For other numbers, make the module with another seed.",
      "The first number is there one cycle after the start, and during a reset.",
      "Until then, number is 0."
    ]).concat([
      "The sequence repeats after 4294967295 numbers.",
      "For 0 to N - 1, multiply number by N and keep the bits above its own.",
      "Such as 16 bits and N = 6: with product = number * 19'd6, product[18:16].",
      "Give number 10 bits more than N needs, so its values stay equally likely.",
      "Don't use it for passwords or keys: the numbers can be predicted."
    ]));
    var one = !byParam && exW === 1;
    var L = Wizard.describe("Random numbers: " + w + (one ? " bit" : " bits") + " each, in " +
      (seedPort ? "a sequence that seed chooses." : seedParam ? "a sequence that SEED chooses." :
        "the sequence of seed " + seed + "."), points);
    var zero = byParam ? "'0" : Wizard.dec(0, w);
    var p = [
      ["input", "wire", 1, "clk", "The clock"],
      ["input", "wire", 1, "reset", "1: start again" + (seedPort ? ", from seed" : ", from the first number")]
    ].concat(seedPort ? [["input", "wire", 16, "seed", "Chooses the sequence"]] : []).concat([
      ["input", "wire", 1, "next", "1: move to the next number"],
      seedPort ? ["output", "reg", w, "number = " + zero, "The random number"] :
        ["output", "wire", w, "number", "The random number"]
    ]);
    L = L.concat(header(name, [
      byParam ? ["BITS", mode === "optional" ? exW : null, "1 to 32"] : null,
      seedParam ? ["SEED", seedMode === "optional" ? seed : null, "0 to 65535"] : null
    ]));
    L = L.concat(Wizard.ports(p));
    L.push(");");
    if (byParam) L = L.concat(limits("BITS", 1, 32));
    if (seedParam) L = L.concat(limits("SEED", 0, 65535));
    var low = byParam ? "32-BITS" : 32 - exW;
    var top = one ? "state[31]" : "state[31:" + low + "]";
    L = L.concat(seedPort ? portBody(zero, top) : constantBody(seedParam ? null : seed, top));
    L.push("endmodule");
    // The instantiation's wires have the example's width, and seed starts at 1.
    var ex = p.map(function (q) { return q[2] === "BITS" ? [q[0], q[1], exW, q[3], q[4]] : q; });
    var sets = [];
    if (mode === "required") sets.push(["BITS", exW]);
    if (seedMode === "required") sets.push(["SEED", seed]);
    var inst = Wizard.wiring(name, ex, null, null, sets.length ? sets : null)
      .replace(name + "_seed;", name + "_seed = 16'd1;  // Chooses the sequence");
    return {
      text: Wizard.verible(L), file: name + (byParam || seedParam ? ".sv" : ".v"), instantiation: inst,
      // A name that says its size, such as random_8bit.
      module_name: byParam ? "random" : "random_" + w + "bit"
    };
  }
}

var wizard = new RandomWizard();
