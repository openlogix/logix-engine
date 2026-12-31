# Tool API

The Logix Engine is an MCP server that offers FPGA tools: lint, test, simulate, format, diagram, build, program a board, list devices, compare boards, list an FPGA's pins, make Verilog with Wizards and more. This document describes those tools for the people who use them:

- **AI agent users.** An AI agent connected to the Logix Engine reads the tool names, descriptions and schemas itself and decides which tools to call. You mostly need the concepts: boards and board variants, folders, testbenches, and what results and errors mean.
- **Application developers.** A hardcoded client, such as the Logix IDE, launches the Logix Engine, calls its tools with JSON arguments over MCP and reads the JSON results. You need the full reference: every input and output field, the errors, and the progress and live output notifications.

In this document, the *host* is the program that talks to the Logix Engine: your application, or your AI agent's MCP client.

This is the engine's tool API: every tool it offers, with its inputs, outputs and errors. Changes only add tools and fields, so existing clients keep working. Each tool is an MCP tool. Its inputs are the tool's arguments, and its outputs are the tool's structured content. The exact JSON schemas and tool descriptions come from the MCP tools/list method, with a published copy in [schemas/tools.json](https://github.com/openlogix/logix-engine/blob/main/schemas/tools.json).

## How an MCP server works

The Logix Engine is a program, `logix-engine`, that a host runs and talks to. It has no window and no network port. Everything goes through the Model Context Protocol (MCP), an open standard for calling a program's functions with JSON.

1. **Launch.** The host starts the Logix Engine as a child process, with command-line arguments such as `--engine-folder` (see Command line). For an AI agent, this launch command is part of the agent app's MCP server settings.
2. **Channel.** The host writes requests to the engine's standard input and reads responses from its standard output. Each message is one JSON-RPC 2.0 document on a single line.
3. **Handshake.** The host sends `initialize`, and the two sides agree on an MCP protocol version (the Logix Engine accepts 2026-07-28 and 2025-11-25). The engine's reply carries its name and version, the website URL, and short instructions for AI agents: what the engine does, that requests are self-contained, the error model, that getting the tools can take minutes and is a step of its own (before the first other call in a session, call `check_updates` with `cached_config_ok` and `check_only`; when `to_download` or `updates` isn't empty, download as a step of its own, telling the user how much, by calling `check_updates` with `cached_config_ok`, then show its `summary` lines), to look in `get_wizards` when a design needs a common block that Wizards make (such as a PLL, a debouncer or a UART) and use `run_wizard` rather than writing it by hand, keeping its code in the project's Wizards file with `edit_wizards_file` (and `update_wizard_code` to tell which code a newer catalog would make differently, updating it only when the user asks), to read a board's resources, requirements and AI hints in `get_catalog` before designing for it, which tools to use for pins, renaming, testbenches, the clock check and finding out why a build failed (`get_artifacts`), the steps for debugging a design on the board (with a link to [Debugging with an AI agent](debugging-with-ai.md)) and for writing a script, a short form of the Default project model, where to read about Open Logix frontends' own project models (`https://www.openlogix.org/llms.txt`, the site's guide for AI agents, or the home page if it isn't there; naming no product, so the engine needn't change when a frontend does), and links to this document and [Command line](command-line.md) on the docs site, so an agent can find the full reference. They're kept under 4,096 characters, as is each tool's description: Claude Code shows an agent no more than that.
4. **Discovery.** The host calls `tools/list` and gets every tool's name, description, input schema and output schema. An AI agent reads these to decide what to call; an application can rely on this document instead.
5. **Calls.** The host calls `tools/call` with a tool's name and its arguments as a JSON object. The response carries the tool's result as JSON in `structuredContent`, or an error object when `isError` is true.
6. **Notifications.** While a tool runs, the engine can send one-way messages that need no reply: progress, and live tool output when the host asks for it. The host can also send a cancel notification to stop a call.
7. **Shutdown.** The host closes the engine's standard input or ends the process.

**Methods and tools are two levels.** A *method* is a message type that MCP itself defines, the same for every MCP server: `initialize`, `tools/list`, `tools/call` and a few others. A *tool* is a function this server offers, such as `build` or `lint`. Tools are never called directly: every tool call is a `tools/call` request whose `name` field names the tool. So the Logix Engine has a handful of methods and many tools.

**Versions.** Two versions matter, and the tool API has no separate version of its own:

- **MCP protocol version**, agreed in the `initialize` handshake. It covers the message format, not the Logix Engine tools, and MCP client libraries handle it.
- **Logix Engine version**, `engine_version` from the `get_engine_info` tool, its release date as `yyyy.mm.dd`, such as `2026.12.01` (its release tag is the same date, `2026-12-01`). It also versions the tool API, whose changes only add tools and fields.

To check, a hardcoded client calls `get_engine_info` right after the handshake and checks `engine_version` against the versions it supports, by its own rule, such as a range or a list of tested releases (versions compare correctly as plain strings). If the version isn't supported, the client calls no other tools and tells the user what it needs (see Start up under Recipes). An AI agent needs no check, since it reads the current tools from `tools/list`.

The host may send several calls without waiting; each response carries the ID of its request. The rest of this document describes each tool.

A call and its response look like this (wrapped for reading; on the wire each is one line):

```json
{"jsonrpc": "2.0", "id": 7, "method": "tools/call",
 "params": {"name": "clean_build",
            "arguments": {"folder": "/home/user/proj/builds"}}}

{"jsonrpc": "2.0", "id": 7,
 "result": {"structuredContent": {"deleted": ["/home/user/proj/builds/icesugar-1-5", "/home/user/proj/builds"]},
            "isError": false}}
```

Most languages have an MCP client library that handles the handshake, IDs and message framing, so an application usually only calls tools and reads results.

## Schemas and validation

- **Export.** The Logix Engine returns each tool's name, description, `inputSchema` and `outputSchema`, in JSON Schema, when a host calls the MCP `tools/list` method. MCP clients, including AI agents, read them from there, so no separate schema file is needed.
- **Input validation.** The engine checks every request against the tool's input schema before doing anything. A request that doesn't match is a request error, returned as a tool error rather than an MCP protocol error. Its message and diagnostics name the field and the problem, so a host or AI agent can fix the call and retry.
- **Rules beyond the schema.** Some rules can't be written in JSON Schema, such as the path keyword rules, symbolic link checks, whether a file exists, or whether a board ID is in the catalog. The engine checks these right after the schema, and they are also request errors.
- **Tight schemas.** Where JSON Schema can express a rule, the schema states it, such as a pattern for catalog IDs, USB IDs and define names, and the allowed values of each enum field. This catches more mistakes early and shows the rules to AI agents.
- **Output.** Each tool's structured content always matches its output schema.
- **Published copy.** To read the schemas without running the engine, see [schemas/tools.json](https://github.com/openlogix/logix-engine/blob/main/schemas/tools.json) in the logix-engine GitHub repository. It holds the same JSON that `tools/list` returns. It is useful for generating client code or browsing the API. A running engine's `tools/list` is the authoritative answer for that version.

## Common types

### Logical types

The Type columns in this document use these logical types. Each maps to a JSON type with extra rules. Plain integer, number and boolean values use those JSON types directly.

**Table 1.** Logical types

| Logical type | JSON type | Rules |
| --- | --- | --- |
| absolute path | string | A complete path in the host computer's native form. On Windows, either `\` or `/` separators are accepted. It contains no `.` or `..` segments, and no `~`, environment variables or other shorthand: the host expands and normalizes it first. The Logix Engine still resolves symbolic links before using it. Case sensitivity follows the platform |
| relative path | string | Relative to the folder named in the field's description. Always uses `/` as the separator on every platform, never starts with `/`, and contains no `.` or `..` segments. An empty string means the folder itself, but only in fields whose description says so. Elsewhere it is a request error |
| build folder path | string | An absolute path that satisfies the path keyword rules |
| catalog ID | string | Lowercase letters, digits and hyphens |
| board ID | string | A board's ID: a catalog ID, or the ID of a board in the request's custom boards folder (its file name without `.json`) |
| display paths | object | How to name paths in what people read (see Display paths) |
| custom boards folder | absolute path | A folder with the host's own boards, one file each, named by board ID (lowercase letters, digits and hyphens) plus `.json`, such as a project's `boards/` folder: board definitions in the catalog's format, with the FPGA as `fpga_id`, a catalog FPGA. See Board specification |
| board definition | object | A board in Logix Catalog's format: its `name` for people, its FPGA as `fpga_id`, its `variants` (a list of variants, each with its selector, the first being the default), its optional `requires` (what every design for the board must do; see requirement), its optional `resources` (see resource), its optional `ai_hints` (see AI hints, under Board specification) and, in `get_catalog` results, its `dimensions`. Every board has the two standard dimensions, `connection` then `memory`, with values the engine defines: connection `usb` (the board's own USB port, through the programmer chip on the board), `bootloader` (its USB port in bootloader mode), the external JTAG adapters `ft2232h`, `ft232h`, `cmsis-dap` and `usb-blaster`, or `unspecified` (not known; shown as "USB"); memory `flash` (kept at power-off) or `ram` (lost at power-off). `dimensions` lists each with the values the board's variants use, in the engine's order, for showing the choices: a dimension has an `id`, a `label` for people (such as "Memory") and its `values`, each with an `id` (such as `ram`), a `label` (such as "RAM") and `help` text. It is derived by the engine, so inputs may leave it out (it is ignored). A dimension with one value is a fact about the board rather than a choice. Versions of a board with any signal on a different pin are different boards, and a board sold in several FPGA sizes is one board per size |
| selector | object | A value of each standard dimension, `connection` and `memory`, such as `{"connection": "usb", "memory": "flash"}`. Each variant has one, which says where it sits among the board's choices, and requests pick a variant with one (`board_variant`). Both fields are required, with the values the engine defines (see board definition) |
| variant | object | One way to program a board, in a board definition's `variants`: its `selector`, and how to program the board that way. It names the programmer to run, such as `openfpgaloader`, and gives the full argument template for it, with variables such as `${VID}`, `${PID}`, `${BUS}`, `${DEV}`, `${SERIAL_NUM}`, `${USB_PATH}` (the device's USB port path, such as `1-2.3`, as dfu-util's `-p` takes it) and `${BITSTREAM}`, and the USB filter that finds the device: `vid`, `pid`, an optional `product_regex`, a regular expression the device's product name must match, for boards that share USB IDs, an optional `serial_regex`, a regular expression the device's serial number must match, for boards that share USB IDs and product names but whose serial numbers tell them apart, and an optional `release`, the device's release number (USB `bcdDevice`, four lowercase hex digits, such as `0500`), for boards that share USB IDs but whose USB chips differ, such as a board debugger that acts like an FTDI FT2232C/D (`0500`) rather than an FT2232H (`0700`). The engine maps the programmer name to its executable and the package that provides it, so there are no separate programmer definitions. The supported programmers are `openfpgaloader`, `iceprog`, `dfu-util` and `icesprog`, all from the `logix-core` package. Catalog variants also have `tested` and optional `user_notes` (see Catalog contents under the get_catalog tool); custom boards take the same fields, `maintainer_notes` included. No two variants of a board have the same selector. Variants differ only in how the board is programmed: they all have the board's FPGA and the same pin file (every LED, button and clock on the same pin), so the same project works with each |
| resource | object | What a board wires to FPGA pins, in a board definition's optional `resources`, a map from name to resource: for creating designs and pin files for the board, such as a blinky; builds never use them. The name is the design's port name, a Verilog identifier: one pin gives a plain port (`led`), several a vector (`leds[7:0]`), bit 0 first. The order of resources in the map means nothing to tools; for easier reading, results list them by type, in this order: `clock`, `leds`, `rgb_led`, `led_matrix`, `buttons`, `switches`, `uart`, `spi_flash`, `sd_card`, `usb_direct`, `pmod`, `header`, `unclassified`, each type in the board file's order (so the same in every frontend, whatever the file's order). `type` says which fields it has: `clock` (`pin`, `mhz`), `leds`, `buttons` and `switches` (`pins`, `active`), `rgb_led` (`red`, `green`, `blue`, `active`), `led_matrix` (`leds`, a pin per LED, and `colors`, a pin per color, `red`, `green`, `blue`: an LED lights when its pin and a color's pin are both active; `active`), `uart` (`tx`, the FPGA's output, `rx`, optional `rts`, `cts`, and `usb_interface`, the USB interface of the board's adapter that is its serial port, so the engine finds the right one), `spi_flash` (an SPI flash memory, usually the one the FPGA loads its design from: `cs`, `mosi` and `miso`, as the FPGA sees them, optional `clk`, left out when the flash's clock is the FPGA's configuration clock pin, which a design reaches only through the FPGA's own primitive, ECP5's `USRMCLK` or Xilinx 7-series' `STARTUPE2`, and optional `wp` and `hold`), `sd_card` (an SD or microSD card slot, its lines by their SD names: `clk`, `cmd`, `dat0`, `dat3`, optional `dat1` and `dat2`, left out when the board doesn't wire them, and optional `detect`, the slot's switch that tells whether a card is in, with `detect_active`, its level with a card in; in SPI mode `dat3` is CS, `cmd` MOSI and `dat0` MISO), `usb_direct` (a USB port wired straight to FPGA pins, so the design itself speaks USB, a full-speed device made by a USB core in the design; not the USB of a programmer or serial bridge chip, which a variant's `usb` filter and a `uart` describe: `dp` and `dn`, the connector's D+ and D- lines, and optional `pull_up`, the pin that switches the 1.5 kOhm pull-up on D+, which makes the computer see a device, left out when the pull-up is fixed, with `pull_up_active`, the level that attaches the device, required with `pull_up` and only with it), `pmod` (`pins`, its 8 signal pins in header order, 1 to 4 then 7 to 10), `header` (`positions`: each position's ID, as the board or its schematic marks it, mapped to one of `{"pin": …}`, `{"power": …}` (`GND`, `VIN` or a voltage such as `3.3V`), `{"net": …}`, `{"unconnected": true}` or `{"unknown": true}`; optional `grid`, the arrangement as rows of IDs; a header is never a design port), and `unclassified` (`pins`: every FPGA pin the board wires to something no other resource describes; none when every pin is in another resource, the board still being completely described). `active` is `high` or `low`; left out, it's unknown. LEDs (`leds`, `rgb_led`, `led_matrix`) may have `ultra_bright: true`: so bright at full drive that they're hard on the eyes, so designs should dim them, such as with PWM at a low duty. Every resource may have `io_standard` (one common name for every family, such as `LVCMOS33`; not used on iCE40), `source` (where its facts come from: `kind`, one of `hardware`, `schematic`, `maker`, `litex`, `amaranth` or `user`, and `ref`) `requires` (what must be done for it to work, such as a jumper a clock needs; see requirement), `user_notes` (warnings for people) and `ai_hints` (see AI hints, under Board specification). Resources may share pins (an LED on a PMOD pin); within one, pins are unique. A board lists what is known: a type it doesn't list is unknown, unless it has an `unclassified` resource, which lists all its wired pins. Later catalog releases may add types: the engine leaves a catalog board's resources of a type it doesn't know out of its results (and logs them), so an older engine keeps reading a newer catalog; in a custom board, an unknown type is a problem, most likely a typo. Example: `"clk": {"type": "clock", "pin": "35", "mhz": 12}`. The full format is Logix Catalog's [docs/model.md](https://github.com/openlogix/logix-catalog/blob/main/docs/model.md) |
| requirement | object | What must be done for a board, or a resource, to work, in its optional `requires` list, by `type`: `drive`, pins a design must drive to a level, as a port of its own (`name`, a port name unique on the board among resources and drives; `pins`, bit 0 first; `level`, `high` or `low`; optional `io_standard`, `why` for people and `source`), or `setup`, something a person must do to the hardware (`text`, what to do, and optional `source`). A board's requirements apply to every design for it, a resource's to designs that use it. Designs generated for a board include its drives, leave out resources that need a setup, so they work on the board as shipped, and include the drives of the resources they use. Example: `{"type": "drive", "name": "wifi_gpio0", "pins": ["L2"], "level": "high", "why": "GPIO0 of the board's ESP32: held low, it resets the board."}` |
| board variant | object | In requests: some or all of a selector's values, such as `{"connection": "ft232h", "memory": "ram"}` or just `{"memory": "ram"}`. The board's first variant with these values is used, so a host can keep only the values the user chose, and `{}` means the first variant, the default. Omitted means the default too. Values no variant has are a request error that lists the board's selectors. Results that depend on the variant, such as `build`'s `board_variant`, give the full selector used |
| FPGA definition | object | An FPGA entry in the catalog format: its `family`, the name on the chip (`ice40`, `ecp5`, `gw1n`, `gw2a`, `gw5a`, `artix7`, `spartan7` or `zynq7000`; the catalog file's name, `fpgas/<family>.json`), `part_number`, `size`, and the toolchain parameters: `nextpnr_device` for every family; `nextpnr_package` for iCE40 and ECP5; `nextpnr_speed`, the speed grade, for ECP5 only; for Gowin only, `packer_device` (the device `gowin_pack` uses) and, when needed, `nextpnr_family` (the die nextpnr uses). What the family implies, such as yosys's Gowin family or the Project X-Ray database folder, isn't repeated. Each family is built by one toolchain (`ice40`, `ecp5`, `gowin` or `openxc7`; `get_catalog` `families` gives it). ECP5, Gowin and Xilinx FPGAs may have a `jtag_idcode`, such as `0x0362d093`, the ID code openFPGALoader's `--detect` reports, which `program_board` checks before writing (see program_board). It identifies the chip, not the size a board uses it as. A field that doesn't belong to the family's toolchain is a request error |
| catalog query | object | Selects entries from one catalog section. It has `fetch`, a boolean that defaults to false, and `ids`, an optional list of catalog IDs. When `fetch` is true, the section is returned with only the listed IDs, or with all its entries when `ids` is omitted, which for boards and FPGAs is long: more than most AI agents' clients accept. `brief`, a boolean that defaults to false, lists the section's entries in a line each instead, in `board_list` or `fpga_list` (Table 15), to choose from; it needs no `fetch`, `ids` narrows it, and the families have no brief form (they're returned in full). An ID that isn't in the section is a request error, which names similar IDs |
| date tag | string | `yyyy-mm-dd` |
| USB ID | string | A 16-bit USB vendor or product ID, written as exactly four lowercase hexadecimal digits, such as `1d50`. Inputs are matched without regard to case |
| text | string | A single line of Unicode text, with no line breaks or other control characters |
| multiline text | string | Unicode text that may span several lines. Lines are separated by `\n` (LF only) on every platform, with no trailing newline. The only control characters allowed are `\n` and tab. The engine converts tool output to this form, including CRLF line endings, and strips terminal color codes |
| boolean | boolean | true or false |
| enum | string | One of the values listed in the field's description |
| list of X | array | Items of type X |
| map of X | object | Keys are catalog IDs or names, and values are of type X |
| error, diagnostic, action, device, resource, testbench result, command | object | See error fields in Table 3, diagnostic fields in Table 4, action codes in Table 5, device fields in Table 13 (list_devices), resource fields in Table 7 (build), testbench result fields in Table 27 (test), and command fields in Table 30 (Commands) |

### Folders

Operations that work on a design take these fields. Paths are absolute unless noted.

**Table 2.** Folder fields

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `source_folder` | absolute path | Yes | The source folder |
| `source_files` | list of relative paths | Yes | HDL files to use, relative to the source folder |
| `constraint_file` | relative path | Depends on the operation | Constraint file, relative to the source folder |
| `build_folder` | build folder path | Yes | The build folder, as an absolute path. It may or may not be inside the source folder, but it can't be the source folder itself |

**Build folders are disposable.** A host or a person can delete a build folder whenever no operation is using it, and no data is lost: it holds only generated files, and the next operation that writes to it creates it again, with the same result. Until the next build, `program_board` returns a request error that says to build first. The only exceptions are files that a host or a person puts there. The full rule is in docs/requirements.md, Interaction with the file system.

### Display paths

Every tool that reports files (`lint`, `test`, `simulate`, `format`, `diagram`, `build`, `program_board`, `list_devices`, `install_driver`, `uninstall_driver` and `get_catalog`) takes an optional `display_paths`, which says how to name paths in what people read. A host that gives the engine copies of the user's files, such as unsaved editor text in a scratch folder, uses it so messages name the files the user knows.

```json
"display_paths": {
  "files": [{"path": "/home/you/.myide/scratch/7/custom-boards.json", "as": "/home/you/blinky/custom-boards.json"}],
  "folders": [{"path": "/home/you/.myide/scratch/7", "as": ""}]
}
```

**Table 2a.** Display paths fields

| Field | Type | Description |
| --- | --- | --- |
| `files` | list of objects | Files named as a whole, each with `path` (absolute path) and `as` (text): a path to this file reads as `as`. Optional |
| `folders` | list of objects | Folders, each with `path` (absolute path) and `as` (text): a path inside the folder keeps its part below the folder, after `as` and `/`, or alone when `as` is empty, so `""` gives names relative to the folder. The folder itself reads as `as`, or `.` when `as` is empty. Optional |

- **Which entry.** File entries come first, then folder entries; within each list, the first that matches wins. A folder matches by whole path parts: `/a/b` matches `/a/b/x.v`, never `/a/bc/x.v`.
- **Real locations.** Paths are compared by where they really are, not by how they're spelled: through symbolic links (such as `/tmp` and `/private/tmp` on macOS), and as the same file on disk, so a case-insensitive volume's spellings match. A file that doesn't exist is compared by its path's parts.
- **Where.** Diagnostics (`file`, and paths in `text`), error `message` and `details`, testbench `output`, the live tool output (`text` and `original_text`) and the source places in `diagram`'s model and page. In text, the engine finds paths it knows, as the request or a tool spelled them, and names them by the same rules.
- **Never.** Command lines (`commands`, and `command` lines in the live output), which must stay rerunnable, and fields that are paths, such as `bitstream`, `page_file` and `waveform_file`.
- **No match.** A path that matches no entry, or any path when the request has no `display_paths`, is shown as the request gave it: source files relative to the source folder, custom board file as its absolute path. A path the request never gave, such as a toolchain file a tool mentions, is shown as the tool printed it.
- **A path in an entry that isn't absolute** is a request error.

### Board specification

The `board` field is a board ID: a catalog ID, such as `"icestick"`, or the ID of one of the host's own boards. [Custom boards](custom-boards.md) explains them step by step, for people and AI agents. Every tool that deals with boards (`build`, `lint`, `test`, `simulate`, `diagram`, `program_board`, `list_devices`, `install_driver`, `uninstall_driver`, `get_catalog`, `compare_boards`, `get_board_pins`, `list_ports`, `edit_constraint_file`, `list_nets`, `check_debug_file`, `get_wizards`, `run_wizard` and `update_wizard_code`) takes the same optional `custom_boards_folder`, the absolute path of a folder with the host's own boards, which is independent of the board a request selects:

- **Format.** The folder holds one file per board, in [Logix Catalog](https://www.openlogix.org/logix-catalog/model/)'s format, named by the board's ID: `my-tang-nano-9k.json` is the board `my-tang-nano-9k`. The engine reads every `*.json` file in the folder and ignores other files; an empty folder means no boards. Each file has `name`, the FPGA as `fpga_id` (a catalog ID: the catalog has every FPGA the toolchain supports, so custom boards add boards, never FPGAs), its `variants`, written out in full, with their USB filters, and optional `resources`. It's exactly a Logix Catalog board file, so a board copies between the catalog and a project as a file, name and all; one from `get_catalog` needs its variants' `usb` filters added, which `get_catalog` leaves out. `dimensions` are ignored.
- **Schema.** The format has a JSON Schema, which Logix Catalog owns, at `https://www.openlogix.org/schemas/logix-board-v1.json` (`boards_schema` in `get_engine_info`). Every catalog board file names it. A file may name it with a `"$schema"` key, so editors that read JSON Schemas, such as VS Code, JetBrains IDEs, Zed or Neovim, check the file and complete its fields as it's written. The key is optional; when it's there, its value must be the schema the engine reads, or the file has a problem at that line. The engine checks more than the schema can, such as that `fpga_id` is a catalog FPGA. The schema only gains optional fields; a breaking change gets a new address (`-v2`).

  ```json
  {
    "$schema": "https://www.openlogix.org/schemas/logix-board-v1.json",
    "name": "My Tang Nano 9K",
    "fpga_id": "gw1nr-lv9qn88pc6-i5",
    "variants": [
      {
        "selector": {"connection": "usb", "memory": "flash"},
        "programmer": "openfpgaloader",
        "args": "--force-terminal-mode --verify -b tangnano9k -f --busdev-num ${BUS}:${DEV} ${BITSTREAM}",
        "usb": {"vid": "0403", "pid": "6010", "product_regex": "^JTAG Debugger$", "release": "0500"},
        "tested": true
      }
    ],
    "resources": {
      "clk": {"type": "clock", "pin": "52", "mhz": 27, "io_standard": "LVCMOS33"}
    }
  }
  ```
- **Replacing catalog boards.** A custom board with a catalog board's ID replaces that catalog board for the request: for building, matching devices and listing.
- **Problems at file, line and column.** The engine reads the folder the request names, and nothing else. Every tool checks every file in it, so a problem in any is a request error in every tool, whichever board the request selects. Its `diagnostics` give each problem at file, line and column, as for source files: invalid JSON (with the parser's message), a field of the wrong type, a misspelled or missing field, a file name that isn't a board ID, an unknown FPGA ID, a `$schema` other than the board schema, a requirement's or resource's problems (a name that isn't a port name or is taken by another resource or drive, a pin twice in one resource, a PMOD without its 8 pins, a clock without a frequency, an I/O standard the FPGA family doesn't use), and in variants an invalid connection or memory value in the selector, a selector another variant has, a programmer, argument template, USB ID, release or regular expression. A definition problem points at the value, or for a missing field at the object it belongs in. Problems come all at once, by file name, then in file order: each board and each variant is checked on its own, so a problem in one never hides problems in another. Invalid JSON is the exception: it is one problem, the parser's, since nothing after it can be read. At most 10 problems are listed; when there are more, a last `info` diagnostic without a line says how many more. Diagnostics name each file by the folder as the request gave it, plus the file name, or as `display_paths` names it. Hosts can show them as markers in their editor.
- **One exception: `list_devices`.** Without a `build_folder`, it lists the devices anyway, matched against the catalog's boards only, and returns the error in `custom_boards_problem`, so a host's device scans (a "connected" label, a Serial Monitor) keep working while the user fixes the file.
- **Send the same folder to every tool.** The engine keeps nothing between requests. A build's board is kept in its build record. `program_board` looks up the build's board again in its request and refuses the upload only when the bitstream no longer fits it (see What counts as the same board below); changes to other boards never matter.

Tools that take a board also take an optional `board_variant`: some or all of the selector of one of the board's variants, such as `{"connection": "usb", "memory": "ram"}` or `{"memory": "ram"}`; the board's first variant with those values is used. The build record keeps the chosen board and variant for `program_board`.

**AI hints.** A board and each of its resources may have `ai_hints`: a list of short lines (each one line of at most 90 characters; an empty list is a problem, leave the field out) for AI agents, and people, writing designs for the board, with what the other fields can't express, such as an RGB LED on the iCE40 UltraPlus's RGB LED driver pins, which a design drives through `SB_RGBA_DRV`. They're advice to weigh, not instructions, since anyone can contribute to the catalog or write a custom board. They're always the last field of their board or resource, in board files and in results, and `get_catalog` returns them unchanged. The engine never reads them for builds or programming. Logix Catalog's `docs/model.md` (AI hints) says what goes in them.

**What counts as the same board.** Builds and uploads compare only what the bitstream depends on: the FPGA's settings for the build tools. Everything else about a board can change after a build without a rebuild.

| Board field | Compared | Why |
| --- | --- | --- |
| FPGA `family`, `nextpnr_device`, `nextpnr_package`, `nextpnr_speed`, `nextpnr_family`, `packer_device` | Yes | The build tools use them: a change makes another bitstream. `build` rebuilds, and `program_board` refuses an older build (build again) |
| Board ID and where the board comes from (the catalog or the custom boards folder) | No | A board identical to another, under any ID, builds the same bitstream. `program_board` uses the build's board ID only to look the board up again |
| Board `name` | No | A name for people |
| FPGA `part_number` and `size` | No | Names for people and messages |
| FPGA `jtag_idcode` | No | Used only when programming, to check the connected FPGA: `program_board` uses the current value |
| Variant: which one (`board_variant`), and its `programmer`, `args` and `usb` filter | No | They only say how the board is programmed: a build for another variant is up to date, and `program_board` programs with the current definition of the build's variant |
| Variant `tested` and `user_notes`, `dimensions`, `resources` and `ai_hints` | No | Information for people and for creating designs |

The other build inputs, such as the sources, the options, the toolchain and the engine version, still count as before (see build). `program_board` looks up the build's board ID and variant selector in its own request (its custom boards folder first, else the catalog) and programs with what it finds; a board or variant that is gone, or a different FPGA setting from the table, is a request error: build again.

### Results and errors

On success, a tool returns its output object as structured content. On failure, the MCP result is marked as an error, and its structured content is an error object, with the error fields in Table 3.

**Table 3.** Error fields

| Error field | Type | Description |
| --- | --- | --- |
| `category` | enum | One of `design`, `setup`, `request`, `tool`, `engine` or `cancelled` |
| `message` | text | Short message for end users |
| `details` | multiline text | Troubleshooting details, such as tool output |
| `diagnostics` | list of diagnostics | Problems with file and line, mainly for design errors. See diagnostic fields in Table 4 |
| `action` | action | Optional suggested action, with `code` (Table 5), `description` (what to do, in words that may be for an AI agent, such as which tool to call) and `for_people` (the same for a host to show to a person, after `message`: it names no tools or fields; since 2026-12-30) |
| `data` | object | Optional extra data, such as candidate devices, or `commands`, the programs a failed call ran, as in Commands. A failed build's error may have a `hint`, a sentence for AI agents that points to `get_artifacts` |

**Table 4.** Diagnostic fields

| Diagnostic field | Type | Description |
| --- | --- | --- |
| `file` | text | The file, when known: as the request named it (a source file relative to the source folder, a custom board file as the folder's absolute path plus its name), or as `display_paths` names it. Many tool messages have no location |
| `line` | integer | Line number, starting at 1, when known |
| `column` | integer | Optional column number, starting at 1 |
| `severity` | enum | `error`, `warning` or `info` |
| `text` | text | The problem, in words |
| `tool` | text | Optional name of the tool that reported it |
| `time_ns` | number | Optional. For a testbench failure, the simulation time it happened at, in nanoseconds, when known |

**Other problem lists.** Two tools check one text for a form, not files, so their `problems` aren't diagnostics: `edit_constraint_file`'s have `level` (`error`, `warning` or `info`) and `text`, each with the port it's about, and `check_debug_file`'s have `code`, `place` and `message` (Table 60a). A host needs a small reader for each of the three.

**Table 5.** Suggested action codes

| Action code | Meaning |
| --- | --- |
| `download_packages` | Required packages are missing or broken and weren't downloaded automatically, because auto-download is off or the download failed. The host downloads them by calling `check_updates` with `cached_config_ok` (the code keeps its name from the deprecated download_packages tool). It's also the action of an error that finds a package damaged after its download, such as a tool program missing: the engine then marks the package broken, so that call, or the next operation that needs it, downloads it again. When one package is at fault, `data.package` names it (such as `logix-core`), so a host can name it without reading the text |
| `connect_board` | No matching board is connected |
| `fix_device_permissions` | A device was found but cannot be opened. On Linux, `install_driver` adds the udev rule it needs, after asking the user; from `program_board`, the error's `data` has the device's `who` and `driver`, as for `install_drivers`. When Linux can't ask for the password, `data.terminal_commands` are the commands to run in a terminal instead, a line each |
| `install_drivers` | A driver required by the board is missing (Windows): `install_driver` installs it, after asking the user. From `program_board`, the error's `data` has the device's `who` and `driver`, as in Table 13, with the question to ask |
| `disconnect_devices` | Other connected devices have the board's USB IDs and its programmer can't tell them apart; disconnect them and retry |
| `confirm_same_ids` | `install_driver` (Windows): other connected devices have the same USB IDs and would get the driver too. Ask the user with the error's `data.consent` (as `driver`'s questions in Table 13), then they unplug them, or retry with `allow_same_ids` |
| `choose_debug_uart` | `build` with `debug_file`: the design has ports on the debugger's UART pins (`data.ports` names them, `data.pins` gives each one's pin, `data.roles` each one's role on the UART, `TX` or `RX` (since 2026-12-06), and `data.tx` and `data.rx` give the UART's pins), which version 1 can't share. Ask the user to remove those ports from the design, or to choose another UART for the debugger, `tx` and `rx` pins in the debug file's `uplink` (such as a USB serial adapter's) |
| `fix_debug_file` | `build` with `debug_file`: one of the debug file's settings is wrong, such as an `uplink` whose `tx` and `rx` are the same pin, a `clock` that isn't in the design, or a net the debugger can't watch or drive. `data.setting` says which: `uplink` (the UART and its baud), `clock` (the clock and `clock_mhz`), `nets` (the nets in `watch` and `drive`) or `test_point` (the test points' nets and pins, since 2026-12-05). Let the user fix that setting, such as in the host's debug settings, open where the problem is. Errors in the design itself, such as a Verilog error, have no action |
| `fix_clocks` | `build` with `check_clocks`: a clock is too slow, needs a target speed, or isn't in the design. `data.build` is the whole build result (Table 7), whose `clocks_summary` and `unused_clocks` say which |
| `fix_warnings` | `build` with `warnings_as_errors`: the build has warnings, which are in `diagnostics`. `data.build` is the whole build result (Table 7) |

### Presentation

The engine reports facts as plain data and leaves presentation to the host. It sends no colors or terminal codes, and strips them from tool output. Tool lines reach the host as the tool printed them, with a few exceptions in the live output only: the engine leaves out empty and blank lines (such as a progress bar's eraser) and lines it knows to be harmless noise (such as warnings about optional speedups a tool doesn't have), removes noise around a message (such as nextpnr's `Info: ` prefix) without changing what it says, and may add a line of its own after a tool's line to explain it. Which lines are affected can change in any version; results and diagnostics are never affected. Otherwise it labels what things are, such as diagnostics with a severity and progress phases with a message, so each host can style, filter and summarize them in its own way.

### Live tool output

A host that wants to show the tools' output as it happens, such as in a console, adds `"logix/output": true` to the `_meta` of its tool call. The engine then sends each line the tools print as a `logix/output` notification while the tool runs, and all of them before the tool result. The stream is flat and in order: an operation that runs several tools, such as `build`, sends each tool's command line followed by that tool's lines, then the next tool's. Without the flag it sends none, so other MCP clients and AI agents never get them. MCP's own logging notifications aren't used, since MCP 2026-07-28 deprecates them.

**Table 22.** logix/output notification fields

| Field | Type | Description |
| --- | --- | --- |
| `request_id` | number or string | The JSON-RPC ID of the tool call the line belongs to |
| `tool` | text | The tool that printed it, such as `yosys`, `nextpnr-ice40` or `openFPGALoader`, or `logix-engine` for the engine's own messages |
| `kind` | enum | `command` for the command line of a tool about to run, sent before its output, `output` for a line the tool printed, or `message` for a line from the engine itself, such as how `program_board` will program the board. Hosts should show unknown kinds like `output` |
| `level` | enum | `error`, `warning` or `info`, from how the tool marks the line, so hosts can color it |
| `text` | text | The line as the tool printed it, without terminal codes and without any noise the engine removed (see Presentation), with paths named as `display_paths` says. A progress bar redrawn with carriage returns gives one line per redraw |
| `original_text` | text | In `output` lines whose noise the engine removed: the line as the tool printed it. Omitted when `text` is the line as printed |
| `redraw` | boolean | In `output` lines: true when the tool prints over this line (a carriage return ended it, as progress bars do), so a console may replace it with the tool's next line, as a terminal does. False otherwise |
| `location` | object | Optional, in `output` lines: the place in one of the request's files that the line names, such as `main.v:12: ERROR: …` or `%Warning-WIDTH: rtl/uart.v:6:9: …`, so a console can make the line a link to it: `file` (named as diagnostics name files, `display_paths` applied, so a path with folders, such as `rtl/uart.v`, works), `line` (from 1) and `column` (from 1, when the line gives one). Only a file that is there, in the source folder or the custom boards folder, counts: a line about a toolchain file, such as an FPGA model, has none. The first place a line names |

Lines that the engine reads into diagnostics still come in the tool result too. The live lines are for showing, not for parsing: `location` says where a line points, so a host never reads paths out of the text.

**Verbose.** Tools that run other tools take an optional boolean `verbose`. It asks those tools to print more detail, which shows in the live output and the logs, and never changes the result. Each tool maps it to what its tools offer: `build` runs yosys and nextpnr without `-q`, `lint` runs Verilator without `--quiet`, `test` and `simulate` run iverilog with `-v`, `format` adds Verible's `--verbose`, `diagram` runs yosys without `-q`, and `program_board` adds openFPGALoader's `--verbose`, or iceprog's or dfu-util's `-v` (icesprog has no such option). A build that is up to date runs nothing, so it prints nothing extra.

### Commands

Results of the tools that run programs (`lint`, `test`, `simulate`, `format`, `diagram`, `build` and `program_board`) list the programs they ran in `commands`, in order, and so does `data.commands` in an error from them. It lets anyone run a step again without the engine, such as to report a bug to the tool's developers. A build that is up to date runs nothing, so its list is empty.

**Table 30.** Command fields

| Field | Type | Description |
| --- | --- | --- |
| `tool` | text | The program's name, such as `yosys` |
| `package` | text | The package it came from, its version and the core's tool, such as `logix-core 2026.11.10 (oss-cad-suite)`. Omitted for a program from elsewhere, such as a custom programmer command |
| `cwd` | absolute path | The folder it ran in |
| `args` | list of text | The program as an absolute path, then its arguments, exactly as passed |
| `shell` | text | One POSIX shell command line that runs it again the same way: in the same folder, with the same minimal environment, `PATH` (the package's `bin` folder, then `/usr/bin:/bin`), `HOME` and `TMPDIR` |

Example:

```json
{
  "tool": "verilator_bin",
  "package": "logix-core 2026.11.10 (oss-cad-suite)",
  "cwd": "/home/user/proj",
  "args": ["/home/user/.logix/ide/engine-data/packages/logix-core/2026-11-10/oss-cad-suite/bin/verilator_bin", "--lint-only", "--quiet", "main.v"],
  "shell": "cd /home/user/proj && env -i PATH=/home/user/.logix/ide/engine-data/packages/logix-core/2026-11-10/oss-cad-suite/bin:/usr/bin:/bin HOME=\"$HOME\" TMPDIR=\"$TMPDIR\" /home/user/.logix/ide/engine-data/packages/logix-core/2026-11-10/oss-cad-suite/bin/verilator_bin --lint-only --quiet main.v"
}
```

Files the engine generated for a step, such as lint's Verilator config in the engine folder's `tmp/` or a testbench's `.limit.v` in the build folder, are named by absolute path and stay where they are, so the line works as long as they do.

### Checked files

Results of the tools that check files (`lint`, `test`, `simulate`, `format`, `diagram` and `build`) list in `checked_files` the files the call read and checked: the listed files, then the files they include, as the engine finds them, then, for `build`, the constraint file. A design error from one of them has the same list in `data.checked_files`. They're named as diagnostics name files (relative to the source folder, or as `display_paths` says), so a host that shows problems on files can replace exactly those files' earlier problems with the call's, and leave the others: a pin file's problems stay after `test`, which never reads it, and a testbench's after `build`.

### Progress

A host that wants progress adds an MCP progress token to its request. The engine then sends progress notifications with a progress value, an optional total and an optional message, such as "Placing and routing".

Every operation that can take more than a second or two reports progress by phase:

- **Phase messages.** Each phase sends a message when it starts, such as "Downloading logix-core", "Synthesizing", "Placing and routing", "Packing bitstream", "Finding device", "Checking FPGA", "Writing flash" or "Verifying".
- **Percentages.** Within a phase, the engine also reports a percentage wherever the underlying tool or download prints one, such as package downloads and openFPGALoader writing and verifying flash. Phases without one send only their start message, and the host shows a spinner.
- **One increasing scale.** MCP requires the progress value to only increase within one operation. So when the operation starts, the engine decides its phases, including any package downloads it needs. It sets total to 100 times the number of phases and reports progress as 100 times the phase index plus the phase's percentage. A host can show an overall bar from progress and total, and the current phase's percentage as progress modulo 100.
- **Unparsed output.** When the engine can't read a tool's output, such as with a custom `programmer_command`, that phase sends only its start message.

### Packages

**Which releases.** The Logix Engine reads which release of each package to use from its remote config, the version folder `remote-config/logix-engine/<NNN>/` in its repo (`NNN` is the config version this engine reads, `004` today), from GitHub: `assign.jsonc` says which engine releases are on which channel, and the engine reads its channel's config file there, such as `prod-channel.jsonc` or `dev-channel.jsonc` (`prod-channel.jsonc` when its channel has none of its own). Its channel is `prod` when `assign.jsonc` lists this release under it, and `dev` otherwise; a locally built engine is always on `dev`. It reads the folder when a host calls `check_updates` (with `cached_config_ok`, only when its copy is more than 24 hours old), and before an operation only when it has no config to use yet, such as at a first start, and keeps a copy in the engine folder, which it uses offline. **Only `check_updates` switches releases:** when the config names a newer release, `check_updates` downloads it, the engine uses it from the next call, and the old one is deleted. Other tools never move to another release, so a host's results stay consistent between its calls; they only download or repair a package of the release in use. So a newer catalog or set of tools reaches an engine without a new engine release, when its host or AI agent calls `check_updates` (at start, as the server instructions ask, and on the user's request). A config that can't be read leaves the one in use; with none to use yet (a first start offline), a tool that needs packages returns a setup error. Two diagnostic settings change this on one computer only: `LOGIX_ENGINE_CHANNEL` picks the channel, and `LOGIX_ENGINE_DEV_REMOTE_CONFIG` names another version folder to read instead, a URL or a local folder, such as a pull request's version (see [Command line](command-line.md)).

Before running, every tool that uses packages checks that all of them are downloaded and intact, not only the ones it needs itself, so no call finds one package without the others (`get_catalog`'s families name files in logix-core, for example). The tools that use none, such as `get_engine_info`, the serial and debug session tools, `get_artifacts` and `clean_build`, skip it. It downloads missing packages and repairs broken ones itself. A package is broken when its receipt is missing or doesn't match the release the remote config names (its URL, platform and SHA-256), or when one of its tools fails to start. Download progress is sent as the operation's progress notifications, and cancelling the operation cancels the download. Two Logix Engine instances never download the same package at the same time.

The `--no-auto-download` command-line argument, described in [Command line](command-line.md), turns this off for offline or managed setups. A missing or broken package is then a setup error with `download_packages`, and so is a download that fails, such as when there's no network. To download, the host calls the check_updates tool, which works whether automatic download is on or off.

Download progress is one phase per package, such as "Downloading logix-core 2026.11.10". Its percentage covers the download (the first 60%) and then unpacking (the last 40%), the same split in every Open Logix program.

**Engine folder layout.** Hosts don't need to know it, but it helps when troubleshooting:

| Path in the engine folder | Contents |
| --- | --- |
| `remote-config/config.json` | The remote config in use: where it was read, when, and the release and SHA-256 of each package |
| `packages/<name>/<release tag>/` | A downloaded package, by its release tag (`yyyy-mm-dd`), such as `packages/logix-core/2026-11-10/`, with one folder per tool in the core (`oss-cad-suite/`, `openxc7/`, `verible/`, `elkjs/`, `logix-viewer/`, and `wdi-simple/` on Windows). Its receipt, `logix-download.json`, is written last; once a newer release is in place, the old one is deleted |
| `downloads/` | Partial downloads, deleted when a download ends |
| `locks/` | One lock file per package, held while downloading it |
| `logs/` | The engine's log session folders when it's at the top (see Logs in [Command line](command-line.md)). Under a host that gives `--log-folder`, the logs are in the host's folder instead |
| `diagram-layouts/` | The diagram's module layouts, reused when a module's drawing hasn't changed, the 500 used last kept. Safe to delete |
| `waveforms/` | The pages `open_waveform` writes when the request has no build folder, the 20 newest kept |
| `tmp/` | Small files the engine generates for the tools, such as the Verilator config that turns off warnings in the FPGA models. Safe to delete |

An interrupted download never leaves a package that looks downloaded, so the next call downloads it again.

## lint tool

Checks the design and, optionally, its testbenches with Verilator in lint-only mode. It is much faster than a build and finds likely mistakes that synthesis accepts, such as width mismatches. It writes nothing and needs no build folder.

The Logix Engine adds the FPGA's primitive models, so designs that use primitives such as `SB_IO`, `EHXPLLL`, `rPLL` or `PLLE2_BASE` lint cleanly, and it turns off warnings inside those models, since they aren't the user's to fix. Verilator treats warnings as failures, so `passed` is false when there are warnings too. `SYNTHESIZE` is defined (unless `synthesize` is false) and `LOGIX_SIM` is `0`. When `top_module` is omitted, every module that no other module uses is checked as a top module. The exact Verilator command is returned in `commands`.

**Problems are the result.** Lint's job is to find problems, so problems in the design are returned in `diagnostics` with `passed` set to false, not as a design error. The other errors in the list below still apply.

**Table 23.** lint tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | board ID | Yes | The target board. It selects the FPGA's primitive models |
| `board_variant` | board variant | No | The board's variant: the first with these values. Omitted means its first |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |
| `top_module` | text | No | Name of the top-level module. When omitted, Verilator checks every module that no other module uses |
| `source_folder`, `source_files` | See folder fields in Table 2 | Yes | The design files |
| `testbench_files` | list of relative paths | No | Testbenches to check too, relative to the source folder. Defaults to none. A file may be listed only once in `source_files` and `testbench_files` together |
| `defines` | map of text | No | Macro definitions, as in the build tool. `SYNTHESIZE` is defined unless `synthesize` is false, and `LOGIX_SIM` is defined as `0` |
| `synthesize` | boolean | No | Define `SYNTHESIZE`, so `` `ifdef SYNTHESIZE `` picks the code for synthesis, as in a build. False leaves it undefined, to check the simulation code instead. Defaults to true |
| `verbose` | boolean | No | Run Verilator without `--quiet`. Defaults to false |

**Table 24.** lint tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `passed` | boolean | True when Verilator found no errors and no warnings |
| `diagnostics` | list of diagnostics | The problems found, at file, line and column where known. A Verilator warning code, such as `WIDTHTRUNC`, ends the text in parentheses, since a `/* verilator lint_off WIDTHTRUNC */` comment names it. Problems in the primitive models keep their location in the text |
| `checked_files` | list of relative paths | The files lint read and checked: the design files, the testbenches and the files they include (see Checked files) |
| `commands` | list of commands | The programs this call ran, in order, so they can be run again without the Logix Engine. See Commands |

**Errors:** setup errors with `download_packages`. Request errors, such as an unknown board, a missing file or an included file outside the source folder. Tool failures, when Verilator fails without reporting a problem. Engine errors and cancellation.

**Includes.** The source file rules in Table 8 (build tool) apply. Verilator and Icarus Verilog don't look for an included file in the including file's folder as yosys does, so the engine passes the folder of every listed and included file as an include folder. An include is then found in the source folder first, then in those folders. Hosts don't deal with the toolchain's own files, such as the primitive models and black boxes for each FPGA family: the Logix Engine adds the right ones for the board's FPGA in lint, test, simulate and build, and doesn't expose toolchain files to hosts, except where a tool says so, such as `language_server` in get_engine_info for running Verible's language server. Source files and includes are only the user's own files.

**Example**

Input:

```json
{
  "board": "icesugar-1-5",
  "top_module": "main",
  "source_folder": "/home/user/proj",
  "source_files": ["main.v", "uart.v"],
  "testbench_files": ["main_tb.v"]
}
```

Output:

```json
{
  "passed": false,
  "diagnostics": [
    {
      "file": "main.v", "line": 6, "column": 9, "severity": "warning",
      "text": "Operator ASSIGNDLY expects 4 bits on the Assign RHS, but Assign RHS's VARREF 'cnt' generates 8 bits. (WIDTHTRUNC)",
      "tool": "verilator"
    }
  ]
}
```

## test tool

Runs testbenches with Icarus Verilog. For each testbench in order, iverilog compiles the design files, the FPGA's primitive models and the testbench into the build folder, then vvp runs it and writes its waveform there. An input of an iCE40 primitive that the design leaves unconnected, such as a RAM's clock enable, has the default the model gives it, as on the FPGA (before 2026-12-26 it was `x`, and lint warned about it). Every testbench runs, even after one fails. By default the Logix Engine stops each testbench at its first failure, so a failing run ends fast; see Test and simulate modes.

Testbenches run in the source folder, so they read data files, such as with `$readmemh`, relative to it. `LOGIX_SIM` is `0` and `SYNTHESIZE` isn't defined, so designs can tell simulation from synthesis. The Logix Engine sees a failure as soon as the testbench prints it, so it can stop the run right away. The exact iverilog and vvp commands are returned in `commands`.

**Testbench rules:** see Writing testbenches. A testbench fails by calling `$error` or `$fatal`, or by printing an assertion failure line (see `diagnostics` in Table 27). It must not call `$dumpfile`, which is a design error at that line.

**Failures are the result.** A failing testbench is returned in `testbenches` with `passed` set to false, not as an error. Compile errors are a design error, since nothing could run.

**Table 25.** test tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | board ID | Yes | The target board. It selects the FPGA's primitive models |
| `board_variant` | board variant | No | The board's variant: the first with these values. Omitted means its first |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |
| `source_folder`, `source_files`, `build_folder` | See folder fields in Table 2 | Yes | The design files, without testbenches |
| `testbench_files` | list of relative paths | Yes | The testbenches to run, in order, relative to the source folder. At least one. A file may be listed only once in `source_files` and `testbench_files` together |
| `defines` | map of text | No | Macro definitions, as in the build tool. `LOGIX_SIM` is always defined as `0` |
| `stop_at_first_failure` | boolean | No | Stop each testbench at its first failure, so a failing run ends fast; its output and waveform then end there. False runs each testbench to the end, to see every failure. Defaults to true |
| `max_sim_time_ns` | integer | No | Stop each testbench when simulated time reaches this many nanoseconds. Defaults to no limit. See Runs that don't end |
| `timeout_seconds` | integer | No | Stop each testbench after this many seconds of real time. Defaults to 600; 0 means no limit |
| `verbose` | boolean | No | Run iverilog with `-v`. Defaults to false |

**Table 26.** test tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `passed` | boolean | True when every testbench passed |
| `testbenches` | list of testbench results | Each testbench's result, in the order given. See Table 27 |
| `checked_files` | list of relative paths | The files it read and checked: the design files, the testbenches and the files they include (see Checked files) |
| `commands` | list of commands | The programs this call ran, in order, so they can be run again without the engine. See Commands |

**Table 27.** Testbench result fields

| Field | Type | Description |
| --- | --- | --- |
| `file` | relative path | The testbench, relative to the source folder |
| `passed` | boolean | True when it ended itself with `$finish` (`ending` is `finished`) without `$fatal`, `$error` or an assertion failure line |
| `diagnostics` | list of diagnostics | Compile warnings, and the testbench's `$fatal`, `$error` and `$warning` messages at file and line. Assertion failure lines, as common testbench assertion macros print them, are errors too, at file and line when they give one, such as `ERROR at main_tb.v:52: ...` and `*** ASSERTION FAILED at main_tb.v:52: ...`; `*** ASSERTION FAILED in main_tb ...` has no location |
| `output` | multiline text | What the testbench printed, such as with `$display`. When it printed more than 400 lines, the first and last 200, with a line saying how many were left out between them. The whole output is in the build folder, in `<testbench>.output.txt`, which `get_artifacts` names |
| `waveform_file` | relative path | The waveform (`.vcd`), relative to the build folder, when the testbench wrote one with `$dumpvars` |
| `ending` | enum | How the run ended: `finished` (the testbench ended itself, with `$finish` or `$fatal`), `first_failure`, `sim_time_limit` or `timeout` (the engine stopped it; its output and waveform end there), or `no_finish` (it ran out of things to simulate without calling `$finish`, which usually means it stopped early by mistake) |
| `ending_text` | text | Optional. For people, when the engine stopped the run at a limit or it never called `$finish` (`ending` `timeout`, `sim_time_limit` or `no_finish`), naming the testbench: "main_tb.v was stopped because it ran too long. Does it end with $finish?", "main_tb.v was stopped at its simulation time limit. Does it end with $finish?" or "main_tb.v ended without calling $finish, which usually means it stopped early by mistake." Omitted for the other endings, whose diagnostics say what happened |
| `failure_count` | integer | How many failures the testbench reported. `diagnostics` lists the first 100, each with its time; a check that fails again at another time is another failure |

**Errors:** design errors for compile errors and `$dumpfile`. Setup errors with `download_packages`. Request errors, such as an unknown board, a missing file or a build folder that breaks the keyword rules. Tool failures, engine errors and cancellation.

**Build folder files.** For a testbench `rtl/uart_tb.v`, the build folder gets `rtl/uart_tb.out` (the compiled simulation) and `rtl/uart_tb.vcd` (the waveform): the testbench's path without its extension. Each run replaces them. Like a build, the first run writes the `.logix-build` marker, so `clean_build` can delete the folder.

**Example**

Input:

```json
{
  "board": "icesugar-1-5",
  "source_folder": "/home/user/proj",
  "source_files": ["main.v"],
  "testbench_files": ["main_tb.v"],
  "build_folder": "/home/user/proj/_build"
}
```

Output:

```json
{
  "passed": false,
  "testbenches": [
    {
      "file": "main_tb.v",
      "passed": false,
      "diagnostics": [
        { "file": "main_tb.v", "line": 10, "severity": "error", "text": "q is 3, expected 9", "tool": "vvp", "time_ns": 95 }
      ],
      "output": "ERROR: main_tb.v:10: q is 3, expected 9\n       Time: 95000  Scope: main_tb",
      "waveform_file": "main_tb.vcd",
      "ending": "first_failure",
      "failure_count": 1
    }
  ]
}
```

## simulate tool

Simulates one testbench and opens its waveform in Open Logix's waveform viewer (below). It compiles and runs the testbench as the test tool does, with the same commands, testbench rules and build folder files, except that `LOGIX_SIM` is defined as `1` and the testbench always runs to the end, so the whole waveform is there to look at. Then it writes the viewer's page next to the waveform and, unless `open` is false, opens it in a window of its own, in Logix Waveforms (see Logix Viewer), and returns.

**A failing testbench** is still simulated and shown, since its waveform is how the user finds the problem. `passed` is false. A testbench that writes no waveform, because it doesn't call `$dumpvars`, is a design error.

**Opening the viewer.** `open` set to false only writes the waveform and the waveform viewer's page, such as when no one is at the screen, or for a host that shows the page in a window of its own. When the window can't open, the simulation still succeeds, with `opened` false and `viewer_problem` saying why. `simulate`, `open_waveform` and `diagram` share these names: `open` (default true), `page_file`, `opened` and `viewer_problem` (until 2026-11-22, `simulate` and `open_waveform` had `open_viewer`, `viewer_file` and `viewer_opened`, and `diagram` didn't open by default). Opening the viewer needs a local frontend: a network adapter turns it off or refuses it for remote frontends, which view waveforms on their own.

**The waveform viewer.** Every simulation also writes Open Logix's own waveform viewer next to the waveform, `<testbench>.html` in the build folder (`page_file`; docs/requirements.md, Waveform viewer). It's one self-contained page with the waveform in it: it needs no network and nothing installed, opens in any web browser, and keeps working after the engine exits. It opens on the testbench's own signals in the order the testbench declares them, or on the view the user saved; a failing run opens at its first failure, with the check's message and its place in the testbench, and every failure is marked. A waveform larger than 50 MB is cut at a timestamp, and the page says so.

- **Views.** The signals shown (a bus's single bits too, by paths such as `main_tb.q[3]`, under a bus row saved with `expanded`), their order, formats and colors, which rows are drawn as an analog line (`analog`), blank rows and groups (a named row over the signals below it, which may be collapsed), the zoom, the cursor and the marker, and the clock whose cycles the time scale may count, are a view, kept in `view_file`, such as `main_tb.view` next to the testbench, a JSON file (one that isn't a JSON object counts as no view). Without `view_file`, the view is `<testbench>.view` in the build folder, kept until the build folder is cleaned. The page saves it after every change through its host: Logix Viewer writes exactly that file, unless `save_view` is false; a host with its own window saves it as it likes; in a browser with no host, the view isn't saved.
- **Hosts** with a window of their own show the page themselves, as they show the diagram's (with `open` false), and load it again after each simulation, with the view as it was. They offer the page contract, `window.logixHost` (see Logix Viewer; the one way for a host's own window, the user's decision, 2026-11-22): the page calls `writeDeclared("view", text)` after every change, the view's JSON as the `.view` file's text, for the host to save in `view_file`; `openSource(file, line)`, when the host lists it in `features`, when the user double-clicks a signal's name or wave (its declaration in the testbench, which its hover boxes also show) or clicks a failure's place, with `file` relative to the source folder; and `saveAs(name, mime, data)` for Save as image (SVG, or PNG at twice the size: the view as it shows, from the settings menu or a right-click on the time ruler), the SVG's text or the PNG as base64, for the host to save where the user chooses. In an iframe, the page posts the same to its parent instead, `{type: "logix-wave:view", view}`, `{type: "logix-wave:open-source", file, line}` and `{type: "logix-wave:save-file", name, mime, data}`, and takes `{type: "logix-wave:theme", theme}`. Both take `?theme=light|dark`. In a browser with no host, an image downloads and the view isn't saved.

**Table 28.** simulate tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | board ID | Yes | The target board. It selects the FPGA's primitive models |
| `board_variant` | board variant | No | The board's variant: the first with these values. Omitted means its first |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |
| `source_folder`, `source_files`, `build_folder` | See folder fields in Table 2 | Yes | The design files, without testbenches |
| `testbench_file` | relative path | Yes | The testbench to simulate, relative to the source folder |
| `open` | boolean | No | Open the waveform viewer's page (`page_file`) in a window of its own (Logix Waveforms), for the person at the screen. Defaults to true. False only writes it, such as for a host that shows the page itself |
| `view_file` | relative path | No | The waveform viewer's view, relative to the source folder, ending in `.view`, such as `main_tb.view`. Its folder must exist; the file may not. When omitted, `<testbench>.view` in the build folder. While there's none, the viewer opens its default view |
| `save_view` | boolean | No | Let Logix Waveforms save the person's view to `view_file` as they change it. Defaults to true. False opens the view and writes nothing |
| `max_sim_time_ns` | integer | No | Stop the testbench when simulated time reaches this many nanoseconds. Defaults to no limit |
| `timeout_seconds` | integer | No | Stop the testbench after this many seconds of real time. Defaults to no limit |
| `defines` | map of text | No | Macro definitions, as in the build tool. `LOGIX_SIM` is always defined as `1` |
| `verbose` | boolean | No | Run iverilog with `-v`. Defaults to false |

**Table 29.** simulate tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `passed` | boolean | As in the testbench results of the test tool: true when the testbench reached `$finish` without a failure |
| `diagnostics` | list of diagnostics | As in the testbench results of the test tool, in Table 27 |
| `output` | multiline text | What the testbench printed |
| `failure_count` | integer | How many failures the testbench reported, as in the test tool |
| `ending` | enum | How the run ended, as in the test tool. Never `first_failure` |
| `ending_text` | text | Optional. How it ended, for people, as in the test tool |
| `waveform_file` | relative path | The waveform (`.vcd`), relative to the build folder |
| `opened` | boolean | True if the waveform viewer's page opened in a window |
| `viewer_problem` | text | Optional. Why it didn't open, in plain words for the person at the screen, such as a missing library (on Linux, named from `ldd`), with what fixes it. Only when `open` was true and it didn't open. Agents pass it on to the person rather than showing the page's content another way. The engine logs it too |
| `page_file` | relative path | Open Logix's waveform viewer, a self-contained page with the waveform in it, relative to the build folder, such as `main_tb.html` |
| `checked_files` | list of relative paths | The files it read and checked: the design files, the testbench and the files they include (see Checked files) |
| `commands` | list of commands | The programs this call ran, in order, so they can be run again without the engine. See Commands |

**Errors:** design errors for compile errors, `$dumpfile` and a testbench without `$dumpvars`. Setup errors with `download_packages`, or when the page can't be written. Request errors, such as a missing file, a view file that isn't `.view`, or whose folder doesn't exist, or a build folder that breaks the keyword rules. Tool failures, engine errors and cancellation.

**Example**

Input:

```json
{
  "board": "icesugar-1-5",
  "source_folder": "/home/user/proj",
  "source_files": ["main.v"],
  "testbench_file": "main_tb.v",
  "build_folder": "/home/user/proj/_build",
  "view_file": "main_tb.view"
}
```

Output:

```json
{
  "passed": true,
  "diagnostics": [],
  "output": "main_tb passed\nmain_tb.v:12: $finish called at 95000 (1ps)",
  "failure_count": 0,
  "ending": "finished",
  "waveform_file": "main_tb.vcd",
  "opened": true,
  "page_file": "main_tb.html"
}
```

## Test and simulate modes

The same testbench serves two purposes: `test` is a batch check that should fail fast, and `simulate` produces a waveform the user can look at to find the problem. The testbench only states what is correct; the Logix Engine applies each mode's policy:

|  | `test` | `simulate` |
| --- | --- | --- |
| At the first failure | Stops the testbench, unless `stop_at_first_failure` is false | Lets it run to the end |
| Waveform | Kept, up to the failure | Complete |
| Finding the failure | Each failure's file, line and simulation time (`time_ns`) | The same, and the waveform viewer opens at the first failure, with its message and its place in the testbench |
| Limits | `timeout_seconds` (default 600) and `max_sim_time_ns` | The same, with no default |
| `passed` | False after any failure, or when stopped by a limit | The same |

### Runs that don't end

A testbench that never calls `$finish`, such as one with a free-running clock, or one stuck in a loop, would run forever. Two limits stop it, and a testbench stopped by either fails, with `ending` saying which:

- **`max_sim_time_ns`** stops it when simulated time passes the limit, so the result is the same on every computer. The engine compiles a small extra module, `<testbench>.limit.v` in the build folder, that ends the simulation at that time; Icarus runs it alongside the testbench without changes to the user's files. Its 1 ns time unit makes the waveform's time unit at most 1 ns.
- **`timeout_seconds`** stops it after that much real time. It also catches a loop that doesn't advance simulated time. `test` stops after 10 minutes unless told otherwise, so an AI agent or CI run can't hang; `simulate` has no default, since someone is watching.

A testbench that runs out of things to simulate without calling `$finish` ends with `no_finish` and fails too: it usually means it stopped early by mistake.

To stop a testbench, the engine asks vvp to exit, which writes out the waveform so far. Any tool the engine stops, such as when the host cancels, is asked to exit first and killed if it hasn't after two seconds.

## Writing testbenches

These are the Logix Engine's guidelines for testbenches. The engine defines the macro `LOGIX_SIM`: 0 in `test` and `lint`, 1 in `simulate`. Assertion failure lines count as failures.

1. **Report a failure with `$error`, then keep going.** Put the expected and actual values in the message. The engine reads `$error` with its file, line and simulation time, and decides whether to stop.
2. **Use `$fatal` only when going on makes no sense,** such as a missing data file. It stops the run in both modes, so `simulate`'s waveform ends there and the checks after it never run: with `$error`, `simulate` runs to the end and shows every failure, and `test` still stops at the first one.
3. **Don't check the mode.** No ``if (!`LOGIX_SIM) $fatal``: the engine stops `test` at the first failure and lets `simulate` run to the end.
4. **End with `$finish`.** A testbench that runs out of things to do without it fails, and one that never ends is stopped by a limit (Runs that don't end) and fails.
5. **Call `$dumpvars(0, <testbench module>)` at the start** to write a waveform, and **never call `$dumpfile`**: the engine decides where the waveform goes.
6. **Read data files relative to the source folder,** such as `$readmemh("data/rom.hex", rom)`. Testbenches run there.
7. **`SYNTHESIZE` isn't defined in `test` and `simulate`,** so `` `ifdef SYNTHESIZE `` / `` `else `` selects the simulation code.
8. **Name testbenches `<name>_tb.v` or `<name>_tb.sv`** and give them a `` `timescale ``. The engine doesn't need the names, since requests list the testbenches, but hosts that follow this naming find them that way.
9. **Files without a `` `timescale `` get 1 ns / 1 ps.** The engine compiles a one-line file, `<testbench>.timescale.v` in the build folder, right after the FPGA's models, so a delay in a design file that sets no time unit, such as a simulated clock in a Wizard's code, means the same on every FPGA family. A file's own `` `timescale `` still wins, and passes on to the files after it, as Verilog says.

**Example**

```verilog
`timescale 1ns/1ps

// Reports a failed check with the actual and expected values. Not fatal.
`define CHECK(actual, want) if ((actual) !== (want)) $error("%s is %0h, expected %0h", `"actual`", (actual), (want));

module counter_tb;
  reg clk = 0;
  wire [3:0] q;
  counter dut(.clk(clk), .q(q));
  always #5 clk = ~clk;

  initial begin
    $dumpvars(0, counter_tb);
    #95  `CHECK(q, 4'd9)
    #10  `CHECK(q, 4'd10)
    $display("End of simulation");
    $finish;
  end
endmodule
```

A failed check reports, for example, `q is a, expected b` at `counter_tb.v:15` with its time. Two Icarus Verilog pitfalls when writing such a macro: keep it on one line, since iverilog reports wrong line numbers after a macro continued over several lines, and don't use a parameter's name inside the message string, since iverilog replaces it there too.

## format tool

Formats Verilog and SystemVerilog files in place with Verible's formatter. Formatting changes only layout, such as indentation, spacing and line breaks, never meaning. The host lists the files; the Logix Engine doesn't search for them. To format text that isn't saved yet, such as an editor's buffer, a host writes it to a file in a scratch folder and formats it there, since requests never carry source text.

Each file is formatted on its own, in order, with the request's `verible_options`; the exact commands are returned in `commands`. A file is rewritten only when its layout changes. A file reached through a symbolic link is formatted where it really is, which must be inside the source folder, and the link stays. Code between `// verilog_format: off` and `// verilog_format: on` comments is left as is.

**Problems are the result.** A file Verible can't format, such as one with a syntax error, is left unchanged and listed as `failed`, with the problems in `diagnostics` and `passed` set to false, as in lint. The other files are still formatted. A statement too complex for Verible to lay out within its search limit fails the same way; its diagnostic suggests the option `--max_search_states=2000000` or `verilog_format: off` comments.

**Table 31.** format tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `source_folder` | absolute path | Yes | The folder with the files |
| `source_files` | list of relative paths | Yes | The files to format, relative to the source folder: `.v`, `.sv`, `.vh` or `.svh`. Each is rewritten in place, and may be listed only once |
| `indentation` | integer | No | The spaces a block is indented by, 1 to 16. Omitted means 2 (since 2026-12-30) |
| `line_length` | integer | No | The longest a line may be, 40 to 1000: longer lines are wrapped where possible, and short ones may be joined up to it. Omitted means 100. The code Wizards make has lines of up to 80, so give 80 to keep its layout (since 2026-12-30) |
| `verible_options` | list of text | No | Extra options for the formatter, for what the two fields don't cover, such as `["--port_declarations_alignment=align"]`; they win over the fields. Each must be one option, `--name` or `--name=value`, so it can't name a file. `--inplace`, which the engine always passes, and the options that read options from elsewhere (`--flagfile`, `--fromenv`, `--tryfromenv`) are refused. Defaults to none, which gives Verible's default style |
| `verbose` | boolean | No | Add Verible's `--verbose`. Defaults to false |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |

**Table 32.** format tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `passed` | boolean | True when every file is formatted now, whether it was rewritten or already formatted |
| `files` | list of objects | Each file, in the request's order, with its `file` as given and its `status`: `formatted` (rewritten), `unchanged` (already formatted) or `failed` (left unchanged; see `diagnostics`) |
| `diagnostics` | list of diagnostics | Why files failed, such as syntax errors at file, line and column |
| `checked_files` | list of relative paths | The files it checked, formatted or not: the request's `source_files` (see Checked files) |
| `commands` | list of commands | The programs this call ran, one per file. See Commands |

**Errors:** setup errors with `download_packages`, for the `logix-core` package. Request errors, such as a missing file, a file that isn't Verilog or SystemVerilog, a file outside the source folder or an option that isn't allowed. Tool failures, when Verible fails without reporting a problem, such as for an option it doesn't know. Engine errors and cancellation.

**Example**

Input:

```json
{
  "source_folder": "/home/user/proj",
  "source_files": ["main.v", "main_tb.v", "uart.v"]
}
```

Output:

```json
{
  "passed": false,
  "files": [
    { "file": "main.v", "status": "formatted" },
    { "file": "main_tb.v", "status": "unchanged" },
    { "file": "uart.v", "status": "failed" }
  ],
  "diagnostics": [
    {
      "file": "uart.v", "line": 12, "column": 6, "severity": "error",
      "text": "syntax error at token \"end\"", "tool": "verible"
    }
  ]
}
```

## find_name_uses tool

`find_name_uses` finds every use of a name of a design, for renaming it: a signal, port, parameter, module, instance, function or named block. A host gives the project's Verilog files and the place of any use of the name, such as the editor's cursor, or a port of the top module by its name, and gets every place to change. It writes no files and runs no FPGA tools.

It follows what the name means, not its text. Another module's signal of the same name isn't a use, while a port's uses include the connections to it (`.clk(...)`), wherever its module is used, and the paths of testbenches (`dut.count`). Both sides of every `` `ifdef `` are read, so code that is off is found too. With `constraint_file`, `debug_file` and `view_files`, the uses in those files are found as well: the ports in the pin file, and the paths in the debug file and the waveform views.

**Never half a rename.** A name whose uses can't all be told is a request error, with the reason for people: one that a macro (`` `define ``) uses in its text, one connected with `.*` or as `.clk` alone, one used outside a module (such as in an included file), or one in a module whose `begin` and `end` don't match. So are the names in the project's Wizards file, which a Wizard makes, the top module's own name, and a place with no name. Other errors in the code don't matter.

**Table 73.** find_name_uses tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `source_folder` | absolute path | Yes | The folder with the files |
| `source_files` | list of relative paths | Yes | All the project's Verilog and SystemVerilog files, testbenches and the Wizards file included. A use in a file left out isn't found. The files they include are read too |
| `file` | relative path | With `line` and `column` | The file with the place: one of the files given |
| `line`, `column` | integers | With `file` | The place, both starting at 1, the column in characters: anywhere in the name, or right after it |
| `port` | string | Without a place | Instead of a place, a port of the top module by its name, without a range, such as `led`: for a host that shows the ports, not the code, such as in a pin form. It needs `top_module` |
| `new_name` | string | No | The new name, to check it: `problem` says why it can't be used |
| `top_module` | string | No | The design's top module: its ports are the names in `constraint_file`, and its own name is refused |
| `constraint_file` | relative path | No | The pin file (`.pcf`, `.lpf`, `.cst` or `.xdc`). It needs `top_module` |
| `debug_file` | relative path | No | The debugger's file, `debug.toml` |
| `view_files` | list of relative paths | No | The testbenches' waveform views (`.view`) |
| `nets` | list of strings | No | Nets the host keeps by their paths from the top module, as `clocks_summary` names clocks, such as `["clk", "div1.tick"]`: the output's `nets` says what each becomes. It needs `top_module` and `new_name` |
| `wizards_file` | relative path | No | The project's Wizards file, one of `source_files`, whose modules' names are refused |

**Table 74.** find_name_uses tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | The name at the place |
| `kind` | string | What it names: `module`, `port` (a module's, or a function's argument), `parameter` (a localparam or an enum's value too), `signal`, `instance`, `function` (a task too), `block` or `type` |
| `module` | string | The module it's in; omitted for a module's own name |
| `uses` | list of objects | Every use, its declaration included, each with its `file`, `line` and `column`, the name's first character, both starting at 1. Sorted by file, then by place |
| `comments` | integer | How many comments of the Verilog files mention the name. They aren't uses, so a rename leaves them |
| `problem` | text | With `new_name`, why it can't be the new name, for people: it isn't a valid name, it's a word of the Verilog language, or the module already uses it. Omitted when it can |
| `nets` | list of strings | With `new_name` and the request's `nets`: each net's path after the rename, in the request's order. One the name isn't in stays as it is. `tick`, renamed to `pulse` in the module `divider`, makes `div1.tick` `div1.pulse`, in each instance of `divider` |

**Errors:** request errors only: a name that can't be renamed (above), a missing file or a file outside the source folder.

**Example**

Input:

```json
{
  "source_folder": "/home/user/proj",
  "source_files": ["main.v", "main_tb.v"],
  "file": "main.v", "line": 4, "column": 9,
  "new_name": "clock",
  "top_module": "main",
  "constraint_file": "pinout.pcf"
}
```

Output:

```json
{
  "name": "clk",
  "kind": "port",
  "module": "main",
  "uses": [
    { "file": "main.v", "line": 4, "column": 9 },
    { "file": "main.v", "line": 11, "column": 18 },
    { "file": "main_tb.v", "line": 9, "column": 14 },
    { "file": "pinout.pcf", "line": 2, "column": 8 }
  ],
  "comments": 1
}
```

## find_definition tool

`find_definition` finds where a name of a design is declared: a signal, port, parameter, module, instance, function or named block. A host gives the project's Verilog files and the place of any use of the name, such as the editor's cursor. It writes no files and runs no FPGA tools.

It reads names as `find_name_uses` does: a connection's port (`.clk(...)`) gives the port in its module, in its file, and a testbench's path (`dut.count`) the signal in the design. **Unfinished code is fine**, so it works while someone types: syntax errors don't matter, and neither does what stops a rename, such as a use in a macro. A port declared twice (`output led; reg led;`) gives the first. Its `declaration` and `comment` are what an editor shows when the mouse is over a name.

**Table 86.** find_definition tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `source_folder` | absolute path | Yes | The folder with the files |
| `source_files` | list of relative paths | Yes | All the project's Verilog and SystemVerilog files, testbenches included. The files they include are read too |
| `file` | relative path | Yes | The file with the place: one of the files given |
| `line`, `column` | integers | Yes | The place, both starting at 1, the column in characters: anywhere in the name, or right after it |

**Table 87.** find_definition tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | The name at the place |
| `kind` | string | What it names, as `find_name_uses` gives it |
| `module` | string | The module it's in; omitted for a module's own name |
| `file` | relative path | The file with the declaration |
| `line`, `column` | integers | The name's first character in its declaration, both starting at 1 |
| `declaration` | string | The declaration as the code has it, to show people, such as `localparam [4:0] LAST = LENGTH - 1`: on one line, without its comments and without the other names of a list (`wire a, b` gives `wire b` for `b`). A module's is its header, on its own lines; an instance's is its module and name, such as `uart sender` |
| `comment` | string | The declaration's comment, without its marks: the one after it on its line, or else the comment lines right above it. Omitted when it has none |

**Errors:** request errors only: a place with no name, a word of the Verilog language, a name the files don't declare (such as an FPGA primitive's), a name of a module defined more than once, a missing file or a file outside the source folder.

## diagram tool

Draws the design as schematic diagrams, one per module, **as written** (the user's decision, 2026-11-22): its other modules, the FPGA's own blocks and memories, and one block per signal the module's own code drives, a register (its clock first) or a block of logic, each named after its signal, its inputs labeled with the named signals its logic reads (the signal itself for a counter), with the wires between them. A value computed straight into another module's port, such as `.valid(a || b)`, is a block named after that port (`sender.valid`). The multiplexers, adders, comparators and bus splits yosys makes of the code aren't drawn: a module reads like its code, and lays out several times faster. Yosys reads the design as written, without synthesis, with `SYNTHESIZE` defined, and the engine draws every module itself: it lays them out with ELK (the Eclipse Layout Kernel, logix-core's `elkjs`, run in a JavaScript engine built into Logix Engine) and writes the SVGs. Nothing else is needed: no browser plugin, runtime or other program.

The diagram starts at `top_module`: the design's top module, or any module of the design files, drawn with its parameters' default values, or those in `parameters`. The modules it uses are drawn too, each once per set of parameters, down to `levels` levels below it (3 by default); deeper ones are in the model with a `note`, and a diagram that starts at one of them shows it. The drawing follows a few rules, so it reads like a hand-drawn schematic:

- **Labels instead of long wires.** A clock or a reset that goes to two or more places is drawn as labels with its name at each place, not as wires across the drawing. A fixed input, such as a PLL's `0`, is a short wire from a label with its value (decimal, or hex from 10 up), while an input left unconnected, whose value doesn't matter (yosys's `x`), is drawn with no wire at all: its port's `fixed` value in the model is "don't care", and its hover says so.
- **Plain names.** Blocks are named in plain words in the model and on hover (Register, Logic, PLL, I/O pin), FPGA blocks by their family's names. Above a block, only a name worth reading: a module's, a register's (the signal it holds) or a memory's, which its read and write ports share (hovering one lights up the others); names over 18 characters are cut with "…", and the layout makes room for them. An input read from a memory has the memory's name (`regs`), and one from a function call the function's (`start`), numbered when a block reads several (`regs (2)`); yosys's own names for them never show. A `case` statement stays logic: yosys would make a memory of a large one. Other boxes show a short sign inside, such as RD and WR for memory ports.
- **What isn't logic isn't drawn.** A memory's initialization isn't a block: the memory says where its initial contents are loaded.
- **Large modules.** A module with more than 1,500 blocks isn't drawn: its diagram would be unreadable. Modules over 150 blocks get a faster, simpler layout. A layout that fails or takes more than 60 seconds leaves only its module undrawn, with a `note`; the engine runs each layout in a process of its own, so a failure never stops the engine. The progress phase is "Preparing the diagram", or "Preparing the diagram (large)" when the modules drawn have more than 300 blocks in all; its percentage is the share of the blocks drawn, reported as each module is done, so a design of one large module reports none before the end.

Each call writes its page, `diagram-<top_module>.html` in the build folder (one per starting module, so each keeps its own window), and the build folder's `diagram/` folder again, deleting the old page and folder first, so a failed call never leaves an old diagram looking current:

- **`diagram-<top_module>.html`**, the page, such as `diagram-main.html`: every module, self-contained in one file, which any web browser opens, with no network. Double-click a module to open it (the path at the top goes back), Find (Ctrl+F, ⌘F on macOS) moves to a name in the module shown, right-click a block for Expand (a module) and Go to source (where the host opens sources), right-click anything with a name (a block, port, pin, label or wire) to copy it, and anywhere below the top module for Up, drag to pan, scroll to zoom (or +, − and F), and hover a block, port, wire, pin or label for its details. Its toolbar matches the waveform viewer's: the zoom group, Export (copy the shown part as an image, or save it as PNG or SVG, through the host's `window.logixHost` or, in a plain browser, as a download) and a help panel. Hosts can embed it (see Showing the diagram). Its Export also saves it as a web page to share: the same page, opening at the module and zoom shown.
- **`<module key>.svg`**, each module's drawing: no script, with a default style scoped to it (`svg.logix-diagram`) whose colors are CSS variables, such as `--logix-diagram-register` and `--logix-diagram-wire`, so a host can theme it without changing the file. Its elements carry data attributes for hosts that add their own interaction: `data-block` (a cell, by its yosys name), `data-port`, `data-pin`, `data-label`, `data-bits` (a wire's net bits) and `data-sj` (a bus split or join).
- **`diagram.json`**, the model: `top`, the top module's key, and `modules`, by key, each with `name`, `top`, `source` (its file and line), `svg_file`, `note`, `too_deep` (true when it wasn't drawn because it's more than `levels` below the top module), `blocks` (each cell, by its yosys name, or `$logix_reg$<signal>` and `$logix_logic$<signal>` for the blocks drawn as written, with `kind` (`logic`, `module` or `fpga`), `category`, `title`, `type`, `width`, `name`, `instance`, `module` (the key of the module it instantiates), `source`, `memory_init`, `fixed` inputs and `ports`, each with `direction`, `width`, `signal` and `by_label`), `labels`, `pins`, `signals` (by net bit, each with its `name` and `width`) and `clocks`. Source files are named as diagnostics name them.
- **`netlist.json`**, yosys's netlist, which the diagram is drawn from.

**Table 33.** diagram tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | board ID | Yes | The target board. Its FPGA family names the FPGA's own blocks and gives their ports' directions |
| `board_variant` | board variant | No | The board's variant. It doesn't change the diagram |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |
| `top_module` | text | Yes | The module the diagram starts at: the design's top module, such as `main`, or any module of the design files, such as `uart` |
| `levels` | number | No | How many levels of modules below `top_module` are drawn, such as 1 for it and the modules it uses. Defaults to 3 |
| `source_folder`, `source_files`, `build_folder` | See folder fields in Table 2 | Yes | The design files, without testbenches or included files. Paths with a double quote (`"`) are refused, since yosys reads them from a script |
| `defines` | map of text | No | Macro definitions, as in the build tool. `SYNTHESIZE` is always defined |
| `parameters` | map of text | No | Values for `top_module`'s own parameters, from name to a whole number as Verilog writes it, such as `{ "DIVISOR": "1000" }` or `{ "INIT": "8'hff" }`, in place of their defaults (since 2026-12-29). A parameter without a default needs one, or the module can't be drawn on its own. For a Wizard's module, `run_wizard`'s `instantiation_parameters` gives example values |
| `open` | boolean | No | Open the page in a window of its own (Logix Diagrams) when it's written, for the person at the screen; a later call for the same page reloads that window. Defaults to true. False only writes it, such as when no one is at the screen or for a host that shows the page in a window of its own |
| `verbose` | boolean | No | Run yosys without `-q`. Defaults to false |
| `display_paths` | display paths | No | How to name paths in what people read, including the diagram's source places. Omitted means as the request gave them (see Display paths) |

**Table 34.** diagram tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `page_file` | relative path | The page, relative to the build folder: `diagram-<top_module>.html`, such as `diagram-main.html` |
| `model_file` | relative path | The model, relative to the build folder: `diagram/diagram.json` |
| `modules` | list of objects | Every module, the top module first, each with `key` (its key in the model and the page, usually its name; a module used with different parameters gets one per version, such as `genrom` and `genrom-2`), `name`, `top`, `svg_file` (relative to the build folder; omitted when it wasn't drawn), `blocks` (how many its diagram has) and `note` (why it wasn't drawn) |
| `opened` | boolean | Whether the page opened in a window |
| `viewer_problem` | text | Optional. Why it didn't open, in plain words, such as a missing library. Only when `open` was true and it didn't open |
| `diagnostics` | list of diagnostics | Yosys warnings while reading the design, at file and line where known. Often empty |
| `checked_files` | list of relative paths | The files it read: the design files and the files they include (see Checked files) |
| `commands` | list of commands | The program this call ran: yosys. See Commands |

**Errors:** design errors, with diagnostics, for errors in the design, such as a syntax error, or a `top_module` that isn't in the files. Setup errors with `download_packages`, for the `logix-core` package. Request errors, such as a missing file or an unknown board. Tool failures, when yosys fails without reporting a problem. Engine errors and cancellation.

**Showing the diagram.** By default `diagram` opens the page in Logix Diagrams (see Logix Viewer) for the person at the screen; an AI agent can also give them `page_file`'s path to open; nothing needs to be generated or installed. A frontend shows the page in a web view, or embeds it in an iframe and talks to it with messages: `?theme=light` or `?theme=dark` in its address sets the theme (otherwise it follows the system), `#main/uart` opens a module, it posts `{"type": "logix-diagram:open-source", "file", "line"}` when the user clicks Go to source (the shown module's source; a double-click on a module opens it, and on any other block does nothing, since 2026-12-20; `file` is named as in diagnostics, so check it's a project file before opening it) and `{"type": "logix-diagram:module", "path"}` when the module shown changes, and it takes `{"type": "logix-diagram:theme", "theme"}`. A host that shows the page in a window of its own offers the page contract, `window.logixHost` (see Logix Viewer), instead: a block's place goes to its `openSource(file, line)`, Export's images to `saveAs`. A module deeper than `levels` shows why it isn't drawn, with Back (all that a web page saved by Export offers), and, in a host that lists `openDiagram`, Create diagram: the page then says that the diagram is being prepared, with Cancel, until the host loads the new page, or sends `{"type": "logix-diagram:prepared", "problem"}` when there won't be one (`problem`, optional, is a sentence for the user; none after a cancel). `?from=main` in the new page's address adds a link back to the diagram of `main`, which calls `openDiagram("main")`; a host may keep that page, so going back is at once. Before it asks, the page's address (`#main/uart`) is the module above the one asked for, so a kept page opens there. The page shows "Go to source" for the module and "Double-click to go to its source" on blocks only when it's hosted, either way.

**Example**

Input:

```json
{
  "board": "icesugar-1-5",
  "top_module": "main",
  "source_folder": "/home/user/proj",
  "source_files": ["main.v", "uart.v"],
  "build_folder": "/home/user/proj/_build"
}
```

Output:

```json
{
  "page_file": "diagram-main.html",
  "model_file": "diagram/diagram.json",
  "modules": [
    { "key": "main", "name": "main", "top": true, "svg_file": "diagram/main.svg", "blocks": 14 },
    { "key": "uart", "name": "uart", "top": false, "svg_file": "diagram/uart.svg", "blocks": 31 }
  ],
  "opened": true,
  "diagnostics": []
}
```

## build tool

Synthesizes the design, places and routes it, and generates the bitstream in the build folder. A build with no changes since the last one returns quickly with `up_to_date` set.

Each FPGA family is built by its toolchain's open source flow: yosys for synthesis, nextpnr for place and route, then the toolchain's bitstream tools (`ice40`: nextpnr-ice40 and icepack; `ecp5`: nextpnr-ecp5 and ecppack; `gowin`, for GW1N, GW2A and GW5A: nextpnr-himbaechel and gowin_pack; `openxc7`, for Artix-7, Spartan-7 and Zynq-7000: nextpnr-xilinx and the openXC7 tools). ECP5 and Xilinx bitstreams are compressed, which the FPGAs unpack by themselves, for faster uploads and starts from flash. The exact commands are returned in `commands`.

The constraint file must be in the family's format and have its extension (any case): `.pcf` for iCE40, `.lpf` for ECP5, `.cst` for Gowin, `.xdc` for Xilinx 7-series (`get_catalog` `families` gives each family's). Any other extension is a request error, since a misnamed file would otherwise build wrongly or fail with a puzzling parse error.

Xilinx builds use two of the core's tools, `oss-cad-suite` and `openxc7`. Two Xilinx builds of the same design differ only in the bitstream header, which holds the build date.

**Table 6.** build tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | board ID | Yes | The target board |
| `board_variant` | board variant | No | The board's variant: the first with these values. Omitted means its first |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |
| `top_module` | text | Yes | Name of the top-level module |
| `source_folder`, `source_files`, `constraint_file`, `build_folder` | See folder fields in Table 2 | Yes | The constraint file is required |
| `defines` | map of text | No | Verilog and SystemVerilog macro definitions, from name to value, such as `{ "USE_PLL": "", "WIDTH": "8" }`. Names follow Verilog identifier rules, and a bad name is a request error. An empty value defines the macro with no text, for use with `` `ifdef ``. The engine always passes each value explicitly, so every tool sees the same text, and passes them in name order, so the same request always gives the same tool commands. `SYNTHESIZE` is always defined |
| `verbose` | boolean | No | Let yosys and nextpnr print more detail, shown in the live output and the logs. Defaults to false. See Verbose under Live tool output |
| `lint` | boolean | No | Check the design with `lint` (Verilator) first, as an editor's Verify does, with the same board, files, top module and defines: it finds likely mistakes synthesis accepts and gives clearer errors. Its problems never stop the build, which alone decides success; they join the build's in `diagnostics` (see Lint first). Defaults to false |
| `debug_file` | relative path | No | A debug file (`debug.toml`), relative to the source folder: build a debug build, with the Logix debugger inserted to watch and drive the nets the file names (see Debugging a design on the board). Omitted means a normal build. A debug build whose design and debugger don't fit together is a design error saying which resource ran out and what the debugger takes; one whose design has ports on the debugger's UART pins is a design error naming them, with `choose_debug_uart`; one whose debug file has a wrong setting (its UART, its clock or a net) has `fix_debug_file`, naming the setting |
| `use_dsp` | boolean | No | Use the FPGA's DSP blocks, its built-in multipliers, for the design's multiplications, or, with false, make them from logic. Omitted means the FPGA's default, `dsp_default` in `get_catalog`'s `fpgas` (off on iCE40 UltraPlus, on for the others). Ignored for an FPGA without DSP blocks the tools can use, whose `dsp_default` is omitted. A design with more multiplications than DSP blocks is a design error that says so |
| `disable_compression` | boolean | No | Write a Xilinx bitstream whole instead of compressed. The live output says how large the bitstream is and, for ECP5 and Xilinx, whether it's compressed, such as "Bitstream: hardware.bit, 276,970 bytes, compressed."; a host that offers this should warn people while it's on, at the end of its output, as Logix IDE does. Bitstreams for Xilinx FPGAs are compressed, for faster uploads and starts from flash; this is for a board that fails to start with one. Temporary: once compression has proved itself on more boards, it is accepted and does nothing. Ignored for other FPGAs. Defaults to false |
| `check_clocks` | boolean | No | Check that the design's clocks are fast enough, and fail the build when they aren't (see Clock check). Defaults to false |
| `clocks` | map of objects | No | The clocks' targets, by the clock's `name` in `clocks_summary`, each with `mhz` (the target speed) and `margin_percent` (the safety margin, from 0 up), such as `{ "clk_pll": { "mhz": 48, "margin_percent": 20 } }`. Without `mhz`, the target is the speed the engine knows the clock has; without `margin_percent`, the margin is 20. Used in `clocks_summary` even without `check_clocks` |
| `warnings_as_errors` | boolean | No | Fail the build when it has a warning (see Warnings as errors). Defaults to false |
| `verbose_synthesis` | boolean | No | Let synthesis (yosys) print all it has to say, for the user to read, as `verbose` does for every tool. The build then always runs, even with no changes since the last one, so there's something to print. Defaults to false |
| `verbose_pnr` | boolean | No | The same for place and route (nextpnr). Defaults to false |

**Table 7.** build tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `bitstream` | relative path | Path of the bitstream, relative to the build folder |
| `board_variant` | selector | The variant the build is for, in full: the one `board_variant` picked. `program_board` programs it by default |
| `up_to_date` | boolean | True if nothing had to be rebuilt |
| `resources` | list of objects | Every resource the toolchain reports, sorted by name ignoring case, each with `name` (the toolchain's own, as nextpnr reports it, such as `ICESTORM_LC` or `SLICE_LUTX`: what people search for and quote), `description` (what it is in a few plain words, such as "Logic cell: a 4-input LUT, a flip-flop and carry logic"; left out for a name the engine doesn't describe yet), `used` and `available` (integers, as nextpnr reports them) `percent` (the share used, rounded to 0.1; `null` when it can't be computed or isn't valid: nothing available, or more used than available) and `display_percent` (the share for showing to people, the preferred way to show it: in whole percent, rounded up; "0%" is guaranteed only when none is used and "100%" only when all are used, "99%" at most before that; `null` when `percent` is). Many are unused, on Xilinx FPGAs most: show the used ones first |
| `resources_summary` | list of objects | The main resources in plain words, so frontends don't need each family's resource names: the family's main capacity measure first (`logic_cells` for iCE40, `luts` elsewhere), then `flip_flops`, `ram_blocks`, `spram_blocks` (the large single-port RAMs of the iCE40 UltraPlus), `multipliers`, `plls` and `io_pins` where the FPGA has them, each with `kind`, `label` (plain words, plural, such as "logic cells"), `used`, `available`, `percent` and `display_percent` (as in `resources`; `null` also when any of its resources' numbers isn't valid). Xilinx `ram_blocks` counts 36 Kbit blocks, two 18 Kbit RAMs or FIFOs as one. Gowin `multipliers` counts 18x18 ones, a 9x9 as half and a 36x36 as four. More kinds may be added |
| `clocks_summary` | list of objects | The design's clocks: each with `name` (for showing to people: the design's own name for it, the one nearest the top module, such as `CLK` for `CLK$SB_IO_IN_$glb_clk`), `net` (the clock net nextpnr reports), `max_mhz` (the maximum frequency it can run at, rounded to 0.01 MHz), `known_mhz` and `known_from` (the speed the engine knows it has and where it comes from: `board`, a clock of the board on the port's pin; `pll`, the FPGA's PLLs and clock dividers; `oscillator`, one in the FPGA, whose speed is the fastest it may run at (see Clock check); both omitted when it can't tell), `target_mhz` (the request's, else `known_mhz`; omitted with neither), `margin_percent`, `required_mhz` (the target with the margin, which `max_mhz` is compared with) and, with `check_clocks`, `result`: `ok`, `too_slow` or `speed_required`. nextpnr gives no speed for a clock with hardly any logic on it, so it isn't listed |
| `clock_check` | text | `off`, `passed`, `failed` (only in a design error's `data.build`) or `skipped` (asked for in a debug build, which is never checked) |
| `unused_clocks` | list of text | The clocks the request gives targets for that aren't in the design, such as one renamed since. With `check_clocks`, each fails the check |
| `report` | multiline text | The build's report for people, the preferred way to show its resource use to people, a line each: the main resource always, the others in `resources_summary` when used, then each clock, such as "The design uses 27 of 7680 logic cells (1%)." and "Clock clk: max 194.4 MHz.", with each `display_percent`, and with `check_clocks` each clock's target and result, such as "Clock pix_clk: max 50.2 MHz, target 48 MHz + 20% = 57.6 MHz. Too slow.". A share that isn't valid is left out. Show it as is (a console, a CLI's output); its wording can change in any version, so programs read the fields above, or `report_lines` to mark lines |
| `report_lines` | list of objects | The report's lines, for a host that marks some, such as in color: each with `text`, `level` (`info`; `error` for a clock that failed the clock check; `warning` for a clock too slow for its target when `check_clocks` is off, whose line then also gives the target) and, for a clock's line, `clock`, its name (since 2026-12-30) |
| `report_summary` | text | The report in one line, for a status bar: the main resource's share, such as "Uses 1% of logic cells." Empty when there's nothing to report |
| `warnings` | list of diagnostics | Warnings from the build's tools. See diagnostic fields in Table 4 |
| `checked_files` | list of relative paths | The files the build read and checked: the design files, the files they include and the constraint file (see Checked files) |
| `diagnostics` | list of diagnostics | Every problem the call found, each with its `tool`: with `lint`, lint's first, then the build's warnings without the ones lint already reported (see Lint first); without it, the same as `warnings` |
| `commands` | list of commands | The programs this call ran, in order, so they can be run again without the Logix Engine. See Commands |
| `debug` | object | Only for a debug build (`debug_file`): `debug_map` (the debug map's path, relative to the build folder: `debug_map.json`), `build_id` (8 hex digits, which the debugger on the board reports), `drive` and `watch` (the nets, as the debug map lists them), `test_point` (the test points, nets wired to FPGA pins, as the debug map lists them; omitted when none; since 2026-12-05) and `debugger` (its own share, synthesized alone, an estimate: `luts`, `flip_flops`, `luts_percent` and `flip_flops_percent` where the build reports the FPGA's totals, and `report`, a line for people, which the build's live output also gives as a `message` line) |

**Lint first.** With `lint` true, `build` runs `lint` first, then builds, as one call: one list of `commands` (Verilator first), the live output of both, and progress on one increasing scale ("Linting", then the build's phases). Lint fails for warnings too, so its result never stops the build. When both tools flag the same mistake, the build's problem is left out: one with the same severity at the same file and line as one of lint's (or, without a file, the same text). Each tool's own problems are all kept. A lint run that fails, such as a tool failure, adds one warning, "Lint couldn't check the design: …", and the build goes on. A failed build's design error has the same merged list in its `diagnostics`.

**Errors:** design errors, such as syntax errors or unknown pin names. Setup errors with `download_packages`. Request errors, such as an unknown board, a constraint file whose extension isn't the board's FPGA family's format, or a build folder that breaks the keyword rules. Tool failures, engine errors and cancellation. Without `check_clocks`, a slow clock is not an error; with it, a design error with the `fix_clocks` action. Warnings are errors only with `warnings_as_errors` (`fix_warnings`).

**Clock check.** nextpnr works out how fast each clock can run (`max_mhz`), and a design may still build when that's less than the clock's real speed: then it may not work, or fail only on some boards or on a warm day. With `check_clocks`, the build fails, as a design error with the `fix_clocks` action, unless every clock in `clocks_summary` has a target speed, reaches it with its margin, and every name in `clocks` is a clock of the design. The engine knows most speeds by itself: a board clock's from the board's data and the constraint file, and from there what the FPGA's PLLs and clock dividers make of it, by their settings in the design. An oscillator in the FPGA has only an approximate frequency, which differs from chip to chip and with the temperature, so its speed is the fastest it may run at, by the FPGA's datasheet, such as 14.4 MHz for an iCE40 UltraPlus's 12 MHz. Others, such as a clock made by a counter, need `mhz`. A failed check keeps the build's result: `data.build` holds it, as Table 7 describes, and the next build with other targets doesn't build again. `program_board` refuses a build that failed its check. Debug builds aren't checked, since the debugger slows the design's clocks down: `clock_check` is `skipped`, and the report says so.

**Clocks with no speed to reach.** A net that clocks registers may have no speed to reach, such as a ring that oscillates by itself to make noise. A design marks it with the Verilog attribute `logix_untimed_clock`, such as `(* logix_untimed_clock *) wire ring;`, and the build leaves it out of `clocks_summary`, the report and the clock check. Mark only such a net: a real clock that is marked isn't checked.

**Warnings as errors.** With `warnings_as_errors`, a build that has any warning in `diagnostics` fails, as a design error with the `fix_warnings` action: the build's own warnings and, with `lint`, lint's, so send `lint` too to have the design's likely mistakes count. The warnings keep their severity, `data.build` holds the build's result, and `program_board` refuses the build, as with the clock check. When both fail, the message says both, and the action is `fix_clocks`. Ignored for debug builds, whose sources have the debugger in them.

**Table 8.** build tool source file rules

| Topic | Rule |
| --- | --- |
| Include lookup | A Verilog `` `include `` is looked up first in the folder of the including file, then in `source_folder`. Included files don't need to be in `source_files` |
| Include location | Included files must be under `source_folder` and pass the same path checks as other source files. A file outside it is a request error |
| Unlisted modules | The engine doesn't search for modules. A module defined in a file that isn't in `source_files` is a design error that names the missing module |
| `up_to_date` | A build is up to date when the engine version, the toolchain packages, the board, the request's fields and the contents of every source, included and constraint file, and of every data file a source reads with `$readmemh` or `$readmemb` (relative to `source_folder`, where yosys runs), are the same as in the last successful build, and its bitstream is still there. Changing any of them makes the next build run again |
| Testbenches | The same rules apply to testbench files |

**Build record.** When a build succeeds, the engine writes a build record into the build folder. It holds the full board spec the build used and its checksum. The `program_board` tool reads it to get the board. A build that fails removes the old record, so `program_board` can't program a stale bitstream.

**Build folder files.** The engine creates the build folder if needed, and first writes a marker file, `.logix-build`, which tells the clean_build tool the folder is a build folder. A build makes `hardware.json` (synthesized netlist), `hardware.names.json` (the names of the design's nets before synthesis, for the clocks' names), the placed and routed design (`hardware.asc` for iCE40, `hardware.config` for ECP5, `hardware.pnr.json` for Gowin, `hardware.fasm` for Xilinx), `hardware.pnr` (nextpnr's report), for Xilinx `hardware.frames` (the configuration frames), the bitstream (`hardware.bin` for iCE40, `hardware.bit` for ECP5 and Xilinx, `hardware.fs` for Gowin), the tool logs `synth.log` and `pnr.log`, and the build record `build-record.json`, written last. Uploading with dfu-util also writes `hardware.dfu`, a copy of the bitstream with the DFU suffix dfu-util checks (any device's IDs and a CRC), and passes it as `${BITSTREAM}`, so the command in `commands` runs again as it is; the next build deletes it with the other outputs. These names are a fixed engine convention, the same for every build and host. Each build replaces the files the previous build made, such as the bitstream, intermediate files and reports. When a build has to run again, it deletes the previous build's outputs first, so a failed build never leaves an old bitstream that looks current. An up-to-date build keeps them. The engine never deletes files in the build folder that it didn't make, such as files put there by the host or the user.

**Example**

Input:

```json
{
  "board": "icesugar-1-5",
  "top_module": "main",
  "source_folder": "/home/user/proj",
  "source_files": ["main.v", "uart.v"],
  "constraint_file": "pinout.pcf",
  "build_folder": "/home/user/proj/_build"
}
```

Output (`resources` shortened to the used ones):

```json
{
  "bitstream": "hardware.bin",
  "board_variant": { "connection": "usb", "memory": "flash" },
  "up_to_date": false,
  "resources": [
    { "name": "ICESTORM_LC", "description": "Logic cell: a 4-input LUT, a flip-flop and carry logic", "used": 50, "available": 5280, "percent": 0.9, "display_percent": "1%" },
    { "name": "SB_GB", "description": "Global buffer, for clocks and other high-fanout signals", "used": 1, "available": 8, "percent": 12.5, "display_percent": "13%" },
    { "name": "SB_IO", "description": "I/O pin", "used": 3, "available": 39, "percent": 7.7, "display_percent": "8%" }
  ],
  "resources_summary": [
    { "kind": "logic_cells", "label": "logic cells", "used": 50, "available": 5280, "percent": 0.9, "display_percent": "1%" },
    { "kind": "ram_blocks", "label": "RAM blocks", "used": 0, "available": 30, "percent": 0.0, "display_percent": "0%" },
    { "kind": "spram_blocks", "label": "SPRAM blocks", "used": 0, "available": 4, "percent": 0.0, "display_percent": "0%" },
    { "kind": "multipliers", "label": "multipliers", "used": 0, "available": 8, "percent": 0.0, "display_percent": "0%" },
    { "kind": "plls", "label": "PLLs", "used": 0, "available": 1, "percent": 0.0, "display_percent": "0%" },
    { "kind": "io_pins", "label": "I/O pins", "used": 3, "available": 39, "percent": 7.7, "display_percent": "8%" }
  ],
  "clocks_summary": [{ "name": "clk", "net": "clk$SB_IO_IN_$glb_clk", "max_mhz": 89.77, "known_mhz": 12, "known_from": "board", "target_mhz": 12, "margin_percent": 20, "required_mhz": 14.4 }],
  "clock_check": "off",
  "unused_clocks": [],
  "report": "The design uses 50 of 5280 logic cells (1%).\nThe design uses 3 of 39 I/O pins (8%).\nClock clk: max 89.8 MHz.",
  "report_summary": "Uses 1% of logic cells.",
  "warnings": [
    { "file": "uart.v", "line": 13, "severity": "warning", "text": "Identifier `\\rx_done' is implicitly declared.", "tool": "yosys" }
  ],
  "diagnostics": [
    { "file": "uart.v", "line": 13, "severity": "warning", "text": "Identifier `\\rx_done' is implicitly declared.", "tool": "yosys" }
  ]
}
```

## program_board tool

Programs a bitstream into the board it was built for, on the device the host chose. The `program_board` tool takes no board input. It reads the board spec from the build record in the build folder, so the board always matches the build. The host names the device with an `id` from `list_devices`, usually one whose `boards` include the build's board, asking the user when several do; the Logix Engine checks it, as described in the [device selection](requirements.md#device-selection) requirements, fills in the argument template of the build's variant and runs it. It never chooses a device itself.

**Note:** the `program_board` tool doesn't build. It programs the bitstream that is already in the build folder. A host that wants to build and program the board in one step calls `build` first, and calls `program_board` only if the build succeeded.

**How it runs:** the engine reads the board from the build record, finds the chosen device and checks it (still connected on the same USB port with the same USB IDs and serial number; matching the build variant's USB filter; and, when the command doesn't name the device by bus and device number or by a serial number only it has, no other connected device with its USB IDs, since the programmer would open the first one), checks the FPGA when it can (see Wrong FPGA below), fills in the variant's argument template, splitting it into words first so paths with spaces stay whole (for dfu-util, `${BITSTREAM}` is `hardware.dfu`, the bitstream with a DFU suffix, written first; see Build folder files), and runs the programmer in the build folder. Progress has the phases "Finding device", "Checking FPGA" (when the FPGA is checked), "Writing flash" (or "Writing RAM") and "Verifying", with percentages read from the programmer's output. With `programmer_command` the phases are "Finding device" and "Programming", without percentages. A programmer that fails because the device is missing or can't be opened gives a setup error with `connect_board` or `fix_device_permissions`; other failures are tool failures with the programmer's output in `details`. The build record's board checksum is checked first, so a damaged record is a request error.

**Wrong FPGA:** before writing over JTAG with openFPGALoader (ECP5, Gowin and Xilinx boards), the engine runs openFPGALoader with `--detect` and only the variant's connection options, such as `--board`, `-c` and `--busdev-num`, so that run can't write anything. It compares the FPGA's ID code with the build FPGA's `jtag_idcode`. A different FPGA, such as an Arty A7-100T connected for an Arty A7-35T build, is a setup error with `connect_board` that names both FPGAs and the catalog boards with the connected FPGA that the device most likely is (those at its strongest match level, as `list_devices` rates them), and nothing is written. The detect run is in `commands`. There is no check for iCE40 boards (programmed through their flash, so the programmer never reads the FPGA's ID), other programmers, a `programmer_command`, or an FPGA without a `jtag_idcode`. The ID code identifies the chip, so a board that uses the same chip as another size, such as an iCE40 HX4K used as an 8k, can't be told apart by it.

**Flash or RAM:** the build's variant decides whether the bitstream goes to flash, where it stays after power-off, or to RAM, where it is lost at power-off (its `memory` value; boards that offer both have a choice, made when building). The write phase is "Writing flash" or "Writing RAM".

**Messages:** with live output, `program_board` says how it programs the board before it starts, naming the board (its description, without the variant), such as "Programming the RAM of the butterstick r1.0 through the FT232H adapter." ("through its USB port" for `usb`, "through its DFU bootloader", "through USB" for `unspecified`; an untested variant adds " (untested)" before the period; the "of" form reads well with any name, including ones ending in parentheses), and after success where the design went: "Programmed the flash of the Alhambra II: the design stays when the board is powered off." or "… is lost …" for RAM. When it fails (a `setup` or `tool` error), the variant's `user_notes` come last, as "Note: …": only then, since on every upload they read like a problem. These are `message` lines; a `programmer_command` gets none, since the engine can't know what it does.

**Table 9.** program_board tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `build_folder` | build folder path | Yes | The build folder of a successful build. It holds the bitstream and the build record |
| `device` | text | Yes | The device to program: the `id` of a device from `list_devices`. It is opaque and short-lived: it stays valid while the device stays on the same USB port |
| `programmer_command` | text | No | A custom command template that replaces the variant's whole command. Its first word is a program from the toolchain package, such as `openFPGALoader`, or an absolute path. It uses the same variables as argument templates and must use `${BITSTREAM}` |
| `verbose` | boolean | No | Let the programmer print more detail. Not applied to a `programmer_command`. Defaults to false |
| `custom_boards_folder` | custom boards folder | No | The host's own boards, as sent to `build`. The build's board must still be the same under its ID (from this folder, else the catalog); otherwise the upload is a request error and nothing runs: build again. Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |

**Table 10.** program_board tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `device` | device | The device that was programmed. See device fields in Table 13 |
| `programmer` | catalog ID | The programmer that was used, such as `openfpgaloader`, or `custom` when `programmer_command` was given |
| `commands` | list of commands | The programs this call ran, in order, so they can be run again without the engine. See Commands |

**Errors:** setup errors with `connect_board` when the chosen device isn't connected anymore or another device is on its port (list the devices again), when the connected FPGA isn't the build's (see Wrong FPGA), or when the programmer doesn't find it (for a dfu-util board, also when it isn't in its bootloader mode), or when the board stops answering while it's being written (such as unplugged): a programmer that repeats the same lines 200 times in a row is stopped, and its repeats past the first 10 aren't in the live output; `disconnect_devices` when the command can't name the device and other connected devices have its USB IDs (icesprog, openFPGALoader with only `--board` or `-c`, such as for USB-Blaster and CMSIS-DAP adapters), or when the programmer itself can't tell them apart; `fix_device_permissions` or `install_drivers` when the device can't be opened, with its `who` and `driver` (as in Table 13, with the question to ask) in `data` on Windows and Linux, and `data.fix` (what to do, for people: show it in place of the action's description, which is for AI agents); on Windows, `connect_board` when the device has its driver but still can't be opened after about 10 seconds of trying. Request errors when `device` isn't a device ID, when the device doesn't match the board's USB filter, when the build folder has no build record, for an invalid custom board, or when the build's board isn't the same anymore. Other request errors, tool failures, engine errors and cancellation.

## list_devices tool

Lists the connected USB devices, each with an `id` for `program_board` and the boards it may be. The Logix Engine reads USB devices with libusb, built into the engine, the same library the programmers use, so the bus and device numbers mean the same to both. Devices are sorted by vendor ID, product ID, bus and device number.

**Matching.** A device matches a variant's USB filter when its USB IDs are equal, its release is equal when the filter has `release`, and, when the filter has `product_regex` or `serial_regex`, its product name or serial number contains a match for it. An unreachable device's names are unknown, so only its USB IDs and release are compared. The engine matches every device against every board on each call: the catalog's and those of the request's `custom_boards_folder` (a custom board replacing the catalog board with its ID), so a host's own boards count as soon as it sends them. Each device lists the boards it matches, strongest first: by their best board variant's match level, then by board ID; custom boards have `custom: true`.

**Match levels.** Each board variant a device fits has a `match` level, since board variants can have different USB filters. Hosts use the level of the board variant they mean, such as the build's or the one the user selected. The levels say what the match means for the user, not why it matched:

- `strong`: the device is very likely this board.
- `possible`: it could be this board, but a few other boards look the same.
- `weak`: it fits, but so do many other boards, such as boards with a common USB chip.

Hosts show the level, in their own words, and compare levels (weak < possible < strong), such as to name the strongest matches and only count the weak ones. How the Logix Engine decides a level is internal: it changes between engine versions without notice, so hosts must never infer the cause of a match or rely on a level staying the same. Several boards can have the same level for one device, such as the two OrangeCrab sizes, and no level proves which board is connected: boards the catalog doesn't know can look the same.

**For a build.** Upload is the common case: with `build_folder`, a host doesn't need the build's board ID or board variant. It programs the only device listed, or asks the user when there are several, and when none is listed it shows `status`, which says the board isn't connected, or that a device that may be it can't be opened yet, and what to do.

**Status.** With `build_folder` or `board`, the result's `status` says whether that board is connected, in the engine's words, so every frontend says it the same way: `code` (`connected`: one device may be it; `several`: more than one, so ask the user which; `unreachable`: none can be opened, but one that can't has its USB IDs; `not_connected`: none), `message` (a sentence naming the board, such as "The Alhambra II isn't detected. Connect it by USB, then try again."), `hints` (lines to show under it, a line each: for `not_connected`, what is connected and tips about the cable and power, and, for a board programmed through its own bootloader, that it isn't found while its design runs, with the variant's `user_notes`, such as how to start the bootloader) and `action` (as in errors: `connect_board`, or the unreachable device's own action). With `board` alone, any device that may be the board counts; with `build_folder`, the devices that fit the build.

**One list.** A host that shows `devices` and `unreachable` together, as a Connected Devices dialog does, orders them by each entry's `rank`: those that may be the request's board (`board`, else the build's) first, then those that may be other boards, then the rest, devices before unreachable ones within each.

**Unreachable devices.** A device the engine sees but can't open, because of missing permissions or a missing driver, can't be programmed and its names can't be read, so it isn't in `devices`. When its USB IDs fit a board, it is listed in `unreachable` with those boards (every board variant `weak`, since its names are unknown) and the action that makes it usable: `install_drivers` on Windows, `fix_device_permissions` elsewhere (on Linux, `install_driver` adds the udev rule that fixes it). On Windows, a device that has its driver but can't be opened yet, such as just after it was plugged in, has `connect_board` instead: wait a few seconds and list the devices again, or plug the board in again. Other devices the engine can't open are left out.

**Drivers on Windows.** The programmers reach most boards through libusb, which on Windows can use only a USB interface that has WinUSB (or libusbK or libusb0), not the driver Windows picks by itself, such as FTDI's. Which interface needs it follows from the board variant's programmer: interface 0 for FTDI chips (iceprog, openFPGALoader's FTDI cables and the boards it knows by name, such as Digilent's, Alchitry's, the Tang Nanos and the ULX3S), the DFU interface for `dfu-util` (a board's bootloader), and none for `icesprog` (the iCESugar's iCELink) and CMSIS-DAP adapters, which Windows' own HID driver serves. On Windows, `list_devices` gives each such device its `driver`, from the drivers Windows has on the present devices with its USB IDs and interface (Windows gives drivers by USB IDs and interface, not by serial number, so such devices normally share it; `ready` only when every one is). A device that isn't `ready` needs WinUSB first: `install_driver` installs it, and `uninstall_driver` undoes it. **Boards that lose their serial port:** a board whose single-channel FTDI chip (such as the FT232H or FT231X) both programs it and is its serial port, such as the ULX3S, the Icepi Zero, the UPduino v3.0 and v3.1 and the VSDSquadron FPGA Mini, has no serial port while WinUSB is installed, and gets it back with `uninstall_driver` (it may need to be plugged in again). Their `driver` has `shares_serial_port` true, and its questions say so.

**udev rules on Linux.** On Linux only root may open a USB device until a udev rule lets others, for every programmer (HID ones, such as `icesprog` and CMSIS-DAP adapters, too). So on Linux, `list_devices` gives every device that fits a board its `driver`, with `needed` `udev-rule`: `ready` when the engine can open it, and `current` the file of Logix Engine's own rule for its USB IDs when there is one (another rule, such as a board maker's or openFPGALoader's, may give access too). A device that isn't `ready` needs a rule: `install_driver` adds Logix Engine's, `/etc/udev/rules.d/70-logix-engine-<vid>-<pid>.rules`, which lets the user at the computer (systemd's `uaccess`) and the `plugdev` group open devices with those USB IDs: the USB device, its HID nodes, and its serial ports (`tty`, for the serial tools; added 2026-11-19: a rule added before lacks it, so its serial ports may need `uninstall_driver` then `install_driver`); `uninstall_driver` removes it (never another rule). On macOS nothing is reported: the programmers open the board as it is.

**Device IDs.** An `id` names the device on this computer for a short time: it is made from where the device is plugged in and what it is, so it stays valid while the device stays on the same USB port, even when it is plugged in again, and survives an engine restart. IDs differ between platforms and computers. Hosts must treat them as opaque, never parse or build them, and list the devices again before asking the user to choose.

**Table 11.** list_devices tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification), matched as well as the catalog's. Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |
| `build_folder` | build folder path | No | A successful build's folder. When given, only the devices that fit the build's board in its board variant are listed, in `devices` and `unreachable`, each with `build_match`, strongest first: the devices `program_board` can program that build into. Their `boards` then hold the build's board alone (since 2026-12-02; they listed every board with the device's USB IDs). The board comes from the build record, so it works for custom boards too |
| `board` | board ID | No | The board the user has chosen, such as the one selected in a frontend's toolbar (a catalog board or one in `custom_boards_folder`). A device that may be it is named as it in `who`, in its `driver` texts and in `note`, `status` says whether it's connected, and, without `build_folder`, devices (and unreachable ones) are listed in this order: those that may be this board, then those that may be other boards, then the rest, in scan order within each. Omitted means none |
| `cached_names_ok` | true/false | No | Whether the names of devices read by a scan in the last 10 seconds may be used again, so only newly connected devices are opened. For a host that lists the devices every few seconds: opening a device may get in the way of another program that uses it. Leave it out when the user chooses a device to program. Defaults to false |

**Table 12.** list_devices tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `devices` | list of devices | The connected devices the engine can open. See device fields in Table 13 |
| `unreachable` | list of objects | Optional. Devices that can't be opened and whose USB IDs fit a board: `id` (as in Table 13, for `install_driver`; `program_board` refuses it), `kind`, `label` (such as "USB device (0403:6010)", since its names can't be read), `who` (as in Table 13), `vid`, `pid`, `bus`, `device`, `boards` (as in Table 13), `action` (the fix for AI agents, see Table 5), `fix` (the same for people, such as "Add a udev rule for it, so it can be programmed and its name read."), `note` (what it may be and what to do, for people, ending with `fix`: "This may be your Alhambra II: it has the same USB IDs. …" when it may be the request's board, `board` or else the build's; otherwise "This may be an FPGA board, the Alhambra II: it has its USB IDs. …", or "This may be an FPGA board: 15 boards have its USB IDs. …"), `rank` (as in Table 13), `build_match` with `build_folder`, and on Windows and Linux `driver` as in Table 13 |
| `status` | object | Only with `build_folder` or `board`: whether that board is connected (see Status above): `code` (`connected`, `several`, `unreachable` or `not_connected`), `message` (a sentence for people, naming the board), `hints` (more lines for people, a line each; often empty) and `action` (optional, as in errors: `connect_board` when it isn't connected, or the unreachable device's own action) |
| `custom_boards_problem` | error | Optional. When `custom_boards_folder` has a problem (without `build_folder`): the error every other board tool returns for it, a request error with a diagnostic per problem, at file, line and column. The devices are matched against the catalog's boards only then. With `build_folder`, a problem is a request error, as for `program_board` |
| `other_serial_ports` | list of objects | Optional, omitted when empty. The USB serial ports the engine couldn't tie to a listed device, sorted by vendor ID, product ID, interface and name: such as two adapters without serial numbers that look the same, a device the engine can't open, or a device that gives the system's serial port list another serial number than its USB listing. Each has `port`, `vid` and `pid` (4 lowercase hex digits), `serial_number` (as the serial port list reports it; omitted when none), `interface` (when the system says), `device_name` (its USB device's name for people, as the system's serial port list gives it, such as "USB Serial (1a86:7523)", for a menu of ports; since 2026-12-17) and `description` ("A serial port of USB Serial (1a86:7523)"). Every USB serial port is either here or in a device's `serial_ports`, so a frontend can always let the user choose any of them; open one with `open_serial` without `device` (Serial ports) |

**Table 13.** Device fields

| Device field | Type | Description |
| --- | --- | --- |
| `id` | text | The device's ID, for `program_board`'s `device`. Opaque and short-lived |
| `kind` | enum | Always `usb` for now. Other kinds may be added later |
| `label` | text | The device for people: its product name (else its manufacturer's name, else "USB device"), then its manufacturer and USB IDs, such as "Alhambra II v1.0A (AlhambraBits, 0403:6010)" |
| `who` | text | The device for people in a sentence, for messages: "the Alhambra II" when it may be the request's `board`, or only one board, else its `label`. Never the first of several boards with its USB IDs |
| `vid`, `pid` | USB ID | USB vendor and product IDs |
| `manufacturer`, `product` | text | Names reported by the device, when available |
| `serial_number` | text | Serial number, when available |
| `release` | text | The USB release number (bcdDevice), four lowercase hex digits, such as `0700`, when available. FTDI chips tell their type by it, and board filters may require it |
| `bus`, `device` | integer | USB bus and device number, for USB devices. The device number changes when the device is plugged in again |
| `build_match` | enum | Only with `build_folder`. How well the device matches the build's board in the build's board variant: `strong`, `possible` or `weak`, as for `boards` (`weak` for an unreachable device) |
| `boards` | list of objects | Optional, omitted when empty. The boards the device may be, best first, each with `board` (its ID), `custom` (true for a board from the custom boards folder, omitted otherwise) and `variants` (the board's variants this device fits, in the board's order, each with its `selector` and its own `match` level) |
| `likely_boards` | list of board IDs | Optional, omitted when empty. The boards the device most likely is, best first: those at its strongest match level, unless that is `weak` (many boards fit, so none is likely). Use it to name what a device probably is; `boards` has every candidate |
| `other_boards` | list of board IDs | Optional, omitted when empty. The other boards worth naming after `likely_boards`, best first: the rest of `boards`, except that when the device has a `strong` match, only the request's board (`board`, else the build's) when the device may be it, since dozens of boards that share a USB chip would only be noise |
| `rank` | integer | The device's place in one list of `devices` and `unreachable` together, 0 first: those that may be the request's board (`board`, else the build's), then those that may be other boards, then the rest; devices before unreachable ones within each, each in its list's order (see One list) |
| `driver` | object | Optional, on Windows and Linux. On Windows, for a device whose board's programmer needs a driver (see Drivers on Windows): the board variant is the build's with `build_folder`, else the first variant of its best match. `needed` (`winusb`), `interface` (the USB interface that needs it, such as 0, an FTDI chip's first channel; its other channels, such as a serial port, keep their driver), `current` (the driver Windows has on that interface now, by its service name in lowercase, such as `ftdibus`, `usbser` or `winusb`; omitted when it has none) `ready` (whether the programmer can use it as it is: true with WinUSB, and with libusbK or libusb0, which older guides installed) and `shares_serial_port` (true when the interface is also the board's serial port, which is gone while WinUSB is installed; omitted when false). On Linux, for every device that fits a board (see udev rules on Linux): `needed` (`udev-rule`), `current` (the file of Logix Engine's rule for its USB IDs, such as `70-logix-engine-0403-6010.rules`; omitted when there's none) and `ready` (whether the engine can open the device); no `interface`. Texts for people, the same for every frontend and naming none (no frontend, menus or buttons): `label` (what it needs, in a sentence: "the WinUSB driver" or "a udev rule"), `state` (such as "Driver: needs WinUSB on USB interface 0 to program the board (it has FTDI's driver now)." or "Access: ready to program the board, with Logix Engine's udev rule (70-logix-engine-0403-6010.rules)."), `tag` (while not ready, short, for a list: "no driver yet" or "no udev rule yet"), `current_label` (Windows: `current` for people, such as "FTDI's driver"), `can_add` (whether `install_driver` has something to do: not ready), `can_remove` (whether `uninstall_driver` may: on Linux, Logix Engine's rule is there; on Windows, the device has a libusb driver), and when they're true `add` and `remove`: the question to ask the user first, with `title`, `lead` (naming the device by `who`), `steps`, an optional `note`, `confirm` (the agreeing button's label, such as "Install Driver"), `busy` (a status line while it runs, such as "Adding the board's udev rule…") and `cancelled` (the line when the user declines, such as "Cancelled: the driver wasn't installed."). A frontend shows them as they are and adds its own words around them (such as where to undo it)
| `serial_ports` | list of objects | Optional, omitted when empty. The device's serial ports, for `open_serial`: `port` (such as `COM5` on Windows, `/dev/cu.usbserial-FTATANKC1` on macOS, `/dev/ttyUSB1` on Linux), `interface` (the USB interface it's on, such as 1 for an FTDI chip's second channel, when the system says), `role` (what it's for, by the device's board: `uart`, the board's serial port, the same as `serial_port`; `programmer`, the interface its programmer uses, such as an FTDI chip's first channel, not a serial port for the design; omitted when not known) and `description` (the port for people, such as "The Alhambra II's serial port", "The Alhambra II's programming port" or "A serial port of USB device (1a86:7523)"). Found by where the device is plugged in: the ports with its USB IDs on its USB port (on Windows, which gives no bus number, the USB port path alone, when no other device with its USB IDs has the same path). Else by its USB IDs and serial number. A device whose serial number no port has (some report one to the USB listing and another to the serial port list, such as the Tang Nano 9K's BL702 on macOS) and whose ports' USB port the system doesn't give gets the ports with its USB IDs when they can only be its own: no other listed device has its USB IDs, they report one serial number, and no USB interface comes twice. Empty when the ports' USB port isn't known and another connected device has its USB IDs and no serial number, since they can't be told apart; ports no device gets are in `other_serial_ports`. On Windows a port appears only while its interface has a serial driver (FTDI's or Windows' own): WinUSB on a programming interface leaves the other channels' ports alone |
| `serial_port` | text | Optional. The serial port of the device's board's UART, the one a Serial Monitor opens: the port on the UART's `usb_interface` (the board's data; Logix Catalog's model) when the board gives it, else the device's only serial port. The board is the build's with `build_folder`, else `board` when the device may be it, else its only likely board. Omitted when it can't be told: then let the user choose from `serial_ports` and `other_serial_ports` |

**Errors:** setup errors with `install_drivers` or `fix_device_permissions` when devices cannot be scanned. Request errors for a build folder without a build record from a successful build, or, with `build_folder`, an invalid custom board (without it, see `custom_boards_problem`). Engine errors.

**Example**

```json
{
  "devices": [
    {
      "id": "usb:1-1:0403:6010:FTATANKC",
      "kind": "usb", "vid": "0403", "pid": "6010",
      "manufacturer": "AlhambraBits", "product": "Alhambra II v1.0A",
      "serial_number": "FTATANKC", "bus": 1, "device": 7,
      "boards": [
        { "board": "alhambra-ii",
          "variants": [{ "selector": { "connection": "usb", "memory": "flash" }, "match": "strong" }] },
        { "board": "alchitry-au",
          "variants": [{ "selector": { "connection": "usb", "memory": "flash" }, "match": "weak" },
                       { "selector": { "connection": "usb", "memory": "ram" }, "match": "weak" }] }
      ]
    }
  ]
}
```

## install_driver tool

Windows and Linux. For a device whose `driver` isn't `ready`: on Windows, installs WinUSB on the USB interface a board's programmer needs (see Drivers on Windows, under list_devices); on Linux, adds Logix Engine's udev rule for its USB IDs (see udev rules on Linux, and On Linux below). On macOS it's a request error: nothing is needed.

**Ask the user first.** Installing a driver changes Windows for every program, so a host asks before calling it, saying which board gets WinUSB. Windows then asks whether Logix Engine may make changes (its permission prompt, UAC), and the user must answer Yes; a refusal is a setup error with `install_drivers`.

**How it runs:** the engine runs logix-core's `wdi-simple` (libwdi's command-line installer, built by logix-core from libwdi's source) to install WinUSB, the same way Zadig does. It runs it as an administrator: it starts itself again that way for this one step, so Windows' prompt names Logix Engine. libwdi signs the driver package it writes with a certificate of its own, which it adds to Windows' trusted stores (`CN=<hardware ID> (libwdi autogenerated)`); `uninstall_driver` removes it. Afterwards the engine lists the devices again, until Windows gives the device WinUSB. **Progress and output:** the phases are "Waiting for permission" (until the user answers Windows' prompt), "Installing driver" (which can take a minute or two) and "Checking driver", after any package download; the live output has a message as each phase starts (so its last line always says where it is, never "answer Yes" after the user has), then, once the helper is done, each step's command line and output (`wdi-simple`'s), since the helper runs hidden, as an administrator. Messages name the device by its board ("the Alhambra II") only when one board fits it (or the build's board, with `build_folder`), and otherwise by its label ("USB device (0403:6010)"), never by the first of many boards with its USB IDs; the same name is the one Device Manager shows for it.

**Other devices with the same USB IDs.** Windows gives drivers by USB IDs and interface, not per board, and libwdi installs on every connected device with those IDs (such as another FTDI board with the same chip). So while other such devices are connected, the tool refuses with a request error naming them and `disconnect_devices`: unplug them, or retry with `allow_same_ids` when the user agrees that they get WinUSB too. A device with the same IDs plugged in later may keep its driver: Windows chooses then. Only the interface the programmer needs changes, so an FTDI chip's other channel, such as the board's serial port, keeps its driver; a chip with one channel has no serial port meanwhile (Boards that lose their serial port, under list_devices). Vendor tools that use that interface (such as Vivado for a Digilent board) can't until `uninstall_driver`.

**On Linux.** Ask the user first, as on Windows, saying that the board's USB IDs get a udev rule. The engine runs itself again as root through `pkexec`, so the desktop shows its password dialog (polkit's), from a host's window or from an AI client in a terminal alike; the rule's file is made by the engine, never from the request. Then it asks udev to apply its rules again (`udevadm control --reload-rules`, `udevadm trigger` for the device and its HID nodes, `udevadm settle`) and lists the devices again until the engine can open the device. Its phases are "Waiting for permission", "Adding rule" and "Checking access", with messages as on Windows. A dismissed password dialog is a setup error with `fix_device_permissions`. Where Linux can't ask (no `pkexec`, or no password dialog, such as over SSH), it's a setup error whose `data.terminal_commands` are the `sudo` commands that do the same in a terminal, a line each, for the user to run. Other devices with the same USB IDs aren't refused, since a rule only gives access: they're listed in `same_ids`.

**Table 39.** install_driver tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `device` | text | Yes | The device: the `id` of a device from `list_devices`, in `devices` or `unreachable` |
| `custom_boards_folder` | custom boards folder | No | The host's own boards, as for `list_devices`. Omitted means none |
| `build_folder` | build folder path | No | A successful build's folder: the driver is the one the build's board and board variant need, as `list_devices`' `driver` with the same `build_folder`. Omitted means the device's best match |
| `allow_same_ids` | boolean | No | On Windows, install even when other connected devices have the same USB IDs, which then get WinUSB too. Default false. Not used on Linux |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them |
| `board` | board ID | No | The board the user has chosen, as for `list_devices`: names the device in `who` and `summary` when it may be that board. Omitted means none |

**Table 40.** install_driver tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `device` | text | The device's `id` now: it can change once the driver lets the engine read its serial number |
| `who` | text | The device for people in a sentence, as in Table 13 |
| `summary` | list of text | What was done, for people, a sentence each, such as "Added a udev rule for the Alhambra II." or "Removed the WinUSB driver for the Alhambra II." and "Windows uses its original driver again.". The same for every frontend, naming none |
| `driver` | object | The device's `driver` now, as in Table 13 (`ready` true) |
| `installed` | boolean | False when the driver was `ready` already, so nothing was done |
| `same_ids` | list of text | Optional, omitted when empty. Other connected devices with the same USB IDs, which got WinUSB too (on Windows, only with `allow_same_ids`), or which the rule lets the user open too (Linux) |

**Errors:** request errors on macOS, for a device that is no known board (or not the build's), for one whose programmer needs no driver, and on Windows while other devices have the same USB IDs (`confirm_same_ids`, with the question in `data.consent`). On Linux, setup errors with `fix_device_permissions` when the user didn't give permission, when Linux can't ask (the `sudo` commands in `data.terminal_commands`, a line each), when the rule couldn't be added, or when the device still can't be opened. Setup errors with `install_drivers` when the user didn't give permission, when the installation failed (with libwdi's reason, and every step's output in `details`), or when Windows still doesn't give the device WinUSB; with `connect_board` when the device isn't connected anymore; with `download_packages` when the FPGA tools package has no `wdi-simple`. Engine errors.

## uninstall_driver tool

Windows and Linux. Undoes `install_driver` for a device. On Linux, it removes Logix Engine's udev rule for the device's USB IDs (never another rule), through `pkexec` as `install_driver` adds it, then asks udev to apply its rules again and reconnects each connected device with those USB IDs in software, as a replug does: it turns the device's hub port off and on again (the port's `disable` file in `/sys/bus/usb/devices`, Linux 4.20 and later), so Linux finds the device again and makes its device files with only the access the remaining rules give, and the change takes effect at once. Only that port is turned off: other devices on the same hub aren't touched, but the board's other functions on the same USB device, such as a serial port, reconnect too; `removed` names the rule's file. Its phases are "Waiting for permission", "Removing rule" and "Checking access". With no such rule it does nothing. On Windows, it removes every driver package libwdi installed for the board's USB interface, then asks Windows to look for drivers again, so Windows restores the device's original driver, if it had one (such as FTDI's, for vendor tools): Windows keeps no history of drivers, it chooses again the best one in its driver store, which is the one the device had before. On macOS it's a request error. Ask the user first: Windows asks whether Logix Engine may make changes, and Linux asks for the user's password, as for `install_driver`.

**How it runs:** the engine finds the packages in Windows' INF folder (`oem<N>.inf`): those libwdi wrote (provider `libwdi`, or `libusbK` or `libusb-win32` for the libusbK and libusb0 drivers older guides installed with Zadig, and libwdi's `DeviceID` naming exactly the interface's hardware ID). Packages from Windows or a vendor never match. Then, as an administrator, it runs `pnputil /delete-driver <package> /uninstall /force` for each, removes libwdi's certificate for that hardware ID from the machine's Root and TrustedPublisher stores, and runs `pnputil /scan-devices`. Like the install, it applies to every device with the same USB IDs. Its progress and output are as `install_driver`'s, with "Removing driver" in place of "Installing driver" (the steps' output is `pnputil`'s and the certificates'). With no such package, it does nothing.

**Table 41.** uninstall_driver tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `device` | text | Yes | The device: the `id` of a device from `list_devices`, in `devices` or `unreachable` |
| `custom_boards_folder` | custom boards folder | No | The host's own boards, as for `list_devices`. Omitted means none |
| `build_folder` | build folder path | No | A successful build's folder, as for `install_driver`. Omitted means the device's best match |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them |
| `board` | board ID | No | The board the user has chosen, as for `list_devices`: names the device in `who` and `summary` when it may be that board. Omitted means none |

**Table 42.** uninstall_driver tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `device` | text | The device's `id` now (it can change with its driver) |
| `who` | text | The device for people in a sentence, as in Table 13 |
| `summary` | list of text | What was done, for people, a sentence each, such as "Added a udev rule for the Alhambra II." or "Removed the WinUSB driver for the Alhambra II." and "Windows uses its original driver again.". The same for every frontend, naming none |
| `driver` | object | The device's `driver` now, as in Table 13, after Windows looked again; it may take a moment more to settle |
| `removed` | list of text | What was removed: on Windows, the driver packages, by their names in Windows (`oem<N>.inf`); on Linux, the udev rule's file. Empty when there was nothing, so nothing was done |

**Errors:** request errors on macOS, for a device that is no known board, and for one whose programmer needs no driver. On Linux, setup errors with `fix_device_permissions` when the user didn't give permission, when Linux can't ask (the `sudo` commands in `data.terminal_commands`, a line each) or when the rule couldn't be removed. Setup errors with `install_drivers` when the user didn't give permission or a package couldn't be removed (every step's output in `details`); with `connect_board` when the device isn't connected anymore. Engine errors.

## get_catalog tool

Returns the board catalog (the `logix-catalog` release the engine's remote config names), with the boards of the request's `custom_boards_folder` among them, so a board picker can list them together.

**Table 14.** get_catalog tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `boards` | catalog query | No | Which boards to return. Omitted means none |
| `fpgas` | catalog query | No | Which FPGAs to return. Omitted means none |
| `families` | catalog query | No | Which FPGA families to return, by ID, such as `ice40` or `gw1n`. Omitted means none |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). When `boards` are fetched, they are returned with the catalog's, with `custom: true`; one with a catalog board's ID replaces that board. `boards.ids` can name them. Omitted means none |
| `display_paths` | display paths | No | How to name paths in what people read. Omitted means as the request gave them (see Display paths) |

**Table 15.** get_catalog tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `boards` | map of board definitions | Board definitions by ID, the custom boards folder's with `custom: true`, without their variants' `usb` filters: which devices are a board is the engine's own matter, and `list_devices` gives each device the boards it may be. Each variant has a `label` for people, its connection and memory labels, such as "USB · Flash" or "FT232H adapter · RAM". Boards have their `resources` when known (see resource), and each resource, besides its catalog fields, has words for people: `type_label` (its type, such as "Clock", "LEDs" or "RGB LED", plural when it has several pins), `pins_text` (its pins, labeled where a type has several kinds, such as "R 40, G 41, B 39", "TX 6, RX 4", or an LED matrix's "1, 2; R 3, G 4, B 5"; an unwired header pin is "–") and `notes_text` (one text: the clock's frequency, the active level, "Ultra bright" for an ultra-bright LED, the I/O standard, "Needs: …" for each requirement and its `user_notes`, such as "12 MHz. From the on-board iCELink's 12 MHz clock output."; omitted when there's nothing), before its `ai_hints`. Each `drive` requirement, the board's and its resources', has a `text` too, such as "Drive wifi_gpio0 (L2) high: GPIO0 of the board's ESP32 WiFi module: …" (a `setup`'s own `text` says it already). A frontend shows them as they are; in a board file they're a problem |
| `fpgas` | map of FPGA definitions | FPGA definitions by catalog ID, each with a `label` for people: its family, part number and size, such as "Lattice iCE40 ICE40HX4K-TQ144 (8k)", and `dsp_default`, whether `build` uses its DSP blocks for multiplications without `use_dsp` (omitted for an FPGA without DSP blocks the tools can use: iCE40 HX and LP, the smallest GW1N, and GW5A, which yosys can't use them on yet) |
| `families` | map of objects | FPGA families by ID (`ice40`, `ecp5`, `gw1n`, `gw2a`, `gw5a`, `artix7`, `spartan7`, `zynq7000`, as FPGA definitions name them), each with `label` (its name for people, with its vendor, such as "Lattice iCE40" or "Gowin GW2A"), `short_label` (such as "iCE40"), `constraint_extension` (its pin constraint files' extension, without the dot, such as `pcf`: the build takes only this format for its boards), `constraint_comment` (what starts a comment line in those files: `#` for `.pcf`, `.lpf` and `.xdc`, `//` for `.cst`; the formats have no block comment every tool accepts, so an editor's Comment/Uncomment uses it), `order` (its place in the engine's order, 0 first), `toolchain` (the toolchain that builds it: `ice40`, `ecp5`, `gowin` or `openxc7`; for logs and diagnostics, while people see the family) and `libraries` (the toolchain's library files for the family: the Verilog of the FPGA's primitives, or cells, such as iCE40's `SB_RGBA_DRV`, with their ports, parameters and, where there is one, a simulation model; each with `path`, an absolute path, and `description`; read only, since they belong to the engine's packages, and their paths change when `check_updates` switches packages; empty when the FPGA tools aren't there), so frontends don't keep their own lists |
| `board_list` | map of objects | With `boards.brief`: each board's `name`, `fpga_id` and, for a custom board, `custom: true`, by ID. Omitted otherwise |
| `fpga_list` | map of strings | With `fpgas.brief`: each FPGA's `label`, by ID. Omitted otherwise |

**Errors:** request errors for unknown sections or IDs. Engine errors.

**Example**

Input:

```json
{
  "boards": { "fetch": true, "ids": ["icesugar-1-5"] }
}
```

Output (`resources` shortened):

```json
{
  "boards": {
    "icesugar-1-5": {
      "name": "iCESugar v1.5",
      "fpga_id": "ice40up5k-sg48",
      "dimensions": [
        { "id": "connection", "label": "Connection",
          "values": [ { "id": "usb", "label": "USB", "help": "The board's own USB port, through the programmer chip on the board." } ] },
        { "id": "memory", "label": "Memory",
          "values": [ { "id": "flash", "label": "Flash", "help": "Kept when the board is powered off." } ] }
      ],
      "variants": [
        {
          "selector": { "connection": "usb", "memory": "flash" },
          "label": "USB · Flash",
          "programmer": "icesprog",
          "args": "${BITSTREAM}",
          "tested": true,
          "user_notes": "Connect only this iCESugar when programming: its programmer can't tell iCESugar boards apart, so the engine refuses when another board with the same USB IDs, such as an iCESugar-Pro, is connected."
        }
      ],
      "resources": {
        "clk": { "type": "clock", "pin": "35", "mhz": 12,
          "source": { "kind": "schematic", "ref": "github.com/wuxx/icesugar schematic/iCESugar-v1.5.pdf" },
          "user_notes": "From the on-board iCELink's 12 MHz clock output.",
          "type_label": "Clock", "pins_text": "35",
          "notes_text": "12 MHz. From the on-board iCELink's 12 MHz clock output." },
        "sw": { "type": "switches", "pins": ["18", "19", "20", "21"], "active": "low",
          "source": { "kind": "schematic", "ref": "github.com/wuxx/icesugar schematic/iCESugar-v1.5.pdf" },
          "user_notes": "A 4-way DIP switch with pull-ups, on the same pins as PMOD4.",
          "type_label": "Switches", "pins_text": "18, 19, 20, 21",
          "notes_text": "Active low. A 4-way DIP switch with pull-ups, on the same pins as PMOD4." }
      }
    }
  },
  "fpgas": {}
}
```

A board with a choice, such as the iCESugar-Pro, which can be programmed to flash or to RAM (dimensions' help and arguments shortened):

```json
{
  "name": "Icesugar Pro",
  "fpga_id": "lfe5u-25f-6bg256c",
  "dimensions": [
    { "id": "connection", "label": "Connection", "values": [ { "id": "usb", "label": "USB", "help": "..." } ] },
    { "id": "memory", "label": "Memory",
      "values": [ { "id": "flash", "label": "Flash", "help": "..." }, { "id": "ram", "label": "RAM", "help": "..." } ] }
  ],
  "variants": [
    { "selector": { "connection": "usb", "memory": "flash" }, "programmer": "openfpgaloader", "args": "...", "tested": true },
    { "selector": { "connection": "usb", "memory": "ram" }, "programmer": "openfpgaloader", "args": "...", "tested": true }
  ]
}
```

**Catalog contents.** The catalog is [Logix Catalog](https://github.com/openlogix/logix-catalog), a board file per board (see Board specification) and the FPGAs, one file per family, downloaded as the `logix-catalog` package, the release the engine's remote config names (a tool that reads boards downloads it first; it's small); `catalog` in `get_engine_info` gives its version. It has every iCE40, ECP5, Gowin (GW1N, GW2A, GW5A) and Xilinx 7-series (Artix-7, Spartan-7, Zynq-7000) FPGA `logix-core`'s tools support, and boards of every family (the [supported boards](https://www.openlogix.org/logix-catalog/boards/)), programmed with `openfpgaloader`, `iceprog`, `dfu-util` or `icesprog`. Some boards have a choice: memory (iCESugar-Pro, ColorLight i5, and most Xilinx and ECP5 boards, which have a RAM and a flash variant; flash is the default wherever a board has it), connection and memory (ColorLight 5A-75E V7.1 and i9 v7.2, FleaFPGA Ohm), or both with fewer combinations (ButterStick r1.0: its DFU bootloader writes flash, its adapters RAM). The others have one value of each, which still tells where an upload goes: the Zynq boards, the QMTECH XC7A100T and the ULX3S upload only to RAM. Every variant has a USB filter, whatever its family. Boards programmed through a cable named with openFPGALoader's `-c` option, such as `-c ft2232`, use that cable's default USB IDs. Every board has `resources`, such as its clock with its frequency and its LEDs with their `active` level (RGB LEDs as `rgb_led`). They come from the boards' example pin files, most of them tried on hardware, and from the boards' schematics and makers, named in `source`. The iCESugar v1.5 lists every pin it wires, so its `unclassified` resource, which says the list is complete, is empty. Clocks that need a jumper have a `setup` requirement (the UPduino v3.0 and v3.1, the ECP5 Evaluation Board), and 5 boards list pins every design must drive: the ULX3S's ESP32 GPIO0, held high, and Fomu's USB pins, held low. A board whose clock isn't documented yet, the ODT IcyBlue Feather, lists no clock; the Tang Primer 20K is two boards, one per carrier board (Dock, with six LEDs, and Lite, without LEDs but with four PMODs); the ButterStick's seven RGB LEDs are a `led_matrix`; the Soan Papdi Mini's clock and RGB LED come from its maker.

**Trust and notes.** Each catalog variant has `tested`: true when its programming is known to work, because it was tried on the board or is used unchanged by a tool that people rely on; false when it hasn't been tried on hardware, such as a board moved to a different programmer. A change rated low risk after checking the programmer's source keeps `tested` true: every openFPGALoader command through an FTDI chip names the chosen device with `--busdev-num ${BUS}:${DEV}` (openFPGALoader's FTDI drivers then open that device), a change made without hardware tests. Optional `user_notes` give warnings and missing information for its users, such as a USB filter that also matches other boards, or a step needed before programming. The catalog file also keeps `maintainer_notes`, where each variant's settings come from and why they changed, which `get_catalog` doesn't return. A USB filter can't always tell one board model from another: boards that use the same USB chip and report the same names look alike to the engine. Hosts can show both fields where users pick a board.

## compare_boards tool

Compares two boards, such as a project's board and one it may move to. It returns facts, not advice: what they mean for a project is the host's decision. A host that keeps a project's sources as they are may warn about each difference; one that adapts projects may convert the pin file or regenerate FPGA-specific parts.

It compares boards, not variants: a board's variants differ only in how it's programmed, so they never change the result.

Every aspect is always listed, in a fixed order, each the same (`yes`), different (`no`) or `unknown`, when the catalog doesn't describe it yet, such as a board's pins: a list of only the differences couldn't tell an aspect that matches from one nobody checked. A host collects what it needs with a filter, such as the aspects whose `same` is `no`. As the catalog learns more about boards, such as their buttons or all their pins, later versions add aspects or settle unknown ones, with the same shape: a host skips aspects it doesn't know, or shows their `text`.

**Table 35.** compare_boards tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `from_board` | board ID | Yes | The first board, such as the project's board now |
| `to_board` | board ID | Yes | The second board, such as the board the project may move to |
| `custom_boards_folder` | custom boards folder | No | The host's own boards (see Board specification). Omitted means none |

**Table 36.** compare_boards tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `same_build` | boolean | True when a build for one board is valid for the other: their FPGAs have the same build settings (see What counts as the same board), so the same bitstream fits both |
| `aspects` | list of objects | Every aspect, in this order, each with `aspect` (its name), `same` (`yes`, `no` or `unknown`), `from` and `to` (the two values, when known; any JSON type, given by the aspect) and `text` (the comparison for people, such as "FPGA: ICE40HX4K-TQ144 → ICE40UP5K-SG48."). The aspects: `board` (the boards' names), `family` (the FPGA family, such as "Lattice iCE40" or "Gowin GW2A"), `fpga` (the part number), `size` (such as "8k"), `constraint_format` (the pin file's extension, such as ".pcf"), `pins` (`yes` for the same board, otherwise `unknown` for now, without values), `clock` (the frequencies in MHz of the clocks in the boards' `resources`, a list of numbers, such as `[12]`) and `leds` (how many LEDs the boards' `resources` list, a number). `clock` and `leds` are `unknown`, without values, when a board lists none, except for the same board |

**Errors:** request errors for an unknown board, or a custom boards folder with problems. Engine errors.

**Example**

Input:

```json
{ "from_board": "icesugar-1-5", "to_board": "alhambra-ii" }
```

Output:

```json
{
  "same_build": false,
  "aspects": [
    {"aspect": "board", "same": "no", "from": "iCESugar v1.5", "to": "Alhambra II", "text": "Board: iCESugar v1.5 → Alhambra II."},
    {"aspect": "family", "same": "yes", "from": "Lattice iCE40", "to": "Lattice iCE40", "text": "Same FPGA family: Lattice iCE40."},
    {"aspect": "fpga", "same": "no", "from": "ICE40UP5K-SG48", "to": "ICE40HX4K-TQ144", "text": "FPGA: ICE40UP5K-SG48 → ICE40HX4K-TQ144."},
    {"aspect": "size", "same": "no", "from": "5k", "to": "8k", "text": "Size: 5k → 8k."},
    {"aspect": "constraint_format", "same": "yes", "from": ".pcf", "to": ".pcf", "text": "Same pin file format: .pcf."},
    {"aspect": "pins", "same": "unknown", "text": "Pins: not known whether they match (the catalog doesn't describe all of a board's pins)."},
    {"aspect": "clock", "same": "yes", "from": [12], "to": [12], "text": "Same clock: 12 MHz."},
    {"aspect": "leds", "same": "no", "from": 1, "to": 8, "text": "LEDs: 1 → 8."}
  ]
}
```

## list_ports tool

`list_ports` lists the ports of a design's top module, with each bit named as pin files name it, for a host's pin form. It reads and elaborates the design with yosys, without synthesis, so it's quick. A design that doesn't parse is a design error: a host keeps the ports it had.

**Table 75.** list_ports tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board`, `board_variant`, `custom_boards_folder` | | | As for `build`. The board gives the FPGA's cell library |
| `top_module` | string | Yes | The design's top module |
| `source_folder` | absolute path | Yes | The folder with the files |
| `source_files` | list of relative paths | Yes | The design's Verilog files, without testbenches |
| `defines` | object | No | Verilog defines, as for `build` |

**Table 76.** list_ports tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `ports` | list of objects | The ports, in the order declared, each with its `name`, `direction` (`input`, `output` or `inout`), `range` (such as `[7:0]`; omitted for one bit), `bits` (as pin files name them, by index, such as `led[0]`, or `clk` alone) and `clock` (whether it clocks the design's registers, directly or through a PLL) |

**Errors:** request errors, and a design error for a design yosys can't read. Setup errors when a package can't be downloaded.

## get_board_pins tool

`get_board_pins` gives a board's FPGA pins as people know them, to choose a design's pins from. `get_catalog` gives the same resources as data; this tool gives them named, grouped and laid out, joined with the pins the board's data doesn't describe (get_fpga_pins). It writes nothing and needs no design.

**Which pin list to use.** Three tools list pins. `get_board_pins`: to choose a design's pins on a board, with names for people, warnings and the pin file's settings. [`list_nets`](#debugging-a-design-on-the-board)' `board_pins`: for the debugger's own pins (its TX and RX, test points), since it also says which pins the design already uses. [`get_fpga_pins`](#get_fpga_pins-tool): a chip's pins with no board, such as to write a custom board's file.

It takes `board`, `board_variant` and `custom_boards_folder`, as for `build`.

**Table 77.** get_board_pins tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `groups` | list of objects | The pins in groups, in the order to offer them: clocks, LEDs, buttons and the like, the serial port, the PMODs and headers, then USB, the flash memory and the FPGA's other pins. Each has its `title`, `layout` (`list`: one a line; `grid`: as the connector is on the board; `flow`: many alike), `pins` (each with `pin` and `text`, such as `LED 0`, or a connector's position), `grid` (rows of cells, each `null` for a gap or with `text` and, unless it's a ground or supply, `pin`) and `note` (what to do before using it, such as removing jumpers). A pin wired to several things is in each one's group |
| `pins` | list of objects | Every pin of the FPGA once, in natural order, with `pin`, `places` (what it's wired to, the main one first, such as `Switch 0` and `PMOD 4, pin 10`), `io_standard` (the board's; for a pin its data doesn't describe, that of the pins of the same bank, when they agree), `clock_mhz` (the board clock's speed), `warning` (such as `The board's flash memory uses this pin.`), `clock_pin` (Xilinx only: whether a clock can enter there) and `bank` (the FPGA's I/O bank, whose pins share their supply; not iCE40) |
| `settings` | object | What the board's pin file can say about a port besides its pin: `settings` (their names, below), and the values to offer: `io_standards` (`value`, `text` such as `3.3 V`, `plain`: whether it's just a voltage, as most designs need; the others, such as `LVDS`, are best shown apart; `only`: `input` or `output` when only such a port can have it; and the `drive_ma` strengths it has), `pulls`, `global_clocks` and `bank_voltages` (`value` and `text`; empty where the format has none), with `default_pull` and `default_drive_ma` (what leaving them unset means, where known); `options`, a port's other settings, and `file_options`, the whole design's (Table 81), each with its `name`, `text` and `about` (for people), `values` (`value` and `text`) and `default` (where known). A host can show the options without knowing them, so new ones need no change in it |

**Errors:** request errors for an unknown board. Setup errors when a package can't be downloaded.

## edit_constraint_file tool

`edit_constraint_file` reads and edits a pin file's text for a board, so a host can show it as a form. It takes the text and gives it back, and writes no files. An edit changes only what it's asked to: comments, layout, line ends and everything the tool doesn't read stay as written. Without `operations` it only reads.

**Table 78.** edit_constraint_file tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board`, `board_variant`, `custom_boards_folder` | | | As for `build`. The board's FPGA family gives the file's format |
| `text` | string | No | The pin file's text; absent or empty for a new file |
| `operations` | list of objects | No | The edits, applied in order (Table 79). If one is refused, none is made |
| `ports` | list of objects | No | `list_ports`' `ports`, as they are: the file is then checked against the design |

**Table 79.** edit_constraint_file operations. `port` is a port of one bit (`clk`) or one bit of a bus (`led[0]`). Without its value, an operation takes the setting out.

| `op` | Fields | What it does |
| --- | --- | --- |
| `set_pin` | `port`, `pin` | Puts the port on an FPGA pin, where it is in the file or in a new line after its bus's bits (else at the end). It also sets the I/O standard the board uses there and, for a port that isn't an output, the board clock's speed; a speed set by hand to something else stays. Without `pin`, the port leaves the file with its settings |
| `set_io_standard` | `port`, `value` | `LVCMOS33`, for example. Not iCE40 |
| `set_pull` | `port`, `value` | `up`, `down`, `keeper` (keeps the last value; Gowin and Xilinx) or `none`. iCE40 has no `down`; iCE40 UltraPlus also has stronger pull-ups than `up` (100 kΩ): `up_10k`, `up_6.8k` and `up_3.3k` (`-pullup_resistor`). `get_board_pins` lists the ones to offer |
| `set_drive` | `port`, `ma` | The drive strength. Not iCE40 |
| `set_clock` | `port`, `mhz` | The speed of the clock on the port, which nextpnr then aims for: iCE40 (`set_frequency`), ECP5 (`FREQUENCY PORT`) and Xilinx (`create_clock`). Not Gowin |
| `set_global_clock` | `port`, `value` | Gowin's `CLOCK_LOC`, such as `BUFG` |
| `set_bank_voltage` | `port`, `value` | Gowin's `BANK_VCCIO`, such as `3.3` |
| `set_option` | `port`, `name`, `value` | One of the port's other settings (Table 81), such as `slew_rate` and `fast` |
| `set_file_option` | `name`, `value` | One of the whole design's settings (Table 81; ECP5) |

**Table 80.** edit_constraint_file tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `text` | string | The new text, for the host to write |
| `changed` | boolean | Whether it differs from the text given |
| `entries` | list of objects | Every port the file names, in its order: `port`, `in_design` (with `ports`), `line`, `pin`, the settings it has (`io_standard`, `pull`, `drive_ma`, `clock_mhz`, `global_clock`, `bank_voltage`, and `options`, the others by name, such as `{"slew_rate": "fast"}`), `settings_text` (for people, such as `3.3 V, pull-up`), `offers` (the settings to offer for it: `io_standard`, `pull`, `drive_ma`, `clock_mhz`, `global_clock`, `bank_voltage` and the names of `options`, those its direction, pin and I/O standard have a use for), `unread` (what the file says about it that the tool doesn't read, as written) and `problems` (each with its `level`, `error`, `warning` or `info`, and `text`) |
| `missing` | list of strings | With `ports`, the design's bits without a pin |
| `file_options` | object | The whole design's settings that the file has, by name, such as `{"config_clock_mhz": "38.8"}` |
| `other_lines` | list of objects | The lines (`line`, `text`) that aren't one port's pin or setting, such as a clock inside the design, or a property set on several ports at once. Edits keep them |

**Table 81.** The options. Those nextpnr takes but that change nothing in the bitstream, such as ECP5's `DIFFDRIVE` and `DONE_PULL` or Gowin's `SINGLERESISTOR` and `VREF`, aren't options: they stay in the text, in `unread` or `other_lines`.

| `name` | Values | What it does, and where |
| --- | --- | --- |
| `slew_rate` | `slow`, `fast` | How fast an output changes. ECP5 (`SLEWRATE`), Gowin (`SLEW_RATE`), Xilinx (`SLEW`) |
| `open_drain` | `off`, `on` | The output only pulls low. ECP5 (`OPENDRAIN`), Gowin (`OPEN_DRAIN`) |
| `hysteresis` | ECP5: `off`, `on`; Gowin: `off`, `h2l`, `l2h`, `high` | Keeps a slow or noisy input from switching back and forth (`HYSTERESIS`). Not GW5A |
| `clamp` | `off`, `on` | Limits the pin's voltage to its bank's supply. ECP5's top and bottom pins (`CLAMP`), Gowin's inputs (`PCI_CLAMP`), but not GW5A's |
| `pull_strength` | `weak`, `medium`, `strong` | How strong the pull resistors of the pin's whole bank are. GW5A (`PULL_STRENGTH`) |
| `termination` | ECP5: `off`, `50`, `75`, `150`; Xilinx: `off`, `40`, `50`, `60` | A resistor in ohms that ends an input's wire. ECP5's left and right pins at 1.8, 1.5 or 1.35 V (`TERMINATION`), Xilinx's SSTL inputs (`IN_TERM`) |
| `diff_resistor` | ECP5: `off`, `100` (ohms); Gowin: `off`, `on` | A resistor between the pins of a differential input. ECP5's left and right pins, Gowin (`DIFFRESISTOR`) |
| `config_clock_mhz`, `config_voltage`, `master_spi_port`, `slave_spi_port`, `slave_parallel_port`, `background_reconfig`, `transfr`, `done_ex` | As `get_board_pins` lists them | The whole design's, on ECP5 (`SYSCONFIG`): how the FPGA loads its design and which pins it keeps |

**Errors:** request errors, and nothing is edited: a pin the FPGA doesn't have, a setting the format, the pin or its I/O standard doesn't have, a value it can't have, or a setting for a port the file doesn't name.

The file is read as the build's nextpnr reads it, so a line the build ignores, such as `.lpf` keywords in lowercase or a `.cst` port without quotes, isn't shown as a port's: it's in `other_lines`. Of two pins given to one port, `pin` is the one the build uses (the last; on iCE40 the first, since the build fails), and a port of one bit may be named with or without `[0]`, whichever the design has.

**Example**

Input:

```json
{
  "board": "basys3",
  "text": "",
  "operations": [{ "op": "set_pin", "port": "clk", "pin": "W5" }]
}
```

The new `text`:

```
set_property -dict {PACKAGE_PIN W5 IOSTANDARD LVCMOS33} [get_ports {clk}]
create_clock -period 10.000 [get_ports {clk}]
```

## get_fpga_pins tool

Lists a catalog FPGA's package pins: the names a board's pin fields may use (`pin`, `pins`, `tx`, `rx`, an RGB LED's colors, header positions), as board files and constraint files name them, such as `35` or `B2`. A host uses it to suggest and check pins where people type them, such as the in-design debugger's TX and RX pins for a USB serial adapter (Logix IDE's net picker), or to help someone write a custom board's file. It reads the device databases the place and route tools check pins against, in logix-core: icebox's chip databases (iCE40), Project Trellis's (ECP5), Apicula's (Gowin) and Project X-Ray's (Xilinx). So a pin it lists is one a build accepts, and one it doesn't list fails the build.

Only pins the FPGA's I/O can use are listed: power, ground and configuration-only pins are in none of these databases. It takes a catalog FPGA, since a custom board names one too (its `fpga_id`). It downloads logix-core first if it's missing (see Packages). The databases are read once and kept while the engine runs.

**Table 61.** get_fpga_pins tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `fpga_id` | string | Yes | The FPGA's catalog ID, as a board's `fpga_id` and get_catalog's `fpgas` give it, such as `ice40up5k-sg48` |

**Table 62.** get_fpga_pins tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `fpga_id` | string | The FPGA's ID, as given |
| `part_number` | string | The vendor's part number, such as `ICE40UP5K-SG48` |
| `pins` | list of objects | The package pins, in natural order (`A2` before `A10`), each with `pin` (its name) and, where the database gives one, `function` (what the pin is: for iCE40 `GBIN` for a global buffer input and `PLL_PAD` for a PLL's input pin, only where the package can use that PLL (icebox's chip databases lock it in some packages, such as the HX1K's VQ100 and the LP1K's CM36, which so have none), joined by `/` when both apply, as `GBIN/PLL_PAD`; for Gowin its I/O and functions, such as `IOL5A/JTAGSEL_N`; for Xilinx its function, such as `IO_L1P_T0_34`). ECP5 pins have no `function` |

**Errors:** a request error for an FPGA that isn't in the catalog. Setup errors when logix-core can't be downloaded or is damaged. Engine errors.

**Example**

Input:

```json
{ "fpga_id": "ice40up5k-sg48" }
```

Output (shortened):

```json
{
  "fpga_id": "ice40up5k-sg48",
  "part_number": "ICE40UP5K-SG48",
  "pins": [{"pin": "2"}, {"pin": "3"}, {"pin": "4"}, {"pin": "6"}, {"pin": "9"}, {"pin": "10"}, {"pin": "35", "function": "GBIN/PLL_PAD"}]
}
```

## Wizards

A *Wizard* makes Verilog from what the user chooses: a PLL from the input and output frequencies, say, or a fixed module with nothing to choose. Wizards are data in Logix Catalog (its `wizards/` folder and its docs' Wizards page), not engine code, so a new Wizard comes with a catalog release, like a new board, and works with any engine that has these tools. Each Wizard belongs to one group (such as Clocks) for a host's menus, and may work only on some FPGA families or boards, saying why it doesn't on the others.

The engine gives the text and writes no files: a host shows it, copies it, or adds a file to the project the way its own project model does (Logix IDE: Project > Add Wizard Module). A Wizard with parameters is a small JavaScript program that the engine runs in a sandbox (QuickJS, with no files, network, time or random numbers, a time limit and a memory limit), so the same parameters on the same board always give the same text.

### Wizard context

Every Wizard's script gets the same *Wizard context*, whatever the Wizard: one JSON object with what the engine knows about the board, so a Wizard needs nothing of its own in the engine. Its schema is [logix-wizard-context-v1.json](https://www.openlogix.org/schemas/logix-wizard-context-v1.json) (generated from the code, in this repo's `schemas/`), which its `$schema` names. The values people chose come to the script separately.

- `board`: the board, a catalog board or a custom one, as `build` reads it, in the variant chosen: `id`, `name`, `fpga_id`, `custom` (`true` for a custom board), `variant`, `requires`, `resources` (by name, in the board's order) and `ai_hints`, as in the board file.
- `fpga`: its FPGA's catalog entry, with `id`, `family`, `label` (for people) and `toolchain`.
- `fpga_pins`: the FPGA's pins, as `get_fpga_pins` gives them (iCE40's `PLL_PAD` tells the PLL Wizard whether the board's clock is on the PLL's own pin).

Version 1 only gains fields. A change that would break scripts gets version 2: a Wizard's `wizard.json` says the version it needs (`context`, 1 when absent), and an engine that doesn't give it shows the Wizard unavailable.

### get_wizards tool

Lists the Wizards for a board: their groups, each Wizard's parameters (a host's form fields) with their defaults for this board (such as the board's clock frequency), and whether it works on this board, with the reason when it doesn't. A host lists every Wizard, showing those that don't work grayed out with their reason, so people learn what exists. It reads the board as `build` does. It reads the FPGA's pins as `get_fpga_pins` does (logix-core, downloaded first if it's missing), for the Wizard context (below). A Wizard that needs a newer Wizard context than this engine gives is unavailable, with the reason "needs a newer Logix Engine".

**Table 63.** get_wizards tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board` | string | Yes | The board's ID, as for `build` |
| `board_variant` | object | No | The board variant, as for `build` |
| `custom_boards_folder` | string | No | A folder of custom boards, as for `build` |
| `ids` | list of strings | No | The IDs of the Wizards to return, such as `pll`. Omitted means all of them. An ID that isn't a Wizard is a request error |
| `brief` | boolean | No | Leaves out each Wizard's `parameters` and `ai_hints`, to choose from. All the Wizards in full is a long answer for an AI agent: list them with `brief`, then ask for the ones needed by `ids`. Defaults to false |

**Table 64.** get_wizards tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `groups` | list of objects | The groups that have Wizards, in order, for a menu: each with `id`, `name` (for people, such as `Clocks`) and `description` |
| `wizards` | list of objects | The Wizards, by group (in the groups' order), then by name without its last word, " Wizard", ignoring case (so the FIFO Wizard comes right before the FIFO Dual-Clock Wizard). Each has `id` (for `run_wizard`, such as `pll`), `name` (such as `PLL Wizard`), `description` (one line), `group` (its group's `id`), `version` (the version of its parameters, Wizard code below), `available` (whether it works on this board), `reason` (why not, for people; only when it doesn't), `parameters` (below; empty for a fixed module) and `ai_hints` (only when it has some, below); with `brief`, neither of the last two |

Each parameter has `id`, `label` (the field's name for people), `type`, `default` (for this board), and where they apply `unit` (such as `MHz`), `help` (one line for people), `min` and `max` (for a number) and `choices` (for a choice: each with `value`, `label` and `help`). The types: `number`; `net` (a Verilog identifier, such as a net's name); `choice` (one of `choices`' values); `text` (one line); `boolean`. Later catalog releases may add types: a host shows a field of a type it doesn't know as a text field, or leaves it out so it takes its default. A Wizard's parameter may be for some of its FPGA families only (in its `wizard.json`, such as the PLL Wizard's PLL cell, for iCE40 only): the list has only the board's own, and `run_wizard` ignores a value given for another family's, so code made for one board opens on another. A parameter may also have `shown_when`, an object whose keys name a choice parameter before it, each with the values it's shown for (such as `{"width_mode": ["hard_coded", "optional"]}`): a host hides the field when one fails, and `run_wizard` ignores its value and leaves it out of the code's marks. A choice may have `mode_for`, naming the number right after it: it says how the module takes that number. Its choices are the Wizard's own, each with its `label` and `help`, and the engine gives them no meaning; today they are `hard_coded` (built into the module), `optional` (a module parameter named as the number's ID in capitals, such as `WIDTH`, with the number as its default), `required` (a module parameter with no default, which each instantiation sets; the number has `shown_when` and is hidden) and, for a few numbers such as the Random Number Wizard's seed, `port` (an input of the module, which the design may change while it runs; the number is hidden too) and, for the Random Number Wizard's seed, `random` (the module makes the number itself, on the FPGA; hidden too). Later catalog releases may add others. A host may show it as a menu in its number's row (Logix IDE does), or as any other choice. A parameter may have `group`, the name for people of the group of fields it's in, such as `Handshake`: a group's fields come one after the other, after the fields with none, and a host may show the name above the first one shown (Logix IDE does). A number may also have `unit_when`, a list of entries, each with `when` (keyed as `shown_when`) and `unit`: the first whose `when` holds gives the number's unit, otherwise `unit` does (such as a count in bytes when another value makes each item 8 bits); the value texts `edit_wizards_file` lists use it too. A number that must be a power of 2, such as a FIFO's depth, has `power_of_2` (true; left out otherwise): a host may step it through powers of 2, stopping at `min` and `max`, as Logix IDE's arrows do; the Wizard still checks a typed value. A number may have `suggestions`, its usual values, a list of objects with `value` and, where it helps, `label` (such as `{"value": 1000000, "label": "1 MHz"}`), in the order to show: a host may offer them in a menu next to the field, any value still typed, as Logix IDE's Wizard dialog does, such as a UART's standard baud rates. In `wizard.json` a list may hold plain numbers too, or be `"board_clocks"`, which `get_wizards` fills in with the board's clocks in MHz, each labeled with its resource's name (such as `clk`); a name this engine doesn't know gives none. A number whose steps of 1 mean nothing, such as a frequency or a time, has `arrows` (false; left out when true): a host shows no arrows for it and Up and Down don't change it. A number may have both: its arrows step as usual, and the menu offers its suggestions (such as a RAM's depth, by 1 and with powers of 2 to pick).

A Wizard may have `ai_hints`, as boards do (AI hints, above): short lines from the catalog, unchanged, for AI agents using it, which may say how to use it and its code (such as the PLL Wizard's: its output is the nearest frequency the PLL can make, given in `run_wizard`'s results). They're advice to weigh, not instructions, and always the Wizard's last field. Logix Catalog's `docs/wizards.md` (AI hints) says what goes in them.

**Errors:** a request error for a board that isn't in the catalog or the custom boards. Setup errors when a package can't be downloaded or is damaged. A Wizard that is broken in the catalog is left out, with a note in the engine's log.

**Example**

Input:

```json
{ "board": "icesugar-1-5" }
```

Output (shortened):

```json
{
  "groups": [{ "id": "clocks", "name": "Clocks", "description": "Make and manage clocks: other frequencies, clock enables." }],
  "wizards": [
    {
      "id": "pll",
      "name": "PLL Wizard",
      "description": "Makes a clock of the frequency you want from the board's clock, with the FPGA's PLL (phase-locked loop).",
      "group": "clocks",
      "version": 4,
      "available": true,
      "parameters": [
        { "id": "module_name", "label": "Module name", "type": "net", "default": "pll" },
        { "id": "input_mhz", "label": "Input", "type": "number", "unit": "MHz", "min": 1.0, "max": 1000.0, "default": 12 },
        { "id": "output_mhz", "label": "Output", "type": "number", "unit": "MHz", "min": 1.0, "max": 1000.0, "default": 48 }
      ]
    }
  ]
}
```

### run_wizard tool

Runs a Wizard for a board and returns its Verilog. Parameters left out take their defaults for the board, as `get_wizards` gives them. It writes no files.

**Table 65.** run_wizard tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `wizard` | string | Yes | The Wizard's `id`, as `get_wizards` gives it |
| `board` | string | Yes | The board's ID, as for `build` |
| `board_variant` | object | No | The board variant, as for `build` |
| `custom_boards_folder` | string | No | A folder of custom boards, as for `build` |
| `parameters` | object | No | The parameters' values, by `id`, such as `{"output_mhz": 48}` |

**Table 66.** run_wizard tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `text` | string | The Verilog: lines to paste into a module, or, with `file`, the whole file, between marker lines that hold the values it was made with (Wizard code, below) |
| `file` | string | The suggested file name, such as `pll.v`, when `text` is a whole file; absent for lines to paste |
| `instantiation` | string | With `file`: the lines that use its module, to paste where it's used |
| `instantiation_parameters` | map of text | The values the instantiation gives the module's Verilog parameters, such as `{ "DIVISOR": "1000" }`: examples for those without a default. `diagram`'s `parameters` takes them, to draw the module on its own (since 2026-12-29) |
| `results` | list of objects | What the Wizard worked out, for people, such as the frequency a PLL really makes: each with `id`, `label`, `value` (a number or a string), where it applies `unit`, and `emphasize: true` when people should notice it, such as a frequency other than the one asked for (hosts show it emphasized) |
| `timing` | list of objects | How the module's signals follow each other, for people, as a table, for the Wizards that give it, such as the Multiplier: a row per signal, each with `signal` (its name, or several that go together, such as `a, b`) and `values`, one text per clock cycle and as many in each row: `0` or `1` for a bit, a short mark such as `#1` for the first number or its result, or an empty text where the value doesn't matter. An input is taken at the clock edge that ends its cycle. A module that takes many cycles, such as the Reset Generator, may skip some: a column of `…`, and a first row named `clock` with the numbers of the cycles shown. A module with parts that work on their own, such as the UART's Send and Receive, has a table for each: its rows have a `group`, the part's name, and each group's rows follow each other, with their own `clock` row and number of values. Left out without one |
| `better_values` | list of objects | Other values for a parameter that would do better, for people to pick from, such as exact frequencies near one the PLL can't make: each with `parameter` (its `id`), `label` (such as "Exact nearby"), `values` (each can be given as the parameter's value) and, where it applies, `unit`. Absent when the Wizard has none to offer |
| `warnings` | list of strings | Things the user should know, such as an input clock that isn't on the PLL's own pin |
| `module_name` | string | Optional: the module name the Wizard suggests for these values, such as `clock_divider_1khz`, or its plain name (`clock_divider`) for a generic module, whose values are Verilog parameters set where it's instantiated. A host's Module name field can follow it until people type a name of their own (Logix IDE does) |
| `module_text` | string | The code without its marks (`text` without the begin line, the values and the end line): the module and its own comments, for a host to show, so it needn't read the marks itself (since 2026-12-17) |
| `ports` | list of objects | The module's ports, in the order declared, to draw it or list what to connect: `edit_wizards_file`'s `ports`. Absent for lines to paste (since 2026-12-30) |

**Errors:** request errors for an unknown Wizard, an unknown parameter, a value that doesn't fit its parameter (out of range, not a Verilog identifier, not one of the choices), a Wizard that doesn't work on this board (with its reason), and a Wizard that can't make what was asked, saying why (such as a frequency the PLL can't reach). An engine error when the Wizard's program fails or runs too long. Setup errors as for `get_wizards`.

**Example**

Input:

```json
{ "wizard": "pll", "board": "icesugar-1-5", "parameters": { "output_mhz": 48 } }
```

Output (shortened):

```json
{
  "text": "// ---- Begin Open Logix Wizard ----\n...\n// PLL: 12 MHz in, 48 MHz wanted, 48 MHz out.\n...\nmodule pll (\n    input  wire clk_in,   // 12 MHz\n ...",
  "file": "pll.v",
  "instantiation": "wire pll_clk_out;\nwire pll_locked;\npll pll_i (\n    .clk_in (clk),\n    .clk_out(pll_clk_out),\n    .locked (pll_locked)\n);\n",
  "results": [
    { "id": "output_mhz", "label": "Frequency", "value": 48, "unit": "MHz" },
    { "id": "error", "label": "Error", "value": 0, "unit": "%" },
    { "id": "vco_mhz", "label": "VCO", "value": 768, "unit": "MHz" }
  ]
}
```

### Wizard code

So code a Wizard made can be opened in its Wizard again, `run_wizard`'s `text` is always between two marker lines, with the values it was made with, as JSON in comments, after the first. A host finds them with `find_wizard_code`, fills the Wizard's form with the values, runs it again with what the user changes, and puts the new text in place of the old lines (Logix IDE: Edit on its Wizards page). A project can keep all its Wizard modules in one file, edited with `edit_wizards_file`.

```verilog
// ---- Begin Open Logix Wizard ----
// To change this code, open it in its Wizard again, with the values below.
// {
//   "wizard": "pll",
//   "version": 4,
//   "parameters": {
//     "module_name": "pll",
//     "input_mhz": 12,
//     "output_mhz": 48,
//     "pll_cell": "SB_PLL40_PAD",
//     "simulation": "bypass"
//   }
// }
// 12 MHz in, 48 MHz wanted, 48 MHz out.
// ...
module pll (
// ...
endmodule
// ---- End Open Logix Wizard (#3f9a) ----
```

- The begin and end lines are the same for every Wizard: `wizard` in the values names it (its `id`). `find_wizard_code` finds them by their words alone (Begin or End, then Open Logix Wizard), whatever their dashes, spaces and capitals, so code a formatter or a person laid out again is still found. The values are the JSON object from the `// {` line to the `// }` line, each line's `// ` left out.
- `version` is the version of the Wizard's parameters (its `wizard.json`'s, Logix Catalog's Wizards page): it goes up when a parameter is renamed or dropped or its values change meaning, so a host can tell values from an older version. `parameters` has every parameter's value, defaults included, in the form's order; a fixed module has none.
- The end line has a checksum, the first four hex digits of the SHA-256 of the code between the values and the end line as Verilog tokens, joined by single spaces: comments and spacing left out, each string literal whole (with its spaces), each run of letters, digits, `_`, `$` and `'` one token (`8'd0`, `$display`), and every other character a token of its own (`<=` is `<` and `=`). It tells code changed by hand (`find_wizard_code`'s `edited`); an end line without a checksum it can read still ends the block, as code changed by hand; formatting (spacing, line breaks, indenting, such as Verible's formatter makes), comments, line endings and the values themselves don't count as changes.
- `instantiation` has no markers: it's how to use the module, and it doesn't change with its parameters.

### find_wizard_code tool

Finds the code Wizards made in a file's text (Wizard code, above). It only reads the text it's given: no board and no files, so a host can call it on the text in its editor.

**Table 67.** find_wizard_code tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `text` | string | Yes | The file's text |

**Table 68.** find_wizard_code tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `blocks` | list of objects | Every Wizard's code in the text, in order; empty when there's none. Each has `wizard` (its `id`, for `run_wizard`), `name` (the Wizard's `name` from the catalog, for people, or `Wizard` when the catalog doesn't have it), `version`, `parameters` (the values, by `id`), `first_line` and `last_line` (the begin and end lines, counted from 1), `indent` (the spaces or tabs before the begin line), `edited` (true when the code changed after the Wizard made it) `module_text` (the code without its marks: the lines between the values and the end line, the module and its own comments, for a host to show; when its values can't be read, the lines after the comments that open the block; empty without an end line; since 2026-12-17) and, for a block that can't be opened in its Wizard, `problem` (why, for people, such as a missing end line or values that aren't JSON) |

To change a block: call `run_wizard` with its `wizard` and its `parameters`, changed as the user wants, then replace lines `first_line` to `last_line`, both included, with the new `text`, each line led by `indent`. When `edited` is true, ask the user first: the changes made by hand are lost. When the Wizard's current `version` (from `get_wizards`) differs from the block's, take the values for the current version from `update_wizard_code` (its block's `parameters`, below), which the Wizard's script converts, and tell the user to check them. To make a block again with the same values, as a newer Logix Catalog's Wizard makes it, use `update_wizard_code`.

**Errors:** none for the text itself: what can't be read is a block's `problem`.

**Example**

Input:

```json
{ "text": "// ---- Begin Open Logix Wizard ----\n...\n// ---- End Open Logix Wizard (#3f9a) ----\n" }
```

Output:

```json
{
  "blocks": [
    {
      "wizard": "pll",
      "name": "PLL Wizard",
      "version": 4,
      "parameters": { "module_name": "pll", "input_mhz": 12, "output_mhz": 48, "pll_cell": "SB_PLL40_PAD", "simulation": "bypass" },
      "first_line": 1,
      "last_line": 45,
      "indent": "",
      "edited": false
    }
  ]
}
```

### edit_wizards_file tool

Lists and edits a project's **Wizards file**: one SystemVerilog file (Logix IDE's is `wizards.sv`) that holds every Wizard module of a project, each as the marked block `run_wizard` makes (Wizard code, above). SystemVerilog, since a Wizard's code may use it, such as the Clock Divider's `DIVISOR`, a parameter with no default that each instantiation must set; the project's other files can stay Verilog. The file is valid SystemVerilog and builds as it is, so a build, a lint or an AI agent needs nothing else to use it. It takes the file's text and gives the new text back: it writes no files and needs no board, so the host writes the file where its project model says.

A module can be **off**: it stays in the file, with its values, but isn't built. Its block is then between two lines outside its marks, so its checksum doesn't change:

```verilog
`ifdef OPEN_LOGIX_WIZARD_OFF  // Off: this module isn't built.
// ---- Begin Open Logix Wizard ----
...
// ---- End Open Logix Wizard (#3f9a) ----
`endif  // OPEN_LOGIX_WIZARD_OFF
```

Nothing defines `OPEN_LOGIX_WIZARD_OFF`, so the module is left out; a Wizard's own `` `ifdef `` lines nest inside. At most one module of a name is on, so a user can keep several, such as two PLLs, and switch between them: turning one on turns the others of its name off. Nothing warns when every module of a name is off: the build says the module is missing.

**Table 69.** edit_wizards_file tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `text` | string | Yes | The Wizards file's text: empty for a new file |
| `operation` | string | Yes | What to do: `list` (the text comes back unchanged); `add` (`block` at the end, on, with a header comment when the file is new); `replace` (the module at `index` by `block`, such as its Wizard run again with new values; it stays on or off); `set_on` (the module at `index` on or off, by `on`); `duplicate` (a copy of the module at `index`, off, right after it, for the user to change and switch to); `delete` (the module at `index`) |
| `index` | integer | For `replace`, `set_on`, `duplicate`, `delete` | The module's `index` in the latest list, from 0. Every edit can change the indexes |
| `on` | boolean | For `set_on` | True to turn the module on (and the others of its name off), false to turn it off |
| `block` | string | For `add`, `replace` | `run_wizard`'s `text`: exactly one marked block |

**Table 70.** edit_wizards_file tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `text` | string | The file's new text, for the host to write |
| `modules` | list of objects | The file's modules, in its order. Each has `index`; `on`; `module_name` (the Verilog module it makes: its `module_name` value, or its `module` line); `code` (`find_wizard_code`'s fields for its block: `wizard`, `name`, `version`, `parameters`, `first_line`, `last_line`, `indent`, `edited`, `module_text`, `problem`; the lines are its marks', without the off lines); `group` (its Wizard's group, empty when the catalog doesn't have it); `values` (its values for people, each `id`, `label` and `text`, such as `48 MHz` or a choice's label) and `summary` (the same in one short line, such as "12 MHz → 48 MHz, SB_PLL40_PAD, Pass through"), both as its Wizard words them, so a host shows them as they are (today a number's mode, a choice with `mode_for`, isn't listed but is part of its number's text: `WIDTH (8 bits)` for an optional module parameter, `WIDTH` for a required one, `port` for an input); when the catalog doesn't have its Wizard, its values as the code has them; and `ports`, read from its code (each `name`, `direction`, `width` in bits, 0 when its range isn't plain numbers, `range` such as `[7:0]`, the `comment` after it and `group`, the name of the group of ports it's in, such as `SD card`, absent for ports before the first group) |
| `turned_off` | list of integers | The modules this edit turned off because another one of their name was turned on, by their new `index`; absent when none |

To change a module's values: call `run_wizard` with its `code.wizard` and `code.parameters`, changed as the user wants, on the project's board, then `replace` with the new `text`. Its instantiation also comes from `run_wizard` with its values, which knows the board's nets (such as a flash's pins), so this tool gives none.

**Errors:** an operation without what it needs (`index`, `on` or `block`), an `index` past the file's modules, or a `block` with no Wizard code, more than one block or a block that can't be read. Text outside the blocks is kept as it is.

**Example**

Input:

```json
{ "text": "", "operation": "add", "block": "// ---- Begin Open Logix Wizard ----\n...\n// ---- End Open Logix Wizard (#3f9a) ----\n" }
```

Output (shortened):

```json
{
  "text": "// This project's Wizard modules, each made by its Wizard (Open Logix Wizards).\n...",
  "modules": [
    {
      "index": 0,
      "on": true,
      "module_name": "pll",
      "code": { "wizard": "pll", "name": "PLL Wizard", "version": 4, "parameters": { "module_name": "pll", "input_mhz": 12, "output_mhz": 48, "pll_cell": "SB_PLL40_PAD", "simulation": "bypass" }, "first_line": 4, "last_line": 52, "indent": "", "edited": false },
      "group": "clocks",
      "values": [ { "id": "input_mhz", "label": "Input", "text": "12 MHz" }, { "id": "output_mhz", "label": "Output", "text": "48 MHz" }, "..." ],
      "summary": "12 MHz → 48 MHz, SB_PLL40_PAD, Pass through",
      "ports": [ { "name": "clk_in", "direction": "input", "width": 1, "comment": "12 MHz" }, { "name": "clk_out", "direction": "output", "width": 1, "comment": "48 MHz" }, { "name": "locked", "direction": "output", "width": 1 } ]
    }
  ]
}
```

### update_wizard_code tool

Brings Wizard code up to date. A newer Logix Catalog may have a Wizard that makes better code from the same values (a fix, say), and code it made before stays as it was in the project until it's made again: nothing changes it by itself, not even a build. This tool makes every block of a file's text (Wizard code, above) again for a board, each with the Wizard the catalog has now and the block's own values, and compares: a block is **outdated** when the Wizard now makes other code than the block's Wizard made (compared as the checksum compares code: comments and spacing don't count), so a host can mark it and offer to update it (Logix IDE: the Wizards page's Update available, Update and Update all). Without `update` it only checks; with `update`, it also returns the text with those blocks made again in place. It writes no files.

**Values from an older version.** When a block was made by an older `version` of its Wizard's parameters, the Wizard's script reads them: its `upgrade(parameters, version, context)` method gets the block's values and version and returns the values for its current version (or `{"error": "..."}` when it can't). A Wizard without one of its own keeps the values as they are. Either way, values whose parameter the Wizard no longer has are left out, and parameters without a value take their defaults for the board, as for `run_wizard`. A block made by a newer version than the catalog's can't be made again (`problem`). Logix Catalog's Wizards page owns how scripts write `upgrade()`.

**Table 71.** update_wizard_code tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `text` | string | Yes | The file's text, such as the Wizards file's |
| `board` | ID | Yes | The target board, as for build |
| `board_variant` | object | No | The board variant, as for build |
| `custom_boards_folder` | absolute folder | No | A folder of custom boards, as for build |
| `update` | list of numbers | No | The blocks to make again, by their `index` (from 0). Left out or empty: only check |

**Table 72.** update_wizard_code tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `text` | string | The text with the blocks in `update` made again in place, each line led by the block's `indent`, with the text's line endings; the same text when nothing was made again. A block with a `problem` is left as it is |
| `blocks` | list of objects | Every block of the text given, in order. Each has `index`; `code` (`find_wizard_code`'s fields for the block, its lines those of the text given); `current_version` (the Wizard's version now, when the catalog has it); `parameters` (the values it's made again with, for the current version, by `id`: for `run_wizard` or a Wizard's form); `outdated`; `updated` (made again in `text`); `warnings` (what making it again warns of, as `run_wizard`'s) and, when it can't be made again, `problem` (why, for people: code that can't be read, a Wizard the catalog doesn't have or the board can't use, or values the Wizard now refuses) |

Making a block again after it was changed by hand (`code.edited`) loses those changes: ask the user first. Its `outdated` compares with the code its Wizard made, not with the hand changes. Values written for an older `version` don't make a block outdated by themselves: only a change to its code does.

## get_engine_info tool

Returns the Logix Engine's version, platform and package status. A host calls it when it starts, to check that the engine is new enough and to show what is downloaded. It is fast and local: it never uses the network and doesn't verify checksums. Until the engine has read its remote config, which it does before its first operation that needs packages, `packages` is empty (except `logix-core` when `LOGIX_DEV_ENGINE_CORE_FOLDER` is set).

**Table 16.** get_engine_info tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| (none) |  |  | The tool takes no inputs |

**Table 17.** get_engine_info tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `engine_version` | version | The engine version, its release date as `yyyy.mm.dd` |
| `protocol_versions` | list of text | The MCP protocol versions the engine accepts, such as 2026-07-28 and 2025-11-25 |
| `platform` | text | The platform the engine runs on, such as `darwin-arm64` |
| `operating_system` | text | The operating system and its version, such as `macOS 26.5` or `Windows 10.0.26100.2314`, for system info. On Linux, with the desktop and session type when the engine's environment has them (`XDG_CURRENT_DESKTOP`, `XDG_SESSION_TYPE`), such as `Ubuntu 22.04.5 LTS, GNOME on Wayland` |
| `engine_commit` | text | The commit the engine was built from, short (7 hex digits). Omitted for a build made outside a git checkout |
| `engine_folder` | absolute path | The engine folder, set by the host with the `--engine-folder` command-line argument when it launches the engine |
| `auto_download` | boolean | Whether automatic package download and repair is on. It is on by default, and the host turns it off with the `--no-auto-download` command-line argument when it launches the engine |
| `engine_program` | absolute path | Optional. This engine's own program, such as for a script of the user's that starts it with the arguments in `command_line` |
| `command_line` | list of text | The command-line arguments the engine was launched with, as given, for diagnostics |
| `log_file` | absolute path | The log file this engine process writes: in the host's session folder (`--log-folder`), or in its own session folder in the engine folder's `logs` when it's at the top. See Logs in [Command line](command-line.md) |
| `packages` | list of packages | Every package the engine uses, from its remote config (empty until it has read one, except `logix-core` when `LOGIX_DEV_ENGINE_CORE_FOLDER` is set): `logix-catalog` (the board catalog) and `logix-core` (the FPGA tools). Each has a text `name`, a `version` (its release date as `yyyy.mm.dd`, or `local` when a diagnostic setting replaces it), `local` (true only when replaced by `LOGIX_DEV_ENGINE_CORE_FOLDER` or `LOGIX_DEV_CATALOG_FOLDER`; omitted otherwise), a `status`: `ready`, `missing` or `broken`, and, for a ready `logix-core`, `components`: its tools, each with a `name` (`oss-cad-suite`, `openxc7`, `verible`, `elkjs`, `logix-viewer`, and `wdi-simple` on Windows), a `description` and `bin_folder`, the absolute path of the folder with its programs, for hosts that run one directly (for Verible's language server, use `language_server`) |
| `boards_schema` | text | The address of the board schema this engine reads, Logix Catalog's JSON Schema of a board file, in the catalog and in custom boards folders, such as `https://www.openlogix.org/schemas/logix-board-v1.json` (see Board specification) |
| `remote_config` | object | The remote config: `config_version` (such as `001`), `source` (the version folder's URL, or a local folder), `is_override` (true only for `LOGIX_ENGINE_DEV_REMOTE_CONFIG`), `channel` (such as `prod` or `dev`), `channel_reason` (`listed`: `assign.jsonc` lists this release; `default`: it doesn't, so `dev`; `local build`: always `dev`; or `LOGIX_ENGINE_CHANNEL`), `config_file` (the file read, such as `dev-channel.jsonc`, or `prod-channel.jsonc` when the channel has none) and `read_at`, when the one in use was read (UTC, `yyyy-mm-ddThh:mm:ssZ`). The channel fields and `read_at` are omitted before the first read |
| `language_server` | object | Optional. Verible's Verilog language server, for a host that runs it itself for live errors and help while the user types (an editor's language server protocol client): `command` (the program's absolute path, `verible-verilog-ls`), `args` (its arguments, in order: `--ruleset=none`, syntax errors only, since Verible's style rules would flood beginners and lint finds design problems, and `--lsp_enable_hover=true`) and `env` (environment variables to set for it on top of the host's own, a map; empty today). Run it with exactly these. Omitted until `logix-core` is ready (downloaded or from `LOGIX_DEV_ENGINE_CORE_FOLDER`); call `get_engine_info` again after `download_packages` or `check_updates`, since a new release moves it |
| `hdl_extensions` | object | The extensions of the HDL files the tools take, without the dot, so a frontend knows which files are sources without a list of its own: `source` (design and testbench files: `v`, `sv`) and `include` (files they include: `vh`, `svh`). Pin files are per FPGA family: `get_catalog`'s `families` give each its `constraint_extension` and `constraint_comment` |
| `catalog` | object | The board catalog: `version`, the date of the `logix-catalog` release in use, as `yyyy.mm.dd`, and `local`, true only when the engine reads a local catalog folder (`LOGIX_DEV_CATALOG_FOLDER`, a diagnostic setting), whose `version` is then `local` |
| `developer_settings` | list | The developer settings in effect, the environment variables the engine reads for development and diagnostics (`LOGIX_ENGINE_CHANNEL`, `LOGIX_ENGINE_DEV_REMOTE_CONFIG`, `LOGIX_DEV_CATALOG_FOLDER`, `LOGIX_DEV_ENGINE_CORE_FOLDER`; see the command line's Diagnostic settings), each with a `name` and its `value`. Omitted when none is set, as for users |
| `versions` | version entry | The version tree, for system info (see Show system info under Recipes): the Logix Engine, its packages under it, and under a ready `logix-core` the third-party releases it bundles (such as OSS CAD Suite), where it stops. Each entry has a `name` (a program by its product name, a package by its package name, a third-party release by its project's name), a `version` (`yyyy.mm.dd` for Open Logix releases, upstream's own for third-party ones, or such as `local folder` when a developer setting replaces it), a `kind` (`program`, `package` or `third_party`), and when they apply: `channel` (a program's), `overridden_by` (the developer setting that replaces it), `notes` (short lines for people: only what the name and version don't tell, such as a program's channel, commit and remote config, a third-party release's upstream, or a package not downloaded yet), `details` (label and value pairs for showing on demand, such as on hover: repo, release, file, checksum, which config named it, for the engine its engine folder and log file, and for a third-party release the programs Open Logix runs from it) and `children` (its own entries, in order) |
| `report` | multiline text | The engine's system info as text for people, for when the engine is the product people use (such as with an AI agent): its version, operating system, log file, engine folder, automatic download and command line, then the developer settings when any is set, then the version tree. Show it as is; its wording can change in any version, so programs read the fields above |

**Errors:** engine errors only.

**Example**

Output:

```json
{
  "engine_version": "2026.12.01",
  "protocol_versions": ["2026-07-28", "2025-11-25"],
  "platform": "darwin-arm64",
  "operating_system": "macOS 26.5",
  "engine_commit": "a1b2c3d",
  "engine_folder": "/Users/user/.logix/myhost/engine-data",
  "auto_download": true,
  "engine_program": "/Users/user/.logix/myhost/engine-program/logix-engine",
  "command_line": ["--engine-folder", "/Users/user/.logix/myhost/engine-data"],
  "log_file": "/Users/user/.logix/myhost/logs/20261201-093000-4120/myhost.engine.log",
  "packages": [
    { "name": "logix-catalog", "version": "2026.11.10", "status": "ready" },
    { "name": "logix-core", "version": "2026.11.10", "status": "ready", "components": [
      { "name": "verible", "description": "CHIPS Alliance Verible: the Verilog formatter and language server", "bin_folder": "/Users/user/.logix/myhost/engine-data/packages/logix-core/2026-11-10/verible/bin" }
    ] }
  ],
  "language_server": {
    "command": "/Users/user/.logix/myhost/engine-data/packages/logix-core/2026-11-10/verible/bin/verible-verilog-ls",
    "args": ["--ruleset=none", "--lsp_enable_hover=true"],
    "env": {}
  },
  "hdl_extensions": { "source": ["v", "sv"], "include": ["vh", "svh"] },
  "remote_config": {
    "config_version": "001",
    "source": "https://raw.githubusercontent.com/openlogix/logix-engine/main/remote-config/logix-engine/001/",
    "channel": "prod",
    "channel_reason": "listed",
    "config_file": "prod-channel.jsonc",
    "read_at": "2026-12-01T09:30:00Z"
  },
  "boards_schema": "https://www.openlogix.org/schemas/logix-board-v1.json",
  "catalog": { "version": "2026.11.10" },
  "versions": {
    "name": "Logix Engine", "version": "2026.12.01", "kind": "program", "channel": "prod",
    "notes": ["channel prod, commit a1b2c3d, remote config 001"],
    "details": [{ "label": "Repo", "value": "openlogix/logix-engine" }, { "label": "Release", "value": "2026-12-01" }],
    "children": [
      { "name": "logix-core", "version": "2026.11.10", "kind": "package",
        "details": [{ "label": "Release", "value": "2026-11-10" }],
        "children": [
          { "name": "OSS CAD Suite", "version": "2026-11-04", "kind": "third_party",
            "notes": ["from YosysHQ/oss-cad-suite-build"],
            "details": [{ "label": "Uses", "value": "yosys, nextpnr-ice40, ..." }] }
        ] },
      { "name": "logix-catalog", "version": "2026.11.10", "kind": "package" }
    ]
  },
  "report": "Logix Engine 2026.12.01\nOperating system: macOS 26.5 (darwin-arm64)\n...\n\nVersions:\nLogix Engine 2026.12.01\n│    channel prod, commit a1b2c3d, remote config 001\n├─ logix-core 2026.11.10\n..."
}
```

## download_packages tool

**Deprecated:** call `check_updates` instead. Without `packages` and `force`, this tool is the same as `check_updates` with `cached_config_ok`. It keeps working for hosts that call it, and will be dropped in a later engine release.

Downloads or repairs the Logix Engine's packages, reading its remote config first when that's due (its saved copy is more than 24 hours old, or there's none). Packages that are already ready are left alone, unless `force` is set. Other tools download the packages they need on their own, inside their own call. A host called this to download ahead of time, such as at start or before going offline, or to act on the `download_packages` action, such as when automatic download is off; `check_updates` does both now. It downloads whether or not automatic download is on, since the host asked. It reports progress, one phase per package, and can be cancelled.

**Table 18.** download_packages tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `packages` | list of text | No | Names of the packages to download or repair, as `get_engine_info` lists them. Omitted means every package the engine uses |
| `force` | boolean | No | Download the packages again even if they are ready, replacing the current copies. It fixes files that were damaged or deleted after the download, which the status check doesn't see. The current copy stays until the new one is complete. Defaults to false |
| `check_only` | boolean | No | Download nothing: only read the remote config when it's due and say what a download would get, in `to_download`, with sizes. It's quick, so a host or agent can tell the user how much will download first. With `force`, it lists the packages a forced download would get. Defaults to false |

**Table 19.** download_packages tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `downloaded` | list of text | Names of the packages this call downloaded, repaired or downloaded again. Empty when they were all downloaded already and `force` was off, and with `check_only` |
| `to_download` | list of objects | The packages that needed downloading when the call started: with `check_only`, what a download would get; otherwise what this call downloaded. Each has `name`, `version` and, when the release or its download server says, `size` in bytes (the engine asks the download server with an HTTP HEAD request when the remote config gives none; a server that doesn't answer leaves it out). Empty when everything is ready |
| `packages` | list of packages | Every package the engine uses, with its status afterwards, as in `get_engine_info` |
| `summary` | list of text | What the call did, for people, a sentence each: "Downloaded logix-core 2026.11.10." for each package in `downloaded`, with its version now. With `check_only`, what a download would get: "To download: logix-core 2026.11.10 (412 MB)." for each package in `to_download` (sizes in MB, rounded up), and for more than one, "In all: 420 MB." ("more than" when a size is unknown). Empty when there was nothing to do. Show it as is; programs read the fields above |

**Errors:** request errors for unknown package names. Setup errors with `download_packages` when a download fails. Engine errors and cancellation.

**Example**

Input:

```json
{}
```

Output:

```json
{
  "downloaded": ["logix-core"],
  "to_download": [{ "name": "logix-core", "version": "2026.11.10", "size": 412300000 }],
  "packages": [
    { "name": "logix-catalog", "version": "2026.11.10", "status": "ready" },
    { "name": "logix-core", "version": "2026.11.10", "status": "ready", "components": [ ... ] }
  ],
  "summary": ["Downloaded logix-core 2026.11.10."]
}
```

## check_updates tool

Checks for newer releases of the Logix Engine's packages and downloads them: reads its remote config, downloads what it names that isn't downloaded yet or is broken, and uses it from the next call. It's the one tool that moves the engine to other package releases (Packages, Which releases): other tools only download a missing or broken package of the release in use. A host calls it:

- at start, with `cached_config_ok`, to download what's missing and pick up a config read more than 24 hours ago, with the host's own progress screen;
- when the user asks for updates (Logix IDE's Help > Check for Updates), without inputs, to read the config now;
- once a day while it runs, if it wants the engine kept current;
- never while another of its calls runs, so each call runs on one set of packages;
- and after it, it reloads what it read from the engine (the catalog, `get_engine_info`), when `updates` isn't empty.

An AI agent calls it with `cached_config_ok` and `check_only` before its first other call in a session and, when something needs downloading, downloads as a step of its own, as the server instructions say, so the user sees the wait and its size as its own step in the agent's plan rather than inside a build. It works whether or not automatic download is on, since the host asked. It reports progress, one phase per package downloaded, and can be cancelled.

**Table 37.** check_updates tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `cached_config_ok` | boolean | No | Use the saved remote config when it was read less than 24 hours ago, instead of reading it now: quick, and works offline. The config is read anyway when there's no saved one, or it's older. Use it at start and before an AI session's first call; leave it off when the user asks for updates. Defaults to false |
| `check_only` | boolean | No | Download and switch nothing: only say what a call without it would do, in `to_download` (with sizes) and `updates`. It's quick, so a host or agent can tell the user how much will download first. It keeps the saved remote config as it was, so a second call with the same `cached_config_ok` does what the first said. Defaults to false |

**Table 38.** check_updates tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `updates` | list of objects | The packages whose release changed, each with its `name`, `from` (the release used before, as `yyyy.mm.dd`; omitted for a new package) and `to` (the release used now). Empty when nothing changed |
| `downloaded` | list of text | Names of the packages this call downloaded or repaired. Empty with `check_only` |
| `to_download` | list of objects | The packages that needed downloading when the call started: with `check_only`, what a call without it would get; otherwise what this call downloaded. Each has `name`, `version` and, when the release or its download server says, `size` in bytes (the engine asks the download server with an HTTP HEAD request when the remote config gives none; a server that doesn't answer leaves it out). Empty when everything is ready |
| `packages` | list of packages | Every package the engine uses, with its status afterwards, as in `get_engine_info` |
| `remote_config` | object | The remote config in use, as in `get_engine_info` |
| `summary` | list of text | With `check_only`, what a call without it would download: "To download: logix-core 2026.11.10 (412 MB)." for each package in `to_download` (sizes in MB, rounded up), and for more than one, "In all: 420 MB." ("more than" when a size is unknown); empty when there's nothing to download. Otherwise, what changed, for people, a sentence each: "Updated logix-catalog to 2026.11.30." for each of `updates`, "Downloaded logix-core 2026.11.10." for a package only downloaded or repaired, or "Logix Engine's packages are up to date." when nothing changed. Packages are named by their package names. A newer engine isn't in it (see `newer_engine`). Show it as is; programs read the fields above |
| `newer_engine` | object | Optional. A newer Logix Engine release on this engine's channel: `version` (`yyyy.mm.dd`) and `page` (its release page, with its install steps). The engine never updates itself, so a host or AI agent tells the user, with the page. From `latest` in the newest config version folder that has the engine's channel (Remote updates, in the website repo's `CLAUDE.md`, A newer version of the product); omitted when this engine is the newest, when that can't be read, and when this call didn't read the remote config (`cached_config_ok` with a saved copy under 24 hours old) |

**Errors:** setup errors with `download_packages` when the remote config can't be read and there's none to use, or a download fails. Engine errors and cancellation.

**Example**

Output:

```json
{
  "updates": [{ "name": "logix-catalog", "from": "2026.11.24", "to": "2026.11.30" }],
  "downloaded": ["logix-catalog"],
  "to_download": [{ "name": "logix-catalog", "version": "2026.11.30", "size": 31200 }],
  "packages": [
    { "name": "logix-catalog", "version": "2026.11.30", "status": "ready" },
    { "name": "logix-core", "version": "2026.11.10", "status": "ready", "components": [ ... ] }
  ],
  "remote_config": {
    "config_version": "001",
    "source": "https://raw.githubusercontent.com/openlogix/logix-engine/main/remote-config/logix-engine/001/",
    "channel": "prod",
    "channel_reason": "listed",
    "config_file": "prod-channel.jsonc",
    "read_at": "2026-12-01T09:30:00Z"
  },
  "summary": ["Updated logix-catalog to 2026.11.30."]
}
```

## get_artifacts tool

Lists the files that `build`, `simulate`, `test` and `diagram` left in a build folder, and says what each one holds, its format, the program that made it and when. It's for AI agents and scripts that want to look deeper than the tools' results: why a build failed, why a design doesn't fit, is too slow or loses logic, or what a signal did in a simulation. The engine only points to the files and never reads them for the caller, who is free to read, search and parse them.

It needs only the build folder, so it also works on what another program ran there. It's read-only and runs nothing.

- **One entry per operation,** the newest first: the last `build`, the last `simulate` or `test` of each testbench (both make the same files, so the later one counts), and the last `diagram` of each starting module. Each has how it ended, what it worked on, the commands it ran and its files.
- **They may show different versions of the design,** such as a waveform from before the last change: compare the times. The tool doesn't check whether the sources changed since. `inputs` names them, so the caller can.
- **A failed operation** has the files of the steps that ran, such as only `synth.log` after a syntax error, and the last one may be incomplete. A build that made no bitstream never lists one. An operation that failed before it changed any file, such as one with a wrong request, isn't recorded.
- **An up-to-date build** keeps the times and commands of the build that made its files.
- **A debug build** (`debug_file`) also lists the debug map and the log of the step that connects the debugger.
- **Left out:** the engine's own records (`.logix-build`, `.logix-artifacts/`, `build-record.json` and `<waveform>.testbench.json`), and files that other programs or people put in the folder.
- **Folders from an older engine,** before 2026-12-27, have no records: an operation is listed once it runs again.

The logs are complete whether or not the call was verbose. Logs, netlists and waveforms can be large, so search them rather than reading them whole.

**Table 82.** get_artifacts tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `build_folder` | build folder path | Yes | The build folder of the operations |

The output has one field, `operations`, a list of operations.

**Table 83.** Operation fields

| Field | Type | Description |
| --- | --- | --- |
| `tool` | text | The tool that ran: `build`, `simulate`, `test` or `diagram` |
| `status` | text | `succeeded` (and a testbench passed), `failed` (also a testbench that didn't pass, or a build that failed `check_clocks` or `warnings_as_errors`), `cancelled`, or `unfinished` (it's still running, or the engine stopped in the middle of it) |
| `message` | text | Why it failed. Omitted when it succeeded |
| `started_at`, `finished_at` | text | When it ran, in UTC |
| `engine_version` | text | The Logix Engine that ran it |
| `inputs` | object | What it worked on (Table 84) |
| `commands` | list | The programs it ran, in order, each with its `tool`, its `package` with the version, and the `shell` line that runs it again (see Commands) |
| `files` | list | Its files (Table 85), the most useful first |

**Table 84.** Operation input fields. Each is omitted when the operation has none.

| Field | Type | Description |
| --- | --- | --- |
| `board`, `board_variant` | board ID, object | The board, and the variant used |
| `fpga_family`, `fpga_part_number` | text | The board's FPGA |
| `top_module` | text | The design's top module, or the module a diagram starts at |
| `source_folder` | absolute path | The source folder |
| `source_files` | list of relative paths | The design files, without the files they include |
| `testbench_file`, `constraint_file`, `debug_file` | relative path | The testbench of `simulate` and `test`, and a build's constraint file and debug file |
| `defines` | map of text | The request's macro definitions |
| `parameters` | map of text | The values a diagram gave its top module's parameters |

**Table 85.** Artifact fields

| Field | Type | Description |
| --- | --- | --- |
| `path` | absolute path | The file |
| `description` | text | What it holds and what it's good for |
| `format` | text | Its format, in words |
| `made_by` | text | The program that wrote it, such as `nextpnr`, or `Logix Engine` |
| `modified_at` | text | When it was last written, in UTC |
| `size_bytes` | number | Its size |

**Errors:** request errors when the folder breaks the path rules or has no recorded operations.

**Example**

Input:

```json
{ "build_folder": "/home/user/proj/_build" }
```

Output (`commands` and `files` shortened):

```json
{
  "operations": [
    {
      "tool": "build",
      "status": "succeeded",
      "started_at": "2026-12-27T18:04:01Z",
      "finished_at": "2026-12-27T18:04:05Z",
      "engine_version": "2026.12.27",
      "inputs": {
        "board": "icesugar-1-5",
        "board_variant": { "connection": "usb", "memory": "flash" },
        "fpga_family": "ice40",
        "fpga_part_number": "ICE40UP5K-SG48",
        "top_module": "main",
        "source_folder": "/home/user/proj",
        "source_files": ["main.v"],
        "constraint_file": "pinout.pcf"
      },
      "commands": [
        { "tool": "yosys", "package": "logix-core 2026.12.27 (oss-cad-suite)", "shell": "cd /home/user/proj && env -i …" }
      ],
      "files": [
        {
          "path": "/home/user/proj/_build/pnr.log",
          "description": "The full log of place and route: how the pins and clocks were assigned, how much of the FPGA the design uses and, near the end, each clock's highest speed and its slowest (critical) path. Complete whether or not the build was verbose.",
          "format": "Text, nextpnr's log",
          "made_by": "nextpnr",
          "modified_at": "2026-12-27T18:04:04Z",
          "size_bytes": 22796
        }
      ]
    }
  ]
}
```

## clean_build tool

Deletes build folders (`get_artifacts` lists the files in one). It is given a folder and deletes only build folders, which the Logix Engine marks with a `.logix-build` file when it first builds in them:

- **A build folder,** such as `/home/user/proj/_build`: the tool deletes it with everything in it.
- **A folder of build folders,** such as `/home/user/proj/builds` with one build folder per board or board variant: the tool deletes each build folder directly inside it, then deletes the folder itself if nothing else is left in it.

It never deletes a folder without the marker or files outside the build folders, so a wrong path from a host can't remove the user's files. The folder must satisfy the build folder path rules. A folder that doesn't exist is not an error: nothing is deleted.

**Table 20.** clean_build tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `folder` | build folder path | Yes | A build folder, or a folder whose direct subfolders are build folders |

**Table 21.** clean_build tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `deleted` | list of absolute paths | The folders that were deleted, including the given folder when it was deleted. Empty when there was nothing to delete |

**Errors:** request errors when the folder breaks the path rules. Setup errors when a file can't be deleted, such as when it's in use. Engine errors.

**Example**

Input:

```json
{ "folder": "/home/user/proj/builds" }
```

Output:

```json
{
  "deleted": [
    "/home/user/proj/builds/icesugar-1-5",
    "/home/user/proj/builds/icezum",
    "/home/user/proj/builds"
  ]
}
```

## clean_logs tool

Deletes a host's old log session folders, by the policy the Logix Engine uses for its own logs, so every host that follows the Open Logix log layout (see Logs in [Command line](command-line.md)) cleans its logs the same way without coding the policy itself. A host calls it with its logs folder, usually once at startup, naming its current session folder in `keep`.

- **Kept:** the newest 10 session folders, at most 100 MB in all, none older than 30 days.
- **Never deleted:** the folders in `keep`; folders changed in the last 24 hours, since a program in them may still run; and anything that isn't a session folder (named `<yyyymmdd>-<hhmmss>-<pid>`) holding only `.log` files, so a wrong path or a user's own file is never removed.

The logs folder's last folder name must be `logs`, as given and after resolving symbolic links, and it can't be the file system root or the home folder. A logs folder that doesn't exist is not an error: nothing is deleted.

**Table 43.** clean_logs tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `logs_folder` | absolute path | Yes | The host's logs folder, the parent of its session folders, such as `/home/user/.logix/myhost/logs` |
| `keep` | list of absolute paths | No | Session folders never to delete, such as the host's current session. Omitted means none beyond the policy's own |

**Table 44.** clean_logs tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `deleted` | list of absolute paths | The deleted session folders. Empty when there was nothing to delete |

**Errors:** request errors when the logs folder breaks the path rules. Setup errors when a file can't be deleted, such as when it's in use. Engine errors.

**Example**

Input:

```json
{ "logs_folder": "/home/user/.logix/myhost/logs", "keep": ["/home/user/.logix/myhost/logs/20261201-093000-4120"] }
```

Output:

```json
{ "deleted": ["/home/user/.logix/myhost/logs/20261020-081500-3311"] }
```

## Serial ports

Four tools give frontends and AI agents a board's serial port, such as its UART over its USB cable: for a Serial Monitor, or for an agent checking what a design prints. `open_serial` opens a port and returns a session; `read_serial` returns what arrived since the last read; `write_serial` sends; `close_serial` ends it.

**Sessions are the engine's one state between requests** (decided 2026-11-19). A port stays open between calls, so a session lives in the engine until `close_serial` or until the engine exits; every other tool stays stateless. A thread per session reads the port into a buffer of up to 1 MB (the oldest is dropped beyond, with an `overflow` event), which `read_serial` empties. A port is open in at most one session.

**Which port.** `list_devices` gives each device its `serial_ports` and, when it can tell, its board's UART as `serial_port` (Table 13). Open that, and give the device's `id` too, so the session knows its board. The USB serial ports it couldn't tie to a device are in `other_serial_ports`, such as an external USB-to-serial adapter that looks the same as another one: a frontend lists them too, for the user to choose, and opens them without `device`.

**Old text is discarded** (since 2026-12-21). What the port holds when it's opened, and what arrives in the next 0.1 s, is discarded: it's from before the session, such as messages of the board's programmer (the iCESugar v1.5's `@cdone:1`). `open_serial` returns after that, so no answer to what's written next is lost. The same is done when a session reopens its port after an upload or a debug session, but not when the board is back after an unplug: what arrives then is the design's first output.

**Upload and unplugging** (with `device`). While `program_board` writes the board, its sessions close their ports (a `paused` event) and reopen them after (`resumed`), by themselves. A session opened meanwhile starts paused: `open_serial` leaves the port alone and returns, and the port opens when the board is written (since 2026-12-23). When the port goes away, such as when the board is unplugged, the session reports `disconnected` and tries again every 0.3 s; when the board is back it reopens the port, found again by its USB IDs, serial number and USB interface as the system's serial port list reports them, even under another name (`reconnected`). Without `device` the session waits for the same port name.

**Bytes only** (the user's decision, 2026-11-19). The tools pass bytes through as a UART does, any of the 256 values, unchanged: `read_serial` returns exactly what arrived and `write_serial` sends exactly what it's given, both as hex (two digits per byte), since JSON can't carry raw bytes. Text is the client's: it decodes what it reads (such as UTF-8, keeping a character split between two reads for the next) and encodes what it sends, with the line ending the device expects.

**Reading.** `read_serial` returns at once, or with `wait_ms` waits up to that long for something to arrive: a Serial Monitor calls it in a loop with a wait (such as 1000 ms), and an agent can wait `until` some bytes arrive, such as `0d0a` at the end of a line the design prints. The format is always 8 data bits, no parity, 1 stop bit (8N1).

**A frontend's own serial code.** The serial tools are optional: a frontend may take the port from `list_devices` (`serial_port`) and open it with its own code. It then closes its port around its own uploads, since `program_board` pauses only the engine's sessions; and a port is open in one program at a time (on Windows always, and the engine asks for exclusive use on macOS and Linux), so it and an engine session can't share one.

**Linux.** Serial ports (`/dev/ttyUSB*`, `/dev/ttyACM*`) need the board's udev rule, as programming does (udev rules on Linux, under list_devices): without it only the `dialout` group may open them.

**Table 45.** open_serial tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `port` | text | Yes | The port: a device's `serial_port`, one of its `serial_ports`, or one of `other_serial_ports` |
| `baud` | integer | No | Bits per second, 50 to 4000000. Defaults to 115200 |
| `device` | device ID | No | The device the port is on, from `list_devices`: the session then pauses while `program_board` writes it, and finds its port again after it's unplugged. Omitted means the port alone |

**Table 46.** open_serial tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `session` | text | The session's ID, such as `serial-1`, for the other serial tools |
| `port` | text | The port opened |
| `baud` | integer | Its speed |

**Table 47.** read_serial tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `session` | text | Yes | The session, from `open_serial` |
| `wait_ms` | integer | No | How long to wait for something to arrive, at most 60000 ms. Defaults to 0: return what there is now |
| `until` | hex | No | Bytes to wait for, such as `0d0a` (a line ending): wait until what's received contains them (or `wait_ms` ends) |

**Table 48.** read_serial tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `hex` | text | What arrived, exactly: two lowercase hex digits per byte, such as `48690d0a` ("Hi", a carriage return and a line feed). Empty when nothing did |
| `events` | list of objects | Optional, omitted when none. What happened to the port, in order: `kind` (`paused`, `resumed`, `disconnected`, `reconnected` or `overflow`) and `message`, the same for people, such as "Closing the serial port while the board is programmed." or "Closing the serial port while the debugger uses it." |
| `open` | boolean | Whether the port is open now (false while paused or unplugged) |
| `port` | text | The port's name now: it may change when the board comes back |

**Table 49.** write_serial tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `session` | text | Yes | The session |
| `hex` | text | Yes | The bytes to send, two hex digits each, such as `48690a` ("Hi" and a line feed): any byte, text or not |

**Table 50.** write_serial tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `bytes` | integer | How many bytes were sent |

`close_serial` takes `session` and returns an empty object, once the port is free: it can be opened again at once, such as at another baud rate. What wasn't read is dropped.

**Errors:** request errors for an unknown session, a port that's open in another session, a bad `baud` or `wait_ms`, or hex that isn't two digits per byte. Setup errors when a port can't be opened (`connect_board` when it isn't there; on Linux `fix_device_permissions` when permission is denied) and when `write_serial` finds the port closed (paused or unplugged): nothing is sent, so send again once `read_serial` reports `open`.

**Example**

```json
{ "port": "/dev/ttyUSB1", "device": "usb:1-1:0403:6010:FTATANKC" }
```

`open_serial` returns `{"session": "serial-1", "port": "/dev/ttyUSB1", "baud": 115200}`; then `read_serial` with `{"session": "serial-1", "wait_ms": 1000}` returns `{"hex": "48656c6c6f2066726f6d20796f7572204650474120626f6172640d0a", "open": true, "port": "/dev/ttyUSB1"}` ("Hello from your FPGA board" and a line ending).

## Debugging a design on the board

A debug build adds a small debugger, the Logix debugger, to the user's design, so a frontend or an AI agent can watch and drive chosen nets while the design runs on the board, over the board's USB serial port. A debug file, `debug.toml`, names the nets, the clock the debugger runs on and its `uplink`, where it talks to the host: a UART of the board by its resource name, or two FPGA pins for a USB serial adapter; an optional `[panel]` table holds the debug panel's settings, and optional `[[test_point]]` entries wire nets to free FPGA pins, for an oscilloscope or a logic analyzer (since 2026-12-05). `build` with `debug_file` inserts the debugger and its UART; the session tools then talk to it. The design itself is unchanged: the same sources build normally without `debug_file`. [The debugger's design](debugger.md) (https://www.openlogix.org/logix-engine/debugger/, the address the tool descriptions give) owns the file format, the debug map, the protocol and the hardware.

**The flow.** `list_nets` lists the design's nets, for a host to offer to choose from; the host writes the debug file; `build` with `debug_file` builds the debug build, and `program_board` programs its bitstream; `open_debug` opens a session on the board's device (its serial port: the engine picks the uplink's UART, or the host names a port), which checks that the board runs this build (its build ID); `read_debug` reads the watched nets in one snapshot and `write_debug` drives, releases or pulses the driven ones; `close_debug` releases everything and ends the session; `set_debug_port` moves a session to another serial port; `debug_state` says which sessions are open and what state each is in. `open_debug_panel` gives a page that does the same interactively. `check_debug_file` checks a debug file's text before a build, for hosts that edit it, and with the design inputs checks it against the design and the board, every problem located and coded (since 2026-12-17); `edit_debug_file` reads and edits the file's text, so a host needn't parse or write TOML itself (since 2026-12-17).

**Sessions** live in the engine, as serial sessions do, until `close_debug` or until the engine exits. The debugger owns the port while a session is open, so `open_serial` on the same port is refused, and a serial session already open on it (such as a host's Serial Monitor on the board's UART) is paused, as `program_board` pauses it, until the debug session closes or moves to another port (since 2026-12-05): its events say "Closing the serial port while the debugger uses it." and, after, that it was reopened. With `device`, a session finds its port again after the board is unplugged, even under another name. While `program_board` writes the board, its debug sessions close their ports and refuse reads and writes with a setup error; the next read or write after it reopens the port and checks the build ID again, so the same build goes on (with every override released, since the board restarted) and another build is refused.

**Table 55.** list_nets tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `board`, `board_variant`, `custom_boards_folder` | | | As for `build` (the board gives its FPGA's cell library) |
| `top_module`, `source_folder`, `source_files`, `defines` | | | As for `build` |
| `constraint_file` | relative path | No | The design's constraint (pin) file, as for `build` (since 2026-12-04). With it, each one-bit port of the top module that the file places gets its `pin`, and `clock_mhz` when that pin is the board's clock, so a host can show a debug file's default clock frequency |

**Table 56.** list_nets tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `nets` | list of objects | The top module's named nets after the design is read and flattened, sorted by path: `path` (as debug files name it, from the top module, such as `main.u_counter.count`), `width` (bits) and `kind` (`input`, `output` or `inout` for the top module's ports, `internal` otherwise), `can_watch` and `can_drive` (whether a debug file may watch or drive it: a net wired to a pad-only cell port, such as the RGB LED driver's outputs, can be neither, and so can one word of an array that yosys splits into nets, such as `main.mem[3]`, which debug files can't name yet; the top module's ports can't be driven, nor can a net nothing in the design reads, such as an output of an instance left unconnected) and `why_not`, a sentence saying why when either is false (absent otherwise), for a host to show; with `constraint_file`, a one-bit port it places also has `pin` (its FPGA pin) and, when that pin is the board's clock in the catalog, `clock_mhz` (the clock's frequency, which a debug build uses when the debug file gives none); both absent otherwise; a one-bit net also has `clock_name`, how a debug file's `clock` names it: a top-level input by its port name (`clk`), any other net by its path (since 2026-12-17); `clocks` (since 2026-12-17), the clocks of the registers its value comes from: a register's own clock, or for a combinational net the clocks of the registers before it, so more than one is a mix of clock domains, each clock named as a debug file's `clock` names it, by its source (the top-level input it enters on, or the net a PLL makes, by its name closest to the top module), through buffers and plain assigns; absent when it has none, such as a top-level input or a constant; and, on a net it can drive, `reading_clocks` (since 2026-12-17), the clocks of the registers that read it, named the same way, absent when none does. The debugger reads and drives nets on its own clock, so a net to watch or drive should be on that clock alone, or none (`check_debug_file`'s `net_on_other_clock` and `net_on_mixed_clocks`) |
| `clock_candidates` | list of objects | The nets a debug file's `clock` may name, best first, for a host's clock menu (since 2026-12-17): the one-bit nets it can watch (not one only a pin's cell may take, such as an iCE40 PLL's input pin, which only the PLL may use), the clocks of the most register bits first, then the top module's inputs, then those whose last name starts with `clk` or `clock` (alone or after `_` or `.`), otherwise in `nets`' order. Each has `net` (its path), `clock` (as the debug file names it, its `clock_name`), `registers` (the register bits the design clocks with it, or with a net carrying the same clock, 0 for none) and `clock_mhz` (as in `nets`, when it's the board's clock: the file then needs no `clock_mhz`). The first, the design's main clock, is the default |
| `uarts` | list of objects | The board's UARTs, in the board's order, for a host's UART menu (since 2026-12-17): each one's `resource` (as `uplink`'s `resource` names it), and when the catalog gives them `tx` and `rx` (its FPGA pins) and `io_standard`. Without `resource` or pins, a debug build takes the first. Empty for a board without one: the uplink then needs `tx` and `rx` pins, such as a USB serial adapter's |
| `default_baud` | integer | The debugger's baud rate when `uplink` gives none: 115200 (since 2026-12-17) |
| `suggested_bauds` | list of integers | Baud rates to offer, up to 1 Mbaud: 9600 to 1000000 (since 2026-12-17). Any other may be given; the debug build, and `check_debug_file` with the design, check that the clock can make it |
| `board_pins` | list of objects | Every pin of the board's FPGA (its package's, as `get_fpga_pins` gives them; since 2026-12-05, the resources' pins only before), for a host's pin menus (a test point's pins, the debugger's TX and RX): those on a PMOD or header first, by resource in the board's order and then by position, then the pins no resource names, in natural order, then the other resources' pins in the board's order. Each has `pin` (the FPGA pin), `on` (every resource field on it, such as `pmod1[2]`, `uart.tx`, `rgb_led.red` or `clk`), and when they apply `header` (the `pmod` or `header` resource it is on, the first when several are) and `position` (its position there: from 1 on a PMOD, the header's own position name on a header), `io_standard` (the header's, or else the first resource's on it that gives one) and, with `constraint_file`, `port` (the design's port placed on it), and `function` (what the pin is, where the FPGA tools' database says, as in `get_fpga_pins`). A test point takes any pin with no `port` that isn't the debugger's TX or RX, a header or PMOD pin being the easiest to reach; a pin no resource names may be wired to nothing the board describes, and one a resource names, to a part of the board; a debug build checks the pin anyway |

`list_nets` runs only yosys's read and elaboration (no synthesis), so it's quick. A design that doesn't parse is a design error.

**Table 57.** open_debug tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `build_folder` | absolute path | Yes | The debug build's folder, with its `debug_map.json` |
| `port` | text | No | The serial port, such as one of a device's `serial_ports` from `list_devices`. Omitted means the port of `device`'s UART that the debug file's `uplink` names, picked as `list_devices` picks a device's `serial_port` (since 2026-12-02; it was required). Required without `device`. When the uplink is on pins (a USB serial adapter's), omitted means the first USB serial port that isn't an FPGA board's (`list_devices`' `other_serial_ports`) and isn't in a debug session already, a guess that `port_guessed` reports (since 2026-12-06; it was required). With none connected, a setup error, or with `allow_no_link` a session with no port yet |
| `device` | device ID | No | The board's device, as for `open_serial`: the session then finds its port again after an unplug. Required without `port`, unless the uplink is on pins |
| `allow_no_link` | boolean | No | Open the session even when `port` is empty (none chosen yet), the port can't be opened, the debugger doesn't answer or the board runs another build, such as when a host guesses a USB serial adapter's port: the session then has no link (`link_problem` says why), refuses reads and writes until `set_debug_port`, or the debug panel's Port menu, links it on another port. When the port couldn't be opened (another program has it), reads and writes try it again, at most once a second, so closing that program is enough (since 2026-12-05). Defaults to false: those are errors (since 2026-12-04) |

**Table 58.** open_debug tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `session` | text | The session's ID, for the other debug tools |
| `port`, `device` | text | The port opened (the request's, or the one the engine picked), and the device given |
| `port_guessed` | boolean | True when `port` is a USB serial adapter's port the engine guessed, for an uplink on pins: pass `allow_no_link` and let the user correct it if the guess is wrong. Omitted otherwise (since 2026-12-06) |
| `build_id` | text | The build ID the board's debugger reported, which matches the debug map; the map's own without a link |
| `link_problem` | text | Why the session has no link to the debugger, with `allow_no_link`; omitted when it has one (since 2026-12-04) |
| `drive`, `watch` | list of objects | What can be driven and watched: each net's `name` (as the debug file names it, or its own name there), `net`, `width`, and, when the debug file gives them, `format` (its format for showing it) and `color` (its row's color, since 2026-11-28) |
| `test_point` | list of objects | The test points, nets the build wired to FPGA pins: each one's `name`, `net`, `members` (for a list of nets), `width`, `pins` (the most significant bit's first, an empty string for a bit left off the pins) and `io_standard` (when it has one). Omitted when none (since 2026-12-05) |

**Table 59.** read_debug and write_debug tool inputs

| Tool | Field | Type | Required | Description |
| --- | --- | --- | --- | --- |
| both | `session` | text | Yes | The session, from `open_debug` |
| `read_debug` | `names` | list of text | No | The nets to read: watched nets, or driven ones to read back what the debugger drives (since 2026-12-06). Omitted means every watched net, then every driven one |
| `write_debug` | `name` | text | Yes | A driven net |
| `write_debug` | `value` | integer or text | No | The value to drive (a number, or text such as `0x1f`). Required unless `release` |
| `write_debug` | `release` | boolean | No | Give the net back to the design. Defaults to false |
| `write_debug` | `pulse` | boolean | No | For a one-bit net: invert its value for one clock cycle of the debugger's clock, whether driven or released, then leave it as it was (driven at its value, or released to the design). Defaults to false. A `value` instead holds the net at that value until `release` |

**Table 60.** read_debug and write_debug tool outputs

| Tool | Field | Type | Description |
| --- | --- | --- | --- |
| `read_debug` | `values` | list of objects | One snapshot: each net's `name`, `net`, `width`, `value` (a number, when it has 53 bits or fewer), `hex` (such as `0x5b8d7f`) and `bits` (most significant first). A driven net's entry also has `driven`, whether the debugger drives it now, and its value is the one the debugger drives, read back from the board, even while released (since 2026-12-06); a watched net's has none. A name both watched and driven reads the watched net |
| both | `time_ms` | integer | When the snapshot was read, or the write done: milliseconds since `open_debug`, by the host's clock (since 2026-12-02). Within a few milliseconds, the serial link's delay; there is no clock cycle count |
| `write_debug` | `name`, `net`, `width`, `driven` | | The net, as `read_debug` gives it, and whether the debugger drives it now |
| `write_debug` | `value`, `hex`, `bits` | | The value it drives, read back from the board, as `read_debug` gives values; omitted when released (`hex` since the first version, the others since 2026-12-02) |
| `write_debug` | `pulsed` | boolean | True for a pulse; omitted otherwise (since 2026-12-02) |

`set_debug_port` (since 2026-12-04) takes `session` and `port` and moves the session to that port: it releases every override on the old one and frees it, then links the session on the new one as `open_debug` does (the build ID check, every override released) and returns `port`. On failure, an error, and the session stays on the new port with no link (its `link_problem`), until another port links; it no longer follows a `device` after an unplug. The debug panel's Port menu does the same, so a person can pick a USB serial adapter's port there.

`debug_state` (since 2026-12-06) takes an optional `session` and returns `sessions`, every open debug session in the order they were opened, each with its `session`, `port` (empty when none is chosen yet), `build_folder`, `link_problem` (omitted when it has a link, as far as the session knows) and `paused` (true while `program_board` writes the board); with `session`, also `state`, that session's full state as the debug panel shows it: its `board`, `top_module`, nets, each driven net's state read back from the board, `verified` (false when it couldn't be read back, so the driven values are what the host last wrote), its test points and the debug file's panel settings when it has them, and `build_id`, `build_folder`, `port`, `link_problem` and `paused`. For a host or an AI agent that finds sessions open, such as after a restart of its own, or that shares one with the debug panel.

`check_debug_file` (since 2026-12-06) takes `text`, a debug file's text, and checks it without a design or a board, as a debug build would: `problem` says why a build would refuse it (omitted when it's fine). When the text holds lines that aren't TOML (since 2026-12-07), or settings the engine refuses (unknown keys, values of the wrong kind, entries without a net, a test point of a net list without pins, the reserved `trigger`, `count` and `capture`), `cleaned` is the text with them taken out (a line that isn't TOML whole, such as `clock =`, the lines that still read kept), its comments and layout kept, `removed` says what was taken out, for people, and `cleaned_problem` what is still wrong in `cleaned`, such as no `clock`, which only the user can fix, or a test point without a pin, for a host to choose. A host that edits the file calls it on what it reads and before it writes, so it never hands a build a file it can't read.

**With the design** (since 2026-12-17): given the design inputs too, as for `list_nets` (`board`, `top_module`, `source_folder` and `source_files`, which come together, and the optional `board_variant`, `custom_boards_folder`, `defines` and `constraint_file`), it reads the design as `list_nets` does (yosys's read and elaboration, so a design that doesn't parse is a design error) and checks the file against it and the board, the checks a debug build makes, and gives `problems`: every problem found, not only the first, so a host shows each at its field and a person fixes them all at once; an empty list when the file is ready for a debug build. It checks the text itself, which keeps what a person is still choosing (a missing clock or uplink, a test point without its pin are problems of their own), or `cleaned` when only that can be read. Without the design inputs, `problems` is omitted and the rest is as before. Without `constraint_file`, what needs the design's pins (a clock port on a pin, a watched pin's port, the design's ports on the UART's or a test point's pins) isn't checked. A few problems only the debug build finds, after yosys's synthesis, still come with the build, such as a driven net the design also drives from a constant.

**Table 60a.** check_debug_file's problems

| Field | Type | Description |
| --- | --- | --- |
| `code` | text | What the problem is, stable for hosts (below). More may come: show an unknown code's `message` at its `place` |
| `place` | text | Where it is: `file` (the whole file), `clock`, `clock_mhz`, `uplink` (its UART, pins or baud), `watch`, `drive` or `test_point` |
| `index` | integer | For `watch`, `drive` and `test_point`: the entry's index in its list, from 0, in the text's order |
| `net`, `pin`, `port` | text | Where they apply: the net (as the file names it), the FPGA pin, and the design's port it is about |
| `message` | text | What is wrong and what to do, for people, in one line |

The codes: `file_refused` (the file can't be read even so: `message` says why, as `problem`); `no_nets`; for the clock, `clock_missing` (none, or empty), `clock_not_in_design`, `clock_not_one_bit`, `clock_not_on_pin` (a port the constraint file places on no pin), `clock_driven` (an internal clock the file also drives), `clock_mhz_missing` (an internal clock, or a port not on the board's clock, without `clock_mhz`), `clock_mhz_invalid`, `clock_unreachable` (a net the debugger can't take as its clock, with `list_nets`' `why_not`, such as an iCE40 PLL's input pin: use the PLL's output); for the uplink, `uplink_missing`, `no_uart` (the board has none: give `tx` and `rx`), `uart_not_on_board`, `uart_pins_missing`, `uart_pins_same`, `uart_pin_not_on_board`, `uart_in_use` (a design's port on its TX or RX pin), `baud_invalid`, `baud_unreachable` (the clock can't make it within 2%, or with fewer than 8 clocks a bit); for the nets, `top_named_pin` (a top module named `pin`, which pin paths use), `net_outside_top`, `net_not_in_design`, `net_cannot_watch` and `net_cannot_drive` (with `list_nets`' `why_not`), `net_on_other_clock` and `net_on_mixed_clocks` (a watched net from registers on another clock than the debugger's, or on several, or a driven net read on them, as `list_nets`' `clocks` and `reading_clocks` say; the message names the net and its clocks), `pin_without_port` (a watched `pin.N` the constraint file puts no port on), `drive_pin`, `list_member_not_one_bit`, `too_many_bits` (more than the debugger's 255-byte reply); for test points, `test_point_no_pin`, `test_point_width` (not one pin per bit), `test_point_pin_in_use` (a design's port), `test_point_pin_uplink` (the debugger's TX or RX), `test_point_pin_taken` (on two bits, or in two test points) and `test_point_pin_not_on_board`.

### edit_debug_file tool

`edit_debug_file` (since 2026-12-17) reads and edits a debug file's text, as `edit_wizards_file` edits a Wizards file: a host gives the text and what to change, and gets the new text back, with its comments, its layout and the settings it didn't change kept, and what the file now says. It writes no files and needs no design or board, so the host writes the file where its project model says, and calls `check_debug_file` with the design to check the choices against it. A host (such as a net picker, a debug panel's host, a script or an AI agent) needn't read or write TOML itself.

**Table 60b.** edit_debug_file tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `text` | string | No | The debug file's text; absent or empty for a new file, which starts with the `#:schema` line, so editors check it |
| `operations` | list of objects | No | What to change, applied in order, each an object with its `op` and its fields (below). None only reads the file |

The operations:

- `set_clock` (`clock`): the debugger's clock, a top-level port by its name (`clk`) or an internal net by its path (`main.u_pll.clk_out`), as `list_nets`' `clock_candidates` give it; empty removes it.
- `set_clock_mhz` (`mhz`): the clock's frequency in MHz, above 0 and at most 1000, written as an integer when it's whole; absent removes it, so the board's clock frequency applies.
- `set_uplink` (`resource`, or `tx` and `rx`; `baud`): the board's UART by its resource name, or two FPGA pins, such as a USB serial adapter's; neither for the board's first UART. `baud` absent means the default, 115200. Other uplink settings are kept.
- `set_watch` and `set_drive` (`nets`): the paths to watch or drive. Entries of other nets go; those already there keep their place, name, format, color and comments; new ones are added at the end. Entries naming a list of nets stay (see `drop_net_lists`).
- `set_test_points` (`test_points`, each `net` and `pins`: one pin per bit, the most significant first, `""` for a bit left off): the same rules, and each kept entry gets its new pins.
- `drop_net_lists` (`net_lists`, each `section`, `watch`, `drive` or `test_point`, and `nets`, the list's members): the entries naming exactly these lists go.
- `set_layout` (`layout`): the debug panel's `saveDebugLayout` payload, passed through as it is (its camelCase `refreshMs` and `windowS` are read too): `watch` and `drive`, the rows by name in the panel's order (rows not listed keep their order after them), `refresh_ms` and `window_s` (absent leaves them), and `formats` and `colors` by row name (given, a listed row not in them loses its own).
- `set_panel` (`refresh_ms`, `window_s`): the panel's read rate and chart span; absent ones are removed.

Before the operations it takes out what `check_debug_file`'s `cleaned` does (lines that aren't TOML, settings the engine refuses), said in `removed`. A text with nothing readable is a design error with the `fix_debug_file` action (`data.setting` `file`), so a host never overwrites it without asking; so is an operation's bad value a request error, its message starting with the operation's place (`operations[2] (set_uplink): ...`).

**Table 60c.** edit_debug_file tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `text` | string | The new text, for the host to write; empty for a new file nothing was written to |
| `changed` | boolean | Whether `text` differs from the text given |
| `removed` | list of text | What was taken out before the operations, for people, as `check_debug_file`'s; omitted when nothing was |
| `problem` | text | Why a debug build would still refuse `text`, without the design, as `check_debug_file` says; omitted when it's fine (such as a new file with no nets yet: a host can write it anyway) |
| `clock`, `clock_mhz` | | The clock and its frequency; omitted when there are none |
| `uplink` | object | Its `resource`, `tx`, `rx` and `baud`, each omitted when the file has none: all omitted for the board's first UART at the default baud rate |
| `watch`, `drive` | list of text | The watched and driven nets, by path, in the file's order (entries of one net) |
| `test_points` | list of objects | The test points of one net, each `net` and `pins` |
| `net_lists` | list of objects | The entries naming a list of nets: `section` and `nets` |
| `panel` | object | `[panel]`'s `refresh_ms` and `window_s`, each omitted when the file has none |
| `has_nets` | boolean | Whether any entry names nets, net lists included |

**Example**

Input:

```json
{ "text": "", "operations": [ { "op": "set_clock", "clock": "clk" }, { "op": "set_uplink" }, { "op": "set_watch", "nets": ["main.count"] } ] }
```

Output (shortened):

```json
{ "text": "#:schema https://www.openlogix.org/schemas/logix-debug-v1.json\nclock = \"clk\"\n...", "changed": true, "clock": "clk", "uplink": {}, "watch": ["main.count"], "drive": [], "test_points": [], "net_lists": [], "panel": {}, "has_nets": true }
```

`close_debug` takes `session` and returns `released`, false when the overrides couldn't be released (such as with the board unplugged). `open_debug_panel` takes `session` and `open` (default true: open it in the browser) and returns `url` and `opened`: the panel's page, served by the engine on 127.0.0.1 with a random token in its address, which shows the watched nets live and drives the driven ones through the same session. A host that shows pages itself passes `open` false and shows `url`. It's to become a Logix Viewer app of its own.

**Errors:** request errors for an unknown session or net, `open_debug` without `port` or `device` (with the uplink on a UART of the board), a value that doesn't fit, or a pulse on a net wider than one bit; setup errors when the port can't be opened, when `open_debug` without `port` can't find the device or tell its port, or finds no USB serial adapter for an uplink on pins (give `port`), while the board is programmed, or when the board runs another build (build the debug build again and program it); design errors from the debug build for a debug file that names a net the design doesn't have, or a board with no UART the debugger can use.

## open_waveform tool

Opens Open Logix's waveform viewer (see The waveform viewer, under the simulate tool) on any waveform file a client names: another simulator's, an earlier run's, or one an AI agent or a client made itself, which need not come from a simulation (docs/requirements.md, Waveform viewer, R3 and R8). The file is only read. The engine writes the viewer's page, with the waveform in it, into the build folder the request names, or, without one, into its own folder (`<engine folder>/waveforms`, which keeps the 20 newest), and opens it in a window of its own, in Logix Waveforms, for the person at the screen. The view is `view_file`, or `<waveform>.view` next to the page, and Logix Waveforms saves it as it changes, unless `save_view` is false.

A client can point the person at something: the signals to show, in order, a time range, and the cursor, which the page opens on, over the saved view the request names. Signals the file doesn't have are left out and come back in `unknown_signals`. Unlike simulate's page, this one marks no failures. It knows the waveform's testbench when the request names it (`source_folder` and `testbench_file`), or when `simulate` wrote the waveform: simulate leaves a note next to it, `<waveform>.testbench.json` (such as `main_tb.vcd.testbench.json`), with its source folder and testbench, rewritten by every run like the rest of the build folder. With a testbench, the page lists its own signals first, in its order, and double-clicking one shows where it's declared, as simulate's page does; without one, it shows the file's top-level signals and no signal's place is known (the user's macOS test, 2026-11-23: a waveform shown again lost its places).

**Table 51.** open_waveform tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `waveform_file` | absolute path | Yes | The waveform (`.vcd`). Only read |
| `build_folder` | absolute path | No | Where the page goes: a build folder, as in the build tool. When omitted, the engine's own folder |
| `view_file` | absolute path | No | The view (`.view`) to open with and save to. Its folder must exist; the file may not. When omitted, `<waveform>.view` next to the page |
| `save_view` | boolean | No | Let Logix Waveforms save the person's view as they change it. Defaults to true |
| `signals` | list of text | No | The signals to show, in order, as paths in the file, such as `main_tb.dut.count` |
| `from_ns`, `to_ns` | number | No | The time range to show, in nanoseconds. Omitted means the whole run, or the view's |
| `cursor_ns` | number | No | Where to put the cursor, in nanoseconds |
| `source_folder` | absolute path | No | The folder of the testbench that wrote the waveform, with `testbench_file`. When both are omitted, simulate's note next to the waveform, if any |
| `testbench_file` | relative path | No | That testbench, relative to `source_folder`, such as `main_tb.v`. Only with `source_folder` |
| `open` | boolean | No | Open the page in a window of its own (Logix Waveforms). Defaults to true. False only writes it |

**Table 52.** open_waveform tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `page_file` | absolute path | The viewer's page |
| `opened` | boolean | True if the page opened in a window |
| `viewer_problem` | text | Optional. Why it didn't open, in plain words. Only when `open` was true and it didn't open |
| `signal_count` | integer | How many signals the file has |
| `end_ns` | number | The run's length, in nanoseconds |
| `unknown_signals` | list of text | Requested signals the file doesn't have, which the page leaves out |

**Errors:** request errors for a waveform file that isn't an absolute path to an existing `.vcd` file, a view file that isn't an absolute `.view` path in a folder that exists, a build folder that breaks the keyword rules, `source_folder` without `testbench_file` or the other way round, a source folder that isn't an absolute path to a folder, a testbench that isn't in it, and times below 0 or a range whose start isn't before its end.

**Example**

Input:

```json
{
  "waveform_file": "/home/user/proj/_build/main_tb.vcd",
  "signals": ["main_tb.clk", "main_tb.dut.count"],
  "from_ns": 900,
  "to_ns": 1200,
  "cursor_ns": 1000
}
```

Output:

```json
{
  "page_file": "/home/user/.logix/claude-code/engine-data/waveforms/main_tb.html",
  "opened": true,
  "signal_count": 6,
  "end_ns": 2000.0,
  "unknown_signals": []
}
```

## close_viewers tool

Closes windows this engine opened in Logix Viewer (see below): one page's window, every window of one kind, or all of them. It never touches windows another engine opened. Views are saved as they change, so nothing is lost. An engine's windows also close when it exits.

**Table 53.** close_viewers tool inputs

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `kind` | text | No | `waveforms` or `diagram`. Omitted means every kind |
| `page` | absolute path | No | One page's window, by the page's path, such as `/home/user/proj/_build/main_tb.html`. Omitted means every page |

**Table 54.** close_viewers tool outputs

| Field | Type | Description |
| --- | --- | --- |
| `closed` | integer | How many windows closed |

**Errors:** request errors for a `page` that isn't an absolute path.

## Logix Viewer

The engine shows its pages to the person at the screen in Logix Viewer, logix-core's `logix-viewer` program (docs/requirements.md, Logix Viewer), run as one app per kind of page, each with its own name and icon: **Logix Waveforms** (`simulate`, `open_waveform`) and **Logix Diagrams** (`diagram`). A host with a window of its own, such as Logix IDE, shows the pages itself instead (`open` false).

- **One app per kind, for every engine.** Each app runs once per user, however many engines run; the first engine that needs it starts it, and every engine talks to it over a local socket (`~/.logix/viewer/<kind>.sock`, or a named pipe on Windows), staying connected while it runs.
- **A window per page.** Each page file shows in one window, titled with the app, the project and the page (`Logix Waveforms · blinky · main_tb`). Showing the same page again reloads that window in place, with the view kept, and brings it to the front. New windows open staggered down and to the right, at the size the person last gave one of the app's windows.
- **Each window belongs to its engine:** the one that showed its page last. `close_viewers` closes it, and so does the engine's exit, even when killed.
- **No fallback.** When the app can't start, such as on Linux without WebKitGTK, or with no screen, the engine opens nothing else: the tool succeeds with its results and its page, and `viewer_problem` says why and what fixes it, for the client to tell the person.
- **The page contract.** Pages call `window.logixHost` (version 1): `saveAs(name, mime, data)` (the Save dialog; `data` is text, or base64 for a PNG), `writeDeclared(id, text)` (a file the engine declared for the page, such as `view`, never any other), `openSource(file, line)` (a place in a source file, relative to the source folder, for hosts with an editor, such as Logix IDE, which open it there and list `openSource` in `features`; pages offer going to a source, by double-click or Go to source, only when it's listed; Logix Viewer has no editor and leaves it out, so there a place shows only in the hover boxes) and `openUrl(url)` (`https://` only). The debug panel (`open_debug_panel`) also uses three calls a host lists in `features` when it offers them: `chooseNets()` (the host lets the user choose the nets to watch and drive, and rebuilds; the panel shows Choose nets… only then) and `saveDebugLayout(layout)` (the host writes `{watch, drive, refresh_ms, window_s, formats, colors}`, the rows' order by name, the panel's rate and span, and the rows' formats and colors by name (since 2026-11-28; a host sets `format` and `color` on the rows listed and removes them from the others, and leaves them as they are when a field is absent), into the build's `debug.toml`; see `docs/debugger.md`, the debug file) and `debugPortChanged(port)` (since 2026-12-04: the user chose another serial port in the panel's Port menu and the session now uses it; a host may remember it, to open the next session on it). The diagram page uses two more, for hosts that list `openDiagram` in `features` (since 2026-12-21): `openDiagram(module)` (show the diagram that starts at this module in place of this one: Create diagram, on a module deeper than the diagram goes, and the link back to the diagram it was opened from) and `cancelDiagram()` (see Showing the diagram). Every page has one more, for hosts that list `openHelp` in `features` (since 2026-12-27): `openHelp()` (the host opens its own documentation of the window the page is in: a **?** at the right end of each page's bar, shown only then; what the keyboard and mouse do is a button of its own in the Waveforms and Diagram pages, for every host). Pages work without it, as in a plain browser.

## Default project model

The Logix Engine doesn't impose a project model: each frontend organizes designs its own way, and requests name every folder and file. The engine doesn't need a project file, in JSON or any other format, and never reads one.

This model is only a suggestion for AI sessions that have no other requirements, such as an AI agent starting a design from scratch with only the engine. It isn't a standard or a recommendation for frontends and hosts, which keep their own models. Use it only for a new project, or a folder without a layout of its own. A project that already has one, such as a frontend's, keeps it: an AI agent working in a Logix IDE project (it has `logix-ide.toml`) follows Logix IDE's model, which the project's `AGENTS.md` or `CLAUDE.md` may give ([Logix IDE: Using an AI agent](https://www.openlogix.org/logix-ide/ai-agents/)), and adds no `logix.json`. The engine's instructions say so too, naming no product: they send agents to `https://www.openlogix.org/llms.txt`, which lists each frontend's model, or to the home page if it isn't there.

- **One folder** holds the project, with every file at its top level.
- **`logix.json`** holds the request values that would otherwise have to be remembered between sessions, under their request field names:

  ```json
  { "board": "icesugar-1-5", "board_variant": { "connection": "usb", "memory": "flash" }, "top_module": "main" }
  ```

  `board` is a board ID. For a board that isn't in the catalog, write its definition as a board file in a custom boards folder, such as `boards/my-board.json` in the project folder (see Board specification), and send the folder as `custom_boards_folder` with every request. `board_variant` is optional: without it, requests use the board's first variant. Copy the values into each request. The engine never reads this file: it is only the AI session's notes.
- **`main.v`** holds the top module, `main`, or **`main.sv`** for SystemVerilog. Other source files sit next to it.
- **One constraint file,** `pinout` with the extension of the FPGA's format: `pinout.pcf` (iCE40), `pinout.lpf` (ECP5), `pinout.cst` (Gowin) or `pinout.xdc` (Xilinx). `get_catalog` gives the board's FPGA.
- **Testbenches** are named `<name>_tb.v` or `<name>_tb.sv`, next to the code they test (see Writing testbenches).
- **Waveform views** are named `<testbench>.view`, next to the testbench, such as `main_tb.view`, and passed as `view_file`, so the view the user saves is kept.
- **`_build`** inside the project folder is the build folder. It is disposable (see Folders), so add it to `.gitignore` in a git repository.

## Recipes for frontend developers

The Logix Engine was designed together with the Logix IDE, and its tools map to what a frontend shows: buttons, panels, a console and a device picker. These recipes give the intended flow for common tasks; the tool sections above have the fields. The Logix IDE is only an example here. The Logix Engine doesn't depend on it or on any of its traits: a frontend can be an editor, a graphical or block-based design tool, a command-line tool, a CI job or anything else.

**Reference frontend.** The Logix IDE ([github.com/openlogix/logix-ide](https://github.com/openlogix/logix-ide), MIT or Apache 2.0) implements every recipe below, and its code is meant as a worked example for any frontend, from Open Logix or not. Read it with its AI spec, its `CLAUDE.md`, which says what each part does and why:

| Recipe | In the Logix IDE |
| --- | --- |
| Start up, calls, progress and live output | [engine/client.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/client.rs) (the MCP session), [setup.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/setup.rs) (download, start, version check) |
| Show whether the board is connected | [engine/devices.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/devices.rs), [ui/src/lib/devices.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/devices.ts) (device groups, match levels in words) |
| Upload: build, pick a device, program | [engine/task.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/task.rs) (`pick_device`), [ui/src/lib/DevicePicker.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/DevicePicker.svelte) |
| Show problems, build results and testbench results | [engine/task.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/task.rs), [ui/src/lib/buildReport.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/buildReport.ts), [ui/src/lib/tasks.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/tasks.ts) |
| Pick a board and its board variant | [engine/catalog.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/catalog.rs), [ui/src/lib/BoardPicker.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/BoardPicker.svelte), [ui/src/lib/variants.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/variants.ts) |
| A project's own boards | [commands.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/commands.rs) (`boards_file`, `custom_boards_stamp`), [engine/catalog.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/catalog.rs) (`project_boards`, `BoardsProblem`, `BoardsFolder` for `display_paths`), [ui/src/lib/boards.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/boards.ts) (`boardsProblemLines`) |
| Debug a design on the board | [debug_file.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/debug_file.rs) (the net picker's choices as `edit_debug_file`'s operations, and its answer as what the picker shows), [engine/debug.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/debug.rs) (`list_nets` for the net picker, `edit_debug_file`, `check_debug_file`, `close_debug`), [engine/task.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/task.rs) (the debug build, `open_debug`, `open_debug_panel`), [debug_window.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/debug_window.rs) (the panel in a window, its host calls) |
| Show the pin file as a form | [engine/pins.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/pins.rs), [ui/src/lib/PinForm.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/PinForm.svelte), [ui/src/lib/pinForm.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/pinForm.ts) |
| Set the clocks' targets | [ui/src/lib/ProjectSettings.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/ProjectSettings.svelte), [ui/src/lib/projectSettings.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/projectSettings.ts), [build_settings.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/build_settings.rs) (what the project keeps, as `build`'s fields) |
| Code Wizards | [engine/wizards.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/wizards.rs), [ui/src/lib/WizardDialog.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/WizardDialog.svelte) (the form), [ui/src/lib/WizardsPage.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/WizardsPage.svelte) (the project's modules) |
| Show a Serial Monitor | [engine/serial.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/serial.rs), [ui/src/lib/SerialMonitor.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/SerialMonitor.svelte), [ui/src/lib/serialPort.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/serialPort.ts) (which port to open) |
| Go to a name's definition, rename a name | [engine/names.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/names.rs), [ui/src/lib/rename.ts](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/rename.ts) |
| Format an unsaved editor buffer | [engine/format.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/format.rs) |
| Show system info | [system_info.rs](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/system_info.rs), [ui/src/lib/SystemInfoDialog.svelte](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/SystemInfoDialog.svelte) |

Logic that every frontend would need and that doesn't depend on a frontend's own model belongs in the Logix Engine, not in each frontend: when a frontend finds itself repeating engine knowledge, such as FPGA family names or the toolchain's resource names, that is a gap to fill in the engine.

### Start up

1. Launch the Logix Engine with `--engine-folder`, and, to keep its logs with yours (the Open Logix log layout, Logs in [Command line](command-line.md)), with `--log-folder` (your session folder) and `--log-name` (your program's short name, a dot, then `engine`, such as `my-ide.engine`). For development, Open Logix frontends honor `LOGIX_DEV_ENGINE_FOLDER` (a folder holding a local `logix-engine` executable) to run it with its own separate engine folder (see [Requirements](requirements.md#interaction-with-the-host)). Do the MCP handshake, then call `get_engine_info`. If you follow the layout, call `clean_logs` with your logs folder, keeping your session folder.
2. Check that `engine_version` is one your frontend supports, by its own rule, such as a version range or a list of tested releases. If it isn't, call no other tools: tell the user which Logix Engine versions the frontend needs, then stop or fall back as the frontend decides.
3. Call `check_updates` with `cached_config_ok` and show its progress. It reads the engine's remote config when that's due and downloads only what's missing, so it returns at once when everything is ready, and it's how a first start downloads the packages with the host's own progress screen. (Tools would download what they need on first use anyway.) When a package is overridden locally with `LOGIX_DEV_ENGINE_CORE_FOLDER` or `LOGIX_DEV_CATALOG_FOLDER` ([Command line](command-line.md#diagnostic-settings)), `get_engine_info` reports it from startup with `local` `true` and `version` `"local"` (`packages` and `language_server` immediately for `logix-core`, and `catalog` for `logix-catalog`), and `check_updates` skips the overridden package without downloading it, so with both packages local the engine starts and works completely offline. Then show package status from its `packages`, and its `summary` lines, if any, in a console. When the user asks for updates, and once a day if you want the engine kept current, call `check_updates` without inputs, never while another call runs, and show its `summary`, a line each. Only `check_updates` moves the engine to other package releases, so reload what you read from the engine (the catalog, `get_engine_info`) after a call whose `updates` isn't empty, and only then.

### Show whether the board is connected

1. Call `list_devices` with `cached_names_ok` every few seconds while the status is on screen, and pause while a task uses the board. It then opens only newly connected devices, so it can go on while another program is in front, or uses a board. The Logix Engine has no device-change notification, so the frontend polls.
2. Call it with `board`, the selected board, and show `status`: "Detected" for `connected` and `several`, and "Not detected" otherwise (a board programmed through its own bootloader may be plugged in and running its design); Upload then checks. To check the selected board variant too, look for it in the device's `boards`. In a list of devices, name each device's `likely_boards`, then its `other_boards`, and order `devices` and `unreachable` together by `rank`. No USB match proves which board is plugged in.
3. When `status` is `unreachable`, show its message and `action` instead, and each unreachable device's `note` (which ends with its `fix`, such as adding a udev rule); offer `install_driver` when its `driver` isn't `ready` (below). A device seen but not usable is a common reason a board "isn't found".
4. When the project's custom boards folder has a problem, `custom_boards_problem` has it: show it as you show the folder's problems elsewhere. The devices are still listed, matched against the catalog only.
5. Device IDs stay the same while a device stays on its USB port, so a selection survives polling and replugging into the same port.

### Upload: build, pick a device, program

1. Call `build`. If it fails, show its diagnostics and stop; `program_board` never builds.
2. Call `list_devices` with the build folder. It lists only devices that fit the build's board and board variant, so the frontend never needs the board ID here.
3. One device: use it. Several: ask the user, with a `strong` `build_match` device pre-selected when there is exactly one. None: show `status`'s `message`, then its `hints`, a line each, and offer its `action`.
4. Call `program_board` with the build folder and the chosen device `id`.
5. On `connect_board` or `disconnect_devices`, list the devices again and let the user retry. Never build or guess a device ID.

On Windows and Linux, a device whose `driver` isn't `ready` (in `devices` or `unreachable`) needs WinUSB (Windows) or a udev rule (Linux) first: before step 4, explain it to the user, with the `add` question its `driver` gives (which board, that the system will ask for permission or a password, and on Windows that other devices with the same USB IDs get it too) and, if they agree, call `install_driver` with the device and the build folder, then list the devices again. Offer `uninstall_driver` somewhere the user can find it later, such as next to the device, for when vendor tools need the board back.

### Show progress and a console

- Add a progress token to every long call. Show an overall bar from `progress / total`, the phase message as its label, and the phase's own percentage as `progress mod 100`. A phase without percentages shows a spinner.
- For a console, add `"logix/output": true` to the call's `_meta` and append each `logix/output` line, styled by `kind` and `level`. A line with a `location` can be a link that opens its file at that line. Show a line with `redraw` true at once, and replace it in place with the same tool's next line, so a progress bar stays on one line and updates as in a terminal; any other line in between keeps it. Don't parse these lines; the result has the diagnostics.
- A "copy command" action can use each `commands` entry's `shell` line, so users can rerun a step or report a tool bug without the engine.
- Cancel with an MCP cancel notification for the call's request ID.

### Check the clocks

- List the clocks in the last build's `clocks_summary`, each with the speed it reached (`max_mhz`), its target (`target_mhz`, known by itself for most) and its margin, and let the user change the target and the margin. Keep only what the user changed, by the clock's name, and send it as `clocks`, with the user's choice as `check_clocks`. Logix IDE does this in its Project Settings window ([`ui/src/lib/ProjectSettings.svelte`](https://github.com/openlogix/logix-ide/blob/main/ui/src/lib/ProjectSettings.svelte)).
- A build that failed its check (`fix_clocks`) has the whole build result in `data.build`: show it as a build's, with a way to the settings.

### Show problems in the editor

- Every tool reports problems as diagnostics with `file` relative to the source folder, `line`, `column` and `severity`, so one routine can underline them for lint, test, build and format alike.
- When a call ends, replace the problems of the files in its `checked_files` (or a design error's `data.checked_files`) with its diagnostics, and keep the other files' problems: each tool reads only some files, such as the pin file only in `build`.
- For live errors while the user types, run Verible's language server yourself, as `get_engine_info`'s `language_server` gives it (command, arguments and environment), and speak the language server protocol with it.
- `lint` is fast and writes nothing, so it suits running on save. For a Verify button that checks and builds, call `build` with `lint` true and show its `diagnostics` (or, when it fails, the error's): lint's and the build's problems in one list, without repeats.
- Show a build's result with the engine's text: `report_summary` in a status bar ("Uses 1% of logic cells.") and `report` in a console, so every frontend words it the same way. For a full report, show `resources` as a table: the toolchain's name, its description, used, available and `display_percent` ("n/a" when it's `null`), the used ones by default, with a way to show the rest (on Xilinx FPGAs most are unused), and `clocks_summary` with each clock's name, maximum speed and net. Logix IDE's Board Utilization window does this (`ui/src/lib/BuildReport.svelte`).
- Turn an error's `action` code into a button: `download_packages` calls `check_updates` with `cached_config_ok`, and `connect_board`, `fix_device_permissions`, `install_drivers` and `disconnect_devices` show short instructions, `choose_debug_uart` opens the debug settings to choose another UART, and `fix_debug_file` opens them where `data.setting` says the problem is.

### Run and debug testbenches

1. "Run tests" calls `test` with every testbench. Each stops at its first failure, so a failing run ends fast, and each result says where and when it failed. Show a result's `ending_text` too, when it has one: a run stopped at a limit, or one that never called `$finish`, fails without a failure of its own.
2. "Debug" on a failing testbench calls `simulate` with a `view_file` next to the testbench, such as `main_tb.view`. The waveform viewer opens at the first failure.
3. The viewer saves the user's view through the host, which writes it to `view_file`, so the next simulation opens with it.

### Pick a board

- Fill a board picker from `get_catalog` with `boards.fetch`, `fpgas.fetch` and `families.fetch` true: group boards by their FPGA's `family`, with the family's `label` and `order`, name each board's FPGA by its `label`, and use the family's `constraint_extension` for the board's pin file and `constraint_comment` to comment out its lines. `get_engine_info`'s `hdl_extensions` say which other files are sources.
- To show a board's resources, as a table, use each resource's `type_label`, `pins_text` and `notes_text`, and each `drive` requirement's `text`, as they are: the engine words them, so new resource types and fields reach every frontend.
- Show each board's `dimensions` labels and help as the board variant choices, each variant's `label` as the current choice, and its `tested` and `user_notes` where the user picks. Keep only the values the user chose, such as `{"memory": "ram"}`, and send them as `board_variant`: the engine uses the board's first variant with them, the same rule a host uses to show which variant that is.
- A user's own boards are custom boards: keep them in a folder in the project, such as `boards/`, a file per board named by its ID, so they work on every platform and anyone who opens the project gets them. Send the folder's path as `custom_boards_folder` with every request, whatever board is selected, and list its boards with the catalog's by sending it to `get_catalog`. The frontend needn't edit, parse or copy them: users edit it with any editor (with a `"$schema"` line naming `boards_schema` from `get_engine_info`, editors that read JSON Schemas check and complete it), the Logix Engine reads it, and a frontend only notices changes on disk, shows the problems the engine reports at line and column, and marks its boards where the user picks so they aren't mistaken for catalog boards.
- When the user changes a project's board, call `compare_boards` with the old and new boards and decide from its aspects what the change means for your project model: warn about each difference, or adapt the project, such as converting the pin file when `constraint_format` differs. `same_build` tells whether an existing build still fits.

### Format an unsaved editor buffer

Requests never carry source text. Write the buffer to a file in a scratch folder, call `format` on it, and read the result back into the editor.

### Go to a name's definition

Write the open files, saved or not, to a scratch folder, call `find_definition` with every Verilog file and the cursor's place, and show the file and line it answers. A request error's message says why there's none, for people.

### Rename a name

Save the open files, then call `find_name_uses` with every project file and the cursor's place: it gives the name, or the reason it can't be renamed. As the user types the new name, call it again with `new_name` and show its `problem`. To rename, replace the old name at each of `uses`, from the last to the first in each file, after checking that each place still holds it; keep the files' earlier text for an undo. A host that keeps clocks' names, such as for `build`'s `clocks`, gives them as `nets` and takes the new ones from the answer.

### Show the pin file as a form

Call `get_board_pins` for the board, `list_ports` for the design (again as its files change; when the design doesn't parse, keep the ports you had and say so), and `edit_constraint_file` with the pin file's text and the ports, without operations, to read it. Show a row for each bit: its pin, by its first place's name, its `settings_text` and its `problems`; then the entries that aren't in the design. When the user picks a pin or a setting, send the text with that one operation, put the text it returns in the editor as one undoable edit, and show the entries it returns. The text stays the only copy, so the form and a text editor can take turns. To rename a port from the form, call `find_name_uses` with its name as `port` ([Rename a name](#rename-a-name)).

### Code Wizards

1. **List them.** Call `get_wizards` for the board: a menu by `groups`, with the Wizards that aren't `available` grayed out with their `reason`.
2. **Show the form.** A field for each of the Wizard's `parameters`, in order, starting at its `default`. Hide a field while its `shown_when` doesn't hold, keeping its value for when it's back, and leave hidden fields out of what you send. A choice with `mode_for` is best shown in the row of the number it names, which keeps its row when the mode hides the number. Show a `group`'s name above its first field, and leave it out while all its fields are hidden. An empty number is for the user to fill in: left out, it would take its default.
3. **Run it as values change.** Call `run_wizard` a moment after the last change, and drop answers older than the newest call. Show `module_text`, the module drawn from `ports`, `results` (those with `emphasize` standing out), `timing` as a table with the cycles numbered (by its first row when that's `clock`), one table for each `group`, under its name, and `warnings`, or the error's message. Offer each of the `better_values` as a click that puts it in its parameter's field. Until the user types a module name, let that field follow `module_name`.
4. **Keep the code.** Call `edit_wizards_file` with the Wizards file's text, `add` and `run_wizard`'s `text` as the `block` (not `module_text`, which has no marks), then write the text it returns. Give the user the `instantiation` to paste.
5. **Show the project's modules** from `edit_wizards_file`'s `list`, with its other operations as buttons. To edit one, open the form with its `code.parameters` and `replace` it with the new `text`; ask first when `code.edited`, since the hand changes are lost.
6. **Offer updates.** Call `update_wizard_code` without `update` to see which blocks are `outdated`, and with the ones the user picks to make them again. Never do it unasked.

### Show a Serial Monitor

List the devices with the board (`list_devices` `board`), take the chosen device's `serial_port` (else let the user pick from its `serial_ports`, and from `other_serial_ports`, opened without `device`), and `open_serial` it with the device's `id` and the baud rate. Then call `read_serial` in a loop with `wait_ms` (such as 1000) and decode `hex` and show it as it comes, and each event's `message`; send what the user types with `write_serial`, encoded (such as UTF-8) with their chosen line ending. Upload needs nothing more: the session pauses and resumes by itself. `close_serial` when the monitor closes or the project changes. Logix IDE's Serial Monitor does this ([`src-tauri/src/engine/serial.rs`](https://github.com/openlogix/logix-ide/blob/main/src-tauri/src/engine/serial.rs)).

### Debug a design on the board

1. **Let the user choose nets.** Call `list_nets` with the design's fields and its `constraint_file`, and offer the nets in a picker: each one's `path` and `width`, with those whose `can_watch` or `can_drive` is false shown but not choosable, their `why_not` as the reason. Offer `clock_candidates` in the clock menu (the first is the default), `uarts` in the UART menu, `suggested_bauds` for the baud rate (`default_baud` when the file gives none), and `board_pins` where the user picks pins: the debugger's TX and RX for a USB serial adapter, and test points' pins.
2. **Keep the debug file in your project model.** The debug file is the frontend's, like a source file: it's a documented format ([the debug file](debugger.md#the-debug-configuration-file), its schema `logix-debug-v1.json`), which the frontend writes from the user's choices, or the user writes by hand, and the engine only reads. Write it where your project keeps sources, such as `debug.toml` in the project folder. Read and edit it with `edit_debug_file`: it gives what the file says, to fill the picker, and makes the user's choices into the new text in place (`set_clock`, `set_uplink`, `set_watch` and so on, or `set_layout` with the panel's `saveDebugLayout` payload), so the user's comments and the order of its entries (the panel's row order) stay; write its `text` back. Offer its cleaned copy (saying what `removed` lists) when the user's file holds what the engine refuses, before writing over it.
3. **Show what's wrong where it is.** Call `check_debug_file` with the file's text and the design's fields (those of `list_nets`) as the user chooses, and show each of its `problems` at its `place` (and its entry, by `index`): the clock menu, the frequency, the UART, the baud rate, a net's row or a test point's pins. Debug only when the list is empty.
4. **Build it apart.** Call `build` with `debug_file` into a build folder of its own, such as `_build_debug`, so a debug build never replaces the normal one. Turn its errors' actions into buttons (`choose_debug_uart`, `fix_debug_file`; Show problems in the editor) that open your debug settings where `data.setting` says.
5. **Program and open.** Upload's steps program the debug build (`list_devices` with its build folder, `program_board`), then `open_debug` with the build folder and the device. With the uplink on pins, pass the serial port the user chose (remember it per project); without one, leave `port` out with `allow_no_link`: the engine guesses the USB serial adapter's port (`port_guessed`), and the session opens anyway so the user can correct it (`set_debug_port`).
6. **Show the panel, or your own view.** `open_debug_panel` with `open` false gives the panel's address: show it in a window or pane of your own, and implement its host calls (the page contract, in [Logix Viewer](#logix-viewer): `chooseNets` to open your net picker, `saveDebugLayout` to write the row order and settings into the debug file, `debugPortChanged` to remember the port). A frontend with its own view calls `read_debug` on a timer and `write_debug` from its controls instead.
7. **Close it.** Call `close_debug` when the user stops debugging, closes the panel or the project, or starts another Debug. A Serial Monitor on the same port is paused while the session runs and resumes by itself after.

AI agents, scripts and tools without a person at the screen follow the same steps with no panel; [Debugging with an AI agent](debugging-with-ai.md) says how they go about finding a bug. [Scripting](scripting.md) has a Python sample that does it.

### Show system info

Give users one place, such as Help > System Info, with the report and a Copy button, for bug reports. Every Open Logix product shows it the same way, so a report reads the same whichever product it came from:

1. The product's own facts: its name and version, the operating system and its version (with the platform), and its own log file.
2. The developer settings, only when at least one is in effect: a "Developer settings:" section, one line per variable, `  NAME = value`: the frontend's own, then `developer_settings` from `get_engine_info`.
3. "Versions:" and the version tree. The frontend's own entry comes first (its name and version, with notes such as its channel, commit and remote config), with its dependencies under it: the engine's `versions` entry, from `get_engine_info`, and anything else the frontend downloads (such as its examples). When the frontend runs another engine binary (such as with `LOGIX_DEV_ENGINE_FOLDER`), it marks the engine's entry with a note naming the variable. Packages or folders overridden by developer settings—such as a frontend's own local folder override (`LOGIX_DEV_IDE_EXAMPLES_FOLDER` in Logix IDE) or the package entries the engine returns in `versions` for `LOGIX_DEV_ENGINE_CORE_FOLDER` and `LOGIX_DEV_CATALOG_FOLDER`—carry version `local folder` and a note naming the variable (`logix-core` keeps its bundled third-party release children read from `logix-core.json`).

In text, each entry is a line, `name version`, its `notes` indented under it, and its children drawn with tree lines (`├─ `, `└─ `, `│  `), as the engine's own `report` shows. Leave `details` out of the text: they follow from the names and versions. In a dialog, show the whole tree, always open, and each entry's `details` on demand: Open Logix products show them under the entry when it's clicked (Logix IDE's `SystemInfoDialog.svelte`). Call `get_engine_info` when the report is opened, so what it shows is what's in place. If the engine isn't running, say so in its place.

## Open questions

These are not decided and none of them is in the API today. They are listed so API users can see what may change and comment.

- **Skipping build steps whose inputs didn't change.** Today a build is up to date as a whole, by a checksum of all its inputs, and otherwise reruns synthesis, place and route, and packing. Incremental build tools such as SCons skip steps whose own inputs are unchanged, so a change to only the constraint file skips synthesis. Per-step checksums in the build record would do the same. Each step's checksum must also cover the versions of the tools and packages it runs, and the Logix Engine version, since a new version can produce different output from the same inputs. Most edits change the sources, which rerun every step anyway, so this waits until large designs make pin-only rebuilds slow.
- **What clean_build may delete.** Today it deletes only folders the Logix Engine marked with `.logix-build`, so it leaves old build folders made by other tools alone until the engine builds in them. The alternative is to delete any folder that passes the build folder path checks. That cleans other tools' old folders too, but a wrong path such as `/home/user/builds/myproject` passes those checks, since one of its last two folder names contains "build". A middle way would be to also refuse folders that directly contain design files, such as `.v`, `.sv` or `.pcf` files.
- **Extra tool arguments for build.** Other FPGA tools let users pass extra options to the synthesis and place-and-route tools, so the build tool likely needs something similar. One option is to define abstract build phases, such as synthesis, place and route, and bitstream, offer portable options such as a target frequency and a seed, and add extra arguments per phase as an explicit escape hatch, passed unchanged to whatever tool runs that phase. The build output would then report which tool and version ran each phase.
- **Include folders for build.** Some projects keep header files in a separate folder. An optional `include_folders` input, a list of relative paths under `source_folder`, would let the host name extra places to look up included files.
- **Separating simulation from viewing.** `simulate` writes the waveform and its viewer page, and opens the page in Logix Waveforms unless `open` is false; `open_waveform` opens any waveform file. Longer term, `simulate` could also return the top-level signals, so other viewers, such as Surfer or a waveform view inside an IDE, fit the same way. It only adds fields, so it breaks nothing.
