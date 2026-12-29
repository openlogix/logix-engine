# Simulations of the Wizards' modules

Each folder here is named for a Wizard of Logix Catalog and tests the code it makes. `tests/wizards.rs` makes a module per case with `run_wizard`, runs the Wizard's testbench on it with the `test` tool, and fails on any error, and on any warning the case doesn't expect. It knows no particular Wizard.

```bash
cargo test --test wizards -- --nocapture
```

The Wizards come from the logix-catalog release that this repo's remote config names (the newest one, on the dev channel), not from the repo's `catalog/` copy. To test a change to a Wizard before it's merged, name a local catalog:

```bash
LOGIX_DEV_CATALOG_FOLDER=/path/to/logix-catalog cargo test --test wizards -- --nocapture
```

Each case's files stay in `target/tmp/wizards/<wizard>/<case>/`, to look into a failure. The testbench writes its waveform only in the `simulate` tool.

## Adding a Wizard

Add a folder with the Wizard's ID and two files. The runner finds it by itself.

- **`cases.json`**: `cases`, each with a `name` (also its folder's name), the Wizard's `parameters` (those left out take their defaults), `defines`, the testbench's macros, and optionally a `board` (the iCESugar v1.5 without one) and `warnings`, exactly those `run_wizard` must give (none without it). Pick a few cases that together cover each value worth testing, such as the smallest size and each way the Wizard writes its code, not every combination.
- **`<wizard>_tb.sv`**: one testbench for all the cases, which its macros adapt. It must:
  - check the module's outputs itself, against what its description promises
  - report a failure with `$error`, saying the step, what it got and what it expected
  - always end, with `$finish`, or `$fatal` when the module is stuck
  - use fixed seeds for random values, so every run is the same.
- **Data files**, only if the module reads one, such as a ROM's words. Every other file in the folder is copied next to the module.

Then break a copy of the Wizard in a few ways, and check that the test fails each time (`LOGIX_DEV_CATALOG_FOLDER`, above).
