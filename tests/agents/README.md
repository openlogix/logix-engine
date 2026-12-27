# Clean AI agents at work with the engine

Does an AI agent that has never heard of Logix Engine work well with it?
These tests start real agents (Claude Code), each with one task a user
might give, such as "This design builds but the green LED never blinks",
and nothing else: an empty folder of its own, the engine as its only MCP
server, and no way to read this repo, other clones, notes, settings or FPGA
tools installed on the computer. What they stumble over is what to fix in
the engine: its instructions, descriptions, errors and results.

They aren't part of `scripts/test.sh` or CI: they cost money, take minutes
and differ from run to run. Run them after a change to what agents see, and
before a promotion.

## Run them

You need macOS (its `sandbox-exec` keeps an agent in its folder), Python 3
and Claude Code, signed in (`claude auth login`). Every run counts toward
your own Claude account. The script needs no Python packages.

```bash
scripts/build.sh
tests/agents/run.py run --hide <the folder of your other clones>
tests/agents/run.py report
```

`run` takes `--case` and `--model` (repeat them for more), `--times` (agents
differ, so two or three say more than one) and `--at-once`. `report` says how
each run ended, tests and builds each final design again, and lists the
largest results and every refused call. `show <run>` prints what one agent
did. The runs are in `~/.logix/agent-tests` (`--work` for another folder).

`run --board` runs the cases that need a board (`"board"` in their
`case.json`, today all on the iCESugar v1.5), one agent at a time: connect
it first. They program its flash. Two of the others say in their prompt that
no board is connected or expect none (`debug`, `program`), so run those with
it unplugged.

## Read the results

- **A design's checks** say whether the task was done right, whatever the
  agent said. Cases with an `answer` in their `case.json` need reading.
- **Refused calls** are the best source of improvements: several agents
  making the same mistake means a description or an error to improve, not
  a mistake of theirs.
- **"Structured content does not match"** is a bug of the engine: a result
  that breaks its tool's declared format (`tests/results.rs`).
- **"exceeds maximum allowed tokens"** too: the agent got nothing.
- **An agent that ran the FPGA tools itself**, or worked around the engine,
  is a finding even when its design is right.

## Add a case

A folder in `cases/`, named for what it tries:

| File | What it holds |
| --- | --- |
| `prompt.txt` | What the user says, in a user's words: no tool names, no hints |
| `files/` | The project the agent starts with. None for a new project |
| `case.json` | `about`; then `check` (how to check the final design: `board`, or `board_file` when the agent writes one, `test`, `build`, `unchanged` files, the project's `folder`) or `answer` (what a right answer says); `prepare` for a project with an earlier run's results; `board` when it needs one connected; and `hide`, folders of this computer a user may not have, such as Apple's developer tools |
