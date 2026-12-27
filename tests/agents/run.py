#!/usr/bin/env python3
"""Clean AI agents at work with the engine (README.md).

run.py run     starts agents, each with one case in an empty folder of its own
run.py report  says how each run went, and builds and tests its final design
run.py show    prints what one agent did, step by step
"""

import argparse
import collections
import concurrent.futures
import filecmp
import hashlib
import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import threading

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent.parent
CASES = HERE / "cases"
PREFIX = "mcp__logix-engine__"
MODELS = ["claude-sonnet-5-6", "claude-haiku-5-5"]
# The tools of FPGA design an agent should reach through the engine.
DIRECT = re.compile(r"\b(yosys|nextpnr\S*|iverilog|vvp|icepack|verilator\S*)\s")


class Engine:
    """A small MCP client, for the script's own calls."""

    def __init__(self, work):
        command = [work / "engine-program/logix-engine", "--engine-folder", work / "engine-data"]
        self.process = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
        )
        self.id = 0
        client = {"name": "agent-tests", "version": "1"}
        self.request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": client})
        self.send({"method": "notifications/initialized"})

    def send(self, message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def request(self, method, params):
        self.id += 1
        self.send({"id": self.id, "method": method, "params": params})
        for line in self.process.stdout:
            message = json.loads(line)
            if message.get("id") == self.id:
                return message["result"]
        raise SystemExit("The engine stopped.")

    def call(self, tool, **arguments):
        """The tool's result and, when it failed, its error's message."""
        result = self.request("tools/call", {"name": tool, "arguments": arguments})
        if result.get("isError"):
            text = result["content"][0]["text"]
            try:
                text = json.loads(text)["message"]
            except (ValueError, KeyError):
                pass
            return None, text
        return result["structuredContent"], None

    def close(self):
        self.process.stdin.close()
        self.process.wait()


def stand_in_viewer(work):
    """Answers as Logix Viewer does, so the agents open no windows here."""
    folder = work / "home/.logix/viewer"
    folder.mkdir(parents=True, exist_ok=True)

    def serve(connection):
        opened = 0
        for line in connection.makefile():
            message = json.loads(line)
            answer = {"ok": True, "id": message.get("id"), "contract": message.get("contract")}
            opened += message.get("type") == "open"
            if message.get("type") == "close":
                answer["done"], opened = f"closed {opened}", 0
            connection.sendall((json.dumps(answer) + "\n").encode())

    def listen(server):
        while True:
            connection, _ = server.accept()
            threading.Thread(target=serve, args=(connection,), daemon=True).start()

    # The apps' names, and a socket path short enough for macOS.
    os.chdir(folder)
    for kind in ("waveform", "waveforms", "diagram", "diagrams"):
        path = pathlib.Path(f"{kind}.sock")
        path.unlink(missing_ok=True)
        server = socket.socket(socket.AF_UNIX)
        server.bind(str(path))
        server.listen(50)
        threading.Thread(target=listen, args=(server,), daemon=True).start()


def sandbox(work, folder, hide):
    """What an agent can't read: its test's own files, the other runs, and the
    folders of the developer that would tell it what a new user can't know."""
    home = pathlib.Path.home()
    hidden = [REPO, work, *hide]
    hidden += [home / p for p in (".logix", ".claude/projects", ".claude/handoffs", ".claude/CLAUDE.md")]
    hidden += [home / p for p in ("Documents", "Desktop", "Downloads")]
    hidden += [pathlib.Path("/opt/homebrew"), pathlib.Path("/usr/local")]
    deny = " ".join(f'(subpath "{p}")' for p in hidden)
    own = [folder / "project", work / "engine-program", work / "engine-data", work / "home"]
    allow = " ".join(f'(subpath "{p}")' for p in own)
    # The engine finds the real location of its folders through these.
    above = " ".join(f'(literal "{p}")' for p in work.parents)
    return f"""(version 1)
(allow default)
(deny file-read* file-write* {deny})
(allow file-read-metadata {above} (subpath "{work}"))
(allow file-read* (literal "{folder}/mcp.json"))
(allow file-read* file-write* {allow} (regex #"^{folder}/[^/]*(build|diagram)[^/]*"))
"""


def prepare(work, folder, case):
    """The project's files and, for questions on earlier results, those."""
    project = folder / "project"
    project.mkdir(parents=True)
    files = CASES / case / "files"
    if files.is_dir():
        shutil.copytree(files, project, dirs_exist_ok=True)
    earlier = json.loads((CASES / case / "case.json").read_text()).get("prepare")
    if earlier:
        testbench = earlier["testbench"]
        sources = sorted(p.name for p in project.glob("*.v") if p.name != testbench)
        base = {"board": "icesugar-1-5", "source_folder": str(project), "source_files": sources}
        base["build_folder"] = str(project / "_build")
        engine = Engine(work)
        for tool, extra in (
            ("simulate", {"testbench_file": testbench, "open": False}),
            ("build", {"top_module": "main", "constraint_file": "pinout.pcf"}),
        ):
            _, error = engine.call(tool, **base, **extra)
            if error:
                raise SystemExit(f"{case}: can't prepare its {tool}: {error}")
        engine.close()


def run_one(work, options, case, model, n):
    name = f"{case} {model} {n}"
    # A name that tells the agent nothing.
    folder = work / "runs" / hashlib.sha1(name.encode()).hexdigest()[:8]
    shutil.rmtree(folder, ignore_errors=True)
    about = json.loads((CASES / case / "case.json").read_text())
    prepare(work, folder, case)
    (folder / "case").write_text(name)
    server = {
        "command": str(work / "engine-program/logix-engine"),
        "args": ["--engine-folder", str(work / "engine-data")],
        "env": {"HOME": str(work / "home"), "PATH": f"{work}/engine-program:/usr/bin:/bin:/usr/sbin:/sbin"},
    }
    (folder / "mcp.json").write_text(json.dumps({"mcpServers": {"logix-engine": server}}))
    (folder / "sandbox.sb").write_text(sandbox(work, folder, [*options.hide, *about.get("hide", [])]))
    home = os.environ["HOME"]
    environment = {k: os.environ[k] for k in ("HOME", "USER", "LOGNAME", "TMPDIR") if k in os.environ}
    environment |= {"LANG": "en_US.UTF-8", "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1"}
    environment["PATH"] = f"/usr/bin:/bin:/usr/sbin:/sbin:{home}/.local/bin"
    command = ["/usr/bin/sandbox-exec", "-f", folder / "sandbox.sb", "claude", "-p"]
    command += [(CASES / case / "prompt.txt").read_text(), "--model", model]
    command += ["--setting-sources", "", "--disable-slash-commands", "--no-session-persistence"]
    command += ["--strict-mcp-config", "--mcp-config", folder / "mcp.json"]
    command += ["--permission-mode", "dontAsk", "--tools", "Bash,Read,Write,Edit,Glob,Grep,WebFetch"]
    command += ["--allowedTools", "mcp__logix-engine", "Bash", "Read", "Write", "Edit", "Glob", "Grep"]
    command += ["WebFetch(domain:www.openlogix.org)", "--max-budget-usd", str(options.budget)]
    command += ["--output-format", "stream-json", "--verbose"]
    with open(folder / "log.jsonl", "w") as log, open(folder / "errors.txt", "w") as errors:
        try:
            done = subprocess.run(
                command, cwd=folder / "project", env=environment, stdin=subprocess.DEVNULL,
                stdout=log, stderr=errors, timeout=options.minutes * 60,
            )
            ending = f"exit {done.returncode}"
        except subprocess.TimeoutExpired:
            ending = "out of time"
    servers = next((m["mcp_servers"] for m in messages(folder) if "mcp_servers" in m), [])
    if [s["status"] for s in servers] != ["connected"]:
        ending = f"NO ENGINE: {servers or (folder / 'errors.txt').read_text()[:200]}"
    print(f"{folder.name}  {name}  {ending}", flush=True)
    return not ending.startswith("NO ENGINE")


def run(options):
    work = options.work.resolve()
    program = work / "engine-program"
    program.mkdir(parents=True, exist_ok=True)
    # A new file: macOS stops a program whose file was written over.
    (program / "logix-engine").unlink(missing_ok=True)
    shutil.copy2(options.engine, program / "logix-engine")
    stand_in_viewer(work)
    # Nor does the debug panel open in the browser here.
    (program / "open").write_text("#!/bin/sh\n")
    (program / "open").chmod(0o755)
    # Its packages, downloaded once for every agent.
    engine = Engine(work)
    ready, error = engine.call("check_updates")
    print(error or "\n".join(ready["summary"]) or "The engine's packages are up to date.")
    engine.close()
    cases = [p.parent.name for p in sorted(CASES.glob("*/case.json"))]
    cases = [c for c in cases if ("board" in json.loads((CASES / c / "case.json").read_text())) == options.board]
    if set(options.case or []) - set(cases):
        raise SystemExit("--board runs only the cases that need a board, and without it they don't run.")
    cases = options.case or cases
    if options.board:
        options.at_once = 1
    jobs = [(c, m, n) for n in range(1, options.times + 1) for c in cases for m in options.model or MODELS]
    with concurrent.futures.ThreadPoolExecutor(options.at_once) as pool:
        for job in [pool.submit(run_one, work, options, *j) for j in jobs]:
            if not job.result():
                pool.shutdown(cancel_futures=True)
                raise SystemExit("An agent had no engine or didn't start: the rest is cancelled.")


def messages(folder):
    for line in open(folder / "log.jsonl"):
        try:
            yield json.loads(line)
        except ValueError:
            pass


def steps(folder):
    """What the agent did: ("say", text), ("use", id, tool, input),
    ("got", id, text, failed) and ("end", the last message)."""
    for message in messages(folder):
        inner = message.get("message")
        content = inner.get("content") if isinstance(inner, dict) else None
        if message["type"] == "result":
            yield "end", message
        for part in content if isinstance(content, list) else []:
            if part["type"] == "text":
                yield "say", part["text"]
            elif part["type"] == "tool_use":
                yield "use", part["id"], part["name"].replace(PREFIX, "engine: "), part["input"]
            elif part["type"] == "tool_result":
                got = part["content"]
                text = got if isinstance(got, str) else " ".join(p.get("text", "") for p in got)
                yield "got", part["tool_use_id"], text, bool(part.get("is_error"))


def check_design(*arguments):
    """check_copy, deleting the copy: a waveform can be gigabytes."""
    work, folder = arguments[1:3]
    try:
        return check_copy(*arguments)
    finally:
        shutil.rmtree(work / "checks" / folder.name, ignore_errors=True)


def check_copy(engine, work, folder, case, check, options):
    """Tests and builds the agent's final design again, in a copy, with the
    options of the agent's last build that change the hardware."""
    copy = work / "checks" / folder.name
    shutil.rmtree(copy, ignore_errors=True)
    shutil.copytree(folder / "project", copy, ignore=shutil.ignore_patterns("_build*", "build*"))
    said = []
    for name in check.get("unchanged", []):
        if not filecmp.cmp(CASES / case / "files" / name, copy / name, shallow=False):
            said.append(f"CHANGED {name}")
    base = copy / check.get("folder", "")
    if not base.is_dir():
        return ["NO PROJECT"]
    files = sorted(str(p.relative_to(base)) for p in base.rglob("*") if p.is_file())
    verilog = [f for f in files if f.endswith((".v", ".sv"))]
    testbenches = [f for f in verilog if "tb" in pathlib.Path(f).stem or "test" in pathlib.Path(f).stem]
    sources = [f for f in verilog if f not in testbenches]
    inputs = {"source_folder": str(base), "source_files": sources, "build_folder": str(base / "_build")}
    inputs["board"] = check.get("board")
    if check.get("board_file"):
        boards = [p for p in copy.rglob("*.json") if '"fpga_id"' in p.read_text()]
        if not boards:
            return ["NO BOARD FILE"]
        inputs["board"], inputs["custom_boards_folder"] = boards[0].stem, str(boards[0].parent)
    if check.get("test") and not testbenches:
        said.append("no testbench")
    elif check.get("test"):
        result, error = engine.call("test", testbench_files=testbenches, **inputs)
        said.append("tests pass" if result and result["passed"] else f"TESTS FAIL {error or ''}")
    if check.get("build"):
        text = "\n".join((base / f).read_text() for f in sources)
        modules = re.findall(r"^\s*module\s+(\w+)", text, re.M)
        used = [m for m in modules if re.search(rf"^\s*{m}\s*(#\s*\(|\w+\s*\()", text, re.M)]
        top = "main" if "main" in modules else [m for m in modules if m not in used][-1]
        pins = [f for f in files if f.endswith((".pcf", ".lpf", ".cst", ".xdc"))]
        if not pins:
            return [*said, "NO PIN FILE"]
        result, error = engine.call("build", top_module=top, constraint_file=pins[0], check_clocks=True, **options, **inputs)
        said.append("builds" if result else f"BUILD FAILS {error}")
    return said


def read_run(work, folder):
    """How one run went: its name, line for the report, cost, the largest
    result of each tool and its refused calls."""
    name = (folder / "case").read_text().strip()
    case = name.split()[0]
    about = json.loads((CASES / case / "case.json").read_text())
    tools, sizes, refused, direct, end, options = {}, {}, [], 0, None, {}
    for step in steps(folder):
        if step[0] == "use":
            tools[step[1]] = step[2]
            if step[2] == "engine: build":
                options = {k: v for k, v in step[3].items() if k in ("use_dsp", "defines")}
            direct += step[2] == "Bash" and bool(DIRECT.search(step[3].get("command", "")))
        elif step[0] == "got":
            tool = tools.get(step[1], "?")
            if tool.startswith("engine: "):
                sizes[tool] = max(sizes.get(tool, 0), len(step[2]))
                if step[3]:
                    refused.append((tool, re.sub(r"\s+", " ", step[2])[:170]))
        elif step[0] == "end":
            end = step[1]
    said = [end["subtype"] if end else "DIDN'T END"]
    if about.get("check"):
        engine = Engine(work)
        said += check_design(engine, work, folder, case, about["check"], options)
        engine.close()
    elif about.get("answer"):
        said.append(f"read its answer: {about['answer']}")
    if direct:
        said.append(f"RAN THE FPGA TOOLS ITSELF {direct} times")
    if options:
        said.append(f"built with {json.dumps(options)}")
    line = f"{folder.name}  {name}  {(end or {}).get('num_turns', 0)} turns  {'; '.join(said)}"
    return name, line, (end or {}).get("total_cost_usd", 0), sizes, refused


def report(options):
    work = options.work.resolve()
    folders = sorted((work / "runs").iterdir())
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        runs = sorted(pool.map(lambda folder: read_run(work, folder), folders))
    sizes, refused = {}, collections.Counter()
    for _, line, _, largest, calls in runs:
        print(line)
        refused.update(calls)
        for tool, size in largest.items():
            sizes[tool] = max(sizes.get(tool, 0), size)
    print(f"\n{len(runs)} runs, ${sum(run[2] for run in runs):.2f}")
    print("\nThe largest result of each tool, in characters (over about 80,000 is lost):")
    for tool, size in sorted(sizes.items(), key=lambda s: -s[1])[:10]:
        print(f"  {size:7}  {tool}")
    print("\nRefused calls, the most common first:")
    for (tool, text), n in refused.most_common(40):
        print(f"  {n}  {tool}  {text}")


def show(options):
    limit = 1500 if options.full else 200
    for step in steps(options.work.resolve() / "runs" / options.run):
        if step[0] == "say":
            print("SAYS ", step[1] if options.full else step[1][:limit])
        elif step[0] == "use":
            print("USES ", step[2], json.dumps(step[3])[:limit])
        elif step[0] == "got":
            print("  GOT" if not step[3] else "  REFUSED", step[2][:limit].replace("\n", " / "))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--work", type=pathlib.Path, default=pathlib.Path.home() / ".logix/agent-tests",
                        help="where the runs go (default: ~/.logix/agent-tests)")
    commands = parser.add_subparsers(required=True)
    p = commands.add_parser("run", help="start the agents")
    p.add_argument("--engine", type=pathlib.Path, default=REPO / "target/debug/logix-engine",
                   help="the engine program to test (default: this clone's build)")
    p.add_argument("--case", action="append", help="only this case (repeat for more)")
    p.add_argument("--model", action="append", help=f"a model (repeat for more; default: {', '.join(MODELS)})")
    p.add_argument("--times", type=int, default=1, help="runs of each case with each model")
    p.add_argument("--at-once", type=int, default=5, help="agents at the same time")
    p.add_argument("--board", action="store_true",
                   help="only the cases that need a board, connected, one agent at a time")
    p.add_argument("--minutes", type=int, default=15, help="an agent's time limit")
    p.add_argument("--budget", type=float, default=4, help="an agent's limit in US dollars")
    p.add_argument("--hide", action="append", type=pathlib.Path, default=[],
                   help="a folder the agents mustn't read, such as your other clones (repeat for more)")
    p.set_defaults(run=run)
    p = commands.add_parser("report", help="how the runs went")
    p.set_defaults(run=report)
    p = commands.add_parser("show", help="what one agent did")
    p.add_argument("run_name", metavar="run", help="its folder's name, from the report")
    p.add_argument("--full", action="store_true", help="longer texts")
    p.set_defaults(run=show)
    options = parser.parse_args()
    command = options.run
    options.run = getattr(options, "run_name", None)
    command(options)


if __name__ == "__main__":
    if sys.platform != "darwin":
        raise SystemExit("These tests need macOS: they keep an agent in its folder with sandbox-exec.")
    main()
