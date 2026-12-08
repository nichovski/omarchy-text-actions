# Text Actions - screenshots as input

**Date:** 2026-12-08 · **Author:** Bogdan

## What it does

Take a screenshot (Omarchy's screenshot copies it to the clipboard), select
nothing, press the overlay key and pick an action. The model reads the text
from the image. For a conversation thread it works on the last message and
uses the earlier ones as context. With a `profile` action it also stays
consistent with what that person already said in the thread.

The overlay shows "Screenshot from the clipboard" instead of the selected text.

## Why

Some text can't be selected (images, some apps), and a reply often depends on
a whole thread, which is easy to screenshot and hard to select.

## How it works

- `capture_selection` (bin/text-actions): after the copy key it checks the
  clipboard types. A text type is staged as before (now read with
  `--type text`, so an image clipboard never becomes garbage text). With no
  text but `image/png` (nothing was selected, so the clipboard kept the
  screenshot), the image is saved to the temp dir.
- `toggle` stages it as `$STATE_DIR/image` (0600) and summons the overlay with
  `{"staged":true,"image":true}`. A new toggle with text removes the old image.
- `run --staged` with empty text and a staged image sends the image: the user
  message becomes `[text, image_url(data:image/png;base64,...)]`. The base64
  goes through files (`--rawfile`, `--slurpfile`), never argv, which also avoids
  the per-argument size limit. The text part (`IMAGE_RULE`) tells the model the
  text is in the screenshot and to work on the last message of a thread.
- Content filter: a blocked screenshot is not retried on the fallback model
  (it may not read images); the error says to select the text instead.
- `TextActions.qml`: `stagedImage` drives the preview line. Steps now carry
  `fromSelection`, so the first step, Regenerate and the tone buttons all run
  with `--staged` (before, tone buttons resent the selected text over stdin,
  which is empty for a screenshot). The diff is skipped when the input is empty.

## Notes

- Needs a model that reads images. Tested with Azure gpt-6.2-sol on a real
  thread screenshot: the answer addressed the last message in context.
- Only `image/png` is read. Omarchy screenshots are PNG.
- An old screenshot still in the clipboard is used if nothing is selected;
  the preview line makes that visible.
