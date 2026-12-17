# Debugging with an AI agent

This guide is for AI agents that use Logix Engine to debug a design on a real board, and for the people who work with them. It says how to go about it: the steps, what to look at first, how to narrow a bug down, and when to stop and ask the person. [Tool API](tool-api.md#debugging-a-design-on-the-board) has every tool's fields, and [Debugger](debugger.md) owns the debug file's format and how the debugger works.

The Logix debugger is a small piece of logic that a debug build adds to the design. It talks to the computer over a serial port, so the agent can read chosen nets (watch) and take some over (drive) while the design runs on the board. The design's own sources don't change: the same sources build normally without the debug file.

## Simulation first

Most bugs are found faster in simulation: a testbench sees every net at every clock cycle, runs without a board, and can be run again in seconds (`test`, `simulate`; [Writing testbenches](tool-api.md#writing-testbenches)). Use the debugger when the design behaves differently on the board than in simulation, or when the question is about the board itself:

- inputs from the real world: buttons, switches, a serial line, a sensor;
- the pin file: a port on the wrong pin, an inverted LED or button;
- the clock: its frequency, a PLL;
- anything the testbench doesn't model.

When the debugger finds the bug, a testbench that shows it keeps it from coming back: suggest one.

## What it needs

- **The board, connected,** as for `program_board`: `list_devices` with the board finds it.
- **A serial link** between the debugger and the computer, its `uplink`:
    - the board's own UART, a `uart` resource in `get_catalog` (the iCESugar v1.5's is named `uart`), on the same USB cable as programming; or
    - a USB serial adapter (3.3 V) on two free FPGA pins, such as a PMOD's. Every board can use one, but a person has to wire it.
- **The design's clock,** of known frequency: an input port on the board's clock pin, or another clock with its `clock_mhz`.

In version 1, the debugger can't share its UART with the design: a design that uses the board's UART itself (such as one that talks over the serial port) needs a USB serial adapter for the debugger. Ask the person before planning on one.

## The steps

1. **Build and test it normally first.** A design that doesn't build normally won't build with the debugger.
2. **List the nets:** `list_nets` with the design's fields, as for `build`, and its `constraint_file`. Each net has its `path`, `width`, and whether it can be watched (`can_watch`) and driven (`can_drive`), with `why_not` when it can't.
3. **Write the debug file** (next section), in the source folder: `debug_file` is a path relative to it. `list_nets`' `clock_candidates` give the clock (the first, the clock of the most registers, is the likeliest; each net's `clocks` say which clocks its value comes from, and the nets to watch or drive must be on the debugger's clock alone, or on none) and `uarts` the board's UARTs. `edit_debug_file` can write it for you from your choices (`set_clock`, `set_uplink`, `set_watch`, `set_drive`), keeping the comments of a file that's already there; write its `text` to the file. Then check it: `check_debug_file` with the file's text and the design's fields, as for `list_nets`, gives every problem the debug build would find, each with its `place` and a `message`; fix them before building.
4. **Build the debug build:** `build` with `debug_file`, into a build folder of its own, such as `_build_debug`, so the normal build stays as it is. Its result's `debug` says what the debugger takes (`debugger.report`).
5. **Program it:** `program_board` with that build folder and the device.
6. **Open a session:** `open_debug` with the build folder and the device (`device`, from `list_devices`). With the board's UART, the engine finds the port. With a USB serial adapter (the uplink on pins), the engine guesses its port, the first of `list_devices`' `other_serial_ports` not in a session already, and says so (`port_guessed`): pass `allow_no_link`, and if the session has no link, ask the person which port it is and move the session there with `set_debug_port`. With no adapter connected, `allow_no_link` opens a session with no port yet (an empty `port`), waiting for `set_debug_port`. The session checks that the board runs this build.
7. **Read and drive:** `read_debug` reads every watched net, then every driven one, in one snapshot (a driven net's entry gives the value the debugger drives and `driven`, whether it drives it now); `write_debug` drives a net (`value`), gives it back to the design (`release`), or, for a one-bit net, pulses it for one clock cycle (`pulse`).
8. **Close it:** `close_debug`, always, when done or when something fails. It releases every driven net and frees the serial port.

`debug_state` lists the open sessions and gives one's state (its port, link and driven nets), such as after the agent restarts or when the person uses the panel too. `check_debug_file` checks a debug file's text before a build and offers a cleaned copy, comments kept; with the design's fields, it checks it against the design too.

The person can watch along: `open_debug_panel` opens a live panel in the browser for the same session, with a chart of the watched nets and controls for the driven ones. Offer it when the person is at the screen; skip it otherwise.

## Writing the debug file

The debug file is TOML. For the iCESugar v1.5, with the board's UART:

```toml
#:schema https://www.openlogix.org/schemas/logix-debug-v1.json
clock = "sys_clk"
uplink = { kind = "uart", resource = "uart" }

[[watch]]
name = "count"
net = "main.count"

[[watch]]
net = "main.u_ctrl.state"

[[drive]]
name = "button"
net = "main.button_pressed"
```

- `clock` is the design's clock port. Its frequency comes from the board when the port is on the board's clock pin, else from `clock_mhz`.
- `uplink` names the board's UART by its resource name, or, for a USB serial adapter, its pins: `{ kind = "uart", tx = "43", rx = "42" }`. `list_nets`' `board_pins` says which pins are free.
- `[[watch]]` and `[[drive]]` entries name nets by their path, from `list_nets`, as they are: their widths come from the design. Name only nets whose `can_watch` or `can_drive` is true.
- `[[test_point]]` entries wire nets to free FPGA pins, for an oscilloscope or a logic analyzer. Only a person with the instrument can read them: add them only when the person asks.

The debugger costs logic and can lower the design's maximum clock. Watch what the question needs, a handful of nets, not every register.

**In a frontend's project,** the frontend may already keep a debug file, such as Logix IDE's `debug.toml` in the project folder, which its own windows edit. Follow the project's rules (its `AGENTS.md` or `CLAUDE.md`, or [llms.txt](https://www.openlogix.org/llms.txt)): edit that file in place, keeping its comments and the order of its entries (the panel's row order), and add only what the question needs.

## What to watch first

Start from what the person sees go wrong, and work back toward the inputs:

- **Nothing happens at all:** a free-running counter driven by the clock. If it doesn't move between two reads, the clock or the design isn't running (wrong clock pin, a PLL that never locks, a reset held on).
- **An output is wrong:** the register that drives it, then what decides its value.
- **A state machine:** its state register, and the inputs its transitions test.
- **An input seems ignored:** the input port itself (ports can be watched), then the first register that samples it. A button that reads the opposite way than expected is inverted on the board.

Two reads a second or more apart show whether something moves at all. Each read is a snapshot over the serial link: `time_ms` says when it was taken, in milliseconds, so the debugger can't see events shorter than that, such as one clock cycle's pulse or a fast serial line. For those, use a test point with an instrument (a person's), or reproduce the behavior in simulation.

## Narrowing a bug down

- **Drive an input instead of waiting for it.** Take over the net that the real input feeds (such as the register after a button's synchronizer, since ports can't be driven) and set it, then read what follows. A pulse gives a one-bit net a single clock cycle, as a button press after debouncing would.
- **Cut the design in two.** Watch a net halfway between the input and the wrong output. Right there means the bug is after it; wrong, before it.
- **Change one thing at a time,** and release a driven net once its question is answered, so the design is back to itself for the next one.
- **Read after each write.** `write_debug` returns the value the board reports back; `read_debug` then shows what the design did with it.
- **Each change to the debug file needs a new debug build and programming.** Plan the nets for a round of questions, not one net per build. Colors and `[panel]` settings don't need a new build.
- **When the cause is found,** fix the design's sources, build and test them normally, and check the fix on the board with the same debug file.

## Without a person watching

When the agent works alone, such as in a script or a long task ([Scripting](scripting.md) has a sample script that follows these rules):

- **Always close the session** (`close_debug`), on success and on failure. An open session holds the serial port and keeps driven nets taken over.
- **Release what you drive.** A driven net stays at its value until it's released, the session closes or the board is programmed again: the design isn't itself until then.
- **No panel.** Don't call `open_debug_panel` with no one to look at it: it opens a browser window.
- **No test points.** They need an instrument and a person to read it.
- **Don't drive outputs that move things,** such as a motor, a relay or anything wired to the board's headers, without the person's say: a driven net can turn them on.
- **Leave the board as you found it** when the task says so: program the normal build again at the end.

## When to ask the person

- The board isn't found, or the build needs a USB serial adapter (the uplink on pins): a person has to plug it in and say which port.
- The build fails with the action `choose_debug_uart`: the design uses the UART's pins itself. Ask whether to use a USB serial adapter on other pins, or to remove those ports for debugging.
- The build fails with `fix_debug_file`: fix the setting that `data.setting` names (the uplink, the clock, the nets or the test points). Ask when the fix needs a choice, such as another clock.
- The build fails because the design and the debugger don't fit: watch fewer or narrower nets, or ask.
- `open_debug` says the board runs another build: build the debug build again and program it. If it happens again, ask whether another program or person is using the board.
- The session has no link (`link_problem`), such as when another program has the serial port (a terminal or a Serial Monitor outside the engine): ask the person to close it; the next read or write tries the port again (at most once a second). With the wrong port, or none, use `set_debug_port`.
- Before driving anything that acts outside the FPGA, and before adding test points.
- When the bug points to the board, not the design: a pin that reads stuck, wiring, power.
