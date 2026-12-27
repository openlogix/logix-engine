"""Sample code, not an API of Logix Engine: a small client for scripts, with
Python's standard library only.

Logix Engine's only API is its tool API, over MCP. This sample shows one way to
use it and may change at any time: copy it next to your script and make it your
own. It starts Logix Engine, does the MCP
handshake and calls its tools, one at a time:

    from logix_engine import Engine, EngineError

    with Engine("/path/to/logix-engine", "/path/to/engine-data") as engine:
        info = engine.call("get_engine_info")
        print(info["engine_version"])

A call returns the tool's result (its structured content, as Tool API
describes each tool's outputs) or raises EngineError with the tool's error
object. The client knows no tool by name, so it keeps working as tools are
added. For a full MCP client, see the MCP Python SDK (the `mcp` package).

Logix Engine's docs: https://www.openlogix.org/logix-engine/scripting/
"""

import json
import subprocess

PROTOCOL_VERSION = "2025-11-25"


class EngineError(Exception):
    """A tool's error, or a protocol error.

    `error` is the tool's error object (Tool API, Errors): `category`,
    `message`, `details`, `diagnostics`, and `action` and `data` when given.
    """

    def __init__(self, error):
        self.error = error
        super().__init__(error.get("message", str(error)))

    @property
    def category(self):
        return self.error.get("category")

    @property
    def action(self):
        """The suggested action's code, such as `connect_board`, or None."""
        return (self.error.get("action") or {}).get("code")


class Engine:
    """A running Logix Engine, talked to over its standard input and output.

    `on_progress(message, progress, total)` gets each progress notification
    of a call made with `progress=True`, and `on_output(line)` each line of
    a call made with `output=True` (a `logix/output` notification: its
    `tool`, `kind`, `level` and `text`). The engine's warnings and errors go
    to this process's standard error.
    """

    def __init__(self, engine, engine_folder, args=(), on_progress=None,
                 on_output=None, client_name="logix-engine-script"):
        self.on_progress = on_progress
        self.on_output = on_output
        self._next_id = 0
        self._process = subprocess.Popen(
            [engine, "--engine-folder", engine_folder, *args],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.server = self._request("initialize", {
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": client_name, "version": "1"},
        })
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def call(self, tool, progress=False, output=False, **arguments):
        """Calls a tool and returns its result, or raises EngineError."""
        meta = {}
        if progress:
            meta["progressToken"] = self._next_id + 1
        if output:
            meta["logix/output"] = True
        params = {"name": tool, "arguments": arguments}
        if meta:
            params["_meta"] = meta
        result = self._request("tools/call", params)
        content = result.get("structuredContent") or {}
        if result.get("isError"):
            raise EngineError(content or {"message": _text(result)})
        return content

    def close(self):
        """Ends the engine: closing its standard input asks it to exit."""
        if self._process.poll() is None:
            self._process.stdin.close()
            try:
                self._process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self._process.kill()
                self._process.wait()
        self._process.stdout.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def _send(self, message):
        line = json.dumps(message, separators=(",", ":")) + "\n"
        self._process.stdin.write(line.encode("utf-8"))
        self._process.stdin.flush()

    def _request(self, method, params):
        self._next_id += 1
        request_id = self._next_id
        self._send({"jsonrpc": "2.0", "id": request_id, "method": method,
                    "params": params})
        while True:
            line = self._process.stdout.readline()
            if not line:
                raise EngineError({"category": "engine", "message":
                                   "Logix Engine exited: see its messages "
                                   "on standard error."})
            message = json.loads(line)
            if "method" in message:
                self._handle(message)
            elif message.get("id") == request_id:
                if "error" in message:
                    raise EngineError({"category": "request",
                                       "message": message["error"]["message"],
                                       "data": message["error"]})
                return message["result"]

    def _handle(self, message):
        """A notification, or a request from the engine, while a call runs."""
        method, params = message["method"], message.get("params") or {}
        if "id" in message:
            # The only request an engine may send this client is a ping.
            if method == "ping":
                self._send({"jsonrpc": "2.0", "id": message["id"],
                            "result": {}})
            else:
                self._send({"jsonrpc": "2.0", "id": message["id"],
                            "error": {"code": -32601,
                                      "message": "Method not found"}})
        elif method == "notifications/progress" and self.on_progress:
            self.on_progress(params.get("message"), params.get("progress"),
                             params.get("total"))
        elif method == "logix/output" and self.on_output:
            self.on_output(params)


def _text(result):
    return " ".join(part.get("text", "") for part in result.get("content", []))


if __name__ == "__main__":
    # Try it: python3 logix_engine.py <logix-engine> <engine folder>
    import sys

    if len(sys.argv) != 3:
        sys.exit("Usage: logix_engine.py <logix-engine> <engine folder>")
    with Engine(sys.argv[1], sys.argv[2]) as engine:
        info = engine.call("get_engine_info")
        print("Logix Engine", info["engine_version"])
