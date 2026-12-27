# Scripting Logix Engine

A script, a test bench in CI or a tool of your own can use Logix Engine the way Logix IDE and AI agents do: it starts the engine and calls its tools over MCP. This page gives two small Python samples to start from. They use Python's standard library only.

**The samples aren't an API of Logix Engine.** Its only API is its [tool API](tool-api.md), over MCP, which a script in any language can use. The samples just show one way to do it, may change at any time and come with no promise to stay compatible. Copy them next to your script and make them your own.

- **[logix_engine.py](https://github.com/openlogix/logix-engine/blob/main/docs/scripts/logix_engine.py)**, a sample client: it starts the engine, does the MCP handshake and calls tools, one at a time.
- **[debug_example.py](https://github.com/openlogix/logix-engine/blob/main/docs/scripts/debug_example.py)**, a script on that client that debugs a design on the board: it builds the design with its debug file, programs the board, reads the watched nets a few times and closes the session.

What stays stable is the engine's interface: its [tool API](tool-api.md) and [command line](command-line.md). For a full MCP client, with every part of the protocol, use the MCP Python SDK (the `mcp` package) or another language's.

## What you need

- **Python 3.8 or later.**
- **Logix Engine,** from the release marked [Latest](https://github.com/openlogix/logix-engine/releases/latest), as its release text says.
- **An engine folder of the script's own,** where the engine keeps its FPGA tools, such as `~/.logix/scripts/engine-data`. Don't share another program's: each host has its own ([Command line](command-line.md#where-the-engine-goes)). The first call that needs the tools downloads them, which takes a few minutes.

## The sample client

```python
from logix_engine import Engine, EngineError

with Engine("/path/to/logix-engine", "/path/to/engine-data") as engine:
    info = engine.call("get_engine_info")
    print(info["engine_version"])
    try:
        engine.call("build", board="icesugar-1-5", top_module="main",
                    source_folder="/path/to/design", source_files=["main.v"],
                    constraint_file="pins.pcf",
                    build_folder="/path/to/design/_build")
    except EngineError as error:
        print(error.category, error)
```

- **`Engine(engine, engine_folder, args=())`** starts the engine with `--engine-folder` and any other [arguments](command-line.md) (such as `["--log-level", "debug"]`). Leaving the `with` block, or `close()`, ends it.
- **`call(tool, **arguments)`** calls a tool with its inputs as keyword arguments and returns its outputs, as [Tool API](tool-api.md) describes each tool. The client knows no tool by name, so new tools and fields work with it as they come.
- **Errors:** a tool that fails raises `EngineError`. Its `error` is the tool's error object ([Results and errors](tool-api.md#results-and-errors)), with `category` and `action` (the suggested action's code, such as `connect_board`) as properties, so a script can tell a design error from a board that isn't connected.
- **Progress:** `call(..., progress=True)` sends the tool's progress to the `on_progress(message, progress, total)` given to `Engine`, such as "Placing and routing" during a build.
- **Live output:** `call(..., output=True)` sends the tool's output lines to `on_output`, as they come ([Live tool output](tool-api.md#live-tool-output)).
- The engine's own warnings and errors go to the script's standard error.

To check that it finds and starts the engine:

```
python3 logix_engine.py /path/to/logix-engine ~/.logix/scripts/engine-data
```

## Debugging from a script

`debug_example.py` follows [Debugging with an AI agent](debugging-with-ai.md)'s steps, with no person at the screen. Give it a design folder with its sources, its pin file and a [debug file](debugger.md):

```
python3 debug_example.py --engine /path/to/logix-engine \
    --engine-folder ~/.logix/scripts/engine-data \
    --board icesugar-1-5 --source-folder ~/my-design \
    --top main --constraint pins.pcf --debug-file debug.toml \
    --reads 3 --pulse main.reverse
```

It builds into the design's `_build_debug` folder, so the normal build stays as it is, programs the board that `list_devices` matches to the build, prints a snapshot of the watched nets each second, pulses a one-bit driven net if `--pulse` names one, and always closes the session, even when something fails:

```
Uses 13% of logic cells.
The debugger uses about 272 LUTs (6%) and 248 flip-flops (5%) of the FPGA's 5280 logic cells.
    38 ms  main.speed = 0x16, main.level = 0x25, main.brightness = 0x02, main.direction = 0x0
  1047 ms  main.speed = 0x16, main.level = 0xa4, main.brightness = 0x34, main.direction = 0x0
  2059 ms  main.speed = 0x16, main.level = 0xdc, main.brightness = 0x5e, main.direction = 0x1
Pulsed main.reverse.
Session closed.
```

Each value has its `hex`, `bits` and `value` ([Debugging a design on the board](tool-api.md#debugging-a-design-on-the-board)): print the form that fits, or compare values to stop a test that fails.
