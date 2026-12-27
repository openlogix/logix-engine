"""Debug a design on the board from a script, with Logix Engine.

Sample code, not an API of Logix Engine: copy it and make it your own.

It builds the design with its debug file, programs the board, reads the
watched nets a few times, optionally pulses a one-bit driven net, and always
closes the session. For example, with a design for the iCESugar v1.5 whose
folder has main.v, pins.pcf and debug.toml:

    python3 debug_example.py --engine /path/to/logix-engine \\
        --engine-folder ~/.logix/scripts/engine-data \\
        --board icesugar-1-5 --source-folder ~/my-design \\
        --top main --constraint pins.pcf --debug-file debug.toml

Logix Engine's docs: https://www.openlogix.org/logix-engine/scripting/
"""

import argparse
import os
import sys
import time

from logix_engine import Engine, EngineError


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--engine", required=True,
                        help="the logix-engine program")
    parser.add_argument("--engine-folder", required=True,
                        help="the engine's folder (its FPGA tools)")
    parser.add_argument("--board", required=True, help="the board's ID")
    parser.add_argument("--source-folder", required=True)
    parser.add_argument("--top", required=True, help="the top module")
    parser.add_argument("--constraint", required=True,
                        help="the pin file, in the source folder")
    parser.add_argument("--debug-file", default="debug.toml",
                        help="the debug file, in the source folder")
    parser.add_argument("--reads", type=int, default=5,
                        help="how many snapshots to read, a second apart")
    parser.add_argument("--pulse",
                        help="a one-bit driven net to pulse after the reads")
    args = parser.parse_args()

    source_folder = os.path.abspath(os.path.expanduser(args.source_folder))
    # The design's files: every Verilog file but the testbenches.
    sources = sorted(f for f in os.listdir(source_folder)
                     if f.endswith((".v", ".sv"))
                     and not f.endswith(("_tb.v", "_tb.sv")))
    # A build folder of its own, so the normal build stays as it is.
    build_folder = os.path.join(source_folder, "_build_debug")

    def progress(message, value, total):
        if message:
            print("  " + message)

    with Engine(args.engine, os.path.expanduser(args.engine_folder),
                on_progress=progress) as engine:
        print("Building the debug build...")
        build = engine.call(
            "build", progress=True, board=args.board, top_module=args.top,
            source_folder=source_folder, source_files=sources,
            constraint_file=args.constraint, build_folder=build_folder,
            debug_file=args.debug_file)
        print(build["report_summary"])
        print(build["debug"]["debugger"]["report"])

        found = engine.call("list_devices", build_folder=build_folder)
        device = pick_device(found)

        print("Programming the board...")
        engine.call("program_board", progress=True,
                    build_folder=build_folder, device=device["id"])

        session = engine.call("open_debug", build_folder=build_folder,
                              device=device["id"])["session"]
        try:
            for i in range(args.reads):
                if i:
                    time.sleep(1)
                snapshot = engine.call("read_debug", session=session)
                values = ", ".join(f"{v['name']} = {v['hex']}"
                                   for v in snapshot["values"])
                print(f"{snapshot['time_ms']:>6} ms  {values}")
            if args.pulse:
                engine.call("write_debug", session=session, name=args.pulse,
                            pulse=True)
                print(f"Pulsed {args.pulse}.")
                snapshot = engine.call("read_debug", session=session)
                print(", ".join(f"{v['name']} = {v['hex']}"
                                for v in snapshot["values"]))
        finally:
            # Always: it releases every driven net and frees the serial port.
            engine.call("close_debug", session=session)
        print("Session closed.")


def pick_device(found):
    """The device to program: the build's board, if exactly one fits."""
    devices = found["devices"]
    strong = [d for d in devices if d.get("build_match") == "strong"]
    if len(strong) == 1:
        return strong[0]
    if len(devices) == 1:
        return devices[0]
    status = found["status"]
    lines = [status["message"], *status.get("hints", [])]
    if devices:
        lines.append("Several devices fit: " +
                     "; ".join(d["label"] for d in devices) + ".")
    raise EngineError({"category": "setup", "message": "\n".join(lines)})


if __name__ == "__main__":
    try:
        main()
    except EngineError as error:
        sys.exit(f"Error: {error}")
