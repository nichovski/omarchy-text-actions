# Text Actions - follow-ups on the result

**Date:** 2026-12-08 · **Branch:** `feature/result-followups` · **Author:** Bogdan

## What it does

The result screen is no longer a dead end with only Copy and Replace:

- **Follow-up actions** - a row with every action (Improve, Fix grammar,
  Longer, Shorter, Simplify, Rephrase, Continue). Clicking one runs it on the
  current result.
- **Refine box** - a text field under the result. Type an instruction ("make it
  formal") and `Enter` runs it on the result. `Enter` on an empty box still
  replaces the selection.
- **Regenerate** (`Ctrl+R`) - runs the last step again on the same input.
- **Undo** (`Ctrl+Z`, shown after a follow-up) - goes back to the previous
  result.

The diff now marks what the **last step** changed in its own input, so after a
follow-up you see what that follow-up did.

## Why

After seeing the diff, the natural next move is "almost, but shorter" or "try
again". Before, that meant going back, reselecting text and starting over.

## How it works

`TextActions.qml` keeps a list of steps: `{ input, output, action, instruction }`.
`resultText` is the last step's output. `startStep` runs one step;
`finishStep` pushes it (or replaces the last one for regenerate).

- The first step works on the selection the old way (`--staged`, or the text
  after `--`).
- Every later step, and a regenerate, sends its input over **stdin** with the new
  `run --stdin` flag. For `--custom` the first stdin line is the instruction and
  the rest is the text. This keeps result text off the command line, in line
  with the earlier privacy work.
- `run` always writes its output to the staged result file, which `paste` and
  `copy` read. Undo pops a step in QML and calls the new `stage-result` command
  (stdin) so `Copy`/`Replace` use the result on screen, not the undone one.
- `runProc` writes its payload on start and then sets `stdinEnabled = false`
  to close stdin. `run --stdin` reads with `head -c`, which waits for EOF.
  Same pattern as the shell's clipboard plugin.
- A failed follow-up keeps the current result and shows the error in a red line
  under it.

## Notes

- Undo goes back one step at a time; there is no redo.
- Testing over IPC: `omarchy-shell shell call <id> <method> ""` needs the third
  argument even for methods without one, and only works while the overlay is
  open.
