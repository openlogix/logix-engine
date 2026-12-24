# Logix Engine Docs

These are Logix Engine's docs. Its **main page**, what it is and how to get
it, is [www.openlogix.org/engine](https://www.openlogix.org/engine/); the
code is on [GitHub](https://github.com/openlogix/logix-engine).

**One open engine to build and test FPGA designs and program boards, for any
IDE or AI agent.**

Logix Engine is a single native program that offers FPGA operations as
[MCP](https://modelcontextprotocol.io) tools: lint, build, test, simulate,
format, draw the design and program the board. Frontends such as
[Logix IDE](https://www.openlogix.org/ide/), scripts, CI and AI agents such
as Claude Code start it and call its tools. It downloads the open source
FPGA tools it needs, builds for every one of the [supported FPGAs](https://www.openlogix.org/logix-catalog/fpgas/),
and knows the [supported boards](https://www.openlogix.org/logix-catalog/boards/) and their pins, and any board
you describe yourself ([custom boards](custom-boards.md)).

Logix Engine runs on macOS with Apple Silicon, Windows x64 and Linux x64.
It's part of [Open Logix](https://www.openlogix.org), free and open source under
MIT or Apache 2.0.

## Documentation

| Page | What it covers |
| --- | --- |
| [Tutorial](tutorial.md) | Step by step, with an AI agent such as Google Antigravity or Claude Code, from installing the engine to designing, testing and programming a board by prompts |
| [Custom boards](custom-boards.md) | Adding a board that isn't one of the supported boards, step by step, by hand or with an AI agent |
| [Tool API](tool-api.md) | Every tool, its inputs, outputs and errors, and recipes for frontend developers |
| [Command line](command-line.md) | Launch arguments and logging |
| [Debugging with an AI agent](debugging-with-ai.md) | How an AI agent debugs a design on the board |
| [Scripting](scripting.md) | Using the engine from a script |
| [Debugger](debugger.md) | The in-design debugger: its design and its file formats |
| [Requirements](requirements.md) | Goals, platforms, capabilities, versioning, the error model, milestones and open questions |
| [Architecture](architecture.md) | The design: components, technology choices, testing, distribution and host code examples |

## Get it

Download the [Latest release](https://github.com/openlogix/logix-engine/releases/latest),
whose page has the install steps. Newer pre-releases are daily development
builds. The code is on [GitHub](https://github.com/openlogix/logix-engine).
