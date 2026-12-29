# Scripts, the shell and skills

A script is JavaScript that reads an Ink document and asks for edits. Ink commits them as one undo step through the same checks as any other edit.

## Run a script

| Where | How |
| --- | --- |
| Ink | Open the Scripts panel, choose a preset or a `.js` file, set its inputs and press Run script |
| Shell | `ink-cli design.ink`, then `.run bar-chart color=#2A9D8F` or any line of JavaScript |
| Agent | The `execute` tool, or `run_script` and `list_scripts` with `--tools granular`. See [Code Mode](code-mode.md) |

In the command palette, search by preset name (**Bar chart**) or category (**Charts**) and press Enter to edit the inputs. Choose **Open a script file…** to load your own file in the same panel.

Scripts run only when someone asks. Opening a document, choosing a script or changing an input does not run one.

You can edit another preset while a script runs. Ink keeps your selection and shows the previous script’s name and status in Scripts. Choose **Reopen** to inspect its output or fix an error, then **Return** to resume your draft. If the script generated a frame, **Show frame** brings it into view.

If you change inputs on the same form during a run, Ink keeps your edits and marks the result as using the previous inputs.

A script that returns an array of layers is a generator. Ink puts the layers in a new frame and stores the script and its inputs with it. Select the frame to change the inputs in the inspector, then press Run again. That replaces everything inside the frame, including layers you edited by hand, and undo brings them back. Detach script keeps the layers and removes the link.

The layers are ordinary ones. Edit, move and export them like any others.

**Save a copy** puts a preset in `%LOCALAPPDATA%\Ink\scripts`, or `scripts` inside `INK_DATA_DIR` when that is set. Edit the file in any program. Each run reads it again.

## Write a script

The functions, inputs and examples are in [the script skill](../skills/ink-scripts/SKILL.md).

## Limits

| Limit | Value |
| --- | --- |
| Running time | 5 seconds |
| JavaScript memory | 128 MiB |
| Edits in one run | 10,000 |
| Layers returned by a generator | 2,000 |
| Inputs | 64 |

Each run has its own `ink-script-worker` process with no file, network, timer or import functions. Ink ends the process if it does not stop by itself. The worker must be next to the program that starts it, which a workspace build takes care of.

A script can edit the page it runs on and pages it adds. It cannot remove pages, change other pages or change document settings such as variables and slides. Colour inputs take fixed colours and cannot follow a variable.

If the document changes while a script runs and the edits conflict, nothing is applied. Run it again.

## ink-cli

To [inspect a saved design or review it in Git](git.md), use `ink-cli inspect design.ink --json` or `ink-cli textconv design.ink`. Both read the file even while someone is editing it.

```sh
ink-cli                      # connect to the document open in Ink
ink-cli -d "Tickets"         # choose one by name, file name or id
ink-cli design.ink           # open a file without a window
ink-cli design.ink -c ".lint --json"
ink-cli design.ink -c ".run columns columns=12" -c ".save"
```

Lines that start with a dot are commands. Everything else is JavaScript, and each entry is one undo step:

```
hero = Insert(ink.page, { kind: "frame", name: "Hero", width: 640, height: 360, fill: "#101828" })
Update(hero, { radius: 16 })
.export hero.png --scale 2
.save
```

Variables stay between lines if they hold plain data. An entry continues on the next line until its brackets close. `.help` lists the commands.

With an open document, edits appear in Ink as you make them and the shell shows up as a participant. With a file, nothing is written until `.save`. When [custom grid columns](layout.md#grids) require upgrading a v1 file, use `.save --upgrade` in a local file session. Older versions of Ink cannot open the resulting v2 file. A file that is already open in Ink is locked, so connect to it instead.

`.export` chooses the format from the file name: PNG, JPEG, WebP, SVG, HTML or PDF, or [MP4, WebM, GIF and Lottie](export.md#from-a-program) for layers that move. It does not replace an existing file without `--force`. `.export shop.html cart --prototype` writes a clickable prototype that starts at the frame `cart`. `.export shop.html cart --css` or `--tailwind` writes [code that is laid out like the design](export.md#code-from-a-program). `.effect` writes a shader as [code for apps and websites](export.md#effects-from-a-program).

`.lint` [checks the whole design](agents.md#check-a-design) and explains which checks it skipped. Give layer IDs to narrow the results. For example, `.lint checkout --start cart` checks the checkout frame with the prototype starting at the cart. Repeat `--start` to include more starts. `.lint --json` prints the revision, findings and coverage without changing the design.

`.check` looks for [low contrast, flashing and lasting motion](motion.md#check-contrast-flashing-and-reduced-motion) on the page, or in the layers you name. `--json` prints everything it measured.

With `-c` or piped input, the shell stops at the first error and exits with status 1.

## Skills

The shell includes Ink's guides `ink-design`, `ink-diagram`, `ink-research`, `ink-handoff`, `ink-shader` and `ink-scripts`, nine [design skills by Jakub Krehel](agents.md#design-skills-by-jakub-krehel), such as `better-typography`, and two [transition skills by Jakub Antalik](agents.md#transition-skills-by-jakub-antalik). List the guides, read the design guide and open its component reference with these commands.

```text
.skills
.skills ink-design
.skills ink-design references/components.md
```

Use the relative path from the guide. The same files are available through [MCP](agents.md#skills) under IDs such as `ink:ink-design`. To use a guide directly in a harness, copy its entire directory from [skills/](../skills/), including any references. The skills by other authors are in [skills/third-party](../skills/third-party/).
