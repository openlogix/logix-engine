# FPGA Design with Logix Engine and an AI Agent

In this tutorial, an AI agent designs hardware for you through Logix Engine.
You describe what you want, such as "make the LED fade through the colors of
the rainbow", and the agent writes the necessary source files, builds them,
tests them, shows the waveforms and programs the board. You don't need to
set up a toolchain, write Verilog yourself or even understand the Verilog
language.

The steps work with any AI agent that can use MCP servers. They show two:
[Google Antigravity](https://antigravity.google/), which you can use for
free with a Google account, as its desktop app or its CLI, and
[Claude Code](https://claude.com/claude-code). Where the agents differ, a
step has a tab for each: choose yours once, and every tab follows.

> [!TIP]
> The prompts in this tutorial are in English, but you can write them in any
> language your agent understands, such as Spanish, German, Hebrew, Japanese or even French.

## Background

Logix Engine ("the engine" in short) is an open source MCP server that takes
care of the FPGA design cycle: lint, build, test, simulate and program the
board. It works with AI agents, and with regular apps such as the
[Logix IDE](https://www.openlogix.org/ide/). It downloads the open source
FPGA tools it needs, and knows about boards, with their FPGAs and pins.
Logix Engine is part of the [Open Logix](https://www.openlogix.org) project.

![You talk to your AI agent, the agent uses Logix Engine and its open source FPGA tools, and the engine programs the FPGA board over USB](images/tutorial-blocks.svg)

## What you need

- **A computer:** a Mac with Apple Silicon (M1 or later), or a 64-bit (x64) PC
  with Windows 10 or 11, or with Linux (such as Ubuntu 22.04 or later).
- **An AI agent:**

    === "Antigravity CLI"

        The Antigravity CLI, in a terminal (on Windows, in PowerShell), installed and signed in with your Google
        account (the free plan works), so that `agy` starts it. If it isn't
        installed yet, follow
        [Antigravity's instructions](https://antigravity.google/docs/getting-started/).

    === "Antigravity app"

        The Antigravity desktop app, installed and signed in with your
        Google account (the free plan works). If it isn't installed yet,
        follow
        [Antigravity's instructions](https://antigravity.google/docs/getting-started/).

    === "Claude Code"

        Claude Code, in a terminal (on Windows, in PowerShell), installed
        and signed in to your Claude account, so that `claude` starts it. If it isn't installed yet, follow the official
        [Claude Code installation instructions](https://code.claude.com/docs/en/setup).

- **An FPGA board (optional):** one of the [supported boards](https://www.openlogix.org/logix-catalog/boards/)
  (or [your own](tool-api.md#board-specification)), with its USB cable.
  Without one, you can do every step but 9. The examples use the
  **iCESugar v1.5**: with another board, name yours in the prompts instead.

## Conventions

Each text block is labeled with where it goes:

**Terminal command:**

```sh
echo "a command to run in a terminal"
```

**AI prompt:**

```text
A prompt to type in your AI agent.
```

Type the prompts as they are, or in your own words or language.

Where the steps differ between macOS, Windows and Linux, they have a tab for
each, as they have for the agents: choose yours once, and every tab follows.
On Windows, the terminal is **PowerShell** (Start menu, type `PowerShell`).

## 1. Start your agent in a new folder

Make a folder for the tutorial's project, and go there. Choose your system
in the tabs below (macOS, Windows or Linux): every tab on the page follows.

=== "macOS"

    **Terminal command:**

    ```sh
    mkdir -p ~/logix-tutorial
    cd ~/logix-tutorial
    ```

=== "Windows"

    **PowerShell command:**

    ```powershell
    mkdir $HOME\logix-tutorial
    cd $HOME\logix-tutorial
    ```

=== "Linux"

    **Terminal command:**

    ```sh
    mkdir -p ~/logix-tutorial
    cd ~/logix-tutorial
    ```

Then start your agent there:

=== "Antigravity CLI"

    **Terminal command:**

    ```sh
    agy
    ```

=== "Antigravity app"

    In the app's sidebar, click **New Project**, then **Add Folder**, choose
    the `logix-tutorial` folder in your home folder, and click **Create**.
    If it asks for a mode, choose **Local mode**.

=== "Claude Code"

    **Terminal command:**

    ```sh
    claude
    ```

If the agent asks whether you trust the folder, say yes.

## 2. Let the agent install the engine

The agent installs Logix Engine for you, following this page:

**AI prompt:**

```text
Install Logix Engine for me. Follow "Install the engine yourself" at
https://www.openlogix.org/logix-engine/tutorial/
```

The agent downloads the engine from its Latest release, checks that it
runs, and connects it to itself. It asks before each command it runs and
each file it changes: read what it says, and approve. It ends by asking you
to restart it.

Restart the agent, so it connects to the engine, and check that it's
connected:

=== "Antigravity CLI"

    Leave it:

    **AI prompt:**

    ```text
    /exit
    ```

    Then start it again in the same folder:

    **Terminal command:**

    ```sh
    agy
    ```

    Check that it's connected:

    **AI prompt:**

    ```text
    /mcp
    ```

=== "Antigravity app"

    In the sidebar, open **Customizations**, then **Installed**: under
    **MCP Servers**, `logix-engine` has a green dot. If it has none, click
    **More actions** (⋮) next to it and choose **Restart**. If it isn't
    listed, quit the app and open it again.

=== "Claude Code"

    Leave it:

    **AI prompt:**

    ```text
    /exit
    ```

    Then start it again in the same folder:

    **Terminal command:**

    ```sh
    claude
    ```

    Check that it's connected:

    **AI prompt:**

    ```text
    /mcp
    ```

The list shows `logix-engine` as connected. If you'd rather install the
engine yourself, or the agent gets stuck, follow
[Install the engine yourself](#install-the-engine-yourself) at the end of
this page, then come back here.

## 3. Meet the engine

Ask what the engine can do:

**AI prompt:**

```text
What can Logix Engine do? Keep it short.
```

The agent lists the engine's tools: lint, build, test, simulate, program the
board and more.

The agent asks for your permission before it uses the engine's tools and
before it writes files in your folder. Let it use the engine's tools without
asking, so the rest of the tutorial flows:

=== "Antigravity CLI"

    Press `y` to allow each tool call. To stop Antigravity asking about the
    engine's tools, type `/permissions` and add an allow rule for
    `mcp(logix-engine/*)`.

=== "Antigravity app"

    Click **Allow** on the card the app shows for each of the engine's tool
    calls. A permission preset that allows MCP tools stops the cards
    (Settings, **General**, **Global Permissions**, **Permission Preset**),
    but it allows web access too, so you may prefer to allow each call.

=== "Claude Code"

    The first time Claude uses one of the engine's tools, choose
    **"Yes, and don't ask again"** for the `logix-engine` tools.

Now tell the engine to fetch the open source FPGA tools it needs:

**AI prompt:**

```text
Download the FPGA tools the engine needs, and show me the progress.
```

> [!NOTE]
> The tools are downloaded into the engine's own folder,
> `.logix/antigravity/engine-data` (or `.logix/claude-code/engine-data`) in
> your home folder, and don't change your computer's setup. This takes a
> minute or two, only the first time.

## 4. Choose your board

**AI prompt:**

```text
Which boards does the engine support? Group them by FPGA family, names only.
```

The engine knows about 80 boards: their FPGA, how to program them, and
what's on their pins. Find yours, and ask about it:

**AI prompt:**

```text
Tell me about the iCESugar v1.5: its FPGA, its clock, its LED and its switches.
```

The agent answers from what the engine knows about its [supported boards](https://www.openlogix.org/logix-catalog/boards/): an iCE40 UltraPlus UP5K, a
12 MHz clock on pin 35, an RGB LED that's lit when its pins are low, and 4
switches, with their pins. It never has to guess a pin.
To see how two boards differ:

**AI prompt:**

```text
Compare the iCESugar v1.5 with the iCEBreaker.
```

## 5. Blink an LED

**AI prompt:**

```text
Start a new project here for the iCESugar v1.5: blink the RGB LED in green about once a second. Then build it.
```

The agent writes three files and builds them:

- `main.v`: the design, a counter whose top bit drives the LED's green pin.
- `pinout.pcf`: which FPGA pins the design's signals use.
- `logix.json`: the agent's notes on the project, such as its board.

The build ends with a bitstream in the `_build/` folder in the project, and
a short report: how much of the FPGA the design uses, and the fastest clock
it could run at.

## 6. See it as a diagram

**AI prompt:**

```text
Make a diagram of the design and open it.
```

The engine draws the design as a schematic and opens it in a window of its own,
Logix Diagrams:
the counter's register, the RGB LED's driver and the pins.

![The diagram of the blinky design: the clock, the counter, the RGB LED's driver and its pins](images/diagram.png)

Try it:

- **Hover** over a block or a wire to see its details, such as a signal's
  name and width.
- **Drag** to move the drawing, **scroll** to zoom, and click **Fit** to see
  all of it again.
- **Find** (Ctrl+F, or ⌘F on a Mac) moves to a name in the module shown.
- Ask the agent about what you see, such as "What's the block between the
  counter and the LED?"

## 7. Test it

On an FPGA, you test before you program the board. Ask for a testbench, a
simulation that checks what the design does:

**AI prompt:**

```text
Write a testbench that checks the green LED turns on and off at the right times, using a small counter so the test is quick. Run it.
```

The agent writes `main_tb.v`, and the test passes. Now see a failure:

**AI prompt:**

```text
Change the testbench to expect the LED to turn on one clock cycle too early. Run it, explain the failure, then put it back.
```

The engine reports the failed check at its line and simulation time, and
the agent explains what went wrong.

## 8. See the signals

**AI prompt:**

```text
Simulate the testbench and show me the waveforms.
```

The waveform viewer opens in a window of its own, Logix Waveforms, with the
testbench's signals. It saves your view (the signals shown, the zoom) as you
change it, so the next simulation opens the same way.

![The waveform viewer showing a testbench's signals over time: the clock, the LED outputs and the design's counter](images/waveforms.png)

Try it:

- **Read the waves:** each row on the right is one signal over time, from
  left to right: the clock ticking, the counter counting up, and the LED
  changing as the counter's top bits change.
- **Click** in the waves to put the cursor there: the **Value** column shows
  each signal's value at that time.
- **Zoom** with the **−** and **+** buttons, or with the mouse wheel or a
  pinch, to see single clock cycles; **Fit** shows the whole simulation.
- **Cycles** counts time in clock cycles instead of nanoseconds.
- **Show a signal:** tick its box in the signal list on the left.

Close the window when you're done. The windows also close when the agent ends.

## 9. Program the board

Connect the board with its USB cable.

**AI prompt:**

```text
Is my board connected?
```

The agent lists what's connected, and how well each device matches your board.

=== "macOS"

    No driver is needed: macOS lets the engine program every board as it is.

=== "Windows"

    The iCESugar v1.5 needs no driver. Many other boards, such as those with
    an FTDI chip, need the WinUSB driver before the engine can program them,
    and the agent says so when it lists the devices. Then ask:

    **AI prompt:**

    ```text
    Install the driver my board needs.
    ```

    The agent explains what changes and asks you first. Then Windows asks
    whether Logix Engine may make changes to your device: choose **Yes**.
    Installing takes a minute or two. To give the board its old driver back
    later, for the board maker's own tools, ask the agent to remove it.

=== "Linux"

    On Linux, your board needs a udev rule that lets your user account open
    it before the engine can program it. If the agent says it
    can't open the board, ask:

    **AI prompt:**

    ```text
    Let me use my board: add the udev rule it needs.
    ```

    The agent explains what changes and asks you first; the rule covers your
    board's USB IDs only. Then Linux asks for your password. If it can't show
    a password dialog, such as over SSH, the agent gives you the commands to
    run instead.

Then:

**AI prompt:**

```text
Program the board with the design.
```

The LED blinks green, about once a second: a design that went from a
sentence to real hardware.

## 10. Change it with prompts

From here on, say what you want, and the agent changes the design in your
project folder, tests it and programs the board. Try these one at a time,
and watch the board after each:

**AI prompt:**

```text
Change the design: make the LED step through its 8 colors (off, red, green, blue and their mixes), about 2 a second. Update the testbench, run it, then program the board.
```

**AI prompt:**

```text
Use the 4 switches: switch 1 pauses the colors, and switches 2 to 4 set the speed. Test it and program the board.
```

**AI prompt:**

```text
Make the LED fade smoothly through the colors of the rainbow, using PWM. Program the board.
```

**AI prompt:**

```text
When switch 1 is on, make the LED breathe slowly on and off in blue, like a sleeping laptop, instead of the rainbow.
```

Bigger changes work too:

**AI prompt:**

```text
Put the rainbow in its own module with a speed parameter, give it its own testbench, and keep main.v short. Run all the tests.
```

> [!TIP]
> If the board does something you didn't expect, say what you see, such as
> "the LED is green when it should be red", and let the agent find out why.

## 11. Look inside with the debugger

A simulation shows every signal, but only what the testbench models. To see
what the design does on the board itself, the agent can add the Logix
debugger: a small piece of logic, added to a debug build only, that reads
chosen signals while the design runs and lets you set some of them. It talks
to your computer over the board's USB serial port, on the same cable, and
your sources don't change.

**AI prompt:**

```text
Debug the design on the board: watch the rainbow's color and brightness as it runs, and let me take over its speed. Open the debug panel so I can see it.
```

The agent lists the design's signals, writes a debug file naming the ones
to watch and drive, builds a debug build in its own folder (`_build_debug`),
programs the board and opens a session. The debug panel opens in your
browser: a chart of the watched signals as the LED fades, and a field for
each signal you drive.

Try it:

- **Set the speed** in the panel, such as twice what it is, and watch the
  LED and the chart change at once, with no new build.
- **Ask the agent** what it sees: "What's the brightness now? Read it twice,
  a second apart."
- **Let the agent drive it:** "Stop the rainbow by setting its speed to 0,
  then give the speed back to the design."

When you're done:

**AI prompt:**

```text
Close the debug session and program the board with the normal build.
```

> [!TIP]
> When the board does something the testbench says it shouldn't, say so and
> ask the agent to find out with the debugger. It follows
> [Debugging with an AI agent](debugging-with-ai.md): watch a few signals,
> narrow the bug down, then fix the design and suggest a test that catches it.

## 12. Ask questions

The agent knows your design and the engine's reports, so ask about either:

**AI prompt:**

```text
How much of the FPGA does the design use now? What uses the most?
```

**AI prompt:**

```text
What's the fastest clock this design could run at, and what limits it?
```

**AI prompt:**

```text
Explain main.v line by line, as if I'm new to Verilog.
```

**AI prompt:**

```text
Why did you choose that counter width? What would happen with a 20-bit counter?
```

## 13. When things go wrong

The engine reports problems as data, with their file and line, so the agent
can fix them:

**AI prompt:**

```text
Put a typo in main.v on purpose, build it, show me the error, then fix it.
```

**AI prompt:**

```text
Check the design for warnings with the linter, and fix them.
```

**AI prompt:**

```text
Format all the Verilog files.
```

Disconnect the board, then:

**AI prompt:**

```text
Program the board with the design.
```

The agent reports that the board isn't detected, and what to check.
Connect it again and ask again.

## 14. Upload without the agent (optional)

The agent can also write a script for what you do often, such as building
the design and programming the board. You then run it yourself, with no AI.

**AI prompt:**

```text
Write a script that uses Logix Engine to build the design and program the board, so I can run it myself in a terminal, without you. Write it in a language my computer already has, so I have nothing to install. Each time it runs, it should use the files that are in the folder then, so it still works after I add, change or remove files. Run it to check that it works, then tell me how to run it.
```

The agent picks the language, so your script may differ from someone
else's. It ends with the command that runs the script.

Try it: change something in the design, such as the rainbow's speed, save
the file, and run the script. The board shows the change. If the design has a
mistake, the script says what's wrong and leaves the board as it is.

## 15. Keep going

Some ideas, each one prompt:

- "Send 'hello' over the board's USB serial port once a second, and show me how to read it on my computer."
- "Make a reaction game: light the LED in a random color, and count how long until I flip switch 1."
- "Turn the color sequence into a table at the top of main.v that I can edit."
- "Make the design work on the iCEBreaker too." Then ask what changed.

Start each new design in its own folder, and start your agent there.

## Clean up

- Build files: ask the agent to clean the build folder, or delete `_build/`.
- To disconnect the engine from your agent:

    === "Antigravity CLI"

        Delete the `logix-engine` entry from `.gemini/config/mcp_config.json`
        in your home folder.

    === "Antigravity app"

        In **Customizations**, **Installed**, **MCP Servers**, click
        **More actions** (⋮) next to `logix-engine` and choose **Delete**.

    === "Claude Code"

        `claude mcp remove --scope user logix-engine`

- To remove the engine, delete your agent's folder in `.logix` in your home
  folder, `.logix/antigravity` or `.logix/claude-code`: it holds the engine
  and its engine folder. On Windows and Linux, if the agent installed
  a driver or a udev rule for a board, ask it to remove it first.

## Install the engine yourself

These are the steps the agent follows in step 2, if you'd rather do them
yourself. Agent: run them for the user, on their computer, then ask them to
restart you.

Each agent gets its own folder in `.logix` in your home folder, where the
engine goes: `antigravity` for Antigravity, `claude-code` for Claude Code
(for another agent, a short name of its own, such as `my-agent`).

1. **Install the engine.** Open the engine's
    [**Latest** release](https://github.com/openlogix/logix-engine/releases/latest)
    and follow the steps for your system on that page. They unpack the
    engine into `.logix/claude-code/engine-program` in your home folder,
    check that it runs, and connect it to Claude Code. They say exactly what
    that release needs, such as a step for files that aren't signed yet.
    Newer pre-releases on the
    [releases page](https://github.com/openlogix/logix-engine/releases) are
    development builds.

    === "Antigravity CLI"

        Take steps 1 to 3 with `antigravity` in place of `claude-code`, so
        the engine goes into `.logix/antigravity/engine-program`. In place
        of the step that connects it to Claude Code, add the engine to
        Antigravity's MCP servers, in `.gemini/config/mcp_config.json` in
        your home folder: make the file if it isn't there, and keep any
        servers it already has. Write full paths, with your home folder in
        place of `<home>` (JSON doesn't understand `~` or `$HOME`):

        === "macOS"

            ```json
            {
              "mcpServers": {
                "logix-engine": {
                  "command": "<home>/.logix/antigravity/engine-program/logix-engine",
                  "args": ["--engine-folder", "<home>/.logix/antigravity/engine-data"]
                }
              }
            }
            ```

            Your home folder is `/Users/` and your user name.

        === "Windows"

            ```json
            {
              "mcpServers": {
                "logix-engine": {
                  "command": "<home>\\.logix\\antigravity\\engine-program\\logix-engine.exe",
                  "args": ["--engine-folder", "<home>\\.logix\\antigravity\\engine-data"]
                }
              }
            }
            ```

            Your home folder is `C:\Users\` and your user name. Write each
            `\` twice, as JSON needs.

        === "Linux"

            ```json
            {
              "mcpServers": {
                "logix-engine": {
                  "command": "<home>/.logix/antigravity/engine-program/logix-engine",
                  "args": ["--engine-folder", "<home>/.logix/antigravity/engine-data"]
                }
              }
            }
            ```

            Your home folder is `/home/` and your user name.

    === "Antigravity app"

        Take the steps of the **Antigravity CLI** tab above, with one change:
        write the `logix-engine` entry in the app's MCP config file, whose
        path **Copy Config File Path** gives (in **Customizations**,
        **Installed**, the **MCP Servers** header). It's in `.gemini` in
        your home folder. Agent: if you aren't sure which file the app
        reads, ask the user to copy its path for you.

    === "Claude Code"

        Take all the steps as they are.

2. **Restart the agent**, so it connects to the engine: in the Antigravity
    app, **Restart** `logix-engine` in **Customizations**, **Installed**,
    **MCP Servers** (or quit the app and open it again); in a CLI, `/exit`,
    then start it again in the project folder.

The engine keeps the FPGA tools it downloads, and its logs, in its engine
folder, `engine-data` in the agent's folder, such as
`.logix/antigravity/engine-data` in your home folder. Each session's logs
are in a folder of their own in its `logs` folder, named by the session's
start time.

## Learn more

- [Logix Engine](https://www.openlogix.org/engine/): what it is and where
  it's going.
- [Tool API](tool-api.md): every tool the agent used here, for writing your
  own frontend or agent.
- [Logix IDE](https://www.openlogix.org/ide/): the same engine in an app,
  FPGA design, made easy.
- [Supported boards](https://www.openlogix.org/logix-catalog/boards/) and [supported FPGAs](https://www.openlogix.org/logix-catalog/fpgas/): what the engine
  works with, and how to add your own board.

Logix Engine is free and open source, under MIT or Apache 2.0. To report a
problem or share an idea, open an issue on
[GitHub](https://github.com/openlogix/logix-engine/issues).
