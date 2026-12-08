# Text Actions - footer buttons and shortcuts

**Date:** 2026-12-08 · **Author:** Bogdan

## What it does

- **Footer of the main screen**: a model picker (the kit's `Dropdown`) and an
  **Options** button. The old "Model: ..." button that opened settings is
  gone; Options (or `Ctrl+,`) opens settings now. A **Profile** button shows
  too when an action uses the profile (see `2026-12-08-action-options.md`).
- `Ctrl+1`..`Ctrl+9` run the Nth item of the filtered list (handled in the
  search box's key handler); each row shows a dim "Ctrl+N" hint.
- Leaving settings with `Esc` focuses the search box again (before, typing
  went nowhere).
- Opening the overlay clears the search box and the refine box. `open()`
  reset `filterText` but not the `TextField`s, so old text stayed.

## Why

Switching models meant going through settings, and picking an action meant
typing or arrowing down.

## How it works

- Model picker: `options` built from `configModels`, `onChanged` calls the
  existing `useModel` (`set-model`). Hidden when there are no models.
- Profile from the footer: `openProfile("actions")` stores where to go back
  in `profileBack`; `leaveProfile()` handles Esc, Back and Save for both
  entry points.

## Notes

- Not tested by clicking: no click tool on the test machine (no `ydotool`).
  The buttons were checked for rendering, the shortcuts with `wtype`.
