# Text Actions - action options (profile, copy, drafts, variants)

**Date:** 2026-12-08 · **Author:** Bogdan

## What it does

Actions in `actions.json` can set four optional fields. None of the built-in
actions use them; they are for your own actions (a reply action is the
typical case: see the example in the README).

- `"profile": true` - your **Profile** (who you are, how you write) is sent
  as context. The Profile screen (footer button, `p` in settings, `Ctrl+S`
  saves) only shows once an action uses it. Empty profile = error.
- `"output": "copy"` - `Enter` copies the result instead of replacing the
  selection, Copy is the primary button and the diff is skipped.
- `"options": N` - N drafts, shown as numbered cards. `Ctrl+1`..`Ctrl+N` or a
  click copies one, `Up`/`Down` picks, `Enter` uses the picked one. Follow-ups
  and the refine box work on the picked draft; variants and Regenerate give N
  new drafts.
- `"variants": [{ label, instruction }]` - quick buttons on the result that
  re-run the action on the original input with extra direction.

## Why

Replying to someone else's text needs to sound like you (profile), must not
paste over their post (copy), and the first draft is often close but not
right (drafts, variants).

## How it works

- `run --action`: `profile` appends `Profile of the person replying:` plus the
  config's `profile` to the system prompt (and, for a screenshot, to stay
  consistent with that person). `--instruction` is appended as
  `Extra direction: ...`. `options > 1` asks for N versions separated by a
  line with only `---`, no numbering. One request, one result.
- `profile-save` saves stdin as the profile (text never on argv).
- `list` passes `output`, `variants` and `options` to the overlay.
- `TextActions.qml`: `copyMode` comes from the run's first action, so
  follow-ups keep it. `options` splits the last step's output on `---` lines
  (and strips stray numbering); `optionIndex` is the picked card and
  `chosenText` the picked draft. `paste`/`copy` read the staged result, so the
  chosen draft is staged first (`withChosen`). Steps carry `fromSelection`, so
  the first run, Regenerate and variants re-read the staged selection.
- `usesProfile` (any action with `profile: true`) shows or hides the Profile
  button, its hint and the `p` key.
- The Profile box is Qt's `TextArea` in a `ScrollView`, styled with the kit's
  `BorderSurface`, because the Omarchy UI kit has no multi-line input.
  `QtQuick.Controls` is imported `as QQC` so it does not shadow the kit's
  `TextField` and `Button`.

## Notes

- The model sometimes numbers drafts anyway; the split strips a leading
  "1." / "-". If it ignores `---`, the result shows as one block.
